//! Приложения для своей панели: открытые окна, закреплённые, установленные, их имена и значки.

use crate::system::data_dir;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use webview2_com::take_pwstr;
use windows::core::{w, Interface, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus as gp;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Window {
    pub hwnd: isize,
    pub key: String,
    pub exe: String,
    pub title: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pin {
    pub key: String,
    pub exe: String,
}

/// Строка в кавычках для JSON.
pub fn js(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Папка, которую страницы видят как https://icons.example.
pub fn icon_dir() -> PathBuf {
    data_dir().unwrap_or_default().join("icons")
}

fn hash(s: &str) -> String {
    // FNV-1a: имя файла должно совпадать между запусками.
    let h = s.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

/// Файл своего значка, который выбрал пользователь.
pub fn custom_icon(key: &str) -> PathBuf {
    icon_dir().join(format!("my-{}.png", hash(key)))
}

fn is_path(key: &str) -> bool {
    key.as_bytes().get(1) == Some(&b':')
}

fn stem(path: &str) -> String {
    let name = path.rsplit('\\').next().unwrap_or(path);
    let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name);
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---------------------------------------------------------------- окна

unsafe fn process_path(pid: u32) -> (String, Option<String>) {
    let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return Default::default() };
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
        .map(|_| String::from_utf16_lossy(&buf[..n as usize]))
        .unwrap_or_default();
    let mut id = [0u16; 256];
    let mut n = id.len() as u32;
    let packaged = GetApplicationUserModelId(p, &mut n, Some(PWSTR(id.as_mut_ptr()))) == ERROR_SUCCESS;
    let _ = CloseHandle(p);
    (exe, (packaged && n > 1).then(|| String::from_utf16_lossy(&id[..n as usize - 1])))
}

unsafe fn window_id(h: HWND) -> Option<String> {
    let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
    let v = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
    let s = take_pwstr(PropVariantToStringAlloc(&v).ok()?);
    (!s.is_empty()).then_some(s)
}

/// Те же правила, по которым окна попадают на панель задач Windows.
unsafe fn on_taskbar(h: HWND) -> bool {
    if !IsWindowVisible(h).as_bool() {
        return false;
    }
    let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
    if !ex.contains(WS_EX_APPWINDOW) {
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if owned || ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) {
            return false;
        }
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
    let mut name = [0u16; 64];
    let n = GetClassNameW(h, &mut name) as usize;
    cloaked == 0 && !["Progman", "HanamyWebMain"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
}

unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows::core::BOOL {
    if on_taskbar(h) {
        (*(lp.0 as *mut Vec<HWND>)).push(h);
    }
    true.into()
}

/// Окна сверху вниз: первым идёт то, с которым работали последним.
pub unsafe fn windows() -> Vec<Window> {
    let mut found: Vec<HWND> = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    let mut out = Vec::new();
    for h in found {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf) as usize;
        if n == 0 {
            continue;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let (exe, packaged) = process_path(pid);
        let mut key = window_id(h).or(packaged).unwrap_or_else(|| exe.clone());
        if key.to_lowercase().ends_with("\\explorer.exe") {
            key = "Microsoft.Windows.Explorer".into();
        }
        if !key.is_empty() {
            out.push(Window { hwnd: h.0 as isize, key, exe, title: String::from_utf16_lossy(&buf[..n]) });
        }
    }
    out
}

// ---------------------------------------------------------------- имена и значки

static KNOWN: Mutex<Option<HashMap<String, (String, String)>>> = Mutex::new(None);

unsafe fn shell_item(key: &str, exe: &str) -> Option<IShellItem> {
    let parse = |p: String| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None).ok();
    if is_path(key) {
        return parse(key.into());
    }
    parse(format!("shell:AppsFolder\\{key}")).or_else(|| (!exe.is_empty()).then(|| parse(exe.into())).flatten())
}

/// Имя и адрес значка. Значок один раз сохраняется в папку и дальше берётся оттуда.
pub unsafe fn info(key: &str, exe: &str) -> (String, String) {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let map = known.get_or_insert_with(HashMap::new);
    let (name, file) = map.entry(key.to_lowercase()).or_insert_with(|| {
        let item = shell_item(key, exe);
        let from_apps = !is_path(key) && shell_item(key, "").is_some();
        let name = item
            .as_ref()
            .filter(|_| from_apps)
            .and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY).ok())
            .map(|p| take_pwstr(p))
            .unwrap_or_else(|| stem(if is_path(key) { key } else { exe }));
        let file = format!("app-{}.png", hash(key));
        let path = icon_dir().join(&file);
        let ready = path.exists() || item.is_some_and(|i| save_icon(&i, &path).is_some());
        (name, if ready { file } else { String::new() })
    });
    let own = custom_icon(key);
    let icon = match std::fs::metadata(&own).and_then(|m| m.modified()) {
        // Время в адресе, чтобы страница заметила замену файла.
        Ok(t) => {
            let t = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            format!("my-{}.png?{t}", hash(key))
        }
        Err(_) => file.clone(),
    };
    (name.clone(), icon)
}

const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

/// Если большого значка у программы нет, Windows кладёт маленький в середину пустой рамки.
fn framed(bits: &[u8], w: i32, h: i32) -> bool {
    let alpha = |x: i32, y: i32| bits[((y * w + x) * 4 + 3) as usize];
    w >= 48 && h >= 48 && (0..3).any(|y| alpha(w / 2, y) > 0) && (6..10).all(|d| alpha(w / 2, d) == 0 && alpha(d, h / 2) == 0)
}

unsafe fn save_icon(item: &IShellItem, to: &std::path::Path) -> Option<()> {
    let mut got = None;
    for size in [96, 48, 32] {
        got = pixels(item, size).or(got);
        if got.as_ref().is_some_and(|(b, w, h)| !framed(b, *w, *h)) {
            break;
        }
    }
    let (bits, w, h) = got?;
    let _ = std::fs::create_dir_all(icon_dir());
    let mut img: *mut gp::GpBitmap = std::ptr::null_mut();
    gp::GdipCreateBitmapFromScan0(w, h, w * 4, crate::overview::PARGB32, Some(bits.as_ptr()), &mut img);
    let ok = !img.is_null() && gp::GdipSaveImageToFile(img.cast(), &HSTRING::from(to.as_os_str()), &PNG, std::ptr::null()).0 == 0;
    if !img.is_null() {
        gp::GdipDisposeImage(img.cast());
    }
    ok.then_some(())
}

unsafe fn pixels(item: &IShellItem, size: i32) -> Option<(Vec<u8>, i32, i32)> {
    let bmp = item.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT).ok()?;
    let mut info = BITMAP::default();
    GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some((&mut info as *mut BITMAP).cast()));
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    let mut bits = vec![0u8; (w * h * 4) as usize];
    let mut head = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let rows = GetDIBits(dc, bmp, 0, h as u32, Some(bits.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bmp.into());
    if rows == 0 || w == 0 {
        return None;
    }
    // Старые значки приходят вовсе без прозрачности.
    if bits.chunks(4).all(|p| p[3] == 0) {
        bits.chunks_mut(4).for_each(|p| p[3] = 255);
    }
    Some((bits, w, h))
}

/// Сохраняет картинку пользователя в папку страниц как PNG.
pub unsafe fn import_image(from: &str, to: &std::path::Path) -> bool {
    let _ = std::fs::create_dir_all(icon_dir());
    let mut img: *mut gp::GpBitmap = std::ptr::null_mut();
    if gp::GdipCreateBitmapFromFile(&HSTRING::from(from), &mut img).0 != 0 {
        return false;
    }
    let ok = gp::GdipSaveImageToFile(img.cast(), &HSTRING::from(to.as_os_str()), &PNG, std::ptr::null()).0 == 0;
    gp::GdipDisposeImage(img.cast());
    ok
}

// ---------------------------------------------------------------- закреплённые

fn pin_file() -> PathBuf {
    data_dir().unwrap_or_default().join("pins.txt")
}

/// Свой список, а в первый раз закреплённое на панели Windows.
pub unsafe fn pins() -> Vec<Pin> {
    if let Ok(text) = std::fs::read_to_string(pin_file()) {
        return text
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(k, e)| Pin { key: k.into(), exe: e.into() })
            .collect();
    }
    let dir = std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    let mut out = Vec::new();
    for f in dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(f.path().as_os_str()), None) else { continue };
        let target = item.GetString(&TARGET).ok().map(|p| take_pwstr(p)).unwrap_or_default();
        let id = item.GetString(&PKEY_AppUserModel_ID).ok().map(|p| take_pwstr(p)).unwrap_or_default();
        let key = if id.is_empty() { target.clone() } else { id };
        if !key.is_empty() {
            out.push(Pin { key, exe: target });
        }
    }
    save_pins(&out);
    out
}

/// System.Link.TargetParsingPath
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };

pub fn save_pins(pins: &[Pin]) {
    let text: String = pins.iter().map(|p| format!("{}\t{}\n", p.key, p.exe)).collect();
    let _ = std::fs::create_dir_all(data_dir().unwrap_or_default());
    let _ = std::fs::write(pin_file(), text);
}

pub fn same(pin: &Pin, key: &str, exe: &str) -> bool {
    pin.key.eq_ignore_ascii_case(key) || (!pin.exe.is_empty() && is_path(&pin.key) && pin.exe.eq_ignore_ascii_case(exe))
}

/// Содержимое панели для страницы.
pub unsafe fn dock_json(active: isize, flash: &[isize]) -> String {
    let wins = windows();
    let mut groups: Vec<(Pin, bool, Vec<&Window>)> = pins().into_iter().map(|p| (p, true, Vec::new())).collect();
    let mut rest: Vec<&Window> = wins.iter().collect();
    // Порядок незакреплённых не должен прыгать при переключении окон.
    rest.sort_by_key(|w| order(&w.key));
    for w in rest {
        match groups.iter_mut().find(|g| same(&g.0, &w.key, &w.exe)) {
            Some(g) => g.2.push(w),
            None => groups.push((Pin { key: w.key.clone(), exe: w.exe.clone() }, false, vec![w])),
        }
    }
    let items: Vec<String> = groups
        .iter()
        .map(|(pin, pinned, ws)| {
            let (name, icon) = info(&pin.key, &pin.exe);
            let titles: Vec<String> = ws.iter().map(|w| js(&w.title)).collect();
            format!(
                "{{\"k\":{},\"n\":{},\"i\":{},\"p\":{pinned},\"a\":{},\"f\":{},\"t\":[{}]}}",
                js(&pin.key),
                js(&name),
                js(&icon),
                ws.iter().any(|w| w.hwnd == active),
                ws.iter().any(|w| flash.contains(&w.hwnd)),
                titles.join(",")
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// Номер, под которым приложение впервые появилось.
fn order(key: &str) -> usize {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let key = key.to_lowercase();
    seen.iter().position(|k| *k == key).unwrap_or_else(|| {
        seen.push(key);
        seen.len() - 1
    })
}

// ---------------------------------------------------------------- запуск и список установленных

pub unsafe fn launch(key: &str, exe: &str) {
    let target = if key.is_empty() {
        exe.to_string()
    } else if is_path(key) || key.contains("://") || key.starts_with("ms-") {
        key.to_string()
    } else if shell_item(key, "").is_some() {
        format!("shell:AppsFolder\\{key}")
    } else {
        exe.to_string()
    };
    if !target.is_empty() {
        ShellExecuteW(None, None, &HSTRING::from(target), None, None, SW_SHOWNORMAL);
    }
}

/// Всё из меню «Пуск» по алфавиту: [{k,n,i}].
pub unsafe fn installed() -> String {
    let mut list: Vec<(String, String)> = Vec::new();
    let folder = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None);
    if let Ok(all) = folder.and_then(|f| f.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)) {
        loop {
            let mut one = [None];
            let mut got = 0;
            if all.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(i) = one[0].take() else { break };
            let name = i.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| take_pwstr(p)).unwrap_or_default();
            let key = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| take_pwstr(p)).unwrap_or_default();
            if !name.is_empty() && !key.is_empty() {
                list.push((name, key));
            }
        }
    }
    list.sort_by_key(|(n, _)| n.to_lowercase());
    let items: Vec<String> = list
        .iter()
        .map(|(n, k)| format!("{{\"k\":{},\"n\":{},\"i\":{}}}", js(k), js(n), js(&info(k, "").1)))
        .collect();
    format!("[{}]", items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(js("а\"б\\\n"), "\"а\\\"б\\\\\\u000a\"");
    }

    #[test]
    fn pins_match_by_id_or_path() {
        let p = Pin { key: r"C:\Игра\Game.exe".into(), exe: r"C:\Игра\Game.exe".into() };
        assert!(same(&p, "Some.Id", r"c:\Игра\game.EXE"));
        let store = Pin { key: "Shop".into(), exe: r"C:\host.exe".into() };
        assert!(same(&store, "shop", "") && !same(&store, "Other", r"C:\host.exe"));
        assert_eq!(stem(r"C:\x\zen.exe"), "Zen");
    }
}
