//! Рабочий стол Windows: куда встроить страницу и как узнать, что под курсором ярлык.

use core::ffi::c_void;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy)]
pub struct Desktop {
    pub progman: HWND,
    /// Окно, в которое встраиваем страницу.
    pub parent: HWND,
    pub defview: HWND,
    pub list: HWND,
    /// Верхнее окно, которое становится активным при клике по рабочему столу.
    pub top: HWND,
}

impl Desktop {
    pub unsafe fn find() -> windows::core::Result<Self> {
        let progman = FindWindowW(w!("Progman"), None)?;
        // Просим Explorer выделить отдельный слой под обои.
        SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);

        if let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
            // Windows 11 24H2+: ярлыки лежат прозрачным слоем прямо в Progman.
            let list = FindWindowExW(Some(defview), None, w!("SysListView32"), None)?;
            let layered = GetWindowLongPtrW(defview, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0;
            let parent = if layered {
                progman
            } else {
                FindWindowExW(None, Some(progman), w!("WorkerW"), None)?
            };
            return Ok(Self { progman, parent, defview, list, top: progman });
        }

        // Старая схема: ярлыки в одном WorkerW, обои в следующем за ним.
        let mut top = HWND::default();
        let _ = EnumWindows(Some(find_icons_owner), LPARAM(&mut top as *mut HWND as isize));
        let defview = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None)?;
        let list = FindWindowExW(Some(defview), None, w!("SysListView32"), None)?;
        let parent = FindWindowExW(None, Some(top), w!("WorkerW"), None)?;
        Ok(Self { progman, parent, defview, list, top })
    }

    /// Ставит окно на место обоев: весь основной монитор, под ярлыками.
    pub unsafe fn place(&self, host: HWND) {
        let r = crate::tray::monitor();
        let mut p = [POINT { x: r.left, y: r.top }];
        MapWindowPoints(None, Some(self.parent), &mut p);
        let after = if self.parent == self.progman { self.defview } else { HWND_TOP };
        let _ = SetWindowPos(
            host,
            Some(after),
            p[0].x,
            p[0].y,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE,
        );
    }

    pub unsafe fn is_foreground(&self) -> bool {
        let f = GetForegroundWindow();
        f == self.top || f == self.progman
    }

    /// Курсор именно над рабочим столом, а не над другим окном?
    pub unsafe fn owns_point(&self, pt: POINT) -> bool {
        let h = WindowFromPoint(pt);
        h == self.list || h == self.defview || h == self.progman || h == self.parent
    }
}

/// Место для страниц внутри окна размером с монитор: всё, кроме панели.
pub unsafe fn page_area() -> RECT {
    let (m, w) = (crate::tray::monitor(), work_area());
    RECT { left: w.left - m.left, top: w.top - m.top, right: w.right - m.left, bottom: w.bottom - m.top }
}

/// Основной монитор без панели задач.
pub unsafe fn work_area() -> RECT {
    let mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    mi.rcWork
}

unsafe extern "system" fn find_icons_owner(h: HWND, l: LPARAM) -> BOOL {
    if FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok() {
        *(l.0 as *mut HWND) = h;
        return false.into();
    }
    true.into()
}

/// Список ярлыков живёт в процессе Explorer, поэтому структура запроса
/// должна лежать в его памяти. Буфер выделяется один раз.
pub struct IconHitTest {
    list: HWND,
    process: HANDLE,
    remote: *mut c_void,
}

/// LVHITTESTINFO
#[repr(C)]
#[derive(Default)]
struct HitInfo {
    pt: POINT,
    flags: u32,
    item: i32,
    sub_item: i32,
    group: i32,
}

const LVM_HITTEST: u32 = 0x1012;

impl IconHitTest {
    pub unsafe fn new(list: HWND) -> windows::core::Result<Self> {
        let mut pid = 0;
        GetWindowThreadProcessId(list, Some(&mut pid));
        let process = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_WRITE, false, pid)?;
        let remote = VirtualAllocEx(process, None, size_of::<HitInfo>(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if remote.is_null() {
            let e = windows::core::Error::from_thread();
            let _ = CloseHandle(process);
            return Err(e);
        }
        Ok(Self { list, process, remote })
    }

    /// При любой ошибке отвечаем «ярлык», чтобы не отнимать клики у рабочего стола.
    pub unsafe fn on_icon(&self, screen: POINT) -> bool {
        // Ярлыки могут быть отключены в меню «Вид», но список помнит их места.
        if !IsWindowVisible(self.list).as_bool() {
            return false;
        }
        let mut p = [screen];
        MapWindowPoints(None, Some(self.list), &mut p);
        let info = HitInfo { pt: p[0], ..Default::default() };
        let written = WriteProcessMemory(
            self.process,
            self.remote,
            &info as *const HitInfo as *const c_void,
            size_of::<HitInfo>(),
            None,
        );
        if written.is_err() {
            return true;
        }
        let mut index = 0usize;
        let sent = SendMessageTimeoutW(
            self.list,
            LVM_HITTEST,
            WPARAM(0),
            LPARAM(self.remote as isize),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut index),
        );
        sent.0 == 0 || index as i32 != -1
    }

    /// Возвращает память Explorer. Вызывается один раз перед выходом.
    pub unsafe fn release(&self) {
        let _ = VirtualFreeEx(self.process, self.remote, 0, MEM_RELEASE);
        let _ = CloseHandle(self.process);
    }
}
