//! BoothManager: a portable downloader and library manager for BOOTH purchases.

// A windowed app: no console window. Command-line use attaches to the calling terminal instead.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod booth;
mod config;
mod custom;
mod db;
mod downloads;
mod external;
mod fsx;
mod import;
mod items;
mod labels;
mod library;
mod local;
mod names;
mod query;
mod relations;
mod scan;
mod shops;
mod server;
mod state;
mod sync;
mod thumbs;
mod translate;
mod update;
#[cfg(all(windows, feature = "window"))]
mod window;

use anyhow::{Context, Result};
use config::{Config, Paths};
use state::{App, AppRef};
use std::path::PathBuf;
use std::time::Duration;

#[derive(PartialEq)]
enum Ui {
    /// Native window (default).
    Window,
    /// Open the UI in the default browser.
    Browser,
    /// Only serve the UI (no window, no browser).
    Headless,
}

struct Args {
    root: Option<PathBuf>,
    port: Option<u16>,
    ui: Ui,
    help: bool,
    headless_sync: bool,
    import: Option<(String, import::Mode)>,
    diagnose: bool,
    save_html: bool,
}

impl Args {
    /// Commands that run in the terminal and exit.
    fn is_command(&self) -> bool {
        self.help || self.headless_sync || self.import.is_some() || self.diagnose
    }
}

const HELP: &str = "Usage: BoothManager.exe [command] [options]

  (no command)     open the BoothManager window
  sync             sync the library, download new files and exit (for Task Scheduler)
  import <folder>  move a BoothDownloader output folder into Assets (--copy keeps the original)
  diagnose         check the login and how the library pages parse (--save-html keeps the pages)

  --root <folder>  data folder (default: the folder BoothManager.exe is in)
  --port <n>       local port for the UI (default 4170)
  --browser        open the UI in your web browser instead of a window
  --headless       only serve the UI on 127.0.0.1, without a window
";

fn parse_args() -> Result<Args> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from(mut it: impl Iterator<Item = String>) -> Result<Args> {
    let mut a = Args {
        root: None,
        port: None,
        ui: Ui::Window,
        help: false,
        headless_sync: false,
        import: None,
        diagnose: false,
        save_html: false,
    };
    let mut copy = false;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--root" => a.root = Some(it.next().context("--root needs a folder")?.into()),
            "--port" => a.port = Some(it.next().context("--port needs a number")?.parse()?),
            "--browser" => a.ui = Ui::Browser,
            "--headless" | "--no-browser" => a.ui = Ui::Headless,
            "sync" | "--sync" => a.headless_sync = true,
            "diagnose" => a.diagnose = true,
            "--save-html" => a.save_html = true,
            "import" => a.import = Some((it.next().context("import needs a folder")?, import::Mode::Move)),
            // Anywhere on the line: `--copy import X` must not move (and delete) the originals.
            "--copy" => copy = true,
            "-h" | "--help" | "/?" => a.help = true,
            other => anyhow::bail!("unknown argument: {other} (see --help)"),
        }
    }
    if copy {
        match a.import.as_mut() {
            Some((_, m)) => *m = import::Mode::Copy,
            None => anyhow::bail!("--copy only applies to import"),
        }
    }
    Ok(a)
}

fn default_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// The release exe has no console of its own; print to the terminal it was started from, if any.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Reports a fatal error where the user can see it: the terminal for commands, a message box otherwise.
fn fail(e: &anyhow::Error, gui: bool) -> ! {
    #[cfg(all(windows, feature = "window"))]
    if gui {
        window::error_box(&format!("BoothManager could not start.\n\n{e:#}"));
        std::process::exit(1);
    }
    let _ = gui;
    eprintln!("\nError: {e:#}");
    std::process::exit(1);
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            attach_console();
            fail(&e, false);
        }
    };
    let gui = !args.is_command() && args.ui != Ui::Headless;
    if !gui || args.ui == Ui::Headless {
        attach_console();
    }
    if args.help {
        println!("BoothManager {}\n\n{HELP}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let started = match rt.block_on(start(args)) {
        Ok(s) => s,
        Err(e) => fail(&e, gui),
    };
    match started {
        Started::Done => {}
        Started::Existing(url) => {
            // Another BoothManager already serves this folder: bring its window forward.
            if !rt.block_on(focus_existing(&url)) {
                let _ = open::that_detached(&url);
            }
        }
        Started::Serving { app, url, ui } => match ui {
            #[cfg(all(windows, feature = "window"))]
            Ui::Window => window::run(rt, app, url),
            #[cfg(not(all(windows, feature = "window")))]
            Ui::Window => {
                let _ = open::that_detached(&url);
                rt.block_on(wait_for_quit(app));
            }
            Ui::Browser => {
                let _ = open::that_detached(&url);
                rt.block_on(wait_for_quit(app));
            }
            Ui::Headless => rt.block_on(wait_for_quit(app)),
        },
    }
}

enum Started {
    /// A command ran to completion.
    Done,
    /// Another instance is already running at this URL.
    Existing(String),
    /// The UI server is running.
    Serving { app: AppRef, url: String, ui: Ui },
}

async fn wait_for_quit(_app: AppRef) {
    let _ = tokio::signal::ctrl_c().await;
}

async fn start(args: Args) -> Result<Started> {
    let paths = Paths::new(args.root.clone().unwrap_or_else(default_root))?;
    let (mut cfg, cfg_warning) = Config::load(&paths.config);
    cfg.clamp();
    if cfg_warning.is_some() {
        // Do not hide a corrupt/unreadable config warning behind the onboarding view.
        cfg.onboarding_done = true;
    }
    if !paths.config.exists() {
        cfg.save(&paths.config)?;
    }
    if let Some(p) = args.port.filter(|&p| p > 0) {
        cfg.port = p;
    }
    // Bind the UI port (or hand over to an already running instance serving this same folder)
    // BEFORE touching the database, which a running instance holds exclusively on a network drive.
    // Trying `bind` first avoids a 2-second Windows loopback TCP connect refusal stall on every normal start.
    let listener_and_port = if args.is_command() {
        None
    } else {
        let mut found = None;
        let mut inst_id: Option<String> = None;
        for port in cfg.port..=cfg.port.saturating_add(19) {
            match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                Ok(l) => {
                    found = Some((l, port));
                    break;
                }
                Err(_) => {
                    let id = inst_id.get_or_insert_with(|| config::root_instance_id(&paths.root));
                    if already_running(port, id).await {
                        return Ok(Started::Existing(format!("http://127.0.0.1:{port}/")));
                    }
                }
            }
        }
        Some(found.context("no free port to listen on")?)
    };

    // One BoothManager per library: a window and a scheduled `sync` on the same folder would both download
    // into the same files and overwrite each other's config.
    if !lock_library(&paths).context("locking the library folder")? {
        return in_use_elsewhere(&args, &cfg, &paths, listener_and_port.as_ref().map(|(_, p)| *p)).await;
    }

    let conn = db::open(&paths.db).context("opening database/library.db")?;
    let app = App::new(paths, conn, cfg.clone());
    if let Some(w) = cfg_warning {
        // Shown in the sync banner until dismissed (a toast would be gone before the window connects).
        app.sync.lock().unwrap().last_error = Some(w);
    }

    if args.headless_sync {
        let _ = db::compact_fts(&app.db(), &app.lang());
        headless_sync(app).await?;
        return Ok(Started::Done);
    }
    if args.diagnose {
        diagnose(app, args.save_html).await?;
        return Ok(Started::Done);
    }
    if let Some((folder, mode)) = &args.import {
        let out = import::prepare(&app, folder)?;
        println!("Importing {} ({:?})…", out.display(), mode);
        let (app2, mode) = (app.clone(), *mode);
        let msg = tokio::task::spawn_blocking(move || import::run(&app2, &out, mode)).await??;
        println!("{msg}");
        return Ok(Started::Done);
    }

    let (listener, port) = listener_and_port.expect("listener bound for UI mode");
    let url = format!("http://127.0.0.1:{port}/");

    println!("BoothManager {}", env!("CARGO_PKG_VERSION"));
    println!("  Library:  {}", app.paths.assets.display());
    println!("  Database: {}", app.paths.data.display());
    println!("  UI:       {url}");

    downloads::start(&app);
    spawn_status_pusher(&app);
    spawn_scheduler(&app);

    // Initial local scan (and any one-time FTS compaction) in the background so the window opens immediately.
    {
        let app2 = app.clone();
        tokio::spawn(async move {
            let a = app2.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = db::compact_fts(&a.db(), &a.lang());
                let before = a.db().total_changes();
                if let Err(e) = scan::scan(&a, None) {
                    // Shown in the sync banner; a toast would be gone before the window connects.
                    eprintln!("scan: {e:#}");
                    a.sync.lock().unwrap().last_error = Some(format!("{e:#}"));
                }
                let changed = a.db().total_changes() != before;
                let lang = a.lang();
                let db = a.db();
                if (changed || db::kv_get(&db, "relations_at").is_none())
                    && relations::recompute(&db, &lang).is_ok()
                {
                    let _ = db::kv_set(&db, "relations_at", &db::now().to_string());
                }
            })
            .await;
            app2.clear_idle_progress();
            app2.emit("item", serde_json::json!({ "id": "*" }));
            tokio::spawn(thumbs::generate_missing(app2.clone()));
            tokio::spawn(shops::fetch_icons(app2.clone()));
            if app2.cfg().sync_on_start && app2.booth.has_cookie() {
                sync::start(&app2, false);
            }
            translate::spawn(&app2);
            if app2.cfg().check_updates && app2.cfg().onboarding_done {
                let app3 = app2.clone();
                tokio::spawn(async move {
                    let _ = update::check(&app3, false).await;
                });
            }
        });
    }

    let router = server::router(app.clone());
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router).await {
            eprintln!("server stopped: {e}");
        }
    });
    Ok(Started::Serving { app, url, ui: args.ui })
}

/// Held (never read) for the whole process. Windows releases it when the process ends, even on a crash.
static LIBRARY_LOCK: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

/// Takes the library's single-instance lock: `database/instance.lock` opened without sharing.
/// False if another BoothManager holds it.
fn lock_library(paths: &Paths) -> std::io::Result<bool> {
    let p = paths.data.join("instance.lock");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(&p) {
            Ok(f) => {
                let _ = LIBRARY_LOCK.set(f);
                Ok(true)
            }
            // ERROR_SHARING_VIOLATION
            Err(e) if e.raw_os_error() == Some(32) => Ok(false),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(windows))]
    {
        let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&p)?;
        let _ = LIBRARY_LOCK.set(f);
        Ok(true)
    }
}

/// Another BoothManager has this library open. Hands over to it where that makes sense, otherwise explains.
async fn in_use_elsewhere(args: &Args, cfg: &Config, paths: &Paths, own_port: Option<u16>) -> Result<Started> {
    // It may be busy (startup scan, reindex), so give it longer to answer than the quick probe at startup.
    let id = config::root_instance_id(&paths.root);
    let mut running = None;
    for port in cfg.port..=cfg.port.saturating_add(19) {
        if Some(port) == own_port {
            continue;
        }
        // A free port has nobody to ask (and a refused loopback connect stalls ~2 s on Windows).
        if tokio::net::TcpListener::bind(("127.0.0.1", port)).await.is_ok() {
            continue;
        }
        if probe_instance(port, &id, Duration::from_secs(8)).await {
            running = Some(port);
            break;
        }
    }
    match running {
        Some(port) if !args.is_command() => Ok(Started::Existing(format!("http://127.0.0.1:{port}/"))),
        Some(port) if args.headless_sync => {
            let c = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build()?;
            let r = c.post(format!("http://127.0.0.1:{port}/api/sync")).header("X-BM", "1").send().await;
            if r.is_ok_and(|r| r.status().is_success()) {
                println!("BoothManager is open on this library, so the sync was started there instead.");
                Ok(Started::Done)
            } else {
                anyhow::bail!("BoothManager is open on this library and did not accept the sync request.")
            }
        }
        _ => anyhow::bail!(
            "This library is in use by another BoothManager (an open window or a scheduled sync).\n\
             Close it, or wait for the sync to finish, and try again."
        ),
    }
}

async fn already_running(port: u16, instance_id: &str) -> bool {
    probe_instance(port, instance_id, Duration::from_secs(2)).await
}

/// True if the server on `port` is the BoothManager for this library folder.
async fn probe_instance(port: u16, instance_id: &str, timeout: Duration) -> bool {
    let c = reqwest::Client::builder().no_proxy().timeout(timeout).build();
    let Ok(c) = c else { return false };
    match c.get(format!("http://127.0.0.1:{port}/api/status")).send().await {
        Ok(r) => r
            .json::<serde_json::Value>()
            .await
            .map(|v| v.get("version").is_some() && v.get("instance_id").and_then(|x| x.as_str()) == Some(instance_id))
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Asks a running instance to bring its window to the front. False if it has no window.
async fn focus_existing(url: &str) -> bool {
    let Ok(c) = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build() else { return false };
    match c.post(format!("{url}api/window/focus")).header("X-BM", "1").send().await {
        Ok(r) => r.json::<serde_json::Value>().await.ok().and_then(|v| v.get("ok")?.as_bool()).unwrap_or(false),
        Err(_) => false,
    }
}

fn spawn_status_pusher(app: &AppRef) {
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if app.take_status_dirty() && app.events.receiver_count() > 0 {
                let st = app.status();
                app.emit("status", st);
            }
        }
    });
}

/// Periodic sync (Settings → Sync → interval) and periodic update checks.
fn spawn_scheduler(app: &AppRef) {
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let cfg = app.cfg();
            let hours = cfg.sync_interval_hours;
            if hours > 0 && app.booth.has_cookie() {
                let (last_finished, last_attempt) = {
                    let s = app.sync.lock().unwrap();
                    (s.last_finished.unwrap_or(0), s.last_attempt.unwrap_or(0))
                };
                let now_t = db::now();
                let due = now_t - last_finished >= hours as i64 * 3600;
                // Back off failed periodic sync attempts by at least 30 minutes instead of spinning every 60s.
                let cooled = now_t - last_attempt >= 1800;
                if due && cooled {
                    sync::start(&app, false);
                }
            }
            if cfg.check_updates && cfg.onboarding_done {
                let (checked, attempted) = {
                    let u = app.update.lock().unwrap();
                    (u.checked_at.unwrap_or(0), u.last_attempt.unwrap_or(0))
                };
                let now_t = db::now();
                if now_t - checked >= update::PERIODIC_INTERVAL_SECS && now_t - attempted >= update::FAILURE_RETRY_SECS {
                    let a = app.clone();
                    tokio::spawn(async move {
                        let _ = update::check(&a, false).await;
                    });
                }
            }
        }
    });
}

/// Checks the session and reports what the library parser sees, without changing the library.
async fn diagnose(app: AppRef, save_html: bool) -> Result<()> {
    println!("Login: {}", if app.booth.has_cookie() { "cookie set, checking…" } else { "no cookie configured" });
    let ok = app.booth.validate().await?;
    println!("  logged in: {ok}");
    app.persist_rotated_cookie();
    if !ok {
        return Ok(());
    }
    for (name, base, _) in sync::LIBRARY_SECTIONS {
        let mut page_no = 1;
        let mut all: Vec<library::Card> = Vec::new();
        loop {
            let url = if page_no == 1 { base.to_string() } else { format!("{base}?page={page_no}") };
            let Some(html) = app.booth.fetch_account_page(&url).await? else { break };
            if save_html {
                let dir = app.paths.data.join("debug");
                std::fs::create_dir_all(&dir)?;
                let out = dir.join(format!("{name}-{page_no}.html"));
                crate::config::write_private(&out, html.as_bytes())?;
            }
            let p = library::parse_page(&html);
            println!("  {name} page {page_no}: {} cards (last page {:?}, next {})", p.cards.len(), p.max_page, p.has_next);
            if p.cards.is_empty() {
                break;
            }
            let (has_next, max_page) = (p.has_next, p.max_page);
            for c in p.cards {
                library::merge_card(&mut all, c);
            }
            if !has_next && page_no >= max_page.unwrap_or(1) {
                break;
            }
            page_no += 1;
        }
        let cards = all.len();
        let named = all.iter().filter(|c| c.name.is_some()).count();
        let shops = all.iter().filter(|c| c.shop.is_some()).count();
        let dls: usize = all.iter().map(|c| c.downloads.len()).sum();
        let labelled: usize = all.iter().map(|c| c.downloads.iter().filter(|d| d.1.is_some()).count()).sum();
        println!("  {name}: {cards} items ({named} named, {shops} with shop), {dls} files ({labelled} with a file name)");
    }
    if save_html {
        println!("  Note: saved HTML in {} contains account data; delete it after debugging.", app.paths.data.join("debug").display());
    }
    Ok(())
}

async fn headless_sync(app: AppRef) -> Result<()> {
    println!("BoothManager: syncing {}", app.paths.root.display());
    let failed_ids = |app: &AppRef| -> std::collections::HashSet<i64> {
        let db = app.db();
        let mut st = match db.prepare("SELECT id FROM downloadables WHERE state='failed' AND removed=0") {
            Ok(st) => st,
            Err(_) => return Default::default(),
        };
        st.query_map([], |r| r.get(0)).map(|m| m.filter_map(|r| r.ok()).collect()).unwrap_or_default()
    };
    let failed_before = failed_ids(&app);
    downloads::start(&app);
    sync::start(&app, false);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut last = String::new();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (running, line) = {
            let s = app.sync.lock().unwrap();
            (s.running, format!("{} {} {}/{}", s.phase, s.message, s.done, s.total))
        };
        if line != last && running {
            println!("  {line}");
            last = line;
        }
        // A paused queue (the login expired) will not finish on its own; the exit check below reports it.
        if !running && (!app.downloads.is_active_or_queued() || app.downloads.is_paused()) {
            break;
        }
    }
    let err = app.sync.lock().unwrap().last_error.clone();
    if let Some(e) = err {
        anyhow::bail!(e);
    }
    // Task Scheduler only sees the exit code: a sync that could not check purchases, or downloads that
    // failed, must not report success.
    if *app.logged_in.lock().unwrap() != Some(true) {
        anyhow::bail!(
            "Not logged in to BOOTH (the session expired or no cookie is set), so purchases were not checked. \
             Open BoothManager and log in again in Settings → Account."
        );
    }
    let failed = failed_ids(&app).difference(&failed_before).count();
    if failed > 0 {
        anyhow::bail!(
            "{failed} download{} failed. Open BoothManager to see why and retry.",
            if failed == 1 { "" } else { "s" }
        );
    }
    println!("Sync finished.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args> {
        parse_args_from(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn copy_flag_anywhere() {
        for line in [&["import", "D:/BD", "--copy"][..], &["--copy", "import", "D:/BD"][..]] {
            let a = parse(line).unwrap();
            assert_eq!(a.import.map(|(_, m)| m), Some(import::Mode::Copy), "{line:?}");
        }
        assert_eq!(parse(&["import", "D:/BD"]).unwrap().import.map(|(_, m)| m), Some(import::Mode::Move));
        assert!(parse(&["--copy"]).is_err());
    }

    #[test]
    #[cfg(windows)]
    fn one_instance_per_library() {
        let dir = std::env::temp_dir().join(format!("bm-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::new(dir.clone()).unwrap();
        assert!(lock_library(&paths).unwrap());
        // A second BoothManager (here: a second open of the same file) is refused while the first runs.
        assert!(!lock_library(&paths).unwrap());
    }
}
