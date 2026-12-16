//! Всё, что программа меняет в Windows: автозапуск и обои. Прежние обои запоминаются и возвращаются.

use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;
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

/// Ставит сакуру обоями Windows или возвращает прежние.
pub unsafe fn set_wallpaper(on: bool) {
    if on == wallpaper() {
        return;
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
    let Some(picture) = std::env::current_exe().ok().map(|e| e.with_file_name("scene").join("wallpaper.jpg")).filter(|p| p.exists()) else {
        return;
    };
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
