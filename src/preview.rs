//! Превью окон над значком панели. Живые миниатюры рисует сама Windows (DWM), поэтому процессор они почти не трогают.

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_AWAY: usize = 1;
/// Поля карточки, высота заголовка и наибольший размер миниатюры в точках без учёта масштаба.
const PAD: i32 = 8;
const HEAD: i32 = 26;
const PIC: (i32, i32) = (230, 130);
const MIN_W: i32 = 130;

pub struct Colors {
    pub back: COLORREF,
    pub text: COLORREF,
    pub line: COLORREF,
}

struct Card {
    hwnd: HWND,
    title: Vec<u16>,
    icon: HICON,
    thumb: isize,
    size: SIZE,
    rect: RECT,
    pic: RECT,
}

struct Peek {
    window: HWND,
    key: String,
    cards: Vec<Card>,
    button: RECT,
    /// Где курсор не закрывает превью: значок и дорожка от него до окна.
    keep: RECT,
    place: Box<dyn Fn(i32, i32) -> RECT>,
    limit: SIZE,
    column: bool,
    colors: Colors,
    /// Карточка под курсором и наведён ли он на её крестик.
    hot: Option<(usize, bool)>,
    away: u32,
}

thread_local! {
    static PEEK: RefCell<Option<Peek>> = const { RefCell::new(None) };
}

fn scale(v: i32) -> i32 {
    v * unsafe { GetDpiForSystem() } as i32 / 96
}

/// Цвет страницы вида #rrggbb.
pub fn color(hex: &str) -> COLORREF {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x201a33);
    COLORREF((v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16 & 0xFF))
}

fn mix(a: COLORREF, b: COLORREF, part: u32) -> COLORREF {
    let one = |s: u32| (((a.0 >> s & 0xFF) * (100 - part) + (b.0 >> s & 0xFF) * part) / 100) << s;
    COLORREF(one(0) | one(8) | one(16))
}

/// Раскладка карточек: (размер окна, карточки, миниатюры). Все размеры уже в точках экрана.
/// Не помещаются в ряд: миниатюры уменьшаются, а когда становятся мелкими, остаётся список заголовков.
fn layout(sizes: &[SIZE], limit: SIZE, column: bool, pad: i32, head: i32, pic: (i32, i32), min: i32) -> (SIZE, Vec<(RECT, RECT)>) {
    for step in (40..=100).rev().step_by(10) {
        let (bw, bh) = (pic.0 * step / 100, pic.1 * step / 100);
        let mut at = pad / 2;
        let mut cross = 0;
        let mut out = Vec::new();
        for s in sizes {
            let (sw, sh) = (s.cx.max(1) as f32, s.cy.max(1) as f32);
            let k = (bw as f32 / sw).min(bh as f32 / sh);
            let (tw, th) = ((sw * k) as i32, (sh * k) as i32);
            let w = if column { bw.max(min) } else { tw.max(min) } + 2 * pad;
            let h = head + bh + 2 * pad;
            let (x, y) = if column { (pad / 2, at) } else { (at, pad / 2) };
            let (px, py) = (x + (w - tw) / 2, y + pad + head + (bh - th) / 2);
            out.push((RECT { left: x, top: y, right: x + w, bottom: y + h }, RECT { left: px, top: py, right: px + tw, bottom: py + th }));
            at += if column { h } else { w };
            cross = cross.max(if column { w } else { h });
        }
        let (long, cross) = (at + pad / 2, cross + pad);
        if long <= if column { limit.cy } else { limit.cx } {
            return (if column { SIZE { cx: cross, cy: long } } else { SIZE { cx: long, cy: cross } }, out);
        }
    }
    let (w, h) = (pic.0 + pic.0 / 3, head + pad);
    let fit = ((limit.cy - pad) / h).max(1) as usize;
    let out: Vec<_> = (0..sizes.len().min(fit) as i32)
        .map(|i| (RECT { left: pad / 2, top: pad / 2 + i * h, right: pad / 2 + w, bottom: pad / 2 + (i + 1) * h }, RECT::default()))
        .collect();
    (SIZE { cx: w + pad, cy: out.len() as i32 * h + pad }, out)
}

unsafe fn icon_of(h: HWND) -> HICON {
    for kind in [2, 0, 1] {
        let mut got = 0usize;
        SendMessageTimeoutW(h, WM_GETICON, WPARAM(kind), LPARAM(0), SMTO_ABORTIFHUNG, 40, Some(&mut got));
        if got != 0 {
            return HICON(got as _);
        }
    }
    match GetClassLongPtrW(h, GCLP_HICONSM) {
        0 => HICON(GetClassLongPtrW(h, GCLP_HICON) as _),
        i => HICON(i as _),
    }
}

pub fn is_open() -> bool {
    PEEK.with_borrow(|p| p.is_some())
}

/// Показывает окна программы key. place по размеру превью отвечает, где ему стоять.
pub unsafe fn open(
    inst: HINSTANCE,
    key: &str,
    windows: Vec<(isize, String)>,
    button: RECT,
    limit: SIZE,
    column: bool,
    colors: Colors,
    place: Box<dyn Fn(i32, i32) -> RECT>,
) {
    if PEEK.with_borrow(|p| p.as_ref().is_some_and(|p| p.key == key)) {
        return;
    }
    close();
    if windows.is_empty() {
        return;
    }
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebPreview"),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    });
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    let Ok(window) = CreateWindowExW(ex, w!("HanamyWebPreview"), w!("Окна"), WS_POPUP, 0, 0, 10, 10, None, None, Some(inst), None) else {
        return;
    };
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const _, 4);
    let _ = DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, &colors.line as *const _ as *const _, 4);
    let cards = windows
        .into_iter()
        .map(|(h, title)| {
            let hwnd = HWND(h as _);
            let thumb = DwmRegisterThumbnail(window, hwnd).unwrap_or(0);
            let size = if thumb != 0 { DwmQueryThumbnailSourceSize(thumb).unwrap_or_default() } else { SIZE::default() };
            // У окна без картинки место под неё остаётся обычной формы.
            let size = if size.cx < 40 || size.cy < 40 { SIZE { cx: 16, cy: 9 } } else { size };
            Card { hwnd, title: title.encode_utf16().collect(), icon: icon_of(hwnd), thumb, size, rect: RECT::default(), pic: RECT::default() }
        })
        .collect();
    PEEK.set(Some(Peek { window, key: key.into(), cards, button, keep: button, place, limit, column, colors, hot: None, away: 0 }));
    arrange();
    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    SetTimer(Some(window), TIMER_AWAY, 60, None);
}

pub unsafe fn close() {
    if let Some(p) = PEEK.take() {
        for c in &p.cards {
            if c.thumb != 0 {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
        }
        let _ = DestroyWindow(p.window);
    }
}

unsafe fn arrange() {
    let placed = PEEK.with_borrow_mut(|p| {
        let p = p.as_mut()?;
        let sizes: Vec<SIZE> = p.cards.iter().map(|c| c.size).collect();
        let (size, cards) = layout(&sizes, p.limit, p.column, scale(PAD), scale(HEAD), (scale(PIC.0), scale(PIC.1)), scale(MIN_W));
        for c in p.cards.drain(cards.len()..) {
            if c.thumb != 0 {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
        }
        for (c, (rect, pic)) in p.cards.iter_mut().zip(cards) {
            (c.rect, c.pic) = (rect, pic);
            if c.thumb != 0 {
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                    rcDestination: pic,
                    fVisible: (pic.right > pic.left).into(),
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(c.thumb, &props);
            }
        }
        let r = (p.place)(size.cx, size.cy);
        p.keep = bridge(&p.button, &r);
        p.hot = None;
        Some((p.window, r))
    });
    if let Some((h, r)) = placed {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        let _ = InvalidateRect(Some(h), None, false);
    }
}

/// Растягивает значок до окна превью, чтобы по дороге к нему оно не закрылось.
fn bridge(b: &RECT, r: &RECT) -> RECT {
    let mut k = *b;
    if r.bottom <= b.top {
        k.top = r.bottom;
    } else if r.top >= b.bottom {
        k.bottom = r.top;
    } else if r.right <= b.left {
        k.left = r.right;
    } else if r.left >= b.right {
        k.right = r.left;
    }
    k
}

fn cross(card: &RECT) -> RECT {
    let (s, pad) = (scale(22), scale(PAD));
    let top = card.top + (scale(HEAD) + pad - s) / 2;
    RECT { left: card.right - pad / 2 - s, top, right: card.right - pad / 2, bottom: top + s }
}

unsafe fn hit(x: i32, y: i32) -> Option<(usize, bool)> {
    let at = POINT { x, y };
    PEEK.with_borrow(|p| {
        let cards = &p.as_ref()?.cards;
        let i = cards.iter().position(|c| PtInRect(&c.rect, at).as_bool())?;
        Some((i, PtInRect(&cross(&cards[i].rect), at).as_bool()))
    })
}

unsafe fn set_hot(hot: Option<(usize, bool)>) {
    let changed = PEEK.with_borrow_mut(|p| p.as_mut().filter(|p| p.hot != hot).map(|p| {
        p.hot = hot;
        p.window
    }));
    if let Some(h) = changed {
        let _ = InvalidateRect(Some(h), None, false);
    }
}

/// Закрывает превью, когда курсор ушёл, и убирает карточки закрытых окон.
unsafe fn tick(h: HWND) {
    let mut c = POINT::default();
    let _ = GetCursorPos(&mut c);
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    let inside = PtInRect(&r, c).as_bool();
    let (away, gone, empty) = PEEK.with_borrow_mut(|p| {
        let Some(p) = p.as_mut() else { return (false, false, false) };
        p.away = if inside || PtInRect(&p.keep, c).as_bool() { 0 } else { p.away + 1 };
        let before = p.cards.len();
        p.cards.retain(|c| {
            let alive = IsWindow(Some(c.hwnd)).as_bool() && IsWindowVisible(c.hwnd).as_bool();
            if !alive && c.thumb != 0 {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
            alive
        });
        (p.away > 4, p.cards.len() != before, p.cards.is_empty())
    });
    if away || empty {
        close();
    } else if gone {
        arrange();
    } else if !inside {
        set_hot(None);
    }
}

unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let mem = CreateCompatibleDC(Some(dc));
    let bmp = CreateCompatibleBitmap(dc, r.right, r.bottom);
    let old = SelectObject(mem, bmp.into());
    PEEK.with_borrow(|p| {
        let Some(p) = p else { return };
        let fill = |r: &RECT, c: COLORREF, round: i32| {
            let (brush, pen) = (CreateSolidBrush(c), CreatePen(PS_SOLID, 1, c));
            let (b, q) = (SelectObject(mem, brush.into()), SelectObject(mem, pen.into()));
            let _ = RoundRect(mem, r.left, r.top, r.right, r.bottom, round, round);
            SelectObject(mem, b);
            SelectObject(mem, q);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        };
        let font = |size: i32, name: PCWSTR| {
            CreateFontW(-scale(size), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, name)
        };
        let (text, glyph) = (font(12, w!("Segoe UI")), font(10, w!("Segoe Fluent Icons")));
        fill(&RECT { left: -1, top: -1, right: r.right + 1, bottom: r.bottom + 1 }, p.colors.back, 0);
        SetBkMode(mem, TRANSPARENT);
        SetTextColor(mem, p.colors.text);
        for (i, c) in p.cards.iter().enumerate() {
            let hot = p.hot.filter(|h| h.0 == i);
            if hot.is_some() {
                fill(&c.rect, mix(p.colors.back, p.colors.text, 16), scale(12));
            }
            let (pad, line, size) = (scale(PAD), scale(HEAD) + scale(PAD), scale(16));
            let x = c.rect.left + pad;
            let mut t = RECT { left: x, top: c.rect.top, right: c.rect.right - pad, bottom: c.rect.top + line };
            if !c.icon.is_invalid() {
                let _ = DrawIconEx(mem, x, c.rect.top + (line - size) / 2, c.icon, size, size, 0, None, DI_NORMAL);
                t.left += size + scale(7);
            }
            if let Some((_, on_cross)) = hot {
                let mut x = cross(&c.rect);
                t.right = x.left - scale(4);
                if on_cross {
                    fill(&x, COLORREF(0x2B2BC4), scale(8));
                    SetTextColor(mem, COLORREF(0xFFFFFF));
                }
                let f = SelectObject(mem, glyph.into());
                DrawTextW(mem, &mut [0xE8BB], &mut x, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                SelectObject(mem, f);
                SetTextColor(mem, p.colors.text);
            }
            let f = SelectObject(mem, text.into());
            DrawTextW(mem, &mut c.title.clone(), &mut t, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(mem, f);
        }
        let _ = DeleteObject(text.into());
        let _ = DeleteObject(glyph.into());
    });
    let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(mem), 0, 0, SRCCOPY);
    SelectObject(mem, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    let _ = EndPaint(h, &ps);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = || hit((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return LRESULT(1),
        WM_TIMER => tick(h),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => set_hot(at()),
        WM_LBUTTONUP | WM_MBUTTONUP => {
            if let Some((i, on_cross)) = at() {
                let target = PEEK.with_borrow(|p| p.as_ref().and_then(|p| p.cards.get(i)).map(|c| c.hwnd));
                let Some(target) = target else { return LRESULT(0) };
                if on_cross || msg == WM_MBUTTONUP {
                    // Карточка уйдёт сама, когда окно закроется: программа может спросить про сохранение.
                    let _ = PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else {
                    close();
                    crate::shell::activate(target.0 as isize);
                }
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_fit_the_screen() {
        for n in [1, 2, 6, 14, 60] {
            for column in [false, true] {
                let limit = SIZE { cx: 1900, cy: 1000 };
                let (s, cards) = layout(&vec![SIZE { cx: 1920, cy: 1080 }; n], limit, column, 8, 26, PIC, MIN_W);
                assert!(s.cx <= limit.cx && s.cy <= limit.cy && !cards.is_empty(), "{n} {column} {s:?}");
                assert!(cards.iter().all(|c| c.0.right <= s.cx && c.0.bottom <= s.cy && c.1.right <= c.0.right && c.1.bottom <= c.0.bottom));
            }
        }
    }

    #[test]
    fn way_to_preview_is_kept() {
        let b = RECT { left: 100, top: 1030, right: 140, bottom: 1070 };
        let k = bridge(&b, &RECT { left: 0, top: 800, right: 300, bottom: 1022 });
        assert_eq!((k.top, k.bottom, k.left), (1022, 1070, 100));
        assert_eq!(color("#ff8000").0, 0x0080FF);
    }
}
