//! The desktop window: a native window that hosts the web UI in WebView2 (part of Windows 10/11),
//! so BoothManager runs as a normal app instead of a console plus a browser tab.

use crate::state::AppRef;
use std::path::{Component, Path, PathBuf};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Icon, Theme, Window, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

enum UserEvent {
    Ready,
    Focus,
    Title(String),
    FetchPage {
        id: u64,
        url: String,
        title: String,
        tx: tokio::sync::oneshot::Sender<Result<(String, String), String>>,
    },
    FetchResult {
        id: u64,
        result: Result<(String, String), String>,
    },
    CloseFetch(u64),
}

struct ActiveFetch {
    id: u64,
    // Drop the WebView before its parent HWND.
    _webview: WebView,
    window: Window,
    tx: Option<tokio::sync::oneshot::Sender<Result<(String, String), String>>>,
}

static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();
/// True only once the desktop window & WebView2 have started and are running an event loop.
static ALIVE: AtomicBool = AtomicBool::new(false);
/// The app window's HWND (0 = no window), so dialogs opened from server threads can be owned by it.
static HWND: AtomicIsize = AtomicIsize::new(0);
static PICKING: AtomicBool = AtomicBool::new(false);
static FETCH_SEQ: AtomicU64 = AtomicU64::new(1);

/// True when the native WebView2 window is running (false in `--browser` / `--headless` mode or after fallback).
pub fn has_window() -> bool {
    ALIVE.load(Ordering::SeqCst) && PROXY.get().is_some()
}

const FETCH_INIT_JS: &str = r#"(function(){
  if (window.top !== window.self) return;
  if (!/^https?:$/i.test(location.protocol)) return;
  let sent = false;
  function isChallenge() {
    const t = (document.title || '').trim().toLowerCase();
    if (t === 'just a moment...' || t.includes('attention required') || t.includes('checking your browser')) return true;
    if (document.querySelector('#challenge-running, #challenge-stage, #challenge-form, #cf-please-wait, #turnstile-wrapper, iframe[src*="challenges.cloudflare.com"]')) return true;
    return false;
  }
  function send() {
    if (sent || isChallenge()) return;
    if (!document.documentElement || !document.body) return;
    if (document.body.innerText.trim().length < 10 && !document.querySelector('meta[property="og:title"], script[type="application/ld+json"]')) return;
    sent = true;
    try {
      window.ipc.postMessage(JSON.stringify({ url: location.href, html: document.documentElement.outerHTML }));
    } catch (_) { sent = false; }
  }
  function schedule() {
    if (sent || isChallenge()) return;
    setTimeout(send, 450);
  }
  if (document.readyState === 'complete') schedule();
  else {
    window.addEventListener('load', schedule, { once: true });
    document.addEventListener('DOMContentLoaded', () => setTimeout(send, 900), { once: true });
  }
})();"#;

/// Opens a visible WebView2 window for `url` so the user can pass browser verification if prompted,
/// then returns `(final_url, html)` once the product page finishes loading.
pub async fn fetch_page(url: &str, store_name: &str) -> Result<(String, String), String> {
    if !ALIVE.load(Ordering::SeqCst) {
        return Err("No desktop window is running.".to_string());
    }
    let proxy = PROXY.get().ok_or_else(|| "No desktop window is running.".to_string())?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = FETCH_SEQ.fetch_add(1, Ordering::SeqCst);
    let title = format!("{store_name} — BoothManager (complete verification if prompted)");
    proxy
        .lock()
        .unwrap()
        .send_event(UserEvent::FetchPage { id, url: url.to_string(), title, tx })
        .map_err(|_| "Desktop window is closed.".to_string())?;
    match tokio::time::timeout(std::time::Duration::from_secs(180), rx).await {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err("Cancelled.".to_string()),
        Err(_) => {
            let _ = proxy.lock().unwrap().send_event(UserEvent::CloseFetch(id));
            Err("Timed out waiting for the page to load.".to_string())
        }
    }
}

/// Shows the Windows folder picker, owned by the app window when there is one (it then stays on top
/// and the window is disabled meanwhile). Blocks until the user picks a folder or cancels.
/// `Err` when a picker is already open.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, &'static str> {
    struct PickGuard;
    impl Drop for PickGuard {
        fn drop(&mut self) {
            PICKING.store(false, Ordering::SeqCst);
        }
    }
    if PICKING.swap(true, Ordering::SeqCst) {
        return Err("A folder dialog is already open.");
    }
    let _guard = PickGuard;
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    let hwnd = HWND.load(Ordering::SeqCst);
    if hwnd != 0 && ALIVE.load(Ordering::SeqCst) {
        dlg = dlg.set_parent(&Owner(hwnd));
    }
    Ok(dlg.pick_folder())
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
    ALIVE.load(Ordering::SeqCst) && PROXY.get().is_some_and(|p| p.lock().unwrap().send_event(UserEvent::Focus).is_ok())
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

const READY_INIT_JS: &str = r#"(function(){
  if (window.__bmReadySent) return;
  window.__bmReadySent = true;
  // Don't use requestAnimationFrame here: WebView2 throttles rAF while the host window is hidden.
  const fire = () => setTimeout(() => {
    try { window.ipc.postMessage('bm:ready'); } catch (_) {}
  }, 40);
  if (document.readyState === 'complete') fire();
  else window.addEventListener('load', fire, { once: true });
})();"#;

/// Replaces the Win32 window class's default white background brush with `#0b0b0d` so the client
/// area never flashes white before WebView2 paints, during resize, or during teardown.
fn set_dark_window_brush(hwnd: isize) {
    use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetClassLongPtrW, GCLP_HBRBACKGROUND};
    // COLORREF is 0x00BBGGRR: #0b0b0d -> R=0x0b, G=0x0b, B=0x0d.
    unsafe {
        let brush = CreateSolidBrush(0x000d0b0b);
        if !brush.is_null() {
            SetClassLongPtrW(hwnd as _, GCLP_HBRBACKGROUND, brush as _);
        }
    }
}

/// Runs the window on the main thread until it is closed, then exits the process.
/// `rt` is the runtime the server runs on; it is kept alive for the lifetime of the window.
pub fn run(rt: tokio::runtime::Runtime, app: AppRef, url: String) -> ! {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();

    let geo_path = app.paths.data.join("window.json");
    let geo: Option<Geometry> = std::fs::read(&geo_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let (w, h) = geo.as_ref().map(|g| (g.width.max(720.0), g.height.max(500.0))).unwrap_or((1360.0, 880.0));
    let start_maximized = geo.as_ref().is_some_and(|g| g.maximized);
    // Start hidden until WebView2 has painted its first dark frame, avoiding a white startup flash.
    let window = match WindowBuilder::new()
        .with_title("BoothManager")
        .with_inner_size(LogicalSize::new(w, h))
        .with_min_inner_size(LogicalSize::new(720.0, 500.0))
        .with_visible(false)
        .with_window_icon(app_icon())
        .with_theme(Some(Theme::Dark))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => fallback_to_browser(&url, &format!("Could not open a window: {e}")),
    };
    set_dark_window_brush(window.hwnd());

    // Keep WebView2's profile inside the portable folder instead of next to the exe
    // (or in %LOCALAPPDATA% when that folder is on a network drive, see `Paths::webview`).
    // External verification popups use a separate context so third-party cookies/storage stay isolated.
    let mut ctx = WebContext::new(Some(app.paths.webview.join("webview")));
    let mut fetch_ctx = WebContext::new(Some(app.paths.webview.join("webview-fetch")));
    let origin = url.trim_end_matches('/').to_string();
    let assets = app.paths.assets.clone();
    let nav_origin = origin.clone();
    let title_proxy = event_loop.create_proxy();
    let ready_proxy = event_loop.create_proxy();
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(&url)
        .with_background_color((0x0b, 0x0b, 0x0d, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_initialization_script(READY_INIT_JS)
        .with_ipc_handler(move |req| {
            if req.body() == "bm:ready" {
                let _ = ready_proxy.send_event(UserEvent::Ready);
            }
        })
        .with_navigation_handler(move |u| {
            if is_local(&u, &nav_origin) {
                return true;
            }
            open_external(&u);
            false
        })
        .with_new_window_req_handler(move |u, _| {
            // Links with target=_blank: safe local files open in their default app; executables/scripts
            // are revealed in Explorer instead of launched directly; web pages open in the browser.
            match media_path(&u, &origin, &assets) {
                Some(p) if is_dangerous_executable(&p) => {
                    crate::server::reveal(&p);
                }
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
    let _ = PROXY.set(Mutex::new(event_loop.create_proxy()));
    HWND.store(window.hwnd(), Ordering::SeqCst);
    ALIVE.store(true, Ordering::SeqCst);

    // Safety fallback: reveal the window even if the initial ready signal is delayed.
    {
        let fallback_proxy = event_loop.create_proxy();
        rt.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            let _ = fallback_proxy.send_event(UserEvent::Ready);
        });
    }

    let main_id = window.id();
    let mut shown = false;
    let mut normal_size = (w, h);
    let mut active_fetch: Option<ActiveFetch> = None;

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _ = (&rt, &webview);
        match event {
            Event::WindowEvent { window_id, event: WindowEvent::Resized(phys), .. } if window_id == main_id => {
                if !window.is_maximized() && !window.is_minimized() && phys.width > 0 && phys.height > 0 {
                    let s = phys.to_logical::<f64>(window.scale_factor());
                    if s.width >= 200.0 && s.height >= 200.0 {
                        normal_size = (s.width, s.height);
                    }
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if active_fetch.as_ref().is_some_and(|f| f.window.id() == window_id) {
                    if let Some(mut f) = active_fetch.take() {
                        f.window.set_visible(false);
                        if let Some(tx) = f.tx.take() {
                            let _ = tx.send(Err("Cancelled.".to_string()));
                        }
                    }
                    return;
                }
                if window_id != main_id {
                    return;
                }
                if busy(&app) && !confirm(window.hwnd(), "Downloads or a sync are still running.\n\nQuit BoothManager anyway? Unfinished downloads continue where they stopped next time.") {
                    return;
                }
                ALIVE.store(false, Ordering::SeqCst);
                HWND.store(0, Ordering::SeqCst);
                if let Some(mut f) = active_fetch.take() {
                    f.window.set_visible(false);
                    if let Some(tx) = f.tx.take() {
                        let _ = tx.send(Err("Cancelled.".to_string()));
                    }
                }
                let maximized = window.is_maximized();
                let (width, height) = if !maximized && !window.is_minimized() {
                    let s = window.inner_size().to_logical::<f64>(window.scale_factor());
                    if s.width >= 200.0 && s.height >= 200.0 { (s.width, s.height) } else { normal_size }
                } else {
                    normal_size
                };
                let geo = Geometry { width, height, maximized };
                if let Ok(b) = serde_json::to_vec(&geo) {
                    let _ = std::fs::write(&geo_path, b);
                }
                // Hide before WebView2 tears down so the empty parent HWND never flashes during exit.
                window.set_visible(false);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Ready) => {
                if !shown {
                    shown = true;
                    if start_maximized {
                        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMAXIMIZED};
                        unsafe { ShowWindow(window.hwnd() as _, SW_SHOWMAXIMIZED); }
                    } else {
                        window.set_visible(true);
                    }
                    window.set_focus();
                }
            }
            Event::UserEvent(UserEvent::Focus) => {
                shown = true;
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Title(t)) => {
                let t = t.trim();
                window.set_title(if t.is_empty() || t == "BoothManager" { "BoothManager" } else { t });
            }
            Event::UserEvent(UserEvent::FetchPage { id, url, title, tx }) => {
                if active_fetch.is_some() {
                    let _ = tx.send(Err("Another verification window is already open.".to_string()));
                    return;
                }
                let popup = match WindowBuilder::new()
                    .with_title(&title)
                    .with_inner_size(LogicalSize::new(920.0, 680.0))
                    .with_window_icon(app_icon())
                    .with_theme(Some(Theme::Dark))
                    .build(target)
                {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = tx.send(Err(format!("Could not open verification window: {e}")));
                        return;
                    }
                };
                let ipc_proxy = PROXY.get().map(|p| p.lock().unwrap().clone());
                let pwv = WebViewBuilder::new_with_web_context(&mut fetch_ctx)
                    .with_url(&url)
                    .with_background_color((0x0b, 0x0b, 0x0d, 255))
                    .with_initialization_script(FETCH_INIT_JS)
                    .with_navigation_handler(|u| is_allowed_fetch_nav(&u))
                    .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                    .with_ipc_handler(move |req| {
                        const MAX_IPC_BYTES: usize = 20 * 1024 * 1024;
                        if req.body().len() > MAX_IPC_BYTES {
                            return;
                        }
                        let Ok(v) = serde_json::from_str::<serde_json::Value>(req.body()) else { return };
                        let Some(page_url) = v.get("url").and_then(|x| x.as_str()).map(str::to_string) else { return };
                        let Some(html) = v.get("html").and_then(|x| x.as_str()).map(str::to_string) else { return };
                        if let Some(p) = &ipc_proxy {
                            let _ = p.send_event(UserEvent::FetchResult { id, result: Ok((page_url, html)) });
                        }
                    })
                    .build(&popup);
                match pwv {
                    Ok(wv) => {
                        popup.set_focus();
                        active_fetch = Some(ActiveFetch { id, window: popup, _webview: wv, tx: Some(tx) });
                    }
                    Err(e) => {
                        let _ = tx.send(Err(format!("WebView2 could not load the page: {e}")));
                    }
                }
            }
            Event::UserEvent(UserEvent::FetchResult { id, result }) => {
                if active_fetch.as_ref().is_some_and(|f| f.id == id) {
                    if let Some(mut f) = active_fetch.take() {
                        f.window.set_visible(false);
                        if let Some(tx) = f.tx.take() {
                            let _ = tx.send(result);
                        }
                    }
                    window.set_focus();
                }
            }
            Event::UserEvent(UserEvent::CloseFetch(id))
                if active_fetch.as_ref().is_some_and(|f| f.id == id) =>
            {
                if let Some(mut f) = active_fetch.take() {
                    f.window.set_visible(false);
                    if let Some(tx) = f.tx.take() {
                        let _ = tx.send(Err("Cancelled.".to_string()));
                    }
                }
            }
            _ => {}
        }
    })
}

fn busy(app: &AppRef) -> bool {
    app.downloads.is_active_or_queued() || app.sync.lock().unwrap().running
}

fn is_local(u: &str, origin: &str) -> bool {
    u == origin
        || u.starts_with(&format!("{origin}/"))
        || u.starts_with(&format!("blob:{origin}/"))
        || u == "about:blank"
}

fn is_allowed_fetch_nav(u: &str) -> bool {
    if u == "about:blank" {
        return true;
    }
    let Ok(parsed) = url::Url::parse(u) else { return false };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else { return false };
    let h = host.to_ascii_lowercase();
    matches!(h.as_str(), "gumroad.com" | "gum.co" | "www.gum.co" | "jinxxy.com" | "payhip.com" | "cloudflare.com")
        || h.ends_with(".gumroad.com")
        || h.ends_with(".jinxxy.com")
        || h.ends_with(".payhip.com")
        || h.ends_with(".cloudflare.com")
}

fn is_dangerous_executable(p: &Path) -> bool {
    let Some(ext) = p.extension().and_then(|e| e.to_str()) else { return false };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "msi"
            | "msp"
            | "msix"
            | "appx"
            | "appinstaller"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "ps1"
            | "psm1"
            | "psd1"
            | "py"
            | "pyw"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "hta"
            | "lnk"
            | "url"
            | "website"
            | "reg"
            | "inf"
            | "cpl"
            | "msc"
            | "jar"
            | "jnlp"
            | "dll"
            | "ocx"
            | "sys"
            | "chm"
            | "application"
            | "appref-ms"
            | "gadget"
            | "vb"
            | "scf"
            | "settingcontent-ms"
            | "searchconnector-ms"
            | "library-ms"
            | "diagcab"
            | "iso"
            | "img"
            | "vhd"
            | "vhdx"
            | "xll"
            | "xlam"
            | "svg"
            | "html"
            | "htm"
            | "mht"
            | "mhtml"
            | "theme"
            | "themepack"
    )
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
    if !p.is_file() {
        return None;
    }
    let canon_assets = std::fs::canonicalize(assets).ok()?;
    let canon_p = std::fs::canonicalize(&p).ok()?;
    if !canon_p.starts_with(&canon_assets) {
        return None;
    }
    // Hand the shell the path as the user knows it (a mapped `Z:\...`), not the canonical
    // `\\?\UNC\...` form, which ShellExecute and Explorer reject.
    Some(crate::config::shell_path(&p))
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
