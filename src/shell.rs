//! Своя панель задач, «Пуск», календарь, быстрые настройки и трей.
//! Рисуют страницы scene/dock.html и scene/panels.html, здесь окна, место на экране и команды.
//! Страницы шлют строки с полями через табуляцию, в ответ получают JSON.

use crate::apps::{self, js, Pin};
use crate::{lang, preview, quick, system, tray};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_JSON: u32 = WM_APP + 1;
const WM_MENU: u32 = WM_APP + 2;
const WM_APPBAR: u32 = WM_APP + 3;
const WM_FRONT: u32 = WM_APP + 4;
const WM_TRAY_LIST: u32 = WM_APP + 5;
const TIMER_TICK: usize = 1;
const TIMER_EDGE: usize = 2;
const TIMER_HOLD: usize = 3;

/// Где стоит панель. Размеры в точках страницы, без учёта масштаба экрана.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub on: bool,
    edge: Edge,
    /// Сколько места панель забирает у окон.
    strip: i32,
    /// Запас внутрь экрана для подсказок и украшений.
    bleed: i32,
    hide: bool,
    /// Клавиша Win открывает свой «Пуск».
    win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

impl Place {
    fn parse(s: &str) -> Option<Self> {
        let f: Vec<&str> = s.split_whitespace().collect();
        let &[on, edge, strip, bleed, hide, win] = f.as_slice() else { return None };
        Some(Self {
            on: on == "1",
            edge: match edge {
                "top" => Edge::Top,
                "left" => Edge::Left,
                "right" => Edge::Right,
                _ => Edge::Bottom,
            },
            strip: strip.parse::<i32>().ok()?.clamp(20, 200),
            bleed: bleed.parse::<i32>().ok()?.clamp(0, 200),
            hide: hide == "1",
            win: win == "1",
        })
    }
}

/// Полоса толщиной size у края r.
fn strip(r: &RECT, edge: Edge, size: i32) -> RECT {
    match edge {
        Edge::Bottom => RECT { top: r.bottom - size, ..*r },
        Edge::Top => RECT { bottom: r.top + size, ..*r },
        Edge::Left => RECT { right: r.left + size, ..*r },
        Edge::Right => RECT { left: r.right - size, ..*r },
    }
}

/// Что остаётся от r за вычетом полосы.
fn rest(r: &RECT, edge: Edge, size: i32) -> RECT {
    match edge {
        Edge::Bottom => RECT { bottom: r.bottom - size, ..*r },
        Edge::Top => RECT { top: r.top + size, ..*r },
        Edge::Left => RECT { left: r.left + size, ..*r },
        Edge::Right => RECT { right: r.right - size, ..*r },
    }
}

/// Место всплывающего окна: рядом с панелью, по центру над точкой at, целиком на экране.
fn popup(r: &RECT, edge: Edge, size: i32, at: POINT, w: i32, h: i32) -> RECT {
    let free = rest(r, edge, size);
    let x = match edge {
        Edge::Left => free.left,
        Edge::Right => free.right - w,
        _ => (at.x - w / 2).clamp(free.left, (free.right - w).max(free.left)),
    };
    let y = match edge {
        Edge::Top => free.top,
        Edge::Bottom => free.bottom - h,
        _ => (at.y - h / 2).clamp(free.top, (free.bottom - h).max(free.top)),
    };
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

struct View {
    window: HWND,
    controller: Option<ICoreWebView2Controller>,
}

struct State {
    inst: HINSTANCE,
    env: ICoreWebView2Environment,
    place: Place,
    dock: Option<View>,
    panel: Option<View>,
    /// Открытое окно: start, calendar, quick, tray, lang. Пусто, если всё закрыто.
    open: String,
    /// Кнопка на экране, возле которой оно стоит.
    anchor: POINT,
    /// Что и когда закрыли: повторное нажатие на кнопку не должно открывать окно заново.
    closed: (String, u32),
    /// Обычное окно, с которым работали до нажатия на панель.
    front: HWND,
    flash: Vec<isize>,
    last: String,
    hook_message: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static MENU_FOR: RefCell<String> = const { RefCell::new(String::new()) };
    static REGION: RefCell<Vec<RECT>> = const { RefCell::new(Vec::new()) };
    static SHOWN: Cell<bool> = const { Cell::new(true) };
    static EDGE_LEFT: Cell<u32> = const { Cell::new(0) };
    /// Когда показано всплывающее окно. Фокус, отнятый сразу после этого, забрала система, а не человек.
    static POPPED: Cell<u32> = const { Cell::new(0) };
    /// Открыто меню значка трея: окно значков ждёт его и не закрывается, потеряв фокус.
    static HOLD: Cell<bool> = const { Cell::new(false) };
    /// Последний список значков трея: окно показывает его сразу, а новый читается следом.
    static TRAY: RefCell<String> = const { RefCell::new(String::new()) };
    /// Список читается: родное окно значков на миг забирает фокус, своё из-за этого не закрываем.
    static READING: Cell<bool> = const { Cell::new(false) };
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

/// Окно панели для потока клавиатуры. Ноль, если клавиша Win остаётся у Windows.
static WIN_TARGET: AtomicIsize = AtomicIsize::new(0);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn scale(v: i32) -> i32 {
    v * unsafe { GetDpiForSystem() } as i32 / 96
}

// ---------------------------------------------------------------- рабочий поток

type Job = Box<dyn FnOnce() + Send>;
static WORKERS: Mutex<Option<[Sender<Job>; 2]>> = Mutex::new(None);

/// Опрос системы идёт не в потоке окон, чтобы панель не подвисала.
/// Долгое (список программ, трей, уведомления) стоит в своей очереди и не задерживает список окон.
fn work(slow: bool, job: impl FnOnce() + Send + 'static) {
    let mut w = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    let start = || {
        let (tx, rx) = channel::<Job>();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            for job in rx {
                job();
            }
        });
        tx
    };
    let _ = w.get_or_insert_with(|| [start(), start()])[slow as usize].send(Box::new(job));
}

/// Отдаёт JSON странице из любого потока.
fn reply(to: isize, json: String) {
    let p = Box::into_raw(Box::new(json));
    unsafe {
        if PostMessageW(Some(HWND(to as _)), WM_JSON, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

// ---------------------------------------------------------------- настройки

fn file() -> std::path::PathBuf {
    system::data_dir().unwrap_or_default().join("panel.txt")
}

/// Первая строка файла: место панели, остальное: настройки вида в JSON.
fn saved() -> Option<(Place, String)> {
    let text = std::fs::read_to_string(file()).ok()?;
    let (place, json) = text.split_once('\n')?;
    Some((Place::parse(place)?, json.to_string()))
}

pub fn config_json() -> String {
    saved().map(|s| s.1).unwrap_or_else(|| "null".into())
}

/// Новые настройки со страницы: сохранить и показать сразу.
pub unsafe fn save(place: &str, json: &str) {
    let Some(new) = Place::parse(place) else { return };
    let _ = std::fs::create_dir_all(system::data_dir().unwrap_or_default());
    let old = crate::backs::chosen(&config_json());
    let _ = std::fs::write(file(), format!("{place}\n{json}"));
    crate::scene_changed(json, old != crate::backs::chosen(json));
    let config = format!("{{\"cfg\":{json}}}");
    let was = with(|s| std::mem::replace(&mut s.place, new.clone()));
    if !new.on {
        close_all();
        return;
    }
    if with(|s| s.dock.is_none()).unwrap_or(false) {
        create_dock();
    } else {
        for h in windows() {
            send(h, &config);
        }
        if was != Some(new) {
            arrange();
        }
    }
}

pub unsafe fn start(inst: HINSTANCE, env: &ICoreWebView2Environment) {
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebPanel"),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    });
    // До версии 2 оформлялась панель Windows. Кто её украшал, сразу получает свою.
    let old = system::data_dir().unwrap_or_default().join("taskbar.ini");
    if let Ok(text) = std::fs::read_to_string(&old) {
        if saved().is_none() && (!text.contains("shape=0") || !text.contains("back=none")) {
            let fill = if text.contains("back=sakura") { "sakura" } else { "gradient" };
            let _ = std::fs::write(file(), format!("1 bottom 58 48 0 1\n{{\"on\":1,\"fill\":\"{fill}\"}}"));
        }
        let _ = std::fs::remove_file(&old);
    }
    let place = saved().map(|s| s.0).unwrap_or(Place { on: false, edge: Edge::Bottom, strip: 56, bleed: 44, hide: false, win: false });
    let on = place.on;
    STATE.set(Some(State {
        inst,
        env: env.clone(),
        place,
        dock: None,
        panel: None,
        open: String::new(),
        anchor: POINT::default(),
        closed: (String::new(), 0),
        front: HWND::default(),
        flash: Vec::new(),
        last: String::new(),
        hook_message: RegisterWindowMessageW(w!("SHELLHOOK")),
    }));
    if on {
        create_dock();
    }
}

pub unsafe fn stop() {
    close_all();
}

unsafe fn close_all() {
    READING.set(false);
    preview::close();
    WIN_TARGET.store(0, Ordering::Release);
    let views = with(|s| [s.dock.take(), s.panel.take()]);
    let had = views.as_ref().is_some_and(|v| v[0].is_some());
    for v in views.into_iter().flatten().flatten() {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: v.window, ..Default::default() };
        SHAppBarMessage(ABM_REMOVE, &mut d);
        if let Some(c) = v.controller {
            let _ = c.Close();
        }
        let _ = DestroyWindow(v.window);
    }
    with(|s| {
        s.open.clear();
        s.last.clear();
    });
    if had {
        tray::show_bar();
    }
}

fn windows() -> Vec<HWND> {
    with(|s| [&s.dock, &s.panel].into_iter().flatten().map(|v| v.window).collect()).unwrap_or_default()
}

fn dock_window() -> Option<HWND> {
    with(|s| s.dock.as_ref().map(|v| v.window)).flatten()
}

fn panel_window() -> Option<HWND> {
    with(|s| s.panel.as_ref().map(|v| v.window)).flatten()
}

fn controller(h: HWND) -> Option<ICoreWebView2Controller> {
    with(|s| [&s.dock, &s.panel].into_iter().flatten().find(|v| v.window == h).and_then(|v| v.controller.clone())).flatten()
}

unsafe fn send(h: HWND, json: &str) {
    if let Some(view) = controller(h).and_then(|c| c.CoreWebView2().ok()) {
        let _ = view.PostWebMessageAsJson(&HSTRING::from(json));
    }
}

// ---------------------------------------------------------------- окна со страницами

/// Прозрачное окно без рамки: видно только то, что нарисовала страница.
unsafe fn create_window(inst: HINSTANCE, title: PCWSTR, ex: WINDOW_EX_STYLE) -> Option<HWND> {
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | ex,
        w!("HanamyWebPanel"),
        title,
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        10,
        10,
        None,
        None,
        Some(inst),
        None,
    )
    .ok()?;
    // Пустая область размытия включает прозрачность окна.
    let none = CreateRectRgn(0, 0, -1, -1);
    let blur = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: none, ..Default::default() };
    let _ = DwmEnableBlurBehindWindow(h, &blur);
    let _ = DeleteObject(none.into());
    Some(h)
}

unsafe fn load(h: HWND, url: PCWSTR) {
    let Some(env) = with(|s| s.env.clone()) else { return };
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, controller| {
        unsafe {
            let Some(c) = controller else { return Ok(()) };
            let kept = with(|s| {
                for v in [&mut s.dock, &mut s.panel].into_iter().flatten() {
                    if v.window == h {
                        v.controller = Some(c.clone());
                        return true;
                    }
                }
                false
            });
            if kept != Some(true) || setup(h, &c, url).is_err() {
                let _ = c.Close();
            }
        }
        Ok(())
    }));
    let _ = env.CreateCoreWebView2Controller(h, &handler);
}

unsafe fn setup(h: HWND, c: &ICoreWebView2Controller, url: PCWSTR) -> windows::core::Result<()> {
    fit(h, c);
    c.cast::<ICoreWebView2Controller2>()?.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 })?;
    let view = c.CoreWebView2()?;
    let s = view.Settings()?;
    s.SetAreDefaultContextMenusEnabled(false)?;
    s.SetIsStatusBarEnabled(false)?;
    s.SetIsZoomControlEnabled(false)?;
    s.SetAreDevToolsEnabled(false)?;
    crate::map_scene(&view)?;
    map_icons(&view)?;
    let mut token = 0;
    view.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(move |_, args| unsafe {
            if let Some(args) = args {
                let mut text = PWSTR::null();
                args.TryGetWebMessageAsString(&mut text)?;
                on_message(h, &take_pwstr(text));
            }
            Ok(())
        })),
        &mut token,
    )?;
    // Страница упала: возвращаем панель Windows и поднимаем свою заново.
    view.add_ProcessFailed(
        &ProcessFailedEventHandler::create(Box::new(move |_, _| unsafe {
            SetTimer(Some(crate::app().map(|a| a.main).unwrap_or_default()), crate::TIMER_PANEL, 1500, None);
            Ok(())
        })),
        &mut token,
    )?;
    view.Navigate(url)
}

/// Папка со значками и своими картинками.
pub unsafe fn map_icons(view: &ICoreWebView2) -> windows::core::Result<()> {
    let _ = std::fs::create_dir_all(apps::icon_dir());
    view.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
        w!("icons.example"),
        &HSTRING::from(apps::icon_dir().as_os_str()),
        COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    )
}

/// Поднимает панель заново после сбоя страницы.
pub unsafe fn recover() {
    close_all();
    if with(|s| s.place.on) == Some(true) {
        create_dock();
    }
}

/// Движок не рисует в окно, которое показали уже после загрузки страницы, пока не напомнить ему.
unsafe fn redraw(h: HWND) {
    if let Some(c) = controller(h) {
        let _ = c.SetIsVisible(false);
        let _ = c.SetIsVisible(true);
    }
}

unsafe fn fit(h: HWND, c: &ICoreWebView2Controller) {
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let _ = c.SetBounds(r);
}

unsafe fn create_dock() {
    let Some(inst) = with(|s| s.inst) else { return };
    let Some(dock) = create_window(inst, w!("Панель Hanamy Web"), WS_EX_NOACTIVATE) else { return };
    let Some(panel) = create_window(inst, w!("Hanamy Web"), WINDOW_EX_STYLE(0)) else { return };
    with(|s| {
        s.dock = Some(View { window: dock, controller: None });
        s.panel = Some(View { window: panel, controller: None });
    });
    let _ = RegisterShellHookWindow(dock);
    // Новое окно покажет себя само, когда загрузится страница.
    SHOWN.set(true);
    arrange();
    load(dock, w!("https://scene.example/dock.html"));
    load(panel, w!("https://scene.example/panels.html"));
}

/// Ставит панель к выбранному краю и отводит ей место.
unsafe fn arrange() {
    let Some((p, Some(h))) = with(|s| (s.place.clone(), s.dock.as_ref().map(|v| v.window))) else { return };
    let r = strip(&tray::monitor(), p.edge, scale(p.strip + p.bleed));
    let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
    if let Some(c) = controller(h) {
        fit(h, &c);
    }
    if p.hide {
        SetTimer(Some(h), TIMER_EDGE, 100, None);
    } else {
        let _ = KillTimer(Some(h), TIMER_EDGE);
    }
    // Панель могла быть спрятана автоскрытием: без этого после его выключения она не вернётся.
    EDGE_LEFT.set(0);
    show_dock(true);
    reserve(h, &p);
    keep_place();
}

/// Занимает место у края экрана, чтобы развёрнутые окна не заходили под панель.
unsafe fn reserve(h: HWND, p: &Place) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_APPBAR, ..Default::default() };
    if p.hide {
        SHAppBarMessage(ABM_REMOVE, &mut d);
        return;
    }
    SHAppBarMessage(ABM_NEW, &mut d);
    d.uEdge = match p.edge {
        Edge::Bottom => ABE_BOTTOM,
        Edge::Top => ABE_TOP,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    };
    d.rc = strip(&tray::monitor(), p.edge, scale(p.strip));
    SHAppBarMessage(ABM_SETPOS, &mut d);
}

/// Проводник иногда возвращает панель Windows на экран, поэтому проверяем раз в секунду.
unsafe fn keep_place() {
    let Some((p, ready)) = with(|s| (s.place.clone(), !s.last.is_empty())) else { return };
    if !ready || !p.on {
        return;
    }
    tray::hide_bar();
    WIN_TARGET.store(if p.win { dock_window().unwrap_or_default().0 as isize } else { 0 }, Ordering::Release);
}

// ---------------------------------------------------------------- состояние панели

fn ours(h: HWND) -> bool {
    windows().contains(&h)
}

/// Активным стало другое окно.
pub unsafe fn on_foreground() {
    let h = GetForegroundWindow();
    if h.is_invalid() || ours(h) || tray::is_native(h) {
        return;
    }
    with(|s| {
        s.front = h;
        s.flash.retain(|f| *f != h.0 as isize);
    });
    poke();
}

/// Собирает список окон в рабочем потоке. Страница получит его, только если что-то изменилось.
unsafe fn poke() {
    let Some((Some(dock), front, flash)) = with(|s| (s.dock.as_ref().map(|d| d.window.0 as isize), s.front, s.flash.clone())) else {
        return;
    };
    let front = front.0 as isize;
    work(false, move || unsafe {
        let apps = apps::dock_json(front, &flash);
        let (v, mute) = quick::volume();
        let lang = lang::button(HWND(front as _));
        reply(dock, format!("{{\"apps\":{apps},\"v\":{v},\"mute\":{mute},\"lang\":{}}}", js(&lang)));
    });
}

/// Полноэкранная игра или видео: панель уходит.
unsafe fn fullscreen() -> bool {
    let f = GetForegroundWindow();
    if f.is_invalid() || ours(f) {
        return false;
    }
    let mut name = [0u16; 64];
    let n = GetClassNameW(f, &mut name) as usize;
    let name = String::from_utf16_lossy(&name[..n]);
    if ["Progman", "WorkerW", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow", "Shell_TrayWnd"].contains(&name.as_str()) {
        return false;
    }
    let mut r = RECT::default();
    let _ = GetWindowRect(f, &mut r);
    let m = tray::monitor();
    // Развёрнутое окно с рамкой тоже чуть шире экрана, но панель оно не закрывает.
    let caption = GetWindowLongPtrW(f, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    !(caption && IsZoomed(f).as_bool()) && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

unsafe fn show_dock(on: bool) {
    if let Some(h) = dock_window() {
        if SHOWN.replace(on) != on {
            let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if let Some(c) = controller(h) {
                let _ = c.SetIsVisible(on);
            }
        }
    }
}

/// Автоскрытие: панель выезжает, когда курсор упёрся в край, и уходит вскоре после него.
unsafe fn edge_tick() {
    let Some((p, open)) = with(|s| (s.place.clone(), !s.open.is_empty())) else { return };
    let mut c = POINT::default();
    let _ = GetCursorPos(&mut c);
    let m = tray::monitor();
    let near = strip(&m, p.edge, if SHOWN.get() { scale(p.strip + 8) } else { 2 });
    let inside = PtInRect(&near, c).as_bool();
    if inside || open || preview::is_open() {
        EDGE_LEFT.set(0);
        if !fullscreen() {
            show_dock(true);
        }
    } else if SHOWN.get() {
        EDGE_LEFT.set(EDGE_LEFT.get() + 1);
        if EDGE_LEFT.get() > 6 {
            show_dock(false);
        }
    }
}

// ---------------------------------------------------------------- команды страниц

unsafe fn on_message(from: HWND, text: &str) {
    let f: Vec<&str> = text.split('\t').collect();
    let arg = |i: usize| f.get(i).copied().unwrap_or("");
    let num = |i: usize| arg(i).parse::<f32>().unwrap_or(0.0) as i32;
    let to = from.0 as isize;
    match f[0] {
        "ready" => {
            send(from, &format!("{{\"cfg\":{},\"user\":{}}}", config_json(), js(&std::env::var("USERNAME").unwrap_or_default())));
            if Some(from) == dock_window() {
                with(|s| s.last = "-".into());
                if !GUARDED.replace(true) {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).args(["--guard", &std::process::id().to_string()]).spawn();
                    }
                }
                let _ = ShowWindow(from, SW_SHOWNOACTIVATE);
                redraw(from);
                SetTimer(Some(from), TIMER_TICK, 1000, None);
                keep_place();
                on_foreground();
                poke();
                if let Some(h) = panel_window() {
                    read_tray(h);
                }
            }
        }
        "region" => {
            let rects = arg(1)
                .split(';')
                .filter_map(|r| {
                    let v: Vec<f32> = r.split(',').filter_map(|n| n.parse().ok()).collect();
                    let &[x, y, w, h] = v.as_slice() else { return None };
                    let s = GetDpiForSystem() as f32 / 96.0;
                    Some(RECT {
                        left: (x * s).floor() as i32,
                        top: (y * s).floor() as i32,
                        right: ((x + w) * s).ceil() as i32,
                        bottom: ((y + h) * s).ceil() as i32,
                    })
                })
                .collect();
            set_region(from, rects);
        }
        "app" => {
            preview::close();
            app_click(arg(1), arg(2) == "new");
        }
        "peek" => peek(from, &f),
        "menu" => {
            // Меню крутит свой цикл сообщений, из обработчика страницы его открывать нельзя.
            MENU_FOR.set(arg(1).to_string());
            let _ = PostMessageW(Some(from), WM_MENU, WPARAM(0), LPARAM(0));
        }
        "open" => open_panel(arg(1), num(2), num(3), num(4), num(5)),
        // Размер окна поменяли прямо в нём, колёсиком с Ctrl.
        "fit" => place_panel(num(1), num(2)),
        "save" => save(arg(1), arg(2)),
        "langs" => {
            let front = with(|s| s.front.0 as isize).unwrap_or(0);
            work(false, move || reply(to, format!("{{\"langs\":{}}}", unsafe { lang::list(HWND(front as _)) })));
        }
        "setlang" => {
            close_panel();
            let front = with(|s| s.front.0 as isize).unwrap_or(0);
            if let Ok(id) = arg(1).parse() {
                work(false, move || unsafe { lang::switch(HWND(front as _), id) });
                poke();
            }
        }
        "shown" => {
            // Страница уже нарисовала нужное окно, можно показывать без мигания.
            let open = with(|s| !s.open.is_empty()).unwrap_or(false);
            if let Some(h) = panel_window().filter(|_| open) {
                let _ = ShowWindow(h, SW_SHOW);
                redraw(h);
                POPPED.set(GetTickCount());
                force_front(h);
                if let Some(c) = controller(h) {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
        }
        "close" => close_panel(),
        "keys" => {
            close_panel();
            back_to_front();
            match arg(1) {
                "search" => tray::keys(&[VK_LWIN, VK_S]),
                "view" => tray::keys(&[VK_LWIN, VK_TAB]),
                "desktop" => tray::keys(&[VK_LWIN, VK_D]),
                "project" => tray::keys(&[VK_LWIN, VK_P]),
                "shot" => tray::keys(&[VK_LWIN, VK_SHIFT, VK_S]),
                "notes" => tray::keys(&[VK_LWIN, VK_N]),
                "quick" => tray::keys(&[VK_LWIN, VK_A]),
                "start" => tray::keys(&[VK_CONTROL, VK_ESCAPE]),
                _ => {}
            }
        }
        "apps" => work(true, move || reply(to, format!("{{\"all\":{}}}", unsafe { apps::installed() }))),
        "launch" => {
            close_panel();
            let key = arg(1).to_string();
            work(false, move || unsafe { apps::launch(&key, "") });
        }
        "pin" => {
            let mut pins = apps::pins();
            let pin = Pin { key: arg(1).into(), exe: String::new() };
            if !pins.contains(&pin) {
                pins.push(pin);
                apps::save_pins(&pins);
                poke();
            }
        }
        "find" => {
            close_panel();
            crate::on_search(arg(1).to_string());
        }
        "settings" => {
            close_panel();
            if let Some((inst, env)) = with(|s| (s.inst, s.env.clone())) {
                crate::settings::open(inst, &env);
            }
        }
        "power" => {
            close_panel();
            power(arg(1));
        }
        "quick" => work(true, move || reply(to, format!("{{\"quick\":{}}}", unsafe { quick::state() }))),
        "vol" => {
            let v = num(1);
            work(false, move || unsafe { quick::set_volume(v) });
        }
        "mute" | "radio" | "media" | "dark" => {
            let (what, arg) = (f[0].to_string(), arg(1).to_string());
            work(true, move || unsafe {
                match what.as_str() {
                    "mute" => quick::toggle_mute(),
                    "radio" => quick::toggle_radio(&arg),
                    "dark" => drop(tray::dark(true)),
                    _ => {
                        quick::media_key(&arg);
                        std::thread::sleep(std::time::Duration::from_millis(300));
                    }
                }
                reply(to, format!("{{\"quick\":{}}}", quick::state()));
            });
        }
        "notes" => work(true, move || reply(to, format!("{{\"notes\":{}}}", quick::notifications()))),
        "forget" => {
            let id = arg(1).parse().ok();
            work(true, move || {
                quick::forget(id);
                reply(to, format!("{{\"notes\":{}}}", quick::notifications()));
            });
        }
        "tray" => {
            let known = TRAY.with_borrow(|t| t.clone());
            if !known.is_empty() {
                send(from, &known);
            }
            read_tray(from);
        }
        "trayclick" => {
            let (i, right, name) = (num(1).max(0) as usize, arg(2) == "right", arg(3).to_string());
            if right {
                hold(from);
            } else {
                close_panel();
            }
            work(true, move || unsafe { tray::click(i, &name, right) });
        }
        _ => {}
    }
}

unsafe fn set_region(h: HWND, rects: Vec<RECT>) {
    if rects.is_empty() || REGION.with_borrow(|r| *r == rects) {
        return;
    }
    let all = CreateRectRgn(0, 0, 0, 0);
    for r in &rects {
        let one = CreateRectRgn(r.left, r.top, r.right, r.bottom);
        CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
        let _ = DeleteObject(one.into());
    }
    if SetWindowRgn(h, Some(all), true) == 0 {
        let _ = DeleteObject(all.into());
    }
    REGION.set(rects);
}

unsafe fn power(what: &str) {
    let run = |args: &[&str]| drop(std::process::Command::new("shutdown.exe").args(args).spawn());
    match what {
        "lock" => drop(LockWorkStation()),
        "sleep" => drop(SetSuspendState(false, false, false)),
        "logout" => run(&["/l"]),
        "restart" => run(&["/r", "/t", "0"]),
        "off" => run(&["/s", "/hybrid", "/t", "0"]),
        _ => {}
    }
}

/// Выводит окно вперёд, даже если Windows не считает нас вправе это делать.
unsafe fn force_front(h: HWND) {
    if SetForegroundWindow(h).as_bool() {
        return;
    }
    let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
    let me = GetCurrentThreadId();
    let _ = AttachThreadInput(me, other, true);
    let _ = SetForegroundWindow(h);
    let _ = AttachThreadInput(me, other, false);
}

/// Нажатие на панель забирает фокус, возвращаем его рабочему окну.
unsafe fn back_to_front() {
    if let Some(h) = with(|s| s.front).filter(|h| IsWindow(Some(*h)).as_bool()) {
        if ours(GetForegroundWindow()) {
            let _ = SetForegroundWindow(h);
        }
    }
}

unsafe fn app_click(key: &str, new: bool) {
    let pin = apps::pins().into_iter().find(|p| p.key == key).unwrap_or(Pin { key: key.into(), exe: String::new() });
    let mine: Vec<_> = apps::windows().into_iter().filter(|w| apps::same(&pin, &w.key, &w.exe)).collect();
    let front = with(|s| s.front.0 as isize).unwrap_or(0);
    if new || mine.is_empty() {
        let exe = mine.first().map(|w| w.exe.clone()).unwrap_or(pin.exe);
        let key = pin.key;
        work(false, move || unsafe { apps::launch(&key, &exe) });
        back_to_front();
        return;
    }
    let active = mine.iter().any(|w| w.hwnd == front) && !IsIconic(HWND(front as _)).as_bool();
    if active && mine.len() == 1 {
        let _ = ShowWindowAsync(HWND(front as _), SW_MINIMIZE);
        return;
    }
    // Несколько окон листаются по кругу: самое давнее из них становится первым.
    let target = if active { mine.last() } else { mine.first() };
    if let Some(w) = target {
        activate(w.hwnd);
    }
}

pub unsafe fn activate(h: isize) {
    let h = HWND(h as _);
    if IsIconic(h).as_bool() {
        let _ = ShowWindowAsync(h, SW_RESTORE);
    }
    force_front(h);
}

/// Превью окон над значком: peek, программа, рамка значка (x y w h), цвета фона, текста и рамки.
unsafe fn peek(dock: HWND, f: &[&str]) {
    let &[_, key, x, y, w, h, back, text, line] = f else { return };
    let Some((inst, p, false)) = with(|s| (s.inst, s.place.clone(), !s.open.is_empty())) else { return };
    let num = |s: &str| scale(s.parse::<f32>().unwrap_or(0.0) as i32);
    let mut d = RECT::default();
    let _ = GetWindowRect(dock, &mut d);
    let (left, top) = (d.left + num(x), d.top + num(y));
    let button = RECT { left, top, right: left + num(w), bottom: top + num(h) };
    let pin = apps::pins().into_iter().find(|p| p.key == key).unwrap_or(Pin { key: key.into(), exe: String::new() });
    let mut mine: Vec<_> = apps::windows().into_iter().filter(|w| apps::same(&pin, &w.key, &w.exe)).map(|w| (w.hwnd, w.title)).collect();
    // Порядок не зависит от того, с каким окном работали последним, иначе карточки прыгали бы.
    mine.sort_by_key(|w| w.0);
    let m = tray::monitor();
    let (edge, size) = (p.edge, scale(p.strip));
    let free = rest(&m, edge, size);
    let limit = SIZE { cx: free.right - free.left, cy: free.bottom - free.top };
    let at = POINT { x: (button.left + button.right) / 2, y: (button.top + button.bottom) / 2 };
    let colors = preview::Colors { back: preview::color(back), text: preview::color(text), line: preview::color(line) };
    let column = matches!(edge, Edge::Left | Edge::Right);
    preview::open(inst, key, mine, button, limit, column, colors, Box::new(move |w, h| popup(&m, edge, size, at, w, h)));
}

// ---------------------------------------------------------------- всплывающие окна

/// Читает значки трея в своём потоке, ответ придёт сообщением WM_TRAY_LIST.
unsafe fn read_tray(panel: HWND) {
    if READING.replace(true) {
        return;
    }
    for k in [VK_LBUTTON, VK_RBUTTON] {
        GetAsyncKeyState(k.0 as i32);
    }
    let to = panel.0 as isize;
    work(true, move || unsafe {
        let p = Box::into_raw(Box::new(format!("{{\"tray\":{}}}", tray::list())));
        if PostMessageW(Some(HWND(to as _)), WM_TRAY_LIST, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    });
}

unsafe fn tray_read(h: HWND, json: String) {
    READING.set(false);
    let open = with(|s| s.open == "tray") == Some(true);
    if TRAY.with_borrow(|t| *t != json) || open {
        // Пустой ответ при живом списке: Windows не успела отдать значки.
        if !(json.ends_with(":[]}") && TRAY.with_borrow(|t| !t.is_empty())) {
            send(h, &json);
            TRAY.set(json);
        }
    }
    if !open || HOLD.get() {
        return;
    }
    // Пока читали, человек мог нажать мимо окна.
    let mut c = POINT::default();
    let _ = GetCursorPos(&mut c);
    let pressed = [VK_LBUTTON, VK_RBUTTON].into_iter().fold(false, |p, k| GetAsyncKeyState(k.0 as i32) != 0 || p);
    if pressed && !ours(GetAncestor(WindowFromPoint(c), GA_ROOT)) {
        close_panel();
    } else {
        force_front(h);
    }
}

/// Оставляет окно значков на экране, пока открыто меню чужой программы.
unsafe fn hold(h: HWND) {
    HOLD.set(true);
    // Первый опрос сбрасывает нажатия, которые были до этого.
    for k in [VK_LBUTTON, VK_RBUTTON, VK_ESCAPE] {
        GetAsyncKeyState(k.0 as i32);
    }
    SetTimer(Some(h), TIMER_HOLD, 30, None);
}

/// Следующее нажатие мыши или Esc закрывает меню, а вместе с ним и окно значков.
unsafe fn hold_tick(h: HWND) {
    let pressed = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) != 0;
    let (mouse, esc) = (pressed(VK_LBUTTON) | pressed(VK_RBUTTON), pressed(VK_ESCAPE));
    if !mouse && !esc && HOLD.get() {
        return;
    }
    HOLD.set(false);
    let _ = KillTimer(Some(h), TIMER_HOLD);
    let mut c = POINT::default();
    let _ = GetCursorPos(&mut c);
    // Нажали на само окно значков: оно остаётся, дальше решает страница.
    if mouse && GetAncestor(WindowFromPoint(c), GA_ROOT) == h {
        return;
    }
    let menu = tray::open_menu();
    close_panel();
    // Нажали на пункт меню: дальше всё делает сама программа.
    if mouse && menu == Some(WindowFromPoint(c)) {
        return;
    }
    let menu = menu.map(|m| m.0 as isize);
    work(true, move || unsafe { tray::tidy(menu) });
}

unsafe fn open_panel(kind: &str, cx: i32, cy: i32, w: i32, h: i32) {
    let Some((open, closed)) = with(|s| (s.open.clone(), s.closed.clone())) else { return };
    if open == kind {
        close_panel();
        return;
    }
    if closed.0 == kind && GetTickCount().wrapping_sub(closed.1) < 350 {
        back_to_front();
        return;
    }
    let (Some(dock), Some(panel)) = (dock_window(), panel_window()) else { return };
    let mut d = RECT::default();
    let _ = GetWindowRect(dock, &mut d);
    with(|s| {
        s.open = kind.to_string();
        s.anchor = POINT { x: d.left + scale(cx), y: d.top + scale(cy) };
    });
    place_panel(w, h);
    if let Some(c) = controller(panel) {
        let _ = c.SetIsVisible(true);
    }
    send(panel, &format!("{{\"open\":{}}}", js(kind)));
}

/// Ставит всплывающее окно размером w на h рядом с его кнопкой.
unsafe fn place_panel(w: i32, h: i32) {
    let (Some((at, p)), Some(panel)) = (with(|s| (s.anchor, s.place.clone())), panel_window()) else { return };
    let m = tray::monitor();
    let free = rest(&m, p.edge, scale(p.strip));
    let (w, h) = (scale(w.max(80)).min(free.right - free.left), scale(h.max(80)).min(free.bottom - free.top));
    let r = popup(&m, p.edge, scale(p.strip), at, w, h);
    let _ = SetWindowPos(panel, Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE);
    if let Some(c) = controller(panel) {
        fit(panel, &c);
    }
}

unsafe fn close_panel() {
    let kind = with(|s| std::mem::take(&mut s.open)).unwrap_or_default();
    if kind.is_empty() {
        return;
    }
    HOLD.set(false);
    with(|s| s.closed = (kind, GetTickCount()));
    if let Some(h) = panel_window() {
        let front = GetForegroundWindow() == h;
        let _ = ShowWindow(h, SW_HIDE);
        send(h, "{\"open\":\"\"}");
        if let Some(c) = controller(h) {
            let _ = c.SetIsVisible(false);
        }
        if front {
            if let Some(f) = with(|s| s.front).filter(|f| IsWindow(Some(*f)).as_bool()) {
                let _ = SetForegroundWindow(f);
            }
        }
    }
}

// ---------------------------------------------------------------- меню по правой кнопке

unsafe fn menu(owner: HWND) {
    preview::close();
    let key = MENU_FOR.take();
    let Ok(menu) = CreatePopupMenu() else { return };
    let add = |id: usize, text: &str| {
        let _ = AppendMenuW(menu, MF_STRING, id, &HSTRING::from(text));
    };
    let line = || {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    };
    let mut pins = apps::pins();
    let at = pins.iter().position(|p| p.key == key);
    let pin = at.map(|i| pins[i].clone()).unwrap_or(Pin { key: key.clone(), exe: String::new() });
    let mine: Vec<_> = if key.is_empty() {
        Vec::new()
    } else {
        apps::windows().into_iter().filter(|w| apps::same(&pin, &w.key, &w.exe)).collect()
    };
    if key.is_empty() {
        add(1, "Настроить панель");
        add(2, "Диспетчер задач");
        add(3, "Показать рабочий стол");
        line();
        add(4, "Вернуть панель Windows");
    } else {
        for (i, w) in mine.iter().take(20).enumerate() {
            add(100 + i, &w.title.chars().take(60).collect::<String>().replace('&', "&&"));
        }
        if !mine.is_empty() {
            line();
        }
        add(10, if mine.is_empty() { "Открыть" } else { "Новое окно" });
        match at {
            Some(i) => {
                add(12, "Открепить");
                if i > 0 {
                    add(13, "Сдвинуть к началу");
                }
                if i + 1 < pins.len() {
                    add(14, "Сдвинуть к концу");
                }
            }
            None => add(11, "Закрепить на панели"),
        }
        line();
        add(15, "Сменить значок…");
        if apps::custom_icon(&key).exists() {
            add(16, "Вернуть обычный значок");
        }
        if !mine.is_empty() {
            line();
            add(17, if mine.len() > 1 { "Закрыть все окна" } else { "Закрыть окно" });
        }
    }
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    force_front(owner);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, owner, None).0 as usize;
    let _ = DestroyMenu(menu);
    back_to_front();
    match picked {
        1 => on_message(owner, "settings"),
        2 => apps::launch("", "taskmgr.exe"),
        3 => on_message(owner, "keys\tdesktop"),
        4 => {
            if let Some((place, json)) = std::fs::read_to_string(file()).ok().as_deref().and_then(|t| t.split_once('\n')) {
                let place = place.replacen('1', "0", 1);
                save(&place, &json.replace("\"on\":1", "\"on\":0"));
            }
        }
        10 => app_click(&key, true),
        11 => {
            let exe = mine.first().map(|w| w.exe.clone()).unwrap_or_default();
            pins.push(Pin { key, exe });
            apps::save_pins(&pins);
        }
        12 => {
            pins.retain(|p| p.key != key);
            apps::save_pins(&pins);
        }
        13 | 14 => {
            if let Some(i) = at {
                pins.swap(i, if picked == 13 { i - 1 } else { i + 1 });
                apps::save_pins(&pins);
            }
        }
        15 => {
            if let Some(path) = crate::settings::pick_image(None) {
                apps::import_image(&path, &apps::custom_icon(&key));
            }
        }
        16 => drop(std::fs::remove_file(apps::custom_icon(&key))),
        17 => {
            for w in &mine {
                let _ = PostMessageW(Some(HWND(w.hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        n if n >= 100 => {
            if let Some(w) = mine.get(n - 100) {
                activate(w.hwnd);
            }
        }
        _ => {}
    }
    poke();
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_JSON => {
            let json = *Box::from_raw(lp.0 as *mut String);
            // Список окон приходит каждую секунду, странице он нужен только новый.
            let repeat = with(|s| {
                let dock = s.dock.as_ref().is_some_and(|d| d.window == h);
                dock && (s.last == json || {
                    s.last = json.clone();
                    false
                })
            });
            if repeat != Some(true) {
                send(h, &json);
            }
        }
        WM_TRAY_LIST => tray_read(h, *Box::from_raw(lp.0 as *mut String)),
        WM_MENU => menu(h),
        WM_TIMER if wp.0 == TIMER_EDGE => edge_tick(),
        WM_TIMER if wp.0 == TIMER_HOLD => hold_tick(h),
        WM_TIMER => {
            let hide = with(|s| s.place.hide).unwrap_or(false);
            if fullscreen() {
                preview::close();
                show_dock(false);
            } else if !hide {
                show_dock(true);
            }
            keep_place();
            poke();
        }
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => {
            if Some(h) == panel_window() && !HOLD.get() && !(READING.get() && with(|s| s.open == "tray") == Some(true)) && with(|s| !s.open.is_empty()) == Some(true) {
                if GetTickCount().wrapping_sub(POPPED.get()) < 400 {
                    let _ = PostMessageW(Some(h), WM_FRONT, WPARAM(0), LPARAM(0));
                } else {
                    close_panel();
                }
            }
        }
        WM_DISPLAYCHANGE if Some(h) == dock_window() => arrange(),
        // Нажатие на панель не должно делать её активным окном.
        WM_MOUSEACTIVATE if Some(h) == dock_window() => return LRESULT(MA_NOACTIVATE as isize),
        // Windows подвинула полосы у краёв экрана: подтверждаем свою.
        WM_APPBAR => {
            if wp.0 as u32 == ABN_POSCHANGED {
                if let Some(p) = with(|s| s.place.clone()) {
                    if !p.hide {
                        reserve(h, &p);
                    }
                }
            }
        }
        WM_FRONT => force_front(h),
        WM_CLOSE => close_panel(),
        m if with(|s| s.hook_message) == Some(m) => {
            match wp.0 as u32 & 0xFFFF {
                0x8006 => {
                    with(|s| {
                        if s.front.0 as isize != lp.0 && !s.flash.contains(&lp.0) {
                            s.flash.push(lp.0);
                        }
                    });
                }
                // Создание, закрытие и смена заголовка окна.
                1 | 2 | 6 => {}
                _ => return LRESULT(0),
            }
            poke();
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

// ---------------------------------------------------------------- клавиша Win

static WIN_ALONE: AtomicIsize = AtomicIsize::new(0);

/// Одиночное нажатие Win открывает свой «Пуск», сочетания с Win не трогаются.
/// Нажатые клавиши нигде не сохраняются: важно только, была ли нажата другая клавиша.
unsafe extern "system" fn key_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let target = WIN_TARGET.load(Ordering::Acquire);
    if code >= 0 && target != 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if !k.flags.contains(LLKHF_INJECTED) {
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let win = k.vkCode == VK_LWIN.0 as u32;
            if down {
                if !win {
                    WIN_ALONE.store(0, Ordering::Relaxed);
                } else if WIN_ALONE.load(Ordering::Relaxed) == 0 {
                    WIN_ALONE.store(1, Ordering::Relaxed);
                }
            } else if win && WIN_ALONE.swap(0, Ordering::Relaxed) == 1 {
                // Пустая клавиша между нажатием и отпусканием: Windows решит, что это было сочетание.
                tray::keys(&[VIRTUAL_KEY(0xFF)]);
                reply(target, "{\"press\":\"start\"}".into());
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// Ставится в потоке мыши: у него свой цикл сообщений и высокий приоритет.
pub unsafe fn watch_win_key() -> Option<HHOOK> {
    let inst = GetModuleHandleW(None).ok()?;
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), Some(inst.into()), 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn place_is_read_and_checked() {
        let p = Place::parse("1 left 60 44 0 1").unwrap();
        assert!(p.on && p.win && !p.hide && p.edge == Edge::Left);
        assert!(Place::parse("1 left 60").is_none() && Place::parse("1 left x 44 0 1").is_none());
        assert_eq!(Place::parse("1 top 9999 44 0 1").unwrap().strip, 200);
    }

    #[test]
    fn strips_and_popups_stay_on_screen() {
        for e in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            let (s, r) = (strip(&M, e, 60), rest(&M, e, 60));
            let area = |r: &RECT| (r.right - r.left) * (r.bottom - r.top);
            assert_eq!(area(&s) + area(&r), area(&M));
            for at in [POINT { x: 0, y: 0 }, POINT { x: 1919, y: 1079 }] {
                let p = popup(&M, e, 60, at, 600, 700);
                assert!(p.left >= r.left && p.top >= r.top && p.right <= r.right && p.bottom <= r.bottom, "{e:?}");
            }
        }
    }
}
