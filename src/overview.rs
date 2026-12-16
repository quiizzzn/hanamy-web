//! Обзор вкладок по Ctrl+Tab: карточки со снимками страниц, как «Представление задач» в Windows.
//! Рисуется в GDI+ и только когда что-то поменялось.

use crate::desktop::work_area;
use core::ffi::c_void;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus as gp;
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// Цвета ARGB.
const DIM: u32 = 0xD81A_1A1C;
const CARD: u32 = 0xFF20_2022;
const CARD_HOVER: u32 = 0xFF2E_2E32;
const EMPTY: u32 = 0xFF2A_2A2D;
const TEXT: u32 = 0xFFF2_F2F2;
const MUTED: u32 = 0xFF9A_9AA0;
const OUTLINE: u32 = 0xFFE8_E8EA;
const CLOSE_BG: u32 = 0xFFC4_2B1C;
pub const PARGB32: i32 = 0x000E_200B;
const TIMER_FADE: usize = 1;

pub enum Action {
    Open(u32),
    Close(u32),
    New,
    Cancel,
}

#[derive(Clone)]
pub struct Item {
    pub id: u32,
    pub title: String,
    pub icon: Option<Rc<Image>>,
    pub thumb: Option<Rc<Image>>,
}

impl Item {
    fn same(&self, o: &Item) -> bool {
        let eq = |a: &Option<Rc<Image>>, b: &Option<Rc<Image>>| a.as_ref().map(Rc::as_ptr) == b.as_ref().map(Rc::as_ptr);
        self.id == o.id && self.title == o.title && eq(&self.icon, &o.icon) && eq(&self.thumb, &o.thumb)
    }
}

/// Картинка GDI+, освобождается сама.
pub struct Image {
    ptr: *mut gp::GpImage,
    w: i32,
    h: i32,
    /// Готовая копия под размер карточки: сжимать снимок при каждой перерисовке слишком дорого.
    fitted: RefCell<Option<Rc<Image>>>,
}

impl Image {
    /// Читает PNG или JPEG и сразу ужимает до нужной ширины, чтобы не держать полный кадр в памяти.
    pub unsafe fn from_stream(stream: &IStream, max_w: i32) -> Option<Self> {
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut src: *mut gp::GpBitmap = std::ptr::null_mut();
        if gp::GdipCreateBitmapFromStream(stream, &mut src).0 != 0 || src.is_null() {
            return None;
        }
        let (mut sw, mut sh) = (0u32, 0u32);
        gp::GdipGetImageWidth(src.cast(), &mut sw);
        gp::GdipGetImageHeight(src.cast(), &mut sh);
        let full = Image { ptr: src.cast(), w: sw as i32, h: sh as i32, fitted: RefCell::new(None) };
        if full.w == 0 || full.h == 0 {
            return None;
        }
        let w = full.w.min(max_w);
        let h = (full.h * w / full.w).max(1);
        full.resize(w, h)
    }

    unsafe fn resize(&self, w: i32, h: i32) -> Option<Image> {
        let mut dst: *mut gp::GpBitmap = std::ptr::null_mut();
        if gp::GdipCreateBitmapFromScan0(w, h, 0, PARGB32, None, &mut dst).0 != 0 {
            return None;
        }
        let small = Image { ptr: dst.cast(), w, h, fitted: RefCell::new(None) };
        let mut g = std::ptr::null_mut();
        gp::GdipGetImageGraphicsContext(small.ptr, &mut g);
        gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBilinear);
        gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetModeHalf);
        gp::GdipDrawImageRectI(g, self.ptr, 0, 0, w, h);
        gp::GdipDeleteGraphics(g);
        Some(small)
    }

    unsafe fn fit(&self, w: i32, h: i32) -> Option<Rc<Image>> {
        let ready = self.fitted.borrow().clone().filter(|i| i.w == w && i.h == h);
        ready.or_else(|| {
            let new = Rc::new(self.resize(w, h)?);
            *self.fitted.borrow_mut() = Some(new.clone());
            Some(new)
        })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe { gp::GdipDisposeImage(self.ptr) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Card {
    fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    /// Карточка вместе с рамкой выделения.
    fn outer(&self, s: f32) -> RECT {
        let m = (7.0 * s).ceil();
        RECT {
            left: (self.x - m) as i32,
            top: (self.y - m) as i32,
            right: (self.x + self.w + m) as i32,
            bottom: (self.y + self.h + m) as i32,
        }
    }
    fn close(&self, s: f32) -> Card {
        let d = 28.0 * s;
        Card { x: self.x + self.w - d - 6.0 * s, y: self.y + 6.0 * s, w: d, h: d }
    }
}

/// Подбирает число колонок так, чтобы все карточки влезли и были как можно крупнее.
fn layout(n: usize, w: f32, h: f32, s: f32) -> (usize, Vec<Card>) {
    let (gap, side, top, header) = (26.0 * s, 60.0 * s, 40.0 * s, 40.0 * s);
    let ratio = w / h;
    let (mut cols, mut cw, mut best) = (1, 0.0f32, 0.0f32);
    for c in 1..=n.max(1) {
        let rows = n.div_ceil(c).max(1) as f32;
        let by_w = (w - 2.0 * side - (c as f32 - 1.0) * gap) / c as f32;
        let by_h = ((h - 2.0 * top - (rows - 1.0) * gap) / rows - header) * ratio;
        let fit = by_w.min(by_h).min(448.0 * s);
        // Чуть меньшие карточки в длинном ряду лучше, чем крупные столбиком.
        if fit > 0.0 && fit >= best * 0.93 {
            (cols, cw) = (c, fit);
        }
        best = best.max(fit);
    }
    // Целые пиксели: снимок ложится один в один, без размытия.
    let cw = cw.floor();
    let ch = (cw / ratio + header).floor();
    let rows = n.div_ceil(cols);
    let y0 = (h - rows as f32 * ch - (rows as f32 - 1.0) * gap) / 2.0;
    let cards = (0..n)
        .map(|i| {
            let (row, col) = (i / cols, i % cols);
            let in_row = cols.min(n - row * cols) as f32;
            let x0 = (w - in_row * cw - (in_row - 1.0) * gap) / 2.0;
            Card { x: (x0 + col as f32 * (cw + gap)).floor(), y: (y0 + row as f32 * (ch + gap)).floor(), w: cw, h: ch }
        })
        .collect();
    (cols, cards)
}

/// Холст в памяти, живёт, пока обзор открыт.
pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    pub bits: *mut c_void,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct State {
    items: Vec<Item>,
    cards: Vec<Card>,
    cols: usize,
    selected: usize,
    /// Карточка под курсором и наведён ли крестик.
    hover: Option<(usize, bool)>,
    area: RECT,
    scale: f32,
    alpha: u8,
    canvas: Canvas,
}

thread_local! {
    static WIN: Cell<HWND> = Cell::new(HWND::default());
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static ON_ACTION: Cell<Option<fn(Action)>> = const { Cell::new(None) };
}

pub unsafe fn create(inst: HINSTANCE, on_action: fn(Action)) -> windows::core::Result<()> {
    ON_ACTION.set(Some(on_action));
    let input = gp::GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let mut token = 0;
    gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut());
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebOverview"),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    });
    WIN.set(CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        w!("HanamyWebOverview"),
        w!("Вкладки"),
        WS_POPUP,
        0,
        0,
        10,
        10,
        None,
        None,
        Some(inst),
        None,
    )?);
    Ok(())
}

pub fn is_open() -> bool {
    STATE.with_borrow(|s| s.is_some())
}

pub unsafe fn show(items: Vec<Item>, selected: usize) {
    let win = WIN.get();
    let area = work_area();
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let scale = GetDpiForWindow(win).max(96) as f32 / 96.0;
    let Some(canvas) = new_canvas(w, h) else { return };
    let (cols, cards) = layout(items.len() + 1, w as f32, h as f32, scale);
    let selected = selected.min(items.len());
    STATE.set(Some(State { items, cards, cols, selected, hover: None, area, scale, alpha: 40, canvas }));
    redraw();
    let _ = ShowWindow(win, SW_SHOW);
    let _ = SetForegroundWindow(win);
    let _ = SetFocus(Some(win));
    SetTimer(Some(win), TIMER_FADE, USER_TIMER_MINIMUM, None);
}

/// Обновляет карточки, если обзор открыт: пришёл свежий снимок или закрылась вкладка.
pub unsafe fn update(items: Vec<Item>) {
    let dirty = STATE.with_borrow_mut(|s| {
        let Some(s) = s else { return Some(Vec::new()) };
        let same_count = items.len() == s.items.len();
        let dirty = same_count.then(|| (0..items.len()).filter(|&i| !items[i].same(&s.items[i])).collect::<Vec<_>>());
        if !same_count {
            let (w, h) = (s.area.right - s.area.left, s.area.bottom - s.area.top);
            (s.cols, s.cards) = layout(items.len() + 1, w as f32, h as f32, s.scale);
            s.hover = None;
        }
        s.selected = s.selected.min(items.len());
        s.items = items;
        dirty
    });
    match dirty {
        Some(cards) => redraw_cards(&cards),
        None => redraw(),
    }
}

/// Двигает выделение по кругу.
pub unsafe fn step(by: isize) {
    let dirty = STATE.with_borrow_mut(|s| {
        let s = s.as_mut()?;
        let old = s.selected;
        s.selected = (old as isize + by).rem_euclid(s.cards.len() as isize) as usize;
        Some([old, s.selected])
    });
    if let Some(d) = dirty {
        redraw_cards(&d);
    }
}

unsafe fn hide() {
    let win = WIN.get();
    let _ = KillTimer(Some(win), TIMER_FADE);
    // Сначала убираем состояние: скрытие окна вернётся сюда через WM_ACTIVATE.
    let state = STATE.take();
    let _ = ShowWindow(win, SW_HIDE);
    drop(state);
}

unsafe fn act(action: Action) {
    if !matches!(action, Action::Close(_)) {
        hide();
    }
    if let Some(f) = ON_ACTION.get() {
        f(action);
    }
}

fn action_for(index: usize) -> Option<Action> {
    STATE.with_borrow(|s| {
        let s = s.as_ref()?;
        Some(s.items.get(index).map_or(Action::New, |i| Action::Open(i.id)))
    })
}

unsafe fn close_at(index: usize) {
    let id = STATE.with_borrow(|s| s.as_ref().and_then(|s| s.items.get(index)).map(|i| i.id));
    if let Some(id) = id {
        act(Action::Close(id));
    }
}

fn hit(lp: LPARAM) -> Option<(usize, bool)> {
    let (x, y) = (lp.0 as i16 as f32, (lp.0 >> 16) as i16 as f32);
    STATE.with_borrow(|s| {
        let s = s.as_ref()?;
        let i = s.cards.iter().position(|c| c.has(x, y))?;
        Some((i, i < s.items.len() && s.cards[i].close(s.scale).has(x, y)))
    })
}

// ---------------------------------------------------------------- рисование

pub unsafe fn new_canvas(w: i32, h: i32) -> Option<Canvas> {
    let info = BITMAPINFO {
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
    let mut bits = std::ptr::null_mut();
    let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    let dc = CreateCompatibleDC(None);
    let old = SelectObject(dc, bmp.into());
    Some(Canvas { dc, bmp, old, bits })
}

unsafe fn redraw() {
    STATE.with_borrow(|s| {
        if let Some(s) = s {
            let all: Vec<usize> = (0..s.cards.len()).collect();
            draw(s, &all, true);
            present(s, None);
        }
    });
}

/// Перерисовывает только названные карточки.
unsafe fn redraw_cards(cards: &[usize]) {
    if cards.is_empty() {
        return;
    }
    STATE.with_borrow(|s| {
        if let Some(s) = s {
            draw(s, cards, false);
            for &i in cards {
                present(s, s.cards.get(i).map(|c| c.outer(s.scale)));
            }
        }
    });
}

unsafe fn present(s: &State, dirty: Option<RECT>) {
    let at = POINT { x: s.area.left, y: s.area.top };
    let size = SIZE { cx: s.area.right - s.area.left, cy: s.area.bottom - s.area.top };
    let from = POINT::default();
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: s.alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
        pptDst: &at,
        psize: &size,
        hdcSrc: s.canvas.dc,
        pptSrc: &from,
        pblend: &blend,
        dwFlags: ULW_ALPHA,
        prcDirty: dirty.as_ref().map_or(std::ptr::null(), |r| r),
        ..Default::default()
    };
    let _ = UpdateLayeredWindowIndirect(WIN.get(), &info);
}

unsafe fn draw(s: &State, only: &[usize], clear: bool) {
    let (w, h) = (s.area.right - s.area.left, s.area.bottom - s.area.top);
    let _ = GdiFlush();
    let mut target: *mut gp::GpBitmap = std::ptr::null_mut();
    if gp::GdipCreateBitmapFromScan0(w, h, w * 4, PARGB32, Some(s.canvas.bits as *const u8), &mut target).0 != 0 {
        return;
    }
    let mut g = std::ptr::null_mut();
    gp::GdipGetImageGraphicsContext(target.cast(), &mut g);
    gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias);
    gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBilinear);
    gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetModeHalf);
    gp::GdipSetTextRenderingHint(g, gp::TextRenderingHintAntiAlias);
    if clear {
        gp::GdipGraphicsClear(g, DIM);
    }

    let k = s.scale;
    let (mut family, mut font, mut format) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    gp::GdipCreateFontFamilyFromName(w!("Segoe UI"), std::ptr::null_mut(), &mut family);
    gp::GdipCreateFont(family, 15.0 * k, 0, gp::UnitPixel, &mut font);
    gp::GdipCreateStringFormat(gp::StringFormatFlagsNoWrap.0, 0, &mut format);
    gp::GdipSetStringFormatTrimming(format, gp::StringTrimmingEllipsisCharacter);
    gp::GdipSetStringFormatLineAlign(format, gp::StringAlignmentCenter);

    let (pad, icon, header) = (12.0 * k, 16.0 * k, 40.0 * k);
    for &i in only {
        let Some(c) = s.cards.get(i) else { continue };
        if !clear {
            let r = c.outer(k);
            gp::GdipSetClipRectI(g, r.left, r.top, r.right - r.left, r.bottom - r.top, gp::CombineModeReplace);
            gp::GdipGraphicsClear(g, DIM);
        }
        let hover = s.hover.filter(|h| h.0 == i);
        fill(g, c, [8.0 * k; 4], if hover.is_some() { CARD_HOVER } else { CARD });
        let body = Card { x: c.x, y: c.y + header, w: c.w, h: c.h - header };
        match s.items.get(i) {
            Some(item) => {
                let at = Card { x: c.x + pad, y: c.y + (header - icon) / 2.0, w: icon, h: icon };
                match &item.icon {
                    Some(img) => {
                        gp::GdipDrawImageRectI(g, img.ptr, at.x as i32, at.y as i32, icon as i32, icon as i32);
                    }
                    None => fill(g, &at, [icon / 2.0; 4], MUTED),
                }
                let left = pad * 2.0 + icon;
                let right = if hover.is_some() { 40.0 * k } else { pad };
                let place = Card { x: c.x + left, y: c.y, w: c.w - left - right, h: header };
                text(g, &item.title, &place, font, format, TEXT);
                let round = [0.0, 0.0, 8.0 * k, 8.0 * k];
                match &item.thumb {
                    Some(img) => {
                        if let Some(img) = img.fit(body.w as i32, body.h as i32) {
                            picture(g, &body, round, &img);
                        }
                    }
                    None => fill(g, &body, round, EMPTY),
                }
                if let Some((_, on_close)) = hover {
                    let x = c.close(k);
                    if on_close {
                        fill(g, &x, [6.0 * k; 4], CLOSE_BG);
                    }
                    let d = 10.0 * k;
                    line(g, TEXT, 1.4 * k, (x.x + d, x.y + d), (x.x + x.w - d, x.y + x.h - d));
                    line(g, TEXT, 1.4 * k, (x.x + x.w - d, x.y + d), (x.x + d, x.y + x.h - d));
                }
            }
            None => {
                let place = Card { x: c.x + pad, y: c.y, w: c.w - 2.0 * pad, h: header };
                text(g, "Новая вкладка", &place, font, format, TEXT);
                fill(g, &body, [0.0, 0.0, 8.0 * k, 8.0 * k], EMPTY);
                let (x, y, d) = (body.x + body.w / 2.0, body.y + body.h / 2.0, 12.0 * k);
                line(g, TEXT, 1.6 * k, (x - d, y), (x + d, y));
                line(g, TEXT, 1.6 * k, (x, y - d), (x, y + d));
            }
        }
        if i == s.selected {
            let o = 4.0 * k;
            let frame = Card { x: c.x - o, y: c.y - o, w: c.w + 2.0 * o, h: c.h + 2.0 * o };
            let path = rounded(&frame, [12.0 * k; 4]);
            let mut pen = std::ptr::null_mut();
            gp::GdipCreatePen1(OUTLINE, 2.5 * k, gp::UnitPixel, &mut pen);
            gp::GdipDrawPath(g, pen, path);
            gp::GdipDeletePen(pen);
            gp::GdipDeletePath(path);
        }
    }

    gp::GdipDeleteStringFormat(format);
    gp::GdipDeleteFont(font);
    gp::GdipDeleteFontFamily(family);
    gp::GdipFlush(g, gp::FlushIntentionSync);
    gp::GdipDeleteGraphics(g);
    gp::GdipDisposeImage(target.cast());
}

/// Радиусы по порядку: левый верхний, правый верхний, правый нижний, левый нижний.
pub unsafe fn rounded(c: &Card, r: [f32; 4]) -> *mut gp::GpPath {
    let mut path = std::ptr::null_mut();
    gp::GdipCreatePath(gp::FillModeAlternate, &mut path);
    // Нулевую дугу GDI+ не принимает, поэтому прямой угол рисуем почти нулевой.
    let d = r.map(|r| (r * 2.0).max(0.02));
    let (x2, y2) = (c.x + c.w, c.y + c.h);
    gp::GdipAddPathArc(path, c.x, c.y, d[0], d[0], 180.0, 90.0);
    gp::GdipAddPathArc(path, x2 - d[1], c.y, d[1], d[1], 270.0, 90.0);
    gp::GdipAddPathArc(path, x2 - d[2], y2 - d[2], d[2], d[2], 0.0, 90.0);
    gp::GdipAddPathArc(path, c.x, y2 - d[3], d[3], d[3], 90.0, 90.0);
    gp::GdipClosePathFigure(path);
    path
}

pub unsafe fn fill(g: *mut gp::GpGraphics, c: &Card, r: [f32; 4], color: u32) {
    let path = rounded(c, r);
    let mut brush: *mut gp::GpSolidFill = std::ptr::null_mut();
    gp::GdipCreateSolidFill(color, &mut brush);
    gp::GdipFillPath(g, brush.cast(), path);
    gp::GdipDeleteBrush(brush.cast());
    gp::GdipDeletePath(path);
}

unsafe fn picture(g: *mut gp::GpGraphics, c: &Card, r: [f32; 4], img: &Image) {
    let path = rounded(c, r);
    let mut brush: *mut gp::GpTexture = std::ptr::null_mut();
    gp::GdipCreateTexture(img.ptr, gp::WrapModeTileFlipXY, &mut brush);
    gp::GdipTranslateTextureTransform(brush, c.x, c.y, gp::MatrixOrderPrepend);
    gp::GdipFillPath(g, brush.cast(), path);
    gp::GdipDeleteBrush(brush.cast());
    gp::GdipDeletePath(path);
}

unsafe fn line(g: *mut gp::GpGraphics, color: u32, width: f32, a: (f32, f32), b: (f32, f32)) {
    let mut pen = std::ptr::null_mut();
    gp::GdipCreatePen1(color, width, gp::UnitPixel, &mut pen);
    gp::GdipDrawLine(g, pen, a.0, a.1, b.0, b.1);
    gp::GdipDeletePen(pen);
}

unsafe fn text(
    g: *mut gp::GpGraphics,
    s: &str,
    c: &Card,
    font: *const gp::GpFont,
    format: *const gp::GpStringFormat,
    color: u32,
) {
    let mut brush: *mut gp::GpSolidFill = std::ptr::null_mut();
    gp::GdipCreateSolidFill(color, &mut brush);
    let place = gp::RectF { X: c.x, Y: c.y, Width: c.w, Height: c.h };
    gp::GdipDrawString(g, &HSTRING::from(s), -1, font, &place, format, brush.cast());
    gp::GdipDeleteBrush(brush.cast());
}

// ---------------------------------------------------------------- ввод

unsafe fn on_key(key: VIRTUAL_KEY) {
    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    let Some((selected, cols, count)) =
        STATE.with_borrow(|s| s.as_ref().map(|s| (s.selected, s.cols as isize, s.cards.len() as isize)))
    else {
        return;
    };
    let at = selected as isize;
    match key {
        VK_TAB => step(if shift { -1 } else { 1 }),
        VK_RIGHT => step(1),
        VK_LEFT => step(-1),
        VK_DOWN if at + cols < count => step(cols),
        VK_UP if at >= cols => step(-cols),
        VK_RETURN | VK_SPACE => {
            if let Some(a) = action_for(selected) {
                act(a);
            }
        }
        VK_ESCAPE => act(Action::Cancel),
        VK_DELETE => close_at(selected),
        VK_W if ctrl => close_at(selected),
        VK_T if ctrl => act(Action::New),
        _ => {}
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN => on_key(VIRTUAL_KEY(wp.0 as u16)),
        WM_MOUSEMOVE => {
            let now = hit(lp);
            let old = STATE.with_borrow_mut(|s| s.as_mut().map(|s| std::mem::replace(&mut s.hover, now)));
            if let Some(old) = old.filter(|old| *old != now) {
                let mut cards: Vec<usize> = [old, now].into_iter().flatten().map(|h| h.0).collect();
                cards.dedup();
                redraw_cards(&cards);
            }
        }
        WM_LBUTTONUP => match hit(lp) {
            Some((i, true)) => close_at(i),
            Some((i, false)) => {
                if let Some(a) = action_for(i) {
                    act(a);
                }
            }
            None => act(Action::Cancel),
        },
        WM_MBUTTONUP => {
            if let Some((i, _)) = hit(lp) {
                close_at(i);
            }
        }
        WM_TIMER if wp.0 == TIMER_FADE => {
            let done = STATE.with_borrow_mut(|s| {
                let Some(s) = s else { return true };
                s.alpha = s.alpha.saturating_add(36);
                present(s, None);
                s.alpha == 255
            });
            if done {
                let _ = KillTimer(Some(h), TIMER_FADE);
            }
        }
        // Переключились в другое окно: обзор больше не нужен.
        WM_ACTIVATE if wp.0 & 0xFFFF == 0 => hide(),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Запуск: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn drawing_speed() {
        unsafe {
            let input = gp::GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
            let mut token = 0;
            gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut());
            for n in [5, 13, 40] {
                let items: Vec<Item> = (0..n)
                    .map(|id| {
                        let blank = Image { ptr: std::ptr::null_mut(), w: 0, h: 0, fitted: RefCell::new(None) };
                        Item { id, title: format!("Вкладка {id}"), icon: None, thumb: blank.resize(480, 258).map(Rc::new) }
                    })
                    .collect();
                let (cols, cards) = layout(items.len() + 1, 1920.0, 1032.0, 1.0);
                let area = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
                let canvas = new_canvas(1920, 1032).unwrap();
                let s = State { items, cards, cols, selected: 0, hover: None, area, scale: 1.0, alpha: 255, canvas };
                let all: Vec<usize> = (0..s.cards.len()).collect();
                let time = |only: &[usize], clear| {
                    let t = std::time::Instant::now();
                    draw(&s, only, clear);
                    t.elapsed().as_secs_f64() * 1000.0
                };
                println!("{n} tabs: first {:.1} ms, full {:.1} ms, hover {:.1} ms", time(&all, true), time(&all, true), time(&[0, 1], false));
            }
        }
    }

    #[test]
    fn cards_fit_and_do_not_overlap() {
        for n in 1..60 {
            let (cols, cards) = layout(n, 1920.0, 1032.0, 1.0);
            assert_eq!(cards.len(), n);
            assert!(cols >= 1);
            for (i, a) in cards.iter().enumerate() {
                assert!(a.w > 40.0, "{n}: {a:?}");
                assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= 1920.0 && a.y + a.h <= 1032.0, "{n}: {a:?}");
                for b in &cards[i + 1..] {
                    assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y);
                }
            }
        }
    }
}
