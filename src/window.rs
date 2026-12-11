//! The desktop window: a native window that hosts the web UI in WebView2 (part of Windows 10/11),
//! so BoothManager runs as a normal app instead of a console plus a browser tab.

use crate::state::AppRef;
use std::path::{Component, Path, PathBuf};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Icon, Theme, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

enum UserEvent {
    Focus,
    Title(String),
}

static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();
/// The app window's HWND (0 = no window), so dialogs opened from server threads can be owned by it.
static HWND: AtomicIsize = AtomicIsize::new(0);
static PICKING: AtomicBool = AtomicBool::new(false);

/// The app window's HWND, or 0 in browser/headless mode. Used as the owner of system dialogs.
pub fn hwnd() -> isize {
    HWND.load(Ordering::SeqCst)
}

/// Shows the Windows folder picker, owned by the app window when there is one (it then stays on top
/// and the window is disabled meanwhile). Blocks until the user picks a folder or cancels.
/// `Err` when a picker is already open.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, &'static str> {
    if PICKING.swap(true, Ordering::SeqCst) {
        return Err("A folder dialog is already open.");
    }
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    let hwnd = HWND.load(Ordering::SeqCst);
    if hwnd != 0 {
        dlg = dlg.set_parent(&Owner(hwnd));
    }
    let picked = dlg.pick_folder();
    PICKING.store(false, Ordering::SeqCst);
    Ok(picked)
}

struct Owner(isize);

impl HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
        // SAFETY: the app window lives until the process exits.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}

impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

/// Brings the window to the front (a second launch asks the running instance to do this).
/// Returns false when this instance has no window (headless or browser mode).
pub fn focus() -> bool {
    PROXY.get().is_some_and(|p| p.lock().unwrap().send_event(UserEvent::Focus).is_ok())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Geometry {
    width: f64,
    height: f64,
    maximized: bool,
}

fn app_icon() -> Option<Icon> {
    let img = image::load_from_memory(include_bytes!("../res/icon.png")).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// Runs the window on the main thread until it is closed, then exits the process.
/// `rt` is the runtime the server runs on; it is kept alive for the lifetime of the window.
pub fn run(rt: tokio::runtime::Runtime, app: AppRef, url: String) -> ! {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let _ = PROXY.set(Mutex::new(event_loop.create_proxy()));

    let geo_path = app.paths.data.join("window.json");
    let geo: Option<Geometry> = std::fs::read(&geo_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let (w, h) = geo.as_ref().map(|g| (g.width.max(720.0), g.height.max(500.0))).unwrap_or((1360.0, 880.0));
    let window = match WindowBuilder::new()
        .with_title("BoothManager")
        .with_inner_size(LogicalSize::new(w, h))
        .with_min_inner_size(LogicalSize::new(720.0, 500.0))
        .with_maximized(geo.as_ref().is_some_and(|g| g.maximized))
        .with_window_icon(app_icon())
        .with_theme(Some(Theme::Dark))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => fallback_to_browser(&url, &format!("Could not open a window: {e}")),
    };
    HWND.store(window.hwnd(), Ordering::SeqCst);

    // Keep WebView2's profile inside the portable folder instead of next to the exe.
    let mut ctx = WebContext::new(Some(app.paths.data.join("webview")));
    let origin = url.trim_end_matches('/').to_string();
    let assets = app.paths.assets.clone();
    let nav_origin = origin.clone();
    let title_proxy = event_loop.create_proxy();
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(&url)
        .with_background_color((0x0b, 0x0b, 0x0d, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(move |u| {
            if is_local(&u, &nav_origin) {
                return true;
            }
            open_external(&u);
            false
        })
        .with_new_window_req_handler(move |u, _| {
            // Links with target=_blank: local files open in their default app, web pages in the browser.
            match media_path(&u, &origin, &assets) {
                Some(p) => {
                    let _ = open::that_detached(p);
                }
                None if is_local(&u, &origin) => {}
                None => open_external(&u),
            }
            NewWindowResponse::Deny
        })
        .with_document_title_changed_handler(move |t| {
            let _ = title_proxy.send_event(UserEvent::Title(t));
        })
        .build(&window);
    let webview = match webview {
        Ok(v) => v,
        Err(e) => {
            window.set_visible(false);
            fallback_to_browser(&url, &format!("WebView2 could not start: {e}"))
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _ = (&rt, &webview, &ctx);
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if busy(&app) && !confirm(window.hwnd(), "Downloads or a sync are still running.\n\nQuit BoothManager anyway? Unfinished downloads continue where they stopped next time.") {
                    return;
                }
                let size = window.inner_size().to_logical::<f64>(window.scale_factor());
                let geo = Geometry { width: size.width, height: size.height, maximized: window.is_maximized() };
                if let Ok(b) = serde_json::to_vec(&geo) {
                    let _ = std::fs::write(&geo_path, b);
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Focus) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Title(t)) => {
                let t = t.trim();
                window.set_title(if t.is_empty() || t == "BoothManager" { "BoothManager" } else { t });
            }
            _ => {}
        }
    })
}

fn busy(app: &AppRef) -> bool {
    app.downloads.is_active_or_queued() || app.sync.lock().unwrap().running
}

fn is_local(u: &str, origin: &str) -> bool {
    u == origin || u.starts_with(&format!("{origin}/")) || u.starts_with("about:") || u.starts_with("data:")
}

fn open_external(u: &str) {
    if u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:") {
        let _ = open::that_detached(u);
    }
}

/// Maps `<origin>/media/<path>` to the file under Assets, refusing anything that escapes it.
fn media_path(u: &str, origin: &str, assets: &Path) -> Option<PathBuf> {
    let rest = u.strip_prefix(&format!("{origin}/media/"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let decoded = percent_encoding::percent_decode_str(rest).decode_utf8().ok()?;
    let rel = Path::new(decoded.as_ref());
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let p = assets.join(rel);
    p.exists().then_some(p)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn confirm(hwnd: isize, text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_YESNO};
    let (t, c) = (wide(text), wide("BoothManager"));
    unsafe { MessageBoxW(hwnd as _, t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONWARNING) == IDYES }
}

/// Shows an error (there is no console in the windowed app).
pub fn error_box(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let (t, c) = (wide(text), wide("BoothManager"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

/// Without WebView2 the UI still works in the browser; the process keeps serving it until
/// the user quits from Settings → About.
fn fallback_to_browser(url: &str, why: &str) -> ! {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
    let msg = format!("{why}\n\nBoothManager will open in your web browser instead. Use Settings → About → Quit to close it.");
    let (t, c) = (wide(&msg), wide("BoothManager"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION);
    }
    let _ = open::that_detached(url);
    loop {
        std::thread::park();
    }
}
