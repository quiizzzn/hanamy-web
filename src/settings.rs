//! Окно «Оформление»: страница scene/settings.html, команды строками с табуляцией, ответы в JSON.

use crate::{apps, shell, system};
use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Open {
    window: HWND,
    controller: Option<ICoreWebView2Controller>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn controller() -> Option<ICoreWebView2Controller> {
    OPEN.with_borrow(|o| o.as_ref().and_then(|o| o.controller.clone()))
}

pub unsafe fn open(inst: HINSTANCE, env: &ICoreWebView2Environment) {
    if let Some(h) = OPEN.with_borrow(|o| o.as_ref().map(|o| o.window)) {
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = SetForegroundWindow(h);
        return;
    }
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: w!("HanamyWebSettings"),
        hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    });
    let dpi = GetDpiForSystem() as i32;
    let area = crate::desktop::work_area();
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    let (width, height) = ((1000 * dpi / 96).min(aw - 40), (860 * dpi / 96).min(ah - 40));
    let Ok(window) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("HanamyWebSettings"),
        w!("Hanamy Web: оформление"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        area.left + (aw - width) / 2,
        area.top + (ah - height) / 2,
        width,
        height,
        None,
        None,
        Some(inst),
        None,
    ) else {
        return;
    };
    let dark = windows::core::BOOL(1);
    let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
    let caption = COLORREF(0x0033_1A1D);
    let _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, &caption as *const _ as *const _, 4);
    OPEN.set(Some(Open { window, controller: None }));
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, controller| {
        unsafe {
            let current = OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.window == window));
            match controller {
                Some(c) if current => {
                    OPEN.with_borrow_mut(|o| {
                        if let Some(o) = o {
                            o.controller = Some(c.clone());
                        }
                    });
                    if setup(window, &c).is_err() {
                        let _ = DestroyWindow(window);
                    }
                }
                Some(c) => {
                    let _ = c.Close();
                }
                None => {
                    let _ = DestroyWindow(window);
                }
            }
        }
        Ok(())
    }));
    if env.CreateCoreWebView2Controller(window, &handler).is_err() {
        let _ = DestroyWindow(window);
    }
}

unsafe fn setup(window: HWND, c: &ICoreWebView2Controller) -> windows::core::Result<()> {
    let mut r = RECT::default();
    GetClientRect(window, &mut r)?;
    c.SetBounds(r)?;
    c.cast::<ICoreWebView2Controller2>()?
        .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0x1D, G: 0x1A, B: 0x33 })?;
    let view = c.CoreWebView2()?;
    let s = view.Settings()?;
    s.SetAreDefaultContextMenusEnabled(false)?;
    s.SetIsStatusBarEnabled(false)?;
    crate::map_scene(&view)?;
    shell::map_icons(&view)?;
    crate::map_backs(&view)?;
    let mut token = 0;
    view.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(|_, args| unsafe {
            if let Some(args) = args {
                let mut text = PWSTR::null();
                args.TryGetWebMessageAsString(&mut text)?;
                on_message(&take_pwstr(text));
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, _| unsafe {
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetForegroundWindow(window);
            if let Some(c) = controller() {
                let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
            Ok(())
        })),
        &mut token,
    )?;
    view.Navigate(w!("https://scene.example/settings.html"))
}

unsafe fn on_message(text: &str) {
    let mut f = text.splitn(3, '\t');
    match (f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or("")) {
        ("ready", ..) => send_state(),
        ("save", place, json) => shell::save(place, json),
        ("reset", ..) => {
            system::reset_taskbar();
            send_state();
        }
        ("win", option, value) => {
            if let Ok(v) = value.parse() {
                system::set_taskbar(option, v);
            }
        }
        ("addback", data, _) => {
            let added = crate::backs::add(data).unwrap_or_default();
            send(&format!("{{\"backs\":{},\"added\":{}}}", crate::backs::list(), apps::js(&added)));
        }
        ("delback", name, _) => {
            crate::backs::remove(name);
            send(&format!("{{\"backs\":{}}}", crate::backs::list()));
        }
        ("load", ..) => {
            if let Some(app) = crate::app() {
                crate::load::measure(&app.env, |json| unsafe { send(json) });
            }
        }
        ("pick", ..) => {
            // Диалог нельзя открывать прямо из обработчика события WebView2.
            if let Some(h) = OPEN.with_borrow(|o| o.as_ref().map(|o| o.window)) {
                let _ = PostMessageW(Some(h), WM_APP, WPARAM(0), LPARAM(0));
            }
        }
        _ => {}
    }
}

unsafe fn send(json: &str) {
    if let Some(view) = controller().and_then(|c| c.CoreWebView2().ok()) {
        let _ = view.PostWebMessageAsJson(&HSTRING::from(json));
    }
}

unsafe fn send_state() {
    send(&format!("{{\"cfg\":{},\"w\":{},\"backs\":{}}}", shell::config_json(), system::taskbar_json(), crate::backs::list()));
}

/// Диалог выбора картинки.
pub unsafe fn pick_image(owner: Option<HWND>) -> Option<String> {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Картинки"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.ico") }]).ok()?;
    d.Show(owner).ok()?;
    Some(take_pwstr(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?))
}

/// Своя картинка для фона панели. Новое имя файла, чтобы страницы не показали старую.
unsafe fn pick_background(owner: HWND) {
    let Some(from) = pick_image(Some(owner)) else { return };
    let name = format!("back-{}.png", windows::Win32::System::SystemInformation::GetTickCount64());
    if apps::import_image(&from, &apps::icon_dir().join(&name)) {
        send(&format!("{{\"image\":{}}}", apps::js(&name)));
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP => {
            pick_background(h);
        }
        WM_SIZE => {
            if let Some(c) = controller() {
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let _ = c.SetBounds(r);
                let _ = c.SetIsVisible(wp.0 as u32 != SIZE_MINIMIZED);
            }
        }
        WM_SETFOCUS => {
            if let Some(c) = controller() {
                let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
        WM_DESTROY => {
            if let Some(c) = OPEN.take().and_then(|o| o.controller) {
                let _ = c.Close();
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

pub unsafe fn close() {
    if let Some(h) = OPEN.with_borrow(|o| o.as_ref().map(|o| o.window)) {
        let _ = DestroyWindow(h);
    }
}
