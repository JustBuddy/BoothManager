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

struct SummaryCache {
    changes: u64,
    lang: String,
    keywords: Vec<String>,
    items: Arc<Vec<crate::query::Summary>>,
}

pub struct App {
    pub paths: Paths,
    pub canon_assets: std::path::PathBuf,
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
    counts_dirty: AtomicBool,
    counts_cache: Mutex<(i64, i64, i64, i64, i64)>,
    adult_re_cache: RwLock<(Vec<String>, Option<regex::Regex>)>,
    summary_cache: Mutex<Option<SummaryCache>>,
    pub translating: AtomicBool,
    /// Set when translation was requested while a run was busy: the run starts over afterwards.
    pub translate_again: AtomicBool,
    pub translate: Mutex<TranslateStatus>,
    /// The local translation server while a run uses it.
    pub local: crate::local::Local,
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
        let instance_id = crate::config::root_instance_id(&paths.root);
        let canon_assets = std::fs::canonicalize(&paths.assets).unwrap_or_else(|_| paths.assets.clone());
        let adult_re = crate::query::adult_regex(&config.adult_keywords);
        let adult_kw = config.adult_keywords.clone();
        Arc::new(App {
            paths,
            canon_assets,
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
            counts_dirty: AtomicBool::new(true),
            counts_cache: Mutex::new((0, 0, 0, 0, 0)),
            adult_re_cache: RwLock::new((adult_kw, adult_re)),
            summary_cache: Mutex::new(None),
            translating: AtomicBool::new(false),
            translate_again: AtomicBool::new(false),
            translate: Mutex::new(TranslateStatus::default()),
            local: Default::default(),
            update: Mutex::new(update),
            thumb_sem: tokio::sync::Semaphore::new(4),
        })
    }

    /// Locks the database. Never hold the guard across an `.await`.
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The connection if nobody holds it right now.
    fn try_db(&self) -> Option<MutexGuard<'_, Connection>> {
        match self.db.try_lock() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    pub fn cfg(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn lang(&self) -> String {
        self.config.read().unwrap().translate_target.clone()
    }

    /// Writes the current config to disk. The snapshot is taken under the save lock, so when two saves race
    /// (a rotated cookie during a settings change) the newest config is the one written last.
    pub fn save_config(&self) -> anyhow::Result<()> {
        static SAVE: Mutex<()> = Mutex::new(());
        let _guard = SAVE.lock().unwrap_or_else(|p| p.into_inner());
        let res = self.cfg().save(&self.paths.config);
        if let Err(e) = &res {
            eprintln!("failed to save config: {e:#}");
        }
        res
    }

    pub fn adult_regex(&self) -> Option<regex::Regex> {
        let kw = &self.config.read().unwrap().adult_keywords;
        {
            let guard = self.adult_re_cache.read().unwrap();
            if guard.0 == *kw {
                return guard.1.clone();
            }
        }
        let re = crate::query::adult_regex(kw);
        let mut guard = self.adult_re_cache.write().unwrap();
        guard.0 = kw.clone();
        guard.1 = re.clone();
        re
    }

    /// Returns all item summaries, cached across unchanged DB states (keyed by SQLite's exact
    /// `total_changes()` counter, target language, and adult keyword list).
    pub fn cached_summaries(&self, db: &Connection, lang: &str) -> anyhow::Result<Arc<Vec<crate::query::Summary>>> {
        let changes = db.total_changes();
        let kw = self.config.read().unwrap().adult_keywords.clone();
        {
            let guard = self.summary_cache.lock().unwrap();
            if let Some(cache) = guard.as_ref() {
                if cache.changes == changes && cache.lang == lang && cache.keywords == kw {
                    return Ok(Arc::clone(&cache.items));
                }
            }
        }
        let adult = self.adult_regex();
        let list = Arc::new(crate::query::summaries(db, lang, &adult, "", &[])?);
        *self.summary_cache.lock().unwrap() = Some(SummaryCache {
            changes,
            lang: lang.to_string(),
            keywords: kw,
            items: Arc::clone(&list),
        });
        Ok(list)
    }

    pub fn emit(&self, name: &'static str, data: Value) {
        if name == "item" {
            self.counts_dirty.store(true, Ordering::Relaxed);
        }
        let _ = self.events.send(Event { name, data });
    }

    pub fn toast(&self, level: &str, message: impl Into<String>) {
        let message = message.into();
        println!("[{level}] {message}");
        self.emit("toast", json!({ "level": level, "message": message }));
    }

    pub fn item_changed(&self, id: &str) {
        self.counts_dirty.store(true, Ordering::Relaxed);
        self.emit("item", json!({ "id": id }));
        self.mark_status();
    }

    pub fn mark_counts_dirty(&self) {
        self.counts_dirty.store(true, Ordering::Relaxed);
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
            let _ = self.save_config(); // logged; the next save retries
        }
    }

    pub fn status(&self) -> Value {
        // Status is pushed every 250 ms and answers the single-instance probe: it must not wait while a long job
        // (scan, reindex) holds the database. Busy: last counts now, fresh ones on the next call.
        let dirty = self.counts_dirty.load(Ordering::Acquire);
        let db = if dirty { self.try_db() } else { None };
        if dirty && db.is_none() {
            self.mark_status(); // the status pusher tries again on its next tick
        }
        let (items, updates, not_downloaded, failed, hidden) = if let Some(db) = db {
            self.counts_dirty.store(false, Ordering::Release);
            let fresh = {
                let (items, hidden): (i64, i64) = db
                    .query_row(
                        "SELECT COALESCE(SUM(CASE WHEN hidden=0 THEN 1 ELSE 0 END), 0),
                                COALESCE(SUM(CASE WHEN hidden=1 THEN 1 ELSE 0 END), 0)
                         FROM items",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap_or((0, 0));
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
            *self.counts_cache.lock().unwrap() = fresh;
            fresh
        } else {
            *self.counts_cache.lock().unwrap()
        };
        let sync = self.sync.lock().unwrap().clone();
        let mut dl = self.downloads.summary();
        dl["failed"] = json!(failed);
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "instance_id": self.instance_id,
            "logged_in": *self.logged_in.lock().unwrap(),
            "has_cookie": self.booth.has_cookie(),
            "onboarding_done": self.config.read().unwrap().onboarding_done,
            "sync": sync,
            "downloads": dl,
            "translate": self.translate.lock().unwrap().clone(),
            "update": self.update.lock().unwrap().clone(),
            "counts": { "items": items, "updates": updates, "not_downloaded": not_downloaded, "hidden": hidden },
        })
    }
}
