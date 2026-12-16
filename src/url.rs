//! Превращает введённый текст в адрес: сайт открываем, остальное ищем.

pub fn to_url(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let low = s.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return Some(s.to_string());
    }
    let host = low.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.split(':').next().unwrap_or("");
    if name == "localhost" || name == "127.0.0.1" {
        return Some(format!("http://{s}"));
    }
    if !s.contains(char::is_whitespace) && looks_like_host(name) {
        return Some(format!("https://{s}"));
    }
    Some(format!("https://www.google.com/search?q={}", encode(s)))
}

fn looks_like_host(h: &str) -> bool {
    let parts: Vec<&str> = h.split('.').collect();
    let ok = |p: &&str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-');
    if parts.len() < 2 || !parts.iter().all(ok) {
        return false;
    }
    let is_ip = parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok());
    let tld = parts[parts.len() - 1];
    is_ip || tld.starts_with("xn--") || (tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic))
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::to_url;

    #[test]
    fn sites_and_searches() {
        let u = |s: &str| to_url(s).unwrap();
        assert_eq!(u("youtube.com"), "https://youtube.com");
        assert_eq!(u(" https://a.b/c "), "https://a.b/c");
        assert_eq!(u("localhost:3000/x"), "http://localhost:3000/x");
        assert_eq!(u("192.168.0.1"), "https://192.168.0.1");
        assert_eq!(u("президент.рф"), "https://президент.рф");
        assert_eq!(u("2.5"), "https://www.google.com/search?q=2.5");
        assert_eq!(u("c++ a&b"), "https://www.google.com/search?q=c%2B%2B+a%26b");
        assert_eq!(u("кот"), "https://www.google.com/search?q=%D0%BA%D0%BE%D1%82");
        assert!(to_url("   ").is_none());
    }
}
