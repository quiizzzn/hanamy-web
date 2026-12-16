//! Раскладки клавиатуры: список для своего окна и переключение.

use crate::apps::js;
use crate::tray;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Раскладка окна, с которым работает человек.
unsafe fn current(front: HWND) -> usize {
    GetKeyboardLayout(GetWindowThreadProcessId(front, None)).0 as usize
}

fn locale(layout: usize) -> String {
    let mut name = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(layout as u32 & 0xFFFF, Some(&mut name), 0) } as usize;
    String::from_utf16_lossy(&name[..n.saturating_sub(1)])
}

fn short(locale: &str) -> String {
    match locale.split('-').next().unwrap_or("") {
        "ru" => "РУС".into(),
        "uk" => "УКР".into(),
        "en" => "ENG".into(),
        other => other.to_uppercase(),
    }
}

/// Короткое имя языка для кнопки на панели.
pub unsafe fn button(front: HWND) -> String {
    short(&locale(current(front)))
}

unsafe fn full_name(locale: &str) -> String {
    let mut buf = [0u16; 128];
    let n = GetLocaleInfoEx(&HSTRING::from(locale), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut buf)) as usize;
    let name = String::from_utf16_lossy(&buf[..n.saturating_sub(1)]);
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| locale.into())
}

/// Название раскладки из реестра: «Русская», «США».
unsafe fn layout_name(layout: usize) -> String {
    let high = layout as u32 >> 16;
    let mut root = HKEY::default();
    let path = w!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts");
    if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, None, KEY_READ, &mut root).is_err() {
        return String::new();
    }
    let mut key = format!("{:08x}", high & 0xFFFF);
    if high & 0xF000 == 0xF000 {
        // У таких раскладок в номере не язык, а поле Layout Id.
        let want = format!("{:04x}", high & 0xFFF);
        for i in 0.. {
            let mut name = [0u16; 16];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let (mut id, mut size) = ([0u16; 16], 32u32);
            let got = RegGetValueW(root, PCWSTR(name.as_ptr()), w!("Layout Id"), RRF_RT_REG_SZ, None, Some(id.as_mut_ptr().cast()), Some(&mut size));
            let end = id.iter().position(|c| *c == 0).unwrap_or(0);
            if got.is_ok() && String::from_utf16_lossy(&id[..end]).eq_ignore_ascii_case(&want) {
                key = String::from_utf16_lossy(&name[..n as usize]);
                break;
            }
        }
    }
    let mut out = String::new();
    let mut sub = HKEY::default();
    if RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut sub).is_ok() {
        let mut buf = [0u16; 128];
        if RegLoadMUIStringW(sub, w!("Layout Display Name"), Some(PWSTR(buf.as_mut_ptr())), 256, None, 0, None).is_ok() {
            out = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
        }
        let _ = RegCloseKey(sub);
    }
    let _ = RegCloseKey(root);
    out
}

/// Список для страницы: [{id,s,n,l,on}].
pub unsafe fn list(front: HWND) -> String {
    let mut all = [HKL::default(); 32];
    let n = GetKeyboardLayoutList(Some(&mut all)) as usize;
    let now = current(front);
    let items: Vec<String> = all[..n.min(32)]
        .iter()
        .map(|h| {
            let id = h.0 as usize;
            let loc = locale(id);
            format!("{{\"id\":\"{id}\",\"s\":{},\"n\":{},\"l\":{},\"on\":{}}}", js(&short(&loc)), js(&full_name(&loc)), js(&layout_name(id)), id == now)
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// Включает раскладку в рабочем окне.
pub unsafe fn switch(front: HWND, id: usize) {
    let wait = || std::thread::sleep(std::time::Duration::from_millis(160));
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let _ = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info);
    let target = if info.hwndFocus.is_invalid() { front } else { info.hwndFocus };
    let _ = PostMessageW(Some(target), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id as isize));
    wait();
    // Не все окна понимают просьбу, тогда листаем раскладки так же, как с клавиатуры.
    for _ in 0..GetKeyboardLayoutList(None) {
        if current(front) == id {
            break;
        }
        tray::keys(&[VK_LWIN, VK_SPACE]);
        wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_have_names() {
        let s = unsafe { list(GetForegroundWindow()) };
        println!("{s}");
        assert!(s.contains("\"id\"") && !s.contains("\"n\":\"\""));
    }
}
