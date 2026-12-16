//! Фон рабочего стола: встроенная сакура или своя картинка из папки backs.
//! Картинки лежат только на компьютере пользователя и в установщик не попадают.

use crate::{apps::js, system::data_dir};
use std::path::PathBuf;

pub fn dir() -> PathBuf {
    data_dir().unwrap_or_default().join("backs")
}

/// Имена файлов приходят от страницы, поэтому пускаем только простые.
fn safe(name: &str) -> bool {
    !name.is_empty() && !name.contains("..") && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// Значение ключа scene из настроек. Пусто: сакура.
pub fn chosen(config: &str) -> String {
    let name = config.split_once("\"scene\":\"").and_then(|(_, r)| r.split_once('"')).map_or("", |(n, _)| n);
    if safe(name) { name.into() } else { String::new() }
}

/// Файл выбранного фона для обоев Windows.
pub fn picture(config: &str) -> PathBuf {
    let own = dir().join(chosen(config));
    if !chosen(config).is_empty() && own.is_file() {
        return own;
    }
    std::env::current_exe().unwrap_or_default().with_file_name("scene").join("wallpaper.jpg")
}

/// Список своих картинок для страницы, новые первыми.
pub fn list() -> String {
    let mut names: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| safe(n))
        .collect();
    names.sort();
    names.reverse();
    format!("[{}]", names.iter().map(|n| js(n)).collect::<Vec<_>>().join(","))
}

/// Сохраняет картинку JPEG, которую страница прислала в base64.
pub fn add(data: &str) -> Option<String> {
    let bytes = base64(data).filter(|b| b.starts_with(&[0xFF, 0xD8]))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    let name = format!("{now}.jpg");
    std::fs::create_dir_all(dir()).ok()?;
    std::fs::write(dir().join(&name), bytes).ok()?;
    Some(name)
}

pub fn remove(name: &str) {
    if safe(name) {
        let _ = std::fs::remove_file(dir().join(name));
    }
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_base64() {
        assert_eq!(chosen(r#"{"on":1,"scene":"17.jpg","x":""}"#), "17.jpg");
        assert_eq!(chosen(r#"{"scene":"..\\a.jpg"}"#), "");
        assert_eq!(chosen("null"), "");
        assert_eq!(base64("aGFuYW15").unwrap(), b"hanamy");
        assert_eq!(base64("aGFuYQ==").unwrap(), b"hana");
        assert!(base64("a*").is_none());
    }
}
