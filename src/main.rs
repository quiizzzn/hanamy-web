//! Hanamy Web: страница вместо обоев, ярлыки поверх неё, поиск по Ctrl+T.
#![windows_subsystem = "windows"]

mod apps;
mod backs;
mod desktop;
mod lang;
mod load;
mod overview;
mod preview;
mod quick;
mod search;
mod settings;
mod shell;
mod system;
mod tray;
mod url;

use desktop::{Desktop, IconHitTest};
use overview::{Action, Image, Item};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type AnyResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const WM_TRAY: u32 = WM_APP + 1;
const WM_SCROLL: u32 = WM_APP + 3;
const WM_BUTTON: u32 = WM_APP + 4;
const WM_WAKE: u32 = WM_APP + 5;
const WM_MOVED: u32 = WM_APP + 6;
const TIMER_STATE: usize = 1;
const TIMER_MOVE: usize = 2;
const TIMER_PANEL: usize = 3;
const HK_NEW: i32 = 1;
const HK_CLOSE: i32 = 2;
const HK_EDIT: i32 = 3;
const HK_NEXT: i32 = 4;
const HK_PREV: i32 = 5;
const MENU_OPEN: usize = 1;
const MENU_EXIT: usize = 2;
const MENU_AUTOSTART: usize = 3;
const MENU_WALLPAPER: usize = 4;
const MENU_TASKBAR: usize = 5;

struct Tab {
    id: u32,
    window: HWND,
    url: String,
    title: String,
    icon: Option<Rc<Image>>,
    /// Последний снимок страницы для обзора вкладок.
    thumb: Option<Rc<Image>>,
    controller: Option<ICoreWebView2Controller>,
    /// Что уже сказано движку о видимости, чтобы не будить спящие вкладки зря.
    shown: Option<bool>,
}

/// Заставка: своя страница поверх вкладок. Движок для неё создаётся при показе
/// и закрывается при уходе, чтобы не держать память зря.
#[derive(Clone)]
struct Scene {
    window: HWND,
    controller: Option<ICoreWebView2Controller>,
    ready: bool,
}

struct App {
    inst: HINSTANCE,
    main: HWND,
    host: HWND,
    desk: Desktop,
    icons: IconHitTest,
    env: ICoreWebView2Environment,
    mutex: HANDLE,
    taskbar_created: u32,
}

/// Значение, общее для главного потока и потока мыши.
struct Shared<T>(Mutex<T>);

impl<T: Copy> Shared<T> {
    const fn new(v: T) -> Self {
        Self(Mutex::new(v))
    }
    fn update(&self, change: impl FnOnce(T) -> T) -> T {
        let mut v = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let old = *v;
        *v = change(old);
        old
    }
    fn get(&self) -> T {
        self.update(|v| v)
    }
    fn set(&self, new: T) {
        self.update(|_| new);
    }
    fn replace(&self, new: T) -> T {
        self.update(|_| new)
    }
}

// Поток мыши берёт из App только дескрипторы окон, COM-объекты трогает лишь главный поток.
unsafe impl Send for App {}
unsafe impl Sync for App {}

static APP: OnceLock<App> = OnceLock::new();
static ACTIVE: Shared<u32> = Shared::new(0);
static COVERED: Shared<bool> = Shared::new(false);
static SCENE_ON: Shared<bool> = Shared::new(false);
/// Когда браузером пользовались в последний раз (GetTickCount).
static USED: Shared<u32> = Shared::new(0);
/// Какие кнопки мыши нажаты на странице: 1 левая, 2 правая, 4 средняя (как в протоколе движка).
static HELD: Shared<u32> = Shared::new(0);
/// Последнее положение курсора, ещё не отданное странице.
static MOVED: Shared<Option<POINT>> = Shared::new(None);
/// Курсор сейчас над страницей.
static OVER: Shared<bool> = Shared::new(false);
/// Накопленная прокрутка (по горизонтали, по вертикали) и точка на экране.
static WHEEL: Shared<(i32, i32, POINT)> = Shared::new((0, 0, POINT { x: 0, y: 0 }));

thread_local! {
    // Заимствования TABS короткие: вызовы Win32 могут вернуться в наши обработчики.
    static TABS: RefCell<Vec<Tab>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u32> = const { Cell::new(1) };
    static HOTKEYS: Cell<bool> = const { Cell::new(false) };
    /// Как сейчас обрезано окно: None, если ещё никак, Some(None), если видно целиком.
    static CLIP: Cell<Option<Option<RECT>>> = const { Cell::new(None) };
    static SCENE: RefCell<Option<Scene>> = const { RefCell::new(None) };
    /// Бездействие до заставки. HANAMY_IDLE задаёт своё число секунд.
    static IDLE_MS: u32 = std::env::var("HANAMY_IDLE").ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(60).clamp(3, 86_400) * 1000;
    /// Ctrl+L: строка меняет адрес текущей вкладки, а не открывает новую.
    static EDITING: Cell<bool> = const { Cell::new(false) };
    /// Прошлое нажатие (кнопка, время, точка, счёт): нужно для двойного клика.
    static LAST_CLICK: Cell<(u32, u32, POINT, u32)> = const { Cell::new((0, 0, POINT { x: 0, y: 0 }, 0)) };
}

fn app() -> Option<&'static App> {
    APP.get()
}

fn main() {
    if let Err(e) = unsafe { run() } {
        let text = HSTRING::from(format!("Hanamy Web не запустился:\n{e:?}"));
        unsafe { MessageBoxW(None, &text, w!("Hanamy Web"), MB_ICONERROR) };
    }
}

unsafe fn run() -> AnyResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Служебные команды установщика.
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--quit"] => {
            if let Ok(h) = FindWindowW(w!("HanamyWebMain"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
                PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))?;
                if let Ok(p) = process {
                    WaitForSingleObject(p, 8000);
                    // Сторож панели выходит следом и отпускает файл программы.
                    std::thread::sleep(std::time::Duration::from_millis(700));
                }
            }
            return Ok(());
        }
        ["--guard", pid] => {
            tray::guard(pid.parse().unwrap_or(0));
            return Ok(());
        }
        ["--taskbar", "reset"] => {
            system::reset_taskbar();
            return Ok(());
        }
        ["--wallpaper", state] => {
            system::set_wallpaper(state == "on");
            return Ok(());
        }
        _ => {}
    }
    let _ = SetCurrentProcessExplicitAppUserModelID(w!("Hanamy.Web"));
    let mutex = CreateMutexW(None, false, w!("Local\\HanamyWeb"))?;
    if GetLastError() == ERROR_ALREADY_EXISTS {
        return Ok(());
    }
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let inst: HINSTANCE = GetModuleHandleW(None)?.into();

    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(main_proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebMain"),
        ..Default::default()
    });
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(plain_proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebHost"),
        ..Default::default()
    });
    // Диспетчер задач относит к приложениям программы с видимым окном верхнего уровня.
    // Окно прозрачное, размером в точку, кнопка с панели задач убирается ниже.
    let icon = LoadIconW(Some(inst), PCWSTR(1 as _))?;
    let main = CreateWindowExW(
        WS_EX_APPWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        w!("HanamyWebMain"),
        w!("Hanamy Web"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        None,
        None,
        Some(inst),
        None,
    )?;
    SetLayeredWindowAttributes(main, COLORREF(0), 0, LWA_ALPHA)?;
    SendMessageW(main, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icon.0 as isize)));
    SendMessageW(main, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(icon.0 as isize)));
    let _ = ShowWindow(main, SW_SHOWNOACTIVATE);

    let desk = Desktop::find()?;
    let host = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        w!("HanamyWebHost"),
        None,
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        10,
        10,
        None,
        None,
        Some(inst),
        None,
    )?;
    SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA)?;
    SetWindowLongPtrW(host, GWL_STYLE, (WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS).0 as isize);
    SetParent(host, Some(desk.parent))?;
    desk.place(host);

    let env = create_environment()?;
    let icons = IconHitTest::new(desk.list)?;
    let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
    let state = APP.get_or_init(|| App { inst, main, host, desk, icons, env, mutex, taskbar_created });
    USED.set(GetTickCount());

    search::create(inst, on_search, || unsafe { focus_page() })?;
    overview::create(inst, on_overview)?;
    tray(NIM_ADD);
    hide_taskbar_button(main);
    shell::start(inst, &state.env);
    SetTimer(Some(main), TIMER_STATE, 1000, None);
    std::thread::spawn(|| unsafe { mouse_thread() });
    let focus = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        None,
        Some(on_foreground),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    refresh_state();

    shell::on_foreground();

    // Адреса в аргументах приходят при перезапуске вместе с Explorer.
    for u in args.iter().filter(|a| !a.starts_with("--")).filter_map(|a| url::to_url(a)) {
        open_tab(u);
    }

    if args.iter().any(|a| a == "--settings") {
        settings::open(state.inst, &state.env);
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    let _ = UnhookWinEvent(focus);
    shell::stop();
    tray(NIM_DELETE);
    state.icons.release();
    let _ = DestroyWindow(host);
    Ok(())
}

unsafe fn create_environment() -> AnyResult<ICoreWebView2Environment> {
    let data = system::data_dir().ok_or("нет LOCALAPPDATA")?.join("Browser");
    // До переименования программа хранила данные сайтов здесь.
    let before = data.parent().and_then(|p| p.parent()).map(|p| p.join("DeskBrowser"));
    if let (false, Some(before)) = (data.exists(), before.filter(|b| b.exists())) {
        std::fs::create_dir_all(data.parent().unwrap_or(&data))?;
        let _ = std::fs::rename(before, &data);
    }
    std::fs::create_dir_all(&data)?;
    let data = HSTRING::from(data.as_os_str());
    let (tx, rx) = std::sync::mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, None, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |result, env| {
            result?;
            let _ = tx.send(env);
            Ok(())
        }),
    )
    .map_err(|e| format!("WebView2: {e:?}"))?;
    Ok(rx.recv()?.ok_or("WebView2 не вернул окружение")?)
}

// ---------------------------------------------------------------- вкладки

fn on_search(text: String) {
    let Some(url) = url::to_url(&text) else { return };
    unsafe {
        let current = active_controller().filter(|_| EDITING.get());
        match current.and_then(|c| c.CoreWebView2().ok()) {
            Some(view) => {
                wake();
                let _ = view.Navigate(&HSTRING::from(url));
            }
            None => open_tab(url),
        }
        focus_page();
    }
}

fn active_controller() -> Option<ICoreWebView2Controller> {
    TABS.with_borrow(|t| t.iter().find(|t| t.id == ACTIVE.get()).and_then(|t| t.controller.clone()))
}

unsafe fn open_tab(url: String) {
    let Some(app) = app() else { return };
    let r = desktop::page_area();
    let Ok(window) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("HanamyWebHost"),
        None,
        WS_CHILD | WS_CLIPCHILDREN,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        Some(app.host),
        None,
        Some(app.inst),
        None,
    ) else {
        return;
    };
    let id = NEXT_ID.replace(NEXT_ID.get() + 1);
    TABS.with_borrow_mut(|t| t.push(Tab { id, window, title: url.clone(), url: url.clone(), icon: None, thumb: None, controller: None, shown: None }));
    activate(id);

    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
        unsafe {
            if let (Ok(()), Some(c)) = (result, controller) {
                if setup_tab(id, window, &c, &url).is_ok() {
                    return Ok(());
                }
                let _ = c.Close();
            }
            close_tab(id);
        }
        Ok(())
    }));
    if app.env.CreateCoreWebView2Controller(window, &handler).is_err() {
        close_tab(id);
    }
}

unsafe fn setup_tab(id: u32, window: HWND, c: &ICoreWebView2Controller, url: &str) -> windows::core::Result<()> {
    // Вкладку могли закрыть, пока движок запускался.
    let alive = TABS.with_borrow_mut(|t| match t.iter_mut().find(|t| t.id == id) {
        Some(t) => {
            t.controller = Some(c.clone());
            true
        }
        None => false,
    });
    if !alive {
        return c.Close();
    }
    let mut r = RECT::default();
    GetClientRect(window, &mut r)?;
    c.SetBounds(r)?;
    let view = c.CoreWebView2()?;
    view.Settings()?.SetIsStatusBarEnabled(false)?;

    let mut token = 0;
    // Ссылки «в новом окне» открываем вкладкой, отдельных окон не бывает.
    view.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(|_, args| unsafe {
            if let Some(args) = args {
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                args.SetHandled(true)?;
                let uri = take_pwstr(uri);
                if uri.starts_with("http://") || uri.starts_with("https://") {
                    open_tab(uri);
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_SourceChanged(
        &SourceChangedEventHandler::create(Box::new(move |view, _| unsafe {
            if let Some(view) = view {
                let mut uri = PWSTR::null();
                view.Source(&mut uri)?;
                let uri = take_pwstr(uri);
                edit_tab(id, |t| t.url = uri);
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_DocumentTitleChanged(
        &DocumentTitleChangedEventHandler::create(Box::new(move |view, _| unsafe {
            if let Some(view) = view {
                let mut title = PWSTR::null();
                view.DocumentTitle(&mut title)?;
                let title = take_pwstr(title);
                edit_tab(id, |t| t.title = if title.is_empty() { t.url.clone() } else { title });
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, _| unsafe {
            capture(id);
            Ok(())
        })),
        &mut token,
    )?;
    if let Ok(v) = view.cast::<ICoreWebView2_15>() {
        v.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |view, _| unsafe {
                if let Some(v) = view.and_then(|v| v.cast::<ICoreWebView2_15>().ok()) {
                    let done = GetFaviconCompletedHandler::create(Box::new(move |_, png| {
                        let icon = png.and_then(|p| Image::from_stream(&p, 64)).map(Rc::new);
                        edit_tab(id, |t| t.icon = icon);
                        Ok(())
                    }));
                    v.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    view.Navigate(&HSTRING::from(url))?;
    update_visibility();
    if ACTIVE.get() == id && app().is_some_and(|a| a.desk.is_foreground()) {
        focus_page();
    }
    Ok(())
}

unsafe fn activate(id: u32) {
    ACTIVE.set(id);
    HELD.set(0);
    wake();
    update_visibility();
}

unsafe fn close_tab(id: u32) {
    let removed = TABS.with_borrow_mut(|t| {
        let i = t.iter().position(|t| t.id == id)?;
        Some((i, t.remove(i)))
    });
    let Some((index, tab)) = removed else { return };
    if let Some(c) = &tab.controller {
        let _ = c.Close();
    }
    let _ = DestroyWindow(tab.window);
    if ACTIVE.get() == id {
        let next = TABS.with_borrow(|t| t.get(index.min(t.len().saturating_sub(1))).map_or(0, |t| t.id));
        activate(next);
    }
}

/// Меняет данные вкладки и, если открыт обзор, перерисовывает её карточку.
unsafe fn edit_tab(id: u32, change: impl FnOnce(&mut Tab)) {
    TABS.with_borrow_mut(|t| {
        if let Some(t) = t.iter_mut().find(|t| t.id == id) {
            change(t);
        }
    });
    if overview::is_open() {
        overview::update(items());
    }
}

/// Снимает страницу для обзора. Скрытую вкладку движок не рисует, у неё остаётся прошлый снимок.
unsafe fn capture(id: u32) {
    if id != ACTIVE.get() || COVERED.get() || scene_shown() {
        return;
    }
    let Some(view) = active_controller().and_then(|c| c.CoreWebView2().ok()) else { return };
    let Some(stream) = SHCreateMemStream(None) else { return };
    let data = stream.clone();
    let done = CapturePreviewCompletedHandler::create(Box::new(move |result| unsafe {
        if result.is_ok() {
            if let Some(img) = Image::from_stream(&data, 480) {
                edit_tab(id, |t| t.thumb = Some(Rc::new(img)));
            }
        }
        Ok(())
    }));
    let _ = view.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &stream, &done);
}

// ---------------------------------------------------------------- заставка

fn scene_shown() -> bool {
    SCENE_ON.get()
}

/// Раз в секунду: не пора ли показать заставку.
unsafe fn check_idle(on_desktop: bool) {
    let now = GetTickCount();
    if on_desktop {
        // Активен рабочий стол, значит любая клавиша или движение мыши относятся к нам.
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut last).as_bool() && (last.dwTime.wrapping_sub(USED.get()) as i32) > 0 {
            USED.set(last.dwTime);
        }
    }
    let busy = COVERED.get() || SCENE.with_borrow(|s| s.is_some());
    if busy {
        return;
    }
    // Без вкладок сцена и есть рабочий стол, ждать нечего.
    if TABS.with_borrow(|t| t.is_empty()) {
        return start_scene();
    }
    if (now.wrapping_sub(USED.get()) as i32) < IDLE_MS.with(|ms| *ms) as i32 {
        return;
    }
    if overview::is_open() || search::is_open() || active_controller().is_some_and(|c| plays_audio(&c)) {
        // Смотрят видео или слушают музыку: это тоже использование.
        USED.set(now);
        return;
    }
    start_scene();
}

unsafe fn start_scene() {
    let Some(app) = app() else { return };
    let mut r = RECT::default();
    let _ = GetClientRect(app.host, &mut r);
    // Пока страница грузится, окно скрыто и видно прежнее содержимое.
    let Ok(window) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("HanamyWebHost"),
        None,
        WS_CHILD | WS_CLIPCHILDREN,
        0,
        0,
        r.right,
        r.bottom,
        Some(app.host),
        None,
        Some(app.inst),
        None,
    ) else {
        return;
    };
    SCENE.set(Some(Scene { window, controller: None, ready: false }));
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, controller| {
        unsafe {
            let Some(c) = controller else {
                wake();
                return Ok(());
            };
            // Заставку могли снять, пока движок запускался.
            let current = SCENE.with_borrow_mut(|s| match s {
                Some(s) if s.window == window => {
                    s.controller = Some(c.clone());
                    true
                }
                _ => false,
            });
            if !current {
                let _ = c.Close();
            } else if setup_scene(window, &c, r).is_err() {
                wake();
            }
        }
        Ok(())
    }));
    if app.env.CreateCoreWebView2Controller(window, &handler).is_err() {
        wake();
    }
}

/// Открывает страницам программы папку scene под адресом https://scene.example.
unsafe fn map_scene(view: &ICoreWebView2) -> windows::core::Result<()> {
    let folder = std::env::current_exe().unwrap_or_default().with_file_name("scene");
    view.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
        w!("scene.example"),
        &HSTRING::from(folder.as_os_str()),
        COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
    )
}

/// Папка со своими фонами.
unsafe fn map_backs(view: &ICoreWebView2) -> windows::core::Result<()> {
    let _ = std::fs::create_dir_all(backs::dir());
    view.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
        w!("backs.example"),
        &HSTRING::from(backs::dir().as_os_str()),
        COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
    )
}

unsafe fn setup_scene(window: HWND, c: &ICoreWebView2Controller, r: RECT) -> AnyResult<()> {
    c.SetBounds(r)?;
    // Иначе перед картинкой мелькнёт белый лист.
    c.cast::<ICoreWebView2Controller2>()?
        .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 16, G: 19, B: 26 })?;
    let view = c.CoreWebView2()?;
    map_scene(&view)?;
    let mut token = 0;
    view.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, args| unsafe {
            let mut ok = BOOL(0);
            if let Some(args) = args {
                args.IsSuccess(&mut ok)?;
            }
            if !ok.as_bool() {
                wake();
                return Ok(());
            }
            SCENE.with_borrow_mut(|s| {
                if let Some(s) = s.as_mut().filter(|s| s.window == window) {
                    s.ready = true;
                }
            });
            update_visibility();
            Ok(())
        })),
        &mut token,
    )?;
    map_backs(&view)?;
    // Настройки идут в адресе, чтобы нужная картинка стояла с первого кадра.
    let config: String = shell::config_json().bytes().map(|b| format!("%{b:02X}")).collect();
    view.Navigate(&HSTRING::from(format!("https://scene.example/index.html#{config}")))?;
    Ok(())
}

/// Убирает заставку и возвращает страницу.
unsafe fn wake() {
    USED.set(GetTickCount());
    let Some(scene) = SCENE.take() else { return };
    // Сначала показываем вкладку под заставкой, чтобы не мелькнули обои.
    update_visibility();
    if let Some(c) = scene.controller {
        let _ = c.Close();
    }
    let _ = DestroyWindow(scene.window);
}

// ---------------------------------------------------------------- обзор вкладок

fn items() -> Vec<Item> {
    TABS.with_borrow(|t| {
        t.iter()
            .map(|t| Item { id: t.id, title: t.title.clone(), icon: t.icon.clone(), thumb: t.thumb.clone() })
            .collect()
    })
}

/// Ctrl+Tab открывает обзор, повторное нажатие двигает выделение.
unsafe fn open_overview(step: isize) {
    if overview::is_open() {
        return overview::step(step);
    }
    let count = TABS.with_borrow(|t| t.len());
    let at = TABS.with_borrow(|t| t.iter().position(|t| t.id == ACTIVE.get())).unwrap_or(0);
    let selected = if count == 0 { 0 } else { (at as isize + step).rem_euclid(count as isize) as usize };
    overview::show(items(), selected);
    capture(ACTIVE.get());
}

fn on_overview(action: Action) {
    unsafe {
        match action {
            Action::Open(id) => {
                activate(id);
                focus_page();
            }
            Action::Close(id) => {
                close_tab(id);
                overview::update(items());
            }
            Action::New => open_search(false),
            Action::Cancel => focus_page(),
        }
    }
}

/// Рисуется только активная вкладка и только когда рабочий стол не закрыт
/// развёрнутым окном. Без вкладок видны обычные обои.
unsafe fn update_visibility() {
    let Some(app) = app() else { return };
    let scene = SCENE.with_borrow(|s| s.clone()).filter(|s| s.ready);
    SCENE_ON.set(scene.is_some());
    let active = ACTIVE.get();
    let page_shown = !COVERED.get() && scene.is_none();
    let (empty, changed) = TABS.with_borrow(|t| {
        let changed: Vec<_> = t
            .iter()
            .filter(|t| t.shown != Some(t.id == active && page_shown))
            .map(|t| (t.id, t.window, t.controller.clone()))
            .collect();
        (t.is_empty(), changed)
    });
    if let Some(s) = &scene {
        let _ = SetWindowPos(s.window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        if let Some(c) = &s.controller {
            let _ = c.SetIsVisible(!COVERED.get());
        }
    }
    for (id, window, controller) in changed {
        let show = id == active && page_shown;
        let _ = ShowWindow(window, if id == active { SW_SHOWNA } else { SW_HIDE });
        let Some(c) = controller else { continue };
        let _ = c.SetIsVisible(show);
        let level = if show { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
        if let Ok(v) = c.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
            let _ = v.SetMemoryUsageTargetLevel(level);
        }
        // Если на скрытой вкладке играет звук, вернёмся к ней в следующий раз.
        let done = show || suspend(&c);
        TABS.with_borrow_mut(|t| {
            if let Some(t) = t.iter_mut().find(|t| t.id == id) {
                t.shown = done.then_some(show);
            }
        });
    }
    let _ = ShowWindow(app.host, if empty && scene.is_none() { SW_HIDE } else { SW_SHOWNA });
    clip_host();
}

/// Усыпляет скрытую страницу, если на ней не играет звук. Просыпается она сама при показе.
unsafe fn suspend(c: &ICoreWebView2Controller) -> bool {
    if plays_audio(c) {
        return false;
    }
    if let Ok(v) = c.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_3>()) {
        let _ = v.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
    }
    true
}

unsafe fn plays_audio(c: &ICoreWebView2Controller) -> bool {
    let mut audio = BOOL(0);
    if let Ok(v) = c.CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_8>()) {
        let _ = v.IsDocumentPlayingAudio(&mut audio);
    }
    audio.as_bool()
}

/// Делает активным рабочий стол и переводит клавиатуру на страницу, если она открыта.
unsafe fn focus_page() {
    let Some(app) = app() else { return };
    if !app.desk.is_foreground() {
        let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let attached = other != 0 && other != me && AttachThreadInput(me, other, true).as_bool();
        let _ = SetForegroundWindow(app.desk.top);
        if attached {
            let _ = AttachThreadInput(me, other, false);
        }
    }
    if let Some(c) = active_controller() {
        let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
}

// ---------------------------------------------------------------- мышь

/// Windows ждёт ответа хука на каждое движение мыши. В своём потоке он отвечает сразу,
/// и курсор не тормозит, чем бы ни был занят главный поток.
unsafe fn mouse_thread() {
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    let inst = app().map(|a| a.inst);
    let _keys = shell::watch_win_key();
    let Ok(_hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), inst, 0) else { return };
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
}

/// Ярлыки лежат поверх страницы и забирают мышь. Всё, что попало мимо них, передаём странице.
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && ACTIVE.get() != 0 && !COVERED.get() {
        let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if forward_mouse(wp.0 as u32, info) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// true: событие ушло странице, рабочему столу его отдавать не надо.
/// Хук обязан отвечать быстро, поэтому здесь только решение, а работа идёт через очередь сообщений.
unsafe fn forward_mouse(msg: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let Some(app) = app() else { return false };
    let held = HELD.get();
    let inside = held != 0 || app.desk.owns_point(info.pt);
    if scene_shown() {
        // Заставку убирает клик мимо ярлыков или колесо. Правая кнопка и ярлыки работают как обычно.
        let wakes = match msg {
            WM_LBUTTONDOWN => inside && !app.icons.on_icon(info.pt),
            WM_MOUSEWHEEL => inside,
            _ => false,
        };
        if wakes {
            let _ = PostMessageW(Some(app.main), WM_WAKE, WPARAM(0), LPARAM(0));
        }
        return wakes;
    }
    if inside {
        USED.set(info.time);
    }
    match msg {
        WM_MOUSEMOVE => {
            if inside || OVER.get() {
                OVER.set(inside);
                // Точка вне страницы снимает с неё подсветку наведения.
                let pt = if inside { info.pt } else { POINT { x: -32000, y: -32000 } };
                if MOVED.replace(Some(pt)).is_none() {
                    let _ = PostMessageW(Some(app.main), WM_MOVED, WPARAM(0), LPARAM(0));
                }
            }
            // Движение не глотаем, иначе курсор замрёт.
            false
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL if inside => {
            let delta = (info.mouseData >> 16) as i16 as i32;
            let vertical = msg == WM_MOUSEWHEEL;
            let (x, y, _) = WHEEL.update(|(x, y, _)| if vertical { (x, y - delta, info.pt) } else { (x + delta, y, info.pt) });
            if (x, y) == (0, 0) {
                let _ = PostMessageW(Some(app.main), WM_SCROLL, WPARAM(0), LPARAM(0));
            }
            true
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN if inside => {
            // Shift + правая кнопка: обычное меню рабочего стола.
            let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
            if (msg == WM_RBUTTONDOWN && shift) || app.icons.on_icon(info.pt) {
                return false;
            }
            let button = button_bit(msg);
            HELD.set(held | button);
            post_button(app, button, true, info.pt);
            true
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            // Отпускание отдаём туда же, где было нажатие.
            let button = button_bit(msg);
            if held & button == 0 {
                return false;
            }
            HELD.set(held & !button);
            post_button(app, button, false, info.pt);
            true
        }
        _ => false,
    }
}

fn button_bit(msg: u32) -> u32 {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
        WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
        _ => 4,
    }
}

unsafe fn post_button(app: &App, button: u32, down: bool, p: POINT) {
    let point = (p.y as u16 as u32) << 16 | p.x as u16 as u32;
    let what = button as usize | (down as usize) << 8;
    let _ = PostMessageW(Some(app.main), WM_BUTTON, WPARAM(what), LPARAM(point as isize));
}

unsafe fn on_button(wp: usize, lp: isize) {
    let (button, down) = ((wp & 0xFF) as u32, wp >> 8 != 0);
    let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
    let (last, time, at, mut count) = LAST_CLICK.get();
    // Отложенное движение старше нажатия, порядок событий важнее.
    MOVED.set(None);
    if down {
        let now = GetMessageTime() as u32;
        let near = (pt.x - at.x).abs() <= 4 && (pt.y - at.y).abs() <= 4;
        let again = last == button && near && now.wrapping_sub(time) <= GetDoubleClickTime();
        count = if again { count + 1 } else { 1 };
        LAST_CLICK.set((button, now, pt, count));
        focus_page();
    }
    let name = ["left", "right", "middle"][button.trailing_zeros().min(2) as usize];
    let kind = if down { "mousePressed" } else { "mouseReleased" };
    send_mouse(kind, pt, &format!(r#","button":"{name}","clickCount":{count}"#));
}

unsafe fn on_move() {
    if let Some(app) = app() {
        let _ = KillTimer(Some(app.main), TIMER_MOVE);
    }
    let Some(pt) = MOVED.replace(None) else { return };
    let held = HELD.get();
    let button = match held {
        0 => "none",
        b if b & 1 != 0 => "left",
        b if b & 2 != 0 => "right",
        _ => "middle",
    };
    send_mouse("mouseMoved", pt, &format!(r#","button":"{button}""#));
}

/// Ctrl + колесо меняет масштаб, Shift + колесо листает вбок.
unsafe fn scroll_page() {
    let (mut x, mut y, pt) = WHEEL.replace((0, 0, POINT::default()));
    if GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 {
        if let Some(c) = active_controller() {
            let mut zoom = 1.0;
            let _ = c.ZoomFactor(&mut zoom);
            let _ = c.SetZoomFactor((zoom * 1.1f64.powf(-y as f64 / 120.0)).clamp(0.25, 5.0));
        }
        return;
    }
    if GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 && x == 0 {
        (x, y) = (y, 0);
    }
    let px = |v: i32| v as f64 * 100.0 / 120.0;
    send_mouse("mouseWheel", pt, &format!(r#","deltaX":{},"deltaY":{}"#, px(x), px(y)));
}

/// Отдаёт событие движку напрямую. Пересылка оконных сообщений не годится:
/// курсор формально над ярлыками, и Chromium сбрасывает наведение и колесо.
unsafe fn send_mouse(kind: &str, mut p: POINT, extra: &str) {
    let (Some(app), Some(c)) = (app(), active_controller()) else { return };
    let Ok(view) = c.CoreWebView2() else { return };
    let (mut zoom, mut scale) = (1.0, 1.0);
    let _ = c.ZoomFactor(&mut zoom);
    if let Ok(c3) = c.cast::<ICoreWebView2Controller3>() {
        let _ = c3.RasterizationScale(&mut scale);
    }
    let _ = ScreenToClient(app.host, &mut p);
    let page = desktop::page_area();
    (p.x, p.y) = (p.x - page.left, p.y - page.top);
    let css = |v: i32| v as f64 / (scale * zoom);
    let key = |k: VIRTUAL_KEY, bit: u32| if GetAsyncKeyState(k.0 as i32) < 0 { bit } else { 0 };
    let modifiers = key(VK_MENU, 1) | key(VK_CONTROL, 2) | key(VK_SHIFT, 8);
    let args = format!(
        r#"{{"type":"{kind}","x":{},"y":{},"modifiers":{modifiers},"buttons":{}{extra}}}"#,
        css(p.x),
        css(p.y),
        HELD.get()
    );
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    let _ = view.CallDevToolsProtocolMethod(w!("Input.dispatchMouseEvent"), &HSTRING::from(args), &done);
}

// ---------------------------------------------------------------- состояние

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    refresh_state();
    shell::on_foreground();
}

/// Горячие клавиши заняты, только пока активен рабочий стол:
/// в других программах Ctrl+T работает как обычно.
unsafe fn refresh_state() {
    let Some(app) = app() else { return };
    let front = GetForegroundWindow();
    // Свёрнутое окно иногда остаётся активным, хотя виден уже рабочий стол.
    let on_desktop = app.desk.is_foreground() || IsIconic(front).as_bool();
    if on_desktop != HOTKEYS.get() {
        HOTKEYS.set(on_desktop);
        for (id, mods, key) in [
            (HK_NEW, MOD_CONTROL, VK_T),
            (HK_CLOSE, MOD_CONTROL, VK_W),
            (HK_EDIT, MOD_CONTROL, VK_L),
            (HK_NEXT, MOD_CONTROL, VK_TAB),
            (HK_PREV, MOD_CONTROL | MOD_SHIFT, VK_TAB),
        ] {
            if on_desktop {
                let _ = RegisterHotKey(Some(app.main), id, mods | MOD_NOREPEAT, key.0 as u32);
            } else {
                let _ = UnregisterHotKey(Some(app.main), id);
            }
        }
    }
    let covered = !on_desktop && is_maximized(front);
    if covered != COVERED.get() {
        COVERED.set(covered);
        HELD.set(0);
        update_visibility();
    }
    check_idle(on_desktop);
}

/// Окно закрывает основной монитор целиком?
unsafe fn is_maximized(h: HWND) -> bool {
    if h.is_invalid() || !IsWindowVisible(h).as_bool() {
        return false;
    }
    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    if mon != MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) {
        return false;
    }
    if IsZoomed(h).as_bool() {
        return true;
    }
    // Полноэкранные игры и видео.
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    let _ = GetMonitorInfoW(mon, &mut mi);
    let _ = GetWindowRect(h, &mut r);
    let m = mi.rcMonitor;
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    ex & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0) == 0
        && r.left <= m.left
        && r.top <= m.top
        && r.right >= m.right
        && r.bottom >= m.bottom
}

/// Полосу под панелью рисует сцена. Когда её нет или она спит под развёрнутым окном,
/// полоса вырезается из окна, и там видны обои с той же картинкой.
unsafe fn clip_host() {
    let Some(app) = app() else { return };
    let whole = scene_shown() && !COVERED.get();
    let want = (!whole).then(|| unsafe { desktop::page_area() });
    if CLIP.replace(Some(want)) == Some(want) {
        return;
    }
    let region = want.map(|r| CreateRectRgn(r.left, r.top, r.right, r.bottom));
    SetWindowRgn(app.host, region, true);
}

/// Настройки сменились: сцена перерисуется сразу, обои Windows получат ту же картинку.
pub unsafe fn scene_changed(config: &str, picture: bool) {
    if let Some(v) = SCENE.with_borrow(|s| s.as_ref().and_then(|s| s.controller.clone())).and_then(|c| c.CoreWebView2().ok()) {
        let _ = v.PostWebMessageAsJson(&HSTRING::from(config));
    }
    if picture {
        system::refresh_wallpaper();
    }
}

unsafe fn relayout() {
    let Some(app) = app() else { return };
    app.desk.place(app.host);
    let mut r = RECT::default();
    let _ = GetClientRect(app.host, &mut r);
    let page = desktop::page_area();
    let mut all: Vec<_> = TABS.with_borrow(|t| t.iter().map(|t| (t.window, t.controller.clone(), page)).collect());
    // Сцена занимает весь экран и видна под панелью, страницы под неё не заходят.
    all.extend(SCENE.with_borrow(|s| s.as_ref().map(|s| (s.window, s.controller.clone(), r))));
    for (window, controller, r) in all {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let _ = SetWindowPos(window, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        if let Some(c) = controller {
            let _ = c.SetBounds(RECT { left: 0, top: 0, right: w, bottom: h });
        }
    }
    clip_host();
}

/// Explorer перезапустился и унёс наши окна с собой: стартуем заново с теми же вкладками.
unsafe fn restart() {
    let Some(app) = app() else { return };
    let urls: Vec<String> = TABS.with_borrow(|t| t.iter().map(|t| t.url.clone()).collect());
    tray(NIM_DELETE);
    let _ = CloseHandle(app.mutex);
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(urls).spawn();
    }
    std::process::exit(0);
}

// ---------------------------------------------------------------- трей и сообщения

unsafe fn hide_taskbar_button(main: HWND) {
    if let Ok(bar) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
        let _ = bar.HrInit();
        let _ = bar.DeleteTab(main);
    }
}

unsafe fn tray(action: NOTIFY_ICON_MESSAGE) {
    let Some(app) = app() else { return };
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: app.main,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: LoadIconW(Some(app.inst), PCWSTR(1 as _)).unwrap_or_default(),
        ..Default::default()
    };
    let mut tip = [0u16; 128];
    for (to, from) in tip.iter_mut().zip("Hanamy Web: Ctrl+T на рабочем столе".encode_utf16()) {
        *to = from;
    }
    d.szTip = tip;
    let _ = Shell_NotifyIconW(action, &d);
}

unsafe fn quit() {
    settings::close();
    let ids: Vec<u32> = TABS.with_borrow(|t| t.iter().map(|t| t.id).collect());
    for id in ids {
        close_tab(id);
    }
    wake();
    PostQuitMessage(0);
}

unsafe fn tray_menu(main: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Новая вкладка"));
    let check = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
    let (autostart, wallpaper) = (system::autostart(), system::wallpaper());
    let _ = AppendMenuW(menu, MF_STRING, MENU_TASKBAR, w!("Оформление"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, check(autostart), MENU_AUTOSTART, w!("Запускать вместе с Windows"));
    let _ = AppendMenuW(menu, check(wallpaper), MENU_WALLPAPER, w!("Фон Hanamy вместо обоев Windows"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Выход"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(main);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, main, None);
    let _ = DestroyMenu(menu);
    match picked.0 as usize {
        MENU_OPEN => open_search(false),
        MENU_TASKBAR => {
            if let Some(app) = app() {
                settings::open(app.inst, &app.env);
            }
        }
        MENU_AUTOSTART => system::set_autostart(!autostart),
        MENU_WALLPAPER => system::set_wallpaper(!wallpaper),
        MENU_EXIT => quit(),
        _ => {}
    }
}

unsafe fn open_search(edit: bool) {
    // Новая вкладка скроет текущую, снимок для обзора делаем заранее.
    capture(ACTIVE.get());
    let current = TABS.with_borrow(|t| t.iter().find(|t| t.id == ACTIVE.get()).map(|t| t.url.clone()));
    let text = if edit { current } else { None };
    EDITING.set(text.is_some());
    search::show(text.as_deref().unwrap_or(""));
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => match wp.0 as i32 {
            HK_NEW => open_search(false),
            HK_EDIT => open_search(true),
            HK_CLOSE => close_tab(ACTIVE.get()),
            HK_NEXT => open_overview(1),
            HK_PREV => open_overview(-1),
            _ => {}
        },
        WM_TIMER if wp.0 == TIMER_MOVE => on_move(),
        WM_TIMER if wp.0 == TIMER_PANEL => {
            let _ = KillTimer(Some(h), TIMER_PANEL);
            shell::recover();
        }
        WM_TIMER => refresh_state(),
        WM_BUTTON => on_button(wp.0, lp.0),
        // Движения копятся до тика таймера: странице хватает 60 в секунду.
        WM_MOVED => {
            SetTimer(Some(h), TIMER_MOVE, USER_TIMER_MINIMUM, None);
        }
        WM_WAKE => {
            wake();
            focus_page();
        }
        WM_CLOSE => quit(),
        WM_DISPLAYCHANGE => relayout(),
        // Панель задач показали, спрятали или перенесли.
        WM_SETTINGCHANGE if wp.0 as u32 == SPI_SETWORKAREA.0 => relayout(),
        WM_TRAY if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) => tray_menu(h),
        WM_SCROLL => scroll_page(),
        m if app().is_some_and(|a| a.taskbar_created == m) => restart(),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe extern "system" fn plain_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, wp, lp)
}
