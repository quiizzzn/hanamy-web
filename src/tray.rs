//! Родная панель Windows: прячется целиком, но продолжает работать, и через неё доступны значки трея.
//! Прятать её окно нельзя, иначе пропадут и значки, поэтому оно делается полностью прозрачным:
//! такое окно не видно, и мышь проходит сквозь него.

use crate::apps::{self, js};
use crate::system;
use std::collections::HashSet;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe fn bar() -> Option<HWND> {
    FindWindowW(w!("Shell_TrayWnd"), None).ok()
}

unsafe fn set_alpha(h: HWND, alpha: u8) {
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    let bit = WS_EX_LAYERED.0 as isize;
    if alpha < 255 {
        if ex & bit == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | bit);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA);
    } else if ex & bit != 0 {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !bit);
    }
}

unsafe fn is_hidden(h: HWND) -> bool {
    let (mut a, mut f) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut f)).is_ok() && f.0 & LWA_ALPHA.0 != 0 && a == 0
}

/// Прячет панель Windows. Автоскрытие нужно, чтобы она не занимала место у окон.
pub unsafe fn hide_bar() {
    if let Some(h) = bar().filter(|h| !is_hidden(*h)) {
        system::hold_auto_hide(true);
        set_alpha(h, 0);
    }
}

/// Возвращает панель Windows, какой она была.
pub unsafe fn show_bar() {
    let Some(h) = bar() else { return };
    system::hold_auto_hide(false);
    set_alpha(h, 255);
    if let Some(h) = overflow() {
        set_alpha(h, 255);
    }
}

/// Основной монитор целиком.
pub unsafe fn monitor() -> RECT {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut mi);
    mi.rcMonitor
}

/// Сторож: ждёт конца программы и, если она не успела прибрать за собой, возвращает панель Windows.
pub unsafe fn guard(pid: u32) {
    use windows::Win32::System::Threading::*;
    if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
        WaitForSingleObject(p, INFINITE);
    }
    if !bar().is_some_and(|h| is_hidden(h)) {
        return;
    }
    // Программа могла перезапуститься сама, тогда панель уже в её руках.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if FindWindowW(w!("HanamyWebMain"), None).is_err() {
        show_bar();
    }
}

// ---------------------------------------------------------------- значки трея

struct Icon {
    name: String,
    element: IUIAutomationElement,
}

unsafe fn buttons(a: &IUIAutomation, window: HWND) -> Vec<(String, Icon)> {
    let list = (|| {
        let class = a.CreatePropertyCondition(UIA_ClassNamePropertyId, &"SystemTray.NormalButton".into())?;
        a.ElementFromHandle(window)?.FindAll(TreeScope_Descendants, &class)
    })();
    let Ok(list) = list else { return Vec::new() };
    (0..list.Length().unwrap_or(0))
        .filter_map(|i| {
            let element = list.GetElement(i).ok()?;
            let id = element.CurrentAutomationId().ok()?.to_string();
            Some((id, Icon { name: element.CurrentName().unwrap_or_default().to_string(), element }))
        })
        .collect()
}

/// Стрелка «Показать скрытые значки». От кнопки языка отличается подписью: у языка она в несколько строк.
unsafe fn press_arrow(on_bar: &[(String, Icon)]) -> bool {
    let arrow = on_bar.iter().find(|(id, i)| id == "SystemTrayIcon" && !i.name.contains(['\n', '\r']));
    if let Some((_, i)) = arrow {
        press(&i.element);
    }
    arrow.is_some()
}

unsafe fn press(e: &IUIAutomationElement) {
    if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
        let _ = p.Invoke();
    }
}

unsafe fn overflow() -> Option<HWND> {
    FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok()
}

/// Родная панель или её окно значков: их мы открываем сами, рабочим окном они не считаются.
pub unsafe fn is_native(h: HWND) -> bool {
    Some(h) == bar() || Some(h) == overflow()
}

/// Открытое сейчас обычное меню Windows.
pub unsafe fn open_menu() -> Option<HWND> {
    FindWindowW(w!("#32768"), None).ok().filter(|h| IsWindowVisible(*h).as_bool())
}

/// Прибирает после меню значка: закрывает его, если программа сама не заметила нажатия мимо,
/// и родное окно значков, если оно осталось открытым (невидимым).
pub unsafe fn tidy(menu: Option<isize>) {
    std::thread::sleep(std::time::Duration::from_millis(250));
    if let Some(h) = menu.map(|m| HWND(m as _)).filter(|h| IsWindowVisible(*h).as_bool()) {
        let _ = PostMessageW(Some(h), WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
    }
    let Some(h) = overflow().filter(|h| IsWindowVisible(*h).as_bool()) else { return };
    if GetForegroundWindow() == h {
        keys(&[VK_ESCAPE]);
    } else if let (Ok(a), Some(b)) = (CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER), bar()) {
        press_arrow(&buttons(&a, b));
    }
}

/// Невидимо открывает родное окно со скрытыми значками и отдаёт все значки.
/// Закрывает его, только если shut: вместе с ним закрылось бы и меню значка.
unsafe fn with_icons<T>(shut: bool, work: impl FnOnce(&[Icon]) -> T) -> Option<T> {
    let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let mut on_bar = buttons(&a, bar()?);
    // У скрытой панели Windows выгружает кнопки. Win+B выдвигает её (невидимую) и возвращает их.
    if on_bar.is_empty() {
        keys(&[VK_LWIN, VK_B]);
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            on_bar = buttons(&a, bar()?);
            if !on_bar.is_empty() {
                break;
            }
        }
    }
    if let Some(h) = overflow() {
        set_alpha(h, 0);
    }
    let mut icons = Vec::new();
    let mut opened = None;
    // Окно могло остаться открытым после меню, тогда стрелка его бы закрыла.
    let mut pressed = false;
    for _ in 0..30 {
        if let Some(h) = overflow().filter(|h| IsWindowVisible(*h).as_bool()) {
            set_alpha(h, 0);
            let found = buttons(&a, h);
            if !found.is_empty() {
                icons.extend(found.into_iter().map(|(_, i)| i));
                opened = Some(h);
                break;
            }
        } else if !pressed {
            pressed = true;
            if !press_arrow(&on_bar) {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    icons.extend(on_bar.into_iter().filter(|(id, _)| id == "NotifyItemIcon").map(|(_, i)| i));
    let out = work(&icons);
    if shut && opened.is_some_and(|h| IsWindowVisible(h).as_bool()) {
        if opened == Some(GetForegroundWindow()) {
            keys(&[VK_ESCAPE]);
        } else {
            press_arrow(&buttons(&a, bar()?));
        }
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if !opened.is_some_and(|h| IsWindowVisible(h).as_bool()) {
                break;
            }
        }
    }
    Some(out)
}

/// Значки приложений, как их запомнила Windows: имя программы, подсказка, картинка.
unsafe fn pictures() -> Vec<(String, String, Vec<u8>)> {
    let mut root = HKEY::default();
    if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), None, KEY_READ, &mut root).is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 64];
        let mut n = name.len() as u32;
        if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
            break;
        }
        let sub = PCWSTR(name.as_ptr());
        let read = |value: PCWSTR, kind: REG_ROUTINE_FLAGS| {
            let mut size = 0u32;
            if RegGetValueW(root, sub, value, kind, None, None, Some(&mut size)).is_err() {
                return Vec::new();
            }
            let mut buf = vec![0u8; size as usize];
            let ok = RegGetValueW(root, sub, value, kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)).is_ok();
            buf.truncate(if ok { size as usize } else { 0 });
            buf
        };
        let text = |b: Vec<u8>| {
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&w)
        };
        let exe = text(read(w!("ExecutablePath"), RRF_RT_REG_SZ));
        let exe = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
        let exe = exe.strip_suffix(".exe").unwrap_or(&exe).to_string();
        out.push((exe, text(read(w!("InitialTooltip"), RRF_RT_REG_SZ)), read(w!("IconSnapshot"), RRF_RT_REG_BINARY)));
    }
    let _ = RegCloseKey(root);
    out
}

unsafe fn running() -> HashSet<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = HashSet::new();
    if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            out.insert(name.strip_suffix(".exe").unwrap_or(&name).to_string());
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Подбирает картинку по подписи значка. Подписи программы меняют, поэтому сравнение мягкое.
fn match_picture(name: &str, pics: &[(String, String, Vec<u8>)]) -> Option<usize> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    let tip = |t: &str| t.trim().to_lowercase();
    pics.iter()
        .position(|p| !p.1.trim().is_empty() && (name.starts_with(&tip(&p.1)) || tip(&p.1).starts_with(&name)))
        .or_else(|| pics.iter().position(|p| p.0.len() > 2 && name.replace(' ', "").contains(&p.0)))
}

/// Список значков для страницы: [{n,i}].
pub unsafe fn list() -> String {
    let names = with_icons(true, |icons| icons.iter().map(|i| i.name.trim().to_string()).collect::<Vec<_>>()).unwrap_or_default();
    let alive = running();
    let mut pics: Vec<_> = pictures().into_iter().filter(|p| alive.contains(&p.0) && !p.2.is_empty()).collect();
    let _ = std::fs::create_dir_all(apps::icon_dir());
    let mut found: Vec<Option<(String, Vec<u8>)>> = names
        .iter()
        .map(|n| {
            let (exe, _, png) = pics[match_picture(n, &pics)?].clone();
            // Прошлые версии той же программы оставляют в реестре дубли.
            pics.retain(|p| p.0 != exe);
            Some((exe, png))
        })
        .collect();
    // Безымянный значок узнаём методом исключения.
    pics.retain(|p| p.0 != "explorer");
    for (n, f) in names.iter().zip(&mut found) {
        if n.is_empty() && f.is_none() && !pics.is_empty() {
            let p = pics.remove(0);
            *f = Some((p.0, p.2));
        }
    }
    let items: Vec<String> = names
        .iter()
        .zip(found)
        .map(|(name, pic)| {
            let file = pic.as_ref().map(|(exe, png)| {
                let f = format!("tray-{exe}.png");
                let _ = std::fs::write(apps::icon_dir().join(&f), png);
                f
            });
            let title = if name.is_empty() { pic.map(|p| p.0).unwrap_or_default() } else { name.clone() };
            format!("{{\"n\":{},\"i\":{}}}", js(&title), js(&file.unwrap_or_default()))
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// Где сейчас значок с такой подписью. Хвост подписи меняется на ходу, поэтому сверяем первое слово.
fn find(names: &[String], index: usize, name: &str) -> usize {
    let word = |s: &str| s.split_whitespace().next().unwrap_or("").to_lowercase();
    if name.is_empty() || names.get(index).is_some_and(|n| word(n) == word(name)) {
        return index;
    }
    names.iter().position(|n| word(n) == word(name)).unwrap_or(index)
}

/// Нажимает значок из списка. Список мог устареть, поэтому номер сверяется с подписью.
pub unsafe fn click(index: usize, name: &str, right: bool) {
    with_icons(!right, |icons| {
        let names: Vec<String> = icons.iter().map(|i| i.name.clone()).collect();
        let Some(i) = icons.get(find(&names, index, name)) else { return };
        if right {
            if let Ok(e) = i.element.cast::<IUIAutomationElement3>() {
                let _ = e.ShowContextMenu();
            }
        } else {
            press(&i.element);
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    });
}

/// Нажимает сочетание клавиш.
pub unsafe fn keys(list: &[VIRTUAL_KEY]) {
    let one = |k: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } },
    };
    let mut all: Vec<INPUT> = list.iter().map(|k| one(*k, KEYBD_EVENT_FLAGS(0))).collect();
    all.extend(list.iter().rev().map(|k| one(*k, KEYEVENTF_KEYUP)));
    SendInput(&all, size_of::<INPUT>() as i32);
}

/// Сообщает, включена ли тёмная тема Windows, и по просьбе переключает её.
pub unsafe fn dark(toggle: bool) -> bool {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let (mut light, mut size) = (1u32, 4u32);
    let _ = RegGetValueW(
        HKEY_CURRENT_USER,
        key,
        w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
        None,
        Some((&mut light as *mut u32).cast()),
        Some(&mut size),
    );
    if toggle {
        light = (light == 0) as u32;
        for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some((&light as *const u32).cast()), 4);
        }
        let what = HSTRING::from("ImmersiveColorSet");
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 300, None);
    }
    light == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_pictures_match_changed_names() {
        let p = |e: &str, t: &str| (e.to_string(), t.to_string(), vec![1u8]);
        let pics = [p("steam", "Steam — синхронизация"), p("telegram", ""), p("taskmgr", "Диспетчер задач")];
        assert_eq!(match_picture("Steam", &pics), Some(0));
        assert_eq!(match_picture(" Telegram Desktop (618168)", &pics), Some(1));
        assert_eq!(match_picture("Диспетчер задач ЦП 10%\r\nПамять", &pics), Some(2));
        assert_eq!(match_picture("", &pics), None);
    }

    #[test]
    fn icons_are_found_after_the_list_moved() {
        let n = ["Figma", " Telegram Desktop (7)", ""].map(String::from);
        assert_eq!(find(&n, 0, "Telegram Desktop (5)"), 1);
        assert_eq!(find(&n, 0, "Figma"), 0);
        assert_eq!(find(&n, 2, "radeonsoftware"), 2);
    }

    /// Открывает меню каждого значка и печатает, какие окна появились. Запуск: cargo test -- --ignored --nocapture real_menu
    #[test]
    #[ignore]
    fn real_menu() {
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows::core::BOOL {
            if IsWindowVisible(h).as_bool() {
                (*(lp.0 as *mut Vec<isize>)).push(h.0 as isize);
            }
            true.into()
        }
        unsafe fn seen() -> Vec<isize> {
            let mut v: Vec<isize> = Vec::new();
            let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
            v
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let n = with_icons(true, |i| i.len()).unwrap_or(0);
            for i in 0..n {
                let before = seen();
                click(i, "", true);
                std::thread::sleep(std::time::Duration::from_millis(900));
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                println!("значок {i}, курсор {},{}", c.x, c.y);
                for h in seen().into_iter().filter(|h| !before.contains(h)) {
                    let (mut name, mut r) = ([0u16; 64], RECT::default());
                    let k = GetClassNameW(HWND(h as _), &mut name) as usize;
                    let _ = GetWindowRect(HWND(h as _), &mut r);
                    println!("   {} {},{},{},{}", String::from_utf16_lossy(&name[..k]), r.left, r.top, r.right, r.bottom);
                }
                keys(&[VK_ESCAPE]);
                tidy(open_menu().map(|m| m.0 as isize));
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }

    /// Читает настоящий трей. Запуск: cargo test -- --ignored --nocapture real_tray
    #[test]
    #[ignore]
    fn real_tray() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let t = std::time::Instant::now();
            println!("{} за {:?}", list(), t.elapsed());
            let t = std::time::Instant::now();
            println!("{}", crate::quick::notifications().chars().take(300).collect::<String>());
            println!("{} за {:?}", crate::quick::state().len(), t.elapsed());
        }
    }
}
