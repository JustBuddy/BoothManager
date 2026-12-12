//! Shared application state, live events and status reporting.

use crate::booth::Booth;
use crate::config::{Config, Paths};
use crate::downloads::Downloads;
use crate::update::UpdateStatus;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub struct Event {
    pub name: &'static str,
    pub data: Value,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct SyncStatus {
    pub running: bool,
    pub phase: String,
    pub message: String,
    pub done: u64,
    pub total: u64,
    pub last_finished: Option<i64>,
    #[serde(skip)]
    pub last_attempt: Option<i64>,
    pub last_error: Option<String>,
}

/// Background translation progress, shown in Settings -> Translation.
#[derive(Clone, Debug, Serialize, Default)]
pub struct TranslateStatus {
    pub running: bool,
    /// "names" (item and shop names) or "descriptions" while running.
    pub phase: String,
    pub done: u64,
    pub total: u64,
    /// Texts that failed in this run and are retried next time.
    pub failed: u64,
    /// Set while waiting out a provider's rate limit.
    pub waiting: Option<String>,
    pub last_error: Option<String>,
    pub last_finished: Option<i64>,
    /// Texts translated by the last finished run.
    pub last_count: u64,
}

pub struct App {
    pub paths: Paths,
    pub instance_id: String,
    db: Mutex<Connection>,
    pub config: RwLock<Config>,
    pub booth: Booth,
    pub events: broadcast::Sender<Event>,
    pub sync: Mutex<SyncStatus>,
    pub sync_cancel: AtomicBool,
    pub logged_in: Mutex<Option<bool>>,
    pub downloads: Downloads,
    status_dirty: AtomicBool,
    pub translating: AtomicBool,
    /// Set when translation was requested while a run was busy: the run starts over afterwards.
    pub translate_again: AtomicBool,
    pub translate: Mutex<TranslateStatus>,
    pub update: Mutex<UpdateStatus>,
    pub thumb_sem: tokio::sync::Semaphore,
}

pub type AppRef = Arc<App>;

impl App {
    pub fn new(paths: Paths, conn: Connection, config: Config) -> AppRef {
        let (tx, _) = broadcast::channel(1024);
        let booth = Booth::new(config.cookie.clone());
        let last_finished = crate::db::kv_get(&conn, "last_sync").and_then(|v| v.parse().ok());
        let update = crate::update::load_cached(&conn);
        let instance_id = root_instance_id(&paths.root);
        Arc::new(App {
            paths,
            instance_id,
            db: Mutex::new(conn),
            config: RwLock::new(config),
            booth,
            events: tx,
            sync: Mutex::new(SyncStatus { phase: "idle".into(), last_finished, ..Default::default() }),
            sync_cancel: AtomicBool::new(false),
            logged_in: Mutex::new(None),
            downloads: Downloads::default(),
            status_dirty: AtomicBool::new(true),
            translating: AtomicBool::new(false),
            translate_again: AtomicBool::new(false),
            translate: Mutex::new(TranslateStatus::default()),
            update: Mutex::new(update),
            thumb_sem: tokio::sync::Semaphore::new(4),
        })
    }

    /// Locks the database. Never hold the guard across an `.await`.
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn cfg(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn lang(&self) -> String {
        self.config.read().unwrap().translate_target.clone()
    }

    pub fn save_config(&self) {
        let cfg = self.cfg();
        if let Err(e) = cfg.save(&self.paths.config) {
            eprintln!("failed to save config: {e}");
        }
    }

    pub fn emit(&self, name: &'static str, data: Value) {
        let _ = self.events.send(Event { name, data });
    }

    pub fn toast(&self, level: &str, message: impl Into<String>) {
        let message = message.into();
        println!("[{level}] {message}");
        self.emit("toast", json!({ "level": level, "message": message }));
    }

    pub fn item_changed(&self, id: &str) {
        self.emit("item", json!({ "id": id }));
        self.mark_status();
    }

    pub fn mark_status(&self) {
        self.status_dirty.store(true, Ordering::Relaxed);
    }

    pub fn take_status_dirty(&self) -> bool {
        self.status_dirty.swap(false, Ordering::Relaxed)
    }

    pub fn set_phase(&self, phase: &str, message: impl Into<String>, done: u64, total: u64) {
        {
            let mut s = self.sync.lock().unwrap();
            s.phase = phase.into();
            s.message = message.into();
            s.done = done;
            s.total = total;
        }
        self.mark_status();
    }

    pub fn set_progress(&self, done: u64, total: u64) {
        {
            let mut s = self.sync.lock().unwrap();
            s.done = done;
            s.total = total;
        }
        self.mark_status();
    }

    /// Clears progress left behind by work outside a sync (the startup scan), unless a sync runs.
    pub fn clear_idle_progress(&self) {
        {
            let mut s = self.sync.lock().unwrap();
            if s.running {
                return;
            }
            s.done = 0;
            s.total = 0;
        }
        self.mark_status();
    }

    pub fn cancelled(&self) -> bool {
        self.sync_cancel.load(Ordering::Relaxed)
    }

    /// Persists a cookie that BOOTH rotated during a request.
    pub fn persist_rotated_cookie(&self) {
        if let Some(c) = self.booth.take_rotated() {
            self.config.write().unwrap().cookie = Some(c);
            self.save_config();
        }
    }

    pub fn status(&self) -> Value {
        let (items, updates, not_downloaded, failed, hidden) = {
            let db = self.db();
            let items: i64 = db.query_row("SELECT COUNT(*) FROM items WHERE hidden=0", [], |r| r.get(0)).unwrap_or(0);
            let hidden: i64 = db.query_row("SELECT COUNT(*) FROM items WHERE hidden=1", [], |r| r.get(0)).unwrap_or(0);
            let updates: i64 = db
                .query_row(
                    "SELECT COUNT(DISTINCT d.item_id) FROM downloadables d JOIN items i ON i.id=d.item_id
                     WHERE i.hidden=0 AND d.is_new=1 AND d.state NOT IN ('done','ignored') AND d.removed=0",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let nd: i64 = db
                .query_row(
                    "SELECT COUNT(DISTINCT d.item_id) FROM downloadables d JOIN items i ON i.id=d.item_id
                     WHERE i.hidden=0 AND d.state IN ('available','failed') AND d.removed=0",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let failed: i64 = db
                .query_row("SELECT COUNT(*) FROM downloadables WHERE state='failed' AND removed=0", [], |r| r.get(0))
                .unwrap_or(0);
            (items, updates, nd, failed, hidden)
        };
        let sync = self.sync.lock().unwrap().clone();
        let mut dl = self.downloads.summary();
        dl["failed"] = json!(failed);
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "instance_id": self.instance_id,
            "logged_in": *self.logged_in.lock().unwrap(),
            "has_cookie": self.booth.has_cookie(),
            "sync": sync,
            "downloads": dl,
            "translate": self.translate.lock().unwrap().clone(),
            "update": self.update.lock().unwrap().clone(),
            "counts": { "items": items, "updates": updates, "not_downloaded": not_downloaded, "hidden": hidden },
        })
    }
}

fn root_instance_id(root: &std::path::Path) -> String {
    let canon = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let s = canon.to_string_lossy().to_ascii_lowercase();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}
