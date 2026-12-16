//! Строка поиска по центру экрана. Обычное поле Win32: появляется мгновенно и почти ничего не весит.

use crate::desktop::work_area;
use core::ffi::c_void;
use std::cell::Cell;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const BG: COLORREF = COLORREF(0x0024_1F1E);
const FG: COLORREF = COLORREF(0x00F2_F0EF);
const EM_SETSEL: u32 = 0x00B1;
const HINT_FG: COLORREF = COLORREF(0x0096_908D);

thread_local! {
    static BAR: Cell<HWND> = Cell::new(HWND::default());
    static EDIT: Cell<HWND> = Cell::new(HWND::default());
    static BRUSH: Cell<HBRUSH> = Cell::new(HBRUSH::default());
    static FONT: Cell<HFONT> = Cell::new(HFONT::default());
    static ON_ENTER: Cell<Option<fn(String)>> = const { Cell::new(None) };
    static ON_CANCEL: Cell<Option<fn()>> = const { Cell::new(None) };
}

pub unsafe fn create(inst: HINSTANCE, on_enter: fn(String), on_cancel: fn()) -> windows::core::Result<()> {
    ON_ENTER.set(Some(on_enter));
    ON_CANCEL.set(Some(on_cancel));
    BRUSH.set(CreateSolidBrush(BG));
    let class = WNDCLASSW {
        lpfnWndProc: Some(bar_proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebSearch"),
        hbrBackground: BRUSH.get(),
        hCursor: LoadCursorW(None, IDC_IBEAM)?,
        ..Default::default()
    };
    RegisterClassW(&class);
    let bar = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        w!("HanamyWebSearch"),
        w!("Поиск"),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        10,
        10,
        None,
        None,
        Some(inst),
        None,
    )?;
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        bar,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const c_void,
        size_of_val(&corner) as u32,
    );
    let edit = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("EDIT"),
        None,
        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        0,
        0,
        10,
        10,
        Some(bar),
        None,
        Some(inst),
        None,
    )?;
    let _ = SetWindowSubclass(edit, Some(edit_proc), 1, 0);
    BAR.set(bar);
    EDIT.set(edit);
    Ok(())
}

pub unsafe fn is_open() -> bool {
    IsWindowVisible(BAR.get()).as_bool()
}

pub unsafe fn show(text: &str) {
    let (bar, edit) = (BAR.get(), EDIT.get());
    let r = work_area();
    let dpi = GetDpiForWindow(bar).max(96) as i32;
    let px = |v: i32| v * dpi / 96;
    let (width, height) = (px(640).min(r.right - r.left - px(40)), px(60));

    let font = CreateFontW(
        -px(21),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        w!("Segoe UI"),
    );
    SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    let old = FONT.replace(font);
    if !old.is_invalid() {
        let _ = DeleteObject(old.into());
    }

    let (x, y) = ((r.left + r.right - width) / 2, (r.top + r.bottom - height) / 2);
    let _ = SetWindowPos(bar, Some(HWND_TOPMOST), x, y, width, height, SWP_NOACTIVATE);
    let _ = SetWindowPos(edit, None, px(22), px(15), width - px(44), px(30), SWP_NOZORDER | SWP_NOACTIVATE);
    let _ = SetWindowTextW(edit, &HSTRING::from(text));
    let _ = ShowWindow(bar, SW_SHOW);
    let _ = SetForegroundWindow(bar);
    let _ = SetFocus(Some(edit));
    SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
}

unsafe fn hide() {
    let _ = ShowWindow(BAR.get(), SW_HIDE);
}

unsafe extern "system" fn edit_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    const ENTER: usize = 13;
    const ESC: usize = 27;
    match (msg, wp.0) {
        (WM_KEYDOWN, ENTER) => {
            let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
            let n = GetWindowTextW(h, &mut buf) as usize;
            hide();
            if let Some(f) = ON_ENTER.get() {
                f(String::from_utf16_lossy(&buf[..n]));
            }
            LRESULT(0)
        }
        (WM_KEYDOWN, ESC) => {
            hide();
            if let Some(f) = ON_CANCEL.get() {
                f();
            }
            LRESULT(0)
        }
        (WM_PAINT, _) => {
            let r = DefSubclassProc(h, msg, wp, lp);
            if GetWindowTextLengthW(h) == 0 {
                let dc = GetDC(Some(h));
                let old = SelectObject(dc, FONT.get().into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, HINT_FG);
                let hint: Vec<u16> = "Поиск или адрес сайта".encode_utf16().collect();
                let _ = TextOutW(dc, 2, 0, &hint);
                SelectObject(dc, old);
                ReleaseDC(Some(h), dc);
            }
            r
        }
        // Без этого поле пищит на Enter и Esc.
        (WM_CHAR, ENTER | ESC) => LRESULT(0),
        _ => DefSubclassProc(h, msg, wp, lp),
    }
}

unsafe extern "system" fn bar_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT => {
            let dc = HDC(wp.0 as *mut c_void);
            SetTextColor(dc, FG);
            SetBkColor(dc, BG);
            LRESULT(BRUSH.get().0 as isize)
        }
        // Текст изменился: подсказку надо стереть или показать снова.
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => {
            let _ = InvalidateRect(Some(EDIT.get()), None, true);
            LRESULT(0)
        }
        // Кликнули мимо строки: прячем её.
        WM_ACTIVATE if wp.0 & 0xFFFF == 0 => {
            hide();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
