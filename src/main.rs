//! BoothManager: a portable downloader and library manager for BOOTH purchases.

// A windowed app: no console window. Command-line use attaches to the calling terminal instead.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod booth;
mod config;
mod custom;
mod db;
mod downloads;
mod external;
mod import;
mod items;
mod labels;
mod library;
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
    let mut it = std::env::args().skip(1);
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
            "--copy" => {
                if let Some((_, m)) = a.import.as_mut() {
                    *m = import::Mode::Copy;
                }
            }
            "-h" | "--help" | "/?" => a.help = true,
            other => anyhow::bail!("unknown argument: {other} (see --help)"),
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
    let mut cfg = Config::load(&paths.config);
    cfg.clamp();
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

    let conn = db::open(&paths.db).context("opening database/library.db")?;
    let app = App::new(paths, conn, cfg.clone());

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
        let out = std::path::Path::new(folder);
        let out = if out.join("BoothDownloaderOut").is_dir() { out.join("BoothDownloaderOut") } else { out.to_path_buf() };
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
                if changed || db::kv_get(&db, "relations_at").is_none() {
                    if relations::recompute(&db, &lang).is_ok() {
                        let _ = db::kv_set(&db, "relations_at", &db::now().to_string());
                    }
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
            if app2.cfg().check_updates {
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

async fn already_running(port: u16, instance_id: &str) -> bool {
    let c = reqwest::Client::builder().timeout(Duration::from_secs(2)).build();
    let Ok(c) = c else { return false };
    match c.get(format!("http://127.0.0.1:{port}/api/status")).send().await {
        Ok(r) => r
            .json::<serde_json::Value>()
            .await
            .map(|v| {
                v.get("version").is_some()
                    && v.get("instance_id").and_then(|x| x.as_str()).is_none_or(|id| id == instance_id)
            })
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Asks a running instance to bring its window to the front. False if it has no window.
async fn focus_existing(url: &str) -> bool {
    let Ok(c) = reqwest::Client::builder().timeout(Duration::from_secs(2)).build() else { return false };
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
            if cfg.check_updates {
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
        if !running && !app.downloads.is_active_or_queued() {
            break;
        }
    }
    let err = app.sync.lock().unwrap().last_error.clone();
    match err {
        Some(e) => anyhow::bail!(e),
        None => Ok(()),
    }
}
