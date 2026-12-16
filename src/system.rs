//! Всё, что программа меняет в настройках Windows: автозапуск, обои, панель задач.
//! Прежние значения запоминаются и возвращаются.

use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const OWN: PCWSTR = w!("Software\\Hanamy Web");
const NAME: PCWSTR = w!("Hanamy Web");
const OLD: PCWSTR = w!("OldWallpaper");

unsafe fn read(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let r = RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size));
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

unsafe fn write(key: PCWSTR, name: PCWSTR, value: &str) -> bool {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2).is_ok()
}

pub unsafe fn autostart() -> bool {
    read(RUN, NAME).is_some()
}

pub unsafe fn set_autostart(on: bool) {
    if !on {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
    } else if let Ok(exe) = std::env::current_exe() {
        write(RUN, NAME, &format!("\"{}\"", exe.display()));
    }
}

pub unsafe fn wallpaper() -> bool {
    read(OWN, OLD).is_some()
}

pub fn data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Hanamy Web"))
}

/// Фон сменили: обои Windows меняются вместе с ним, если их ставила программа.
pub unsafe fn refresh_wallpaper() {
    let picture = crate::backs::picture(&crate::shell::config_json());
    if wallpaper() && picture.exists() {
        apply(&picture.display().to_string());
    }
}

/// Ставит фон программы обоями Windows или возвращает прежние.
pub unsafe fn set_wallpaper(on: bool) {
    if on == wallpaper() {
        // Картинка могла обновиться вместе с программой.
        return refresh_wallpaper();
    }
    if !on {
        let old = read(OWN, OLD).unwrap_or_default();
        // Исходный файл могли удалить, на этот случай есть копия.
        let copy = data_dir().map(|d| d.join("old-wallpaper")).filter(|p| p.exists());
        let path = if old.is_empty() || PathBuf::from(&old).exists() { old } else { copy.map_or(old, |p| p.display().to_string()) };
        apply(&path);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, OWN, OLD);
        return;
    }
    let picture = crate::backs::picture(&crate::shell::config_json());
    if !picture.exists() {
        return;
    }
    let mut buf = [0u16; 1024];
    let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), Default::default());
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let old = String::from_utf16_lossy(&buf[..len]);
    if let Some(dir) = data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::copy(&old, dir.join("old-wallpaper"));
    }
    if write(OWN, OLD, &old) {
        apply(&picture.display().to_string());
    }
}

unsafe fn apply(path: &str) {
    let mut p: Vec<u16> = HSTRING::from(path).iter().copied().chain([0]).collect();
    let _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(p.as_mut_ptr().cast()), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
}

// ---------------------------------------------------------------- панель задач

const ADVANCED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
const SEARCH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Search");
const SAVED: PCWSTR = w!("Software\\Hanamy Web\\Taskbar");

/// Ключ страницы, раздел реестра, имя, значение по умолчанию.
const OPTIONS: [(&str, PCWSTR, PCWSTR, u32); 6] = [
    ("align", ADVANCED, w!("TaskbarAl"), 1),
    ("size", ADVANCED, w!("IconSizePreference"), 1),
    ("search", SEARCH, w!("SearchboxTaskbarMode"), 2),
    ("combine", ADVANCED, w!("TaskbarGlomLevel"), 0),
    ("taskview", ADVANCED, w!("ShowTaskViewButton"), 1),
    ("seconds", ADVANCED, w!("ShowSecondsInSystemClock"), 0),
];

unsafe fn read_num(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut size) = (0u32, 4u32);
    RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut size))
        .is_ok()
        .then_some(v)
}

unsafe fn write_num(key: PCWSTR, name: PCWSTR, v: u32) {
    let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
}

unsafe fn auto_hide(set: Option<bool>) -> bool {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    let now = SHAppBarMessage(ABM_GETSTATE, &mut d) as u32;
    if let Some(on) = set {
        d.hWnd = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
        d.lParam = LPARAM(if on { now | ABS_AUTOHIDE } else { now & !ABS_AUTOHIDE } as isize);
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
    now & ABS_AUTOHIDE != 0
}

/// Включает автоскрытие панели Windows на время работы своей и потом возвращает как было.
pub unsafe fn hold_auto_hide(on: bool) {
    let own = w!("Software\\Hanamy Web");
    let name = w!("BarAutoHide");
    if on {
        if read_num(own, name).is_none() {
            write_num(own, name, auto_hide(None) as u32);
        }
        auto_hide(Some(true));
    } else if let Some(was) = read_num(own, name) {
        auto_hide(Some(was == 1));
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, own, name);
    }
}

unsafe fn notify_taskbar() {
    let area = w!("TraySettings");
    SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.0 as isize), SMTO_ABORTIFHUNG, 300, None);
}

pub unsafe fn set_taskbar(option: &str, value: u32) {
    // Запоминаем то, что было до первого изменения.
    let remember = |name: PCWSTR, old: u32| {
        if read_num(SAVED, name).is_none() {
            write_num(SAVED, name, old);
        }
    };
    if option == "hide" {
        remember(w!("AutoHide"), auto_hide(None) as u32);
        auto_hide(Some(value == 1));
    } else if let Some((_, key, name, default)) = OPTIONS.into_iter().find(|o| o.0 == option) {
        remember(name, read_num(key, name).unwrap_or(default));
        write_num(key, name, value.min(3));
        notify_taskbar();
    }
}

/// Возвращает настройки панели, какими они были до программы.
pub unsafe fn reset_taskbar() {
    for (_, key, name, _) in OPTIONS {
        if let Some(old) = read_num(SAVED, name) {
            write_num(key, name, old);
        }
    }
    if let Some(old) = read_num(SAVED, w!("AutoHide")) {
        auto_hide(Some(old == 1));
    }
    let _ = RegDeleteTreeW(HKEY_CURRENT_USER, SAVED);
    notify_taskbar();
}

pub unsafe fn taskbar_json() -> String {
    let mut out = format!("{{\"w.hide\":{}", auto_hide(None) as u32);
    for (id, key, name, default) in OPTIONS {
        out += &format!(",\"w.{id}\":{}", read_num(key, name).unwrap_or(default));
    }
    out + "}"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Меняет настоящие настройки панели и возвращает их. Запуск: cargo test -- --ignored taskbar
    #[test]
    #[ignore]
    fn taskbar_settings_change_and_return() {
        unsafe {
            let before = taskbar_json();
            for (id, v) in [("align", 0), ("size", 0), ("search", 1), ("combine", 2), ("taskview", 0), ("seconds", 1), ("hide", 1)] {
                set_taskbar(id, v);
                assert!(taskbar_json().contains(&format!("\"w.{id}\":{v}")), "{id}");
            }
            reset_taskbar();
            assert_eq!(taskbar_json(), before);
        }
    }
}
