//! Download queue: resolves signed URLs, resumes partial files, retries, reports progress.

use crate::booth::{header, is_not_logged_in};
use crate::db::now;
use crate::state::AppRef;
use anyhow::{anyhow, Result};
use futures_util::StreamExt;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

const RUN: u8 = 0;
const CANCEL: u8 = 1;
const PAUSE: u8 = 2;

#[derive(Debug)]
struct Stopped(u8);
impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "stopped")
    }
}
impl std::error::Error for Stopped {}

struct Active {
    ctl: Arc<AtomicU8>,
    bytes: u64,
    size: Option<u64>,
    speed: f64,
}

#[derive(Default)]
struct Inner {
    queue: VecDeque<i64>,
    queued_set: HashSet<i64>,
    active: HashMap<i64, Active>,
    paused: bool,
    /// Paused because BOOTH rejected the login; logging in again resumes.
    paused_for_login: bool,
}

impl Inner {
    fn signal_active(&self, ctl: u8) {
        for a in self.active.values() {
            a.ctl.store(ctl, Ordering::Relaxed);
        }
    }
}

#[derive(Default)]
pub struct Downloads {
    inner: Mutex<Inner>,
    notify: tokio::sync::Notify,
}

impl Downloads {
    pub fn summary(&self) -> Value {
        let i = self.inner.lock().unwrap();
        let speed: f64 = i.active.values().map(|a| a.speed).sum();
        json!({ "active": i.active.len(), "queued": i.queue.len(), "speed_bps": speed as u64, "paused": i.paused })
    }

    pub fn is_paused(&self) -> bool {
        self.inner.lock().unwrap().paused
    }

    pub fn speed_of(&self, id: i64) -> u64 {
        self.inner.lock().unwrap().active.get(&id).map(|a| a.speed as u64).unwrap_or(0)
    }

    pub fn live_progress(&self, id: i64) -> Option<(u64, Option<u64>)> {
        self.inner.lock().unwrap().active.get(&id).map(|a| (a.bytes, a.size))
    }

    pub fn wake(&self) {
        self.notify.notify_one();
    }

    pub fn is_active_or_queued(&self) -> bool {
        let i = self.inner.lock().unwrap();
        !i.active.is_empty() || !i.queue.is_empty()
    }
}

pub fn start(app: &AppRef) {
    // Requeue whatever was pending when the app was closed.
    let pending: Vec<i64> = {
        let db = app.db();
        let _ = db.execute("UPDATE downloadables SET state='queued' WHERE state='downloading'", []);
        let mut st = db.prepare("SELECT id FROM downloadables WHERE state='queued' ORDER BY item_id, position, id").unwrap();
        let ids = st.query_map([], |r| r.get(0)).unwrap().filter_map(|r| r.ok()).collect();
        ids
    };
    {
        let mut i = app.downloads.inner.lock().unwrap();
        for id in pending {
            if i.queued_set.insert(id) {
                i.queue.push_back(id);
            }
        }
    }

    let app = app.clone();
    tokio::spawn(async move {
        loop {
            let max = app.cfg().max_downloads.max(1) as usize;
            let next = {
                let mut i = app.downloads.inner.lock().unwrap();
                if !i.paused && i.active.len() < max {
                    let n = i.queue.pop_front();
                    if let Some(id) = n {
                        i.queued_set.remove(&id);
                        i.active.insert(id, Active { ctl: Arc::new(AtomicU8::new(RUN)), bytes: 0, size: None, speed: 0.0 });
                    }
                    n
                } else {
                    None
                }
            };
            match next {
                Some(id) => {
                    let app2 = app.clone();
                    tokio::spawn(async move { run_one(app2, id).await });
                    app.mark_status();
                }
                None => {
                    tokio::select! {
                        _ = app.downloads.notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    }
                }
            }
        }
    });
}

pub fn emit_dl(app: &AppRef, id: i64) {
    let row = {
        let db = app.db();
        db.query_row(
            "SELECT item_id, state, bytes_done, size, filename, error FROM downloadables WHERE id=?",
            [id],
            |r| {
                Ok(json!({
                    "id": id, "item_id": r.get::<_, String>(0)?, "state": r.get::<_, String>(1)?,
                    "bytes_done": r.get::<_, i64>(2)?, "size": r.get::<_, Option<i64>>(3)?,
                    "filename": r.get::<_, Option<String>>(4)?, "error": r.get::<_, Option<String>>(5)?,
                    "speed_bps": 0
                }))
            },
        )
        .ok()
    };
    if let Some(v) = row {
        if v.get("state").and_then(Value::as_str) != Some("downloading") {
            app.mark_counts_dirty();
        }
        app.emit("download", v);
    }
    app.mark_status();
}

/// Queues downloadables (skipping done/ignored/active ones). Returns how many were queued.
pub fn enqueue(app: &AppRef, ids: &[i64]) -> usize {
    if ids.is_empty() {
        return 0;
    }
    let mut queued = Vec::new();
    {
        let db = app.db();
        let mut i = app.downloads.inner.lock().unwrap();
        if let Ok(tx) = db.unchecked_transaction() {
            if let Ok(mut st) = tx.prepare(
                "UPDATE downloadables SET state='queued', error=NULL WHERE id=? AND state IN ('available','failed') AND removed=0",
            ) {
                for &id in ids {
                    if i.queued_set.contains(&id) || i.active.contains_key(&id) {
                        continue;
                    }
                    if st.execute([id]).unwrap_or(0) > 0 {
                        i.queued_set.insert(id);
                        i.queue.push_back(id);
                        queued.push(id);
                    }
                }
            }
            let _ = tx.commit();
        };
    }
    if !queued.is_empty() {
        app.mark_counts_dirty();
        emit_many(app, &queued);
        app.downloads.notify.notify_one();
    }
    queued.len()
}

/// One event per download, or a single "everything changed" for a large batch.
fn emit_many(app: &AppRef, ids: &[i64]) {
    if ids.len() > 32 {
        app.emit("item", json!({ "id": "*" }));
        app.mark_status();
    } else {
        for &id in ids {
            emit_dl(app, id);
        }
    }
}

pub fn enqueue_where(app: &AppRef, where_sql: &str, args: &[&dyn rusqlite::ToSql]) -> usize {
    let ids: Vec<i64> = {
        let db = app.db();
        let sql = format!(
            "SELECT d.id FROM downloadables d JOIN items i ON i.id=d.item_id WHERE d.state IN ('available','failed') AND d.removed=0 AND i.hidden=0 AND ({where_sql})
             ORDER BY COALESCE(i.library_order, 1e9), d.position, d.id"
        );
        let ids = db
            .prepare(&sql)
            .and_then(|mut st| Ok(st.query_map(args, |r| r.get(0))?.filter_map(|r| r.ok()).collect()))
            .unwrap_or_default();
        ids
    };
    enqueue(app, &ids)
}

pub fn cancel(app: &AppRef, id: i64) {
    let was_queued = {
        let mut i = app.downloads.inner.lock().unwrap();
        if let Some(a) = i.active.get(&id) {
            a.ctl.store(CANCEL, Ordering::Relaxed);
            false
        } else if i.queued_set.remove(&id) {
            if let Some(pos) = i.queue.iter().position(|x| *x == id) {
                i.queue.remove(pos);
            }
            true
        } else {
            false
        }
    };
    if was_queued {
        let _ = app.db().execute("UPDATE downloadables SET state='available' WHERE id=? AND state='queued'", [id]);
        emit_dl(app, id);
    }
}

pub fn cancel_all(app: &AppRef) {
    let queued: Vec<i64> = {
        let mut i = app.downloads.inner.lock().unwrap();
        i.signal_active(CANCEL);
        i.queued_set.clear();
        i.queue.drain(..).collect()
    };
    let _ = app.db().execute("UPDATE downloadables SET state='available' WHERE state='queued'", []);
    app.mark_counts_dirty();
    emit_many(app, &queued);
}

/// Pauses the queue because the login expired. False if it was already paused.
fn pause_for_login(app: &AppRef) -> bool {
    let mut i = app.downloads.inner.lock().unwrap();
    if i.paused {
        return false;
    }
    i.paused = true;
    i.paused_for_login = true;
    i.signal_active(PAUSE);
    drop(i);
    app.mark_status();
    true
}

/// After a successful login: continues downloads that were paused only because the login had expired.
pub fn resume_after_login(app: &AppRef) {
    let resume = {
        let mut i = app.downloads.inner.lock().unwrap();
        std::mem::take(&mut i.paused_for_login)
    };
    if resume {
        set_paused(app, false);
    }
}

pub fn set_paused(app: &AppRef, paused: bool) {
    {
        let mut i = app.downloads.inner.lock().unwrap();
        i.paused = paused;
        i.paused_for_login = false;
        if paused {
            i.signal_active(PAUSE);
        }
    }
    app.downloads.notify.notify_one();
    app.mark_status();
}

async fn run_one(app: AppRef, id: i64) {
    let ctl = app.downloads.inner.lock().unwrap().active.get(&id).map(|a| a.ctl.clone());
    let Some(ctl) = ctl else { return };
    let mut reserved_part: Option<PathBuf> = None;
    let res = download(&app, id, &ctl, &mut reserved_part).await;
    app.persist_rotated_cookie();
    match res {
        Ok(()) => {
            app.downloads.inner.lock().unwrap().active.remove(&id);
            let item: Option<String> = app.db().query_row("SELECT item_id FROM downloadables WHERE id=?", [id], |r| r.get(0)).ok();
            if let Some(item) = item {
                app.item_changed(&item);
            }
        }
        Err(e) => {
            // Re-read ctl in case Cancel arrived while unwinding from Pause.
            let stopped = e.downcast_ref::<Stopped>().map(|s| {
                let cur = ctl.load(Ordering::Relaxed);
                if cur == CANCEL { CANCEL } else { s.0 }
            });
            // An expired login fails every download the same way: pause the queue and keep this one queued,
            // instead of failing the whole queue file by file.
            let stopped = if stopped.is_none() && is_not_logged_in(&e) {
                *app.logged_in.lock().unwrap() = Some(false);
                if pause_for_login(&app) {
                    app.toast("warn", "Downloads paused: your BOOTH login expired. Log in again in Settings → Account and they continue.");
                }
                Some(PAUSE)
            } else {
                stopped
            };
            match stopped {
                Some(PAUSE) => {
                    let db = app.db();
                    let _ = db.execute("UPDATE downloadables SET state='queued' WHERE id=? AND state='downloading'", [id]);
                    let mut i = app.downloads.inner.lock().unwrap();
                    if i.active.remove(&id).is_some() && i.queued_set.insert(id) {
                        i.queue.push_front(id);
                    }
                }
                Some(_) => {
                    // Delete only the `.part` reserved by this run, and do so before releasing `state='downloading'` / `active`.
                    if let Some(p) = reserved_part {
                        let _ = tokio::fs::remove_file(&p).await;
                    }
                    app.downloads.inner.lock().unwrap().active.remove(&id);
                    let db = app.db();
                    // Do not overwrite 'ignored' if the user ignored an active download.
                    let _ = db.execute(
                        "UPDATE downloadables SET state='available', bytes_done=0 WHERE id=? AND state IN ('queued', 'downloading')",
                        [id],
                    );
                }
                None => {
                    app.downloads.inner.lock().unwrap().active.remove(&id);
                    let msg = format!("{e:#}");
                    eprintln!("download {id} failed: {msg}");
                    let db = app.db();
                    // Also from 'queued': a failure before the download starts (e.g. the drive is gone) must not leave
                    // the row queued forever with nothing in the queue.
                    let _ = db.execute(
                        "UPDATE downloadables SET state='failed', error=? WHERE id=? AND state IN ('queued', 'downloading')",
                        params![msg, id],
                    );
                }
            }
        }
    }
    emit_dl(&app, id);
    app.downloads.notify.notify_one();
}

/// Makes a server-provided file name safe for Windows and non-hidden for `scan.rs`.
pub fn sanitize_filename(name: &str, fallback: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    s = s.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).to_string();
    let stem = s.split('.').next().unwrap_or("");
    let reserved = crate::config::is_windows_reserved(stem);
    if s.is_empty() || reserved {
        s = format!("{fallback}{}", if s.is_empty() { String::new() } else { format!("_{s}") });
    }
    if s.chars().count() > 180 || s.len() > 240 {
        let ext = Path::new(&s)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| e.chars().count() <= 20 && e.len() <= 32)
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let max_chars = 180usize.saturating_sub(ext.chars().count());
        let max_bytes = 240usize.saturating_sub(ext.len());
        let mut keep = String::new();
        for c in s.chars() {
            if keep.chars().count() + 1 > max_chars || keep.len() + c.len_utf8() > max_bytes {
                break;
            }
            keep.push(c);
        }
        let keep = keep.trim_end_matches(['.', ' ']);
        s = format!("{keep}{ext}");
    }
    s
}

fn names_equal(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Splits a file name into its stem and extension (with the dot, or empty).
fn split_name(name: &str) -> (&str, String) {
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (stem, ext)
}

fn part_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.part"))
}

fn unique_name(dir: &Path, name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let exists_on_disk = |cand: &str| dir.join(cand).exists() || part_path(dir, cand).exists();
    if !exists_on_disk(name) && !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = split_name(name);
    for n in 1.. {
        let cand = format!("{stem} ({n}){ext}");
        if !exists_on_disk(&cand) && !taken(&cand) {
            return cand;
        }
    }
    unreachable!()
}

/// True if `name` is `preferred` or one of the `stem (n).ext` names `unique_name` derives from it.
fn is_name_variant(name: &str, preferred: &str) -> bool {
    if names_equal(name, preferred) {
        return true;
    }
    let (stem, ext) = split_name(preferred);
    let Some(rest) = name.strip_prefix(stem).and_then(|r| r.strip_prefix(" (")) else { return false };
    let Some(num) = rest.strip_suffix(ext.as_str()).and_then(|r| r.strip_suffix(')')) else { return false };
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

/// Chooses the file name for a download into `dir`. `resume_from` is the name this download used before.
fn pick_name(dir: &Path, preferred: &str, allow_untracked: bool, resume_from: Option<&str>, is_taken: &dyn Fn(&str) -> bool) -> String {
    // This download's own `.part` from an earlier run (pause, retry, restart): keep its name so it resumes.
    if let Some(prev) = resume_from {
        if is_name_variant(prev, preferred) && !is_taken(prev) && !dir.join(prev).exists() && part_path(dir, prev).is_file() {
            return prev.to_string();
        }
    }
    if allow_untracked && dir.join(preferred).exists() && !part_path(dir, preferred).exists() && !is_taken(preferred) {
        return preferred.to_string();
    }
    unique_name(dir, preferred, is_taken)
}

/// Parses `Content-Range: bytes <start>-<end>/<total>` (case-insensitive unit) and verifies the range starts at `expected_start`.
pub(crate) fn parse_content_range(val: &str, expected_start: u64) -> Option<u64> {
    let trimmed = val.trim();
    if !trimmed.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("bytes ")) {
        return None;
    }
    let rest = trimmed[6..].trim();
    let (span, total_str) = rest.split_once('/')?;
    let (start_str, end_str) = span.split_once('-')?;
    let start: u64 = start_str.trim().parse().ok()?;
    let end: u64 = end_str.trim().parse().ok()?;
    let total: u64 = total_str.trim().parse().ok()?;
    if start != expected_start || end < start || end >= total {
        return None;
    }
    Some(total)
}

/// Atomically picks and reserves a unique filename for `id` in `downloadables` under the DB lock,
/// preventing concurrent downloads for the same item from colliding on the same `.part` file.
fn reserve_target_name(
    app: &AppRef,
    id: i64,
    item_id: &str,
    dir: &Path,
    preferred: &str,
    allow_untracked: bool,
    resume_from: Option<&str>,
) -> Result<(String, PathBuf)> {
    let db = app.db();
    let taken: Vec<String> = {
        let mut st = db.prepare(
            "SELECT filename FROM downloadables WHERE item_id=? AND id<>? AND filename IS NOT NULL AND state IN ('done','downloading')",
        )?;
        let v = st.query_map(params![item_id, id], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        v
    };
    let is_taken = |n: &str| taken.iter().any(|t| names_equal(t, n));
    let final_name = pick_name(dir, preferred, allow_untracked, resume_from, &is_taken);
    db.execute("UPDATE downloadables SET filename=?2 WHERE id=?1", params![id, final_name])?;
    Ok((final_name.clone(), dir.join(&final_name)))
}

/// Fails with `Stopped` once the download was told to pause or cancel.
fn check_stop(ctl: &AtomicU8) -> Result<()> {
    let stop = ctl.load(Ordering::Relaxed);
    if stop != RUN {
        return Err(Stopped(stop).into());
    }
    Ok(())
}

async fn sleep_interruptible(dur: Duration, ctl: &Arc<AtomicU8>) -> Result<()> {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        check_stop(ctl)?;
        let rem = deadline.saturating_duration_since(Instant::now());
        tokio::time::sleep(rem.min(Duration::from_millis(200))).await;
    }
    Ok(())
}

fn file_name_from_url(u: &str) -> Option<String> {
    let url = url::Url::parse(u).ok()?;
    let seg = url.path_segments()?.next_back()?;
    let dec = percent_encoding::percent_decode_str(seg).decode_utf8_lossy().to_string();
    (!dec.is_empty()).then_some(dec)
}

fn update_live(app: &AppRef, id: i64, bytes: u64, size: Option<u64>, speed: f64) {
    if let Some(a) = app.downloads.inner.lock().unwrap().active.get_mut(&id) {
        a.bytes = bytes;
        a.size = size;
        a.speed = speed;
    }
}

async fn download(app: &AppRef, id: i64, ctl: &Arc<AtomicU8>, reserved_part: &mut Option<PathBuf>) -> Result<()> {
    let (item_id, label, prev_name, mut prev_size):(String, Option<String>, Option<String>, Option<i64>) = app.db().query_row(
        "SELECT item_id, label, filename, size FROM downloadables WHERE id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let dir = app.paths.item_dir(&item_id).join("Binary");
    tokio::fs::create_dir_all(&dir).await?;
    app.db().execute("UPDATE downloadables SET state='downloading', error=NULL WHERE id=?", [id])?;
    emit_dl(app, id);

    let mut target: Option<(String, PathBuf)> = None;
    let mut last_err = anyhow!("download failed");
    for attempt in 1..=4u32 {
        if attempt > 1 {
            sleep_interruptible(Duration::from_secs([0, 0, 3, 10, 30][attempt as usize]), ctl).await?;
        }
        check_stop(ctl)?;
        let signed = match app.booth.resolve_downloadable(id).await {
            Ok(u) => u,
            Err(e) if e.is::<crate::booth::BoothError>() => return Err(e),
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        if target.is_none() {
            let raw = file_name_from_url(&signed).or(label.clone()).unwrap_or_else(|| format!("download_{id}"));
            let name = sanitize_filename(&raw, &format!("download_{id}"));
            let (res_name, res_path) = reserve_target_name(app, id, &item_id, &dir, &name, false, prev_name.as_deref())?;
            *reserved_part = Some(part_path(&dir, &res_name));
            target = Some((res_name, res_path));
        }
        let (name, path) = target.clone().unwrap();
        let part = part_path(&dir, &name);
        let mut existing = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);

        let mut req = app
            .booth
            .anon
            .get(&signed)
            .header(reqwest::header::ACCEPT_ENCODING, "identity");
        if existing > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={existing}-"));
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = e.into();
                continue;
            }
        };
        let st = resp.status();
        if st == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = tokio::fs::remove_file(&part).await;
            last_err = anyhow!("resume rejected, restarting");
            continue;
        }
        if !st.is_success() {
            last_err = anyhow!("file server answered {st}");
            if st.is_client_error() && st != reqwest::StatusCode::FORBIDDEN && st != reqwest::StatusCode::TOO_MANY_REQUESTS {
                break;
            }
            continue;
        }
        // Files come from the storage host as binary types; a web page here is an error or landing page
        // (e.g. a removed file redirecting to the item), which must not be saved as the finished download.
        let is_html = header(&resp, reqwest::header::CONTENT_TYPE)
            .is_some_and(|ct| ct.trim_start().to_ascii_lowercase().starts_with("text/html"));
        if is_html {
            last_err = anyhow!("BOOTH sent a web page instead of the file; it may have been removed");
            break;
        }
        let resumed = st == reqwest::StatusCode::PARTIAL_CONTENT && existing > 0;
        if !resumed {
            existing = 0;
        }
        let total = if resumed {
            match header(&resp, reqwest::header::CONTENT_RANGE).and_then(|cr| parse_content_range(cr, existing)) {
                Some(t) => Some(t),
                None => {
                    let cr = header(&resp, reqwest::header::CONTENT_RANGE).unwrap_or("<missing>").to_string();
                    drop(resp);
                    let _ = tokio::fs::remove_file(&part).await;
                    last_err = anyhow!("server returned unexpected Content-Range ({cr}), restarting");
                    continue;
                }
            }
        } else {
            resp.content_length()
        };
        // A `.part` left by an earlier run belongs to a file of the size recorded then. If the server's file has a
        // different size now (the creator replaced it), appending would corrupt it: start over.
        if resumed {
            if let (Some(prev), Some(now_total)) = (prev_size, total) {
                if prev as u64 != now_total {
                    drop(resp);
                    let _ = tokio::fs::remove_file(&part).await;
                    last_err = anyhow!("file changed on the server, restarting");
                    continue;
                }
            }
        }

        // If an untracked file/folder already occupies `path`, reserve a distinct name rather than
        // adopting by size alone (different files can share a byte length).
        let (name, path, part) = if path.exists() {
            let (new_name, new_path) = reserve_target_name(app, id, &item_id, &dir, &name, false, None)?;
            target = Some((new_name.clone(), new_path.clone()));
            let new_part = part_path(&dir, &new_name);
            *reserved_part = Some(new_part.clone());
            if resumed {
                // `resp` started at byte `existing` of the old `.part`; abandon it and restart from byte 0 on `new_part`.
                drop(resp);
                let _ = tokio::fs::remove_file(&part).await;
                last_err = anyhow!("target file already existed, restarting under new name");
                continue;
            }
            (new_name, new_path, new_part)
        } else {
            (name, path, part)
        };

        app.db().execute("UPDATE downloadables SET filename=?2, size=?3 WHERE id=?1", params![id, name, total.map(|t| t as i64)])?;
        // The `.part` now belongs to this size, so later retries in this call resume it.
        prev_size = total.map(|t| t as i64);

        let mut file = if resumed {
            tokio::fs::OpenOptions::new().append(true).open(&part).await?
        } else {
            tokio::fs::File::create(&part).await?
        };
        let mut writer = tokio::io::BufWriter::with_capacity(512 * 1024, &mut file);
        let mut stream = resp.bytes_stream();
        let mut bytes = existing;
        let mut last_emit = Instant::now();
        let mut window_start = Instant::now();
        let mut window_bytes = 0u64;
        let mut speed = 0.0f64;
        let mut stream_err = None;
        while let Some(chunk) = stream.next().await {
            let stop = ctl.load(Ordering::Relaxed);
            if stop != RUN {
                writer.flush().await.ok();
                drop(writer);
                drop(file);
                if stop == CANCEL {
                    let _ = tokio::fs::remove_file(&part).await;
                } else {
                    let _ = app.db().execute("UPDATE downloadables SET bytes_done=? WHERE id=?", params![bytes as i64, id]);
                }
                return Err(Stopped(stop).into());
            }
            match chunk {
                Ok(c) => {
                    writer.write_all(&c).await?;
                    bytes += c.len() as u64;
                    window_bytes += c.len() as u64;
                }
                Err(e) => {
                    stream_err = Some(e);
                    break;
                }
            }
            let el = window_start.elapsed();
            if el >= Duration::from_millis(500) {
                let inst = window_bytes as f64 / el.as_secs_f64();
                speed = if speed == 0.0 { inst } else { speed * 0.6 + inst * 0.4 };
                window_start = Instant::now();
                window_bytes = 0;
            }
            if last_emit.elapsed() >= Duration::from_millis(250) {
                last_emit = Instant::now();
                update_live(app, id, bytes, total, speed);
                app.emit(
                    "download",
                    json!({"id": id, "item_id": item_id, "state": "downloading", "bytes_done": bytes, "size": total,
                           "filename": name, "error": null, "speed_bps": speed as u64}),
                );
                app.mark_status();
            }
        }
        writer.flush().await?;
        drop(writer);
        file.sync_all().await.ok();
        drop(file);
        update_live(app, id, bytes, total, 0.0);
        app.db().execute("UPDATE downloadables SET bytes_done=? WHERE id=?", params![bytes as i64, id])?;
        if let Some(e) = stream_err {
            last_err = anyhow!("connection lost: {e}");
            continue;
        }
        if let Some(t) = total {
            if bytes != t {
                last_err = anyhow!("incomplete download ({bytes} of {t} bytes)");
                continue;
            }
        }
        // Never replaces a file that appeared under this name meanwhile (an import, a file the user put there):
        // the download then lands as "name (n)" instead. Retries briefly on antivirus/indexer locks.
        let placed = {
            let (part, path) = (part.clone(), path.clone());
            tokio::task::spawn_blocking(move || crate::fsx::place(&part, &path)).await??
        };
        let name = placed.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
        mark_of_the_web(&placed).await;
        return finish(app, id, &item_id, &name, bytes);
    }
    Err(last_err)
}

/// Tags downloaded files with Windows Mark-of-the-Web (ZoneId=3 / Internet) on NTFS so SmartScreen
/// and shell execution prompts still protect the user. Best-effort (ignored on non-NTFS drives).
#[cfg(windows)]
async fn mark_of_the_web(path: &Path) {
    let mut ads = std::ffi::OsString::from(path.as_os_str());
    ads.push(":Zone.Identifier");
    let _ = tokio::fs::write(PathBuf::from(ads), b"[ZoneTransfer]\r\nZoneId=3\r\n").await;
}

#[cfg(not(windows))]
async fn mark_of_the_web(_path: &Path) {}

fn finish(app: &AppRef, id: i64, item_id: &str, name: &str, size: u64) -> Result<()> {
    let t = now();
    let db = app.db();
    let tx = db.unchecked_transaction()?;
    tx.execute(
        "UPDATE downloadables SET state='done', filename=?2, size=?3, bytes_done=?3, downloaded_at=?4, error=NULL, is_new=0 WHERE id=?1",
        params![id, name, size as i64, t],
    )?;
    tx.execute(
        "INSERT INTO local_files(item_id, name, size, mtime) VALUES(?,?,?,?)
         ON CONFLICT(item_id, name) DO UPDATE SET size=excluded.size, mtime=excluded.mtime",
        params![item_id, name, size as i64, t],
    )?;
    tx.execute("UPDATE items SET first_download_at=COALESCE(first_download_at, ?2) WHERE id=?1", params![item_id, t])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sanitizes() {
        assert_eq!(sanitize_filename("a/b:c?.zip", "x"), "a_b_c_.zip");
        assert_eq!(sanitize_filename("CON.txt", "dl"), "dl_CON.txt");
        assert_eq!(sanitize_filename("  ", "dl"), "dl");
        assert_eq!(sanitize_filename("name. ", "dl"), "name");
        assert_eq!(sanitize_filename(".hidden.zip", "dl"), "hidden.zip");
        let long_ext = format!("a.{}", "x".repeat(250));
        let clean = sanitize_filename(&long_ext, "dl");
        assert!(clean.len() <= 240 && clean.chars().count() <= 180);
    }

    #[test]
    fn name_variants() {
        assert!(is_name_variant("Model.zip", "Model.zip"));
        assert!(is_name_variant("Model (2).zip", "Model.zip"));
        assert!(is_name_variant("Model (12)", "Model"));
        assert!(!is_name_variant("Model (x).zip", "Model.zip"));
        assert!(!is_name_variant("Model ().zip", "Model.zip"));
        assert!(!is_name_variant("Other.zip", "Model.zip"));
        assert!(!is_name_variant("Model (1).rar", "Model.zip"));
    }

    #[test]
    fn resumes_own_part_file() {
        let dir = std::env::temp_dir().join(format!("bm-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let free = |_: &str| false;

        // A paused or interrupted download left Model.zip.part: the next run continues it, not "Model (1).zip".
        std::fs::write(dir.join("Model.zip.part"), b"half").unwrap();
        assert_eq!(pick_name(&dir, "Model.zip", true, Some("Model.zip"), &free), "Model.zip");
        // Without a record of owning it, the .part belongs to someone else.
        assert_eq!(pick_name(&dir, "Model.zip", true, None, &free), "Model (1).zip");
        // Another download of the same item holds that name.
        assert_eq!(pick_name(&dir, "Model.zip", true, Some("Model.zip"), &|n: &str| n == "Model.zip"), "Model (1).zip");

        // The same for a name that was already deduplicated.
        std::fs::write(dir.join("Model (1).zip.part"), b"half").unwrap();
        assert_eq!(pick_name(&dir, "Model.zip", true, Some("Model (1).zip"), &free), "Model (1).zip");
        // A stored name for a different file (the server renamed it) is not resumed.
        assert_eq!(pick_name(&dir, "New.zip", true, Some("Model.zip"), &free), "New.zip");
        // The final file already exists next to the .part: never append to it.
        std::fs::write(dir.join("Model.zip"), b"done").unwrap();
        assert_eq!(pick_name(&dir, "Model.zip", false, Some("Model.zip"), &free), "Model (2).zip");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_content_range_validates_start_offset() {
        assert_eq!(parse_content_range("bytes 100-199/200", 100), Some(200));
        assert_eq!(parse_content_range("Bytes 100-199/200", 100), Some(200));
        assert_eq!(parse_content_range("bytes 0-99/100", 0), Some(100));
        // Wrong start offset must be rejected to prevent corrupting .part
        assert_eq!(parse_content_range("bytes 0-199/200", 100), None);
        assert_eq!(parse_content_range("bytes 101-199/200", 100), None);
        // Unknown total or invalid bounds
        assert_eq!(parse_content_range("bytes 100-199/*", 100), None);
        assert_eq!(parse_content_range("bytes 200-199/300", 200), None);
        assert_eq!(parse_content_range("bytes 100-200/200", 100), None);
        assert_eq!(parse_content_range("items 100-199/200", 100), None);
    }

    #[test]
    fn reserve_target_name_avoids_concurrent_collision() {
        let root = std::env::temp_dir().join(format!("bm-dl-reserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = crate::config::Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        {
            let db = app.db();
            db.execute("INSERT INTO items(id, name, source, added_at) VALUES('100', 'Avatar', 'library', 1)", []).unwrap();
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, state, first_seen) VALUES(1, '100', 'A', 'downloading', 1), (2, '100', 'B', 'downloading', 1)",
                [],
            )
            .unwrap();
        }
        let dir = app.paths.item_dir("100").join("Binary");
        std::fs::create_dir_all(&dir).unwrap();

        let (n1, _) = reserve_target_name(&app, 1, "100", &dir, "Package.zip", true, None).unwrap();
        let (n2, _) = reserve_target_name(&app, 2, "100", &dir, "Package.zip", true, None).unwrap();
        assert_eq!(n1, "Package.zip");
        assert_eq!(n2, "Package (1).zip");

        // Resuming download 1 keeps its own .part name without colliding with download 2.
        std::fs::write(dir.join("Package.zip.part"), b"partial").unwrap();
        let (n1_resume, _) = reserve_target_name(&app, 1, "100", &dir, "Package.zip", true, Some("Package.zip")).unwrap();
        assert_eq!(n1_resume, "Package.zip");

        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enqueue_where_skips_hidden_items() {
        let root = std::env::temp_dir().join(format!("bm-dl-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = crate::config::Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        app.downloads.inner.lock().unwrap().paused = true;
        {
            let db = app.db();
            db.execute(
                "INSERT INTO items(id, name, source, added_at, hidden) VALUES('1', 'Visible', 'library', 1, 0), ('2', 'Hidden', 'library', 2, 1)",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, state, first_seen) VALUES(10, '1', 'vis.zip', 'available', 1), (20, '2', 'hid.zip', 'available', 1)",
                [],
            )
            .unwrap();
        }
        let queued = enqueue_where(&app, "1=1", &[]);
        assert_eq!(queued, 1);
        let vis_state: String = app.db().query_row("SELECT state FROM downloadables WHERE id=10", [], |r| r.get(0)).unwrap();
        let hid_state: String = app.db().query_row("SELECT state FROM downloadables WHERE id=20", [], |r| r.get(0)).unwrap();
        assert_eq!(vis_state, "queued");
        assert_eq!(hid_state, "available");

        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }
}
