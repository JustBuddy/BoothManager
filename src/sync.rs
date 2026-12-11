//! A sync: read the Booth library, record items and their downloadables, refresh metadata,
//! rescan the disk, recompute relations and queue downloads.

use crate::booth::is_not_logged_in;
use crate::config::AutoDownload;
use crate::db::now;
use crate::library::{parse_page, Card};
use crate::state::AppRef;
use anyhow::Result;
use futures_util::stream::{self, StreamExt};
use rusqlite::{params, OptionalExtension};
use std::collections::HashSet;
use std::sync::atomic::Ordering;

/// (sync phase, first page URL, item source)
pub const LIBRARY_SECTIONS: [(&str, &str, &str); 3] = [
    ("library", "https://accounts.booth.pm/library", "library"),
    ("gifts", "https://accounts.booth.pm/library/gifts", "gift"),
    ("free", "https://accounts.booth.pm/library/free_downloads", "free"),
];

/// Starts a sync in the background unless one is running. Returns whether it started.
pub fn start(app: &AppRef, full: bool) -> bool {
    {
        let mut s = app.sync.lock().unwrap();
        if s.running {
            return false;
        }
        s.running = true;
        s.last_error = None;
    }
    app.sync_cancel.store(false, Ordering::Relaxed);
    app.mark_status();
    let app = app.clone();
    tokio::spawn(async move {
        let res = run(&app, full).await;
        app.persist_rotated_cookie();
        let finished = now();
        {
            let mut s = app.sync.lock().unwrap();
            s.running = false;
            s.phase = "idle".into();
            s.message.clear();
            s.done = 0;
            s.total = 0;
            match &res {
                Ok(_) => s.last_finished = Some(finished),
                Err(e) => s.last_error = Some(format!("{e:#}")),
            }
        }
        if res.is_ok() {
            let _ = crate::db::kv_set(&app.db(), "last_sync", &finished.to_string());
        }
        match res {
            Ok(msg) => app.toast("success", msg),
            Err(e) if app.cancelled() => app.toast("info", format!("Sync cancelled ({e})")),
            Err(e) => app.toast("error", format!("Sync failed: {e:#}")),
        }
        app.emit("item", serde_json::json!({ "id": "*" }));
        app.mark_status();
        tokio::spawn(crate::thumbs::generate_missing(app.clone()));
        crate::translate::spawn(&app);
    });
    true
}

macro_rules! check_cancel {
    ($app:expr) => {
        if $app.cancelled() {
            anyhow::bail!("cancelled");
        }
    };
}

async fn run(app: &AppRef, full: bool) -> Result<String> {
    // 1. Login
    let mut logged_in = false;
    if app.booth.has_cookie() {
        app.set_phase("login", "Checking BOOTH login…", 0, 0);
        logged_in = app.booth.validate().await?;
        *app.logged_in.lock().unwrap() = Some(logged_in);
        app.persist_rotated_cookie();
        if !logged_in {
            app.toast("warn", "Your BOOTH session expired. Paste a fresh cookie in Settings → Account.");
        }
    }

    // 2. Library pages
    let mut new_items = 0usize;
    let mut new_files = 0usize;
    if logged_in {
        let mut cards: Vec<(Card, &'static str)> = Vec::new();
        for (phase, base, source) in LIBRARY_SECTIONS {
            check_cancel!(app);
            let got = scrape(app, phase, base).await?;
            for c in got {
                // An item can be both purchased and in free downloads: keep one entry, merge files.
                if let Some((existing, _)) = cards.iter_mut().find(|(e, _)| e.item_id == c.item_id) {
                    let mut tmp = vec![existing.clone()];
                    crate::library::merge_card(&mut tmp, c);
                    *existing = tmp.pop().unwrap();
                } else {
                    cards.push((c, source));
                }
            }
        }
        let (ni, nf) = record_cards(app, &cards)?;
        new_items = ni;
        new_files = nf;
    }

    // 3. Disk scan
    check_cancel!(app);
    app.set_phase("scan", "Scanning the Assets folder…", 0, 0);
    {
        let app2 = app.clone();
        tokio::task::spawn_blocking(move || crate::scan::scan(&app2, None)).await??;
    }

    // 4. Metadata + gallery images
    check_cancel!(app);
    let todo: Vec<(String, u64)> = {
        let db = app.db();
        let sql = if full {
            "SELECT id, booth_id FROM items WHERE booth_id IS NOT NULL AND source<>'custom' ORDER BY COALESCE(library_order, 1e9)"
        } else {
            "SELECT id, booth_id FROM items WHERE booth_id IS NOT NULL AND source<>'custom'
               AND (meta_at IS NULL OR meta_at < ?1 OR (source='free' AND in_library=1) OR source='manual')
             ORDER BY COALESCE(library_order, 1e9)"
        };
        let stale = now() - 30 * 86400;
        let mut st = db.prepare(sql)?;
        let rows = if full { st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?.filter_map(|r| r.ok()).collect() }
                   else { st.query_map([stale], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?.filter_map(|r| r.ok()).collect() };
        rows
    };
    let total = todo.len() as u64;
    if total > 0 {
        app.set_phase("metadata", "Fetching item details and images…", 0, total);
        let mut done = 0u64;
        let mut s = stream::iter(todo.into_iter().map(|(id, bid)| {
            let app = app.clone();
            async move {
                if app.cancelled() {
                    return;
                }
                if let Err(e) = crate::items::refresh_item(&app, &id, bid).await {
                    eprintln!("metadata {id}: {e:#}");
                }
            }
        }))
        .buffer_unordered(3);
        while s.next().await.is_some() {
            done += 1;
            app.set_progress(done, total);
            if done % 25 == 0 {
                app.emit("item", serde_json::json!({ "id": "*" }));
            }
        }
        check_cancel!(app);
    }

    // 5. Relations
    app.set_phase("relations", "Linking assets to avatars…", 0, 0);
    {
        let app2 = app.clone();
        tokio::task::spawn_blocking(move || {
            let lang = app2.lang();
            crate::relations::recompute(&app2.db(), &lang)
        })
        .await??;
    }

    // 6. Downloads
    let mut queued = 0;
    if logged_in {
        app.set_phase("downloads", "Queueing downloads…", 0, 0);
        queued = match app.cfg().auto_download {
            AutoDownload::All => crate::downloads::enqueue_where(app, "1", &[]),
            AutoDownload::NewItems => crate::downloads::enqueue_where(app, "i.first_download_at IS NULL", &[]),
            AutoDownload::Off => 0,
        };
    }

    let mut msg = String::from("Sync finished");
    if !logged_in {
        msg = "Library scanned (not logged in to BOOTH, so purchases were not checked)".into();
    } else {
        let mut parts = vec![];
        if new_items > 0 {
            parts.push(format!("{new_items} new item{}", if new_items == 1 { "" } else { "s" }));
        }
        if new_files > 0 {
            parts.push(format!("{new_files} new file{}", if new_files == 1 { "" } else { "s" }));
        }
        if queued > 0 {
            parts.push(format!("{queued} download{} queued", if queued == 1 { "" } else { "s" }));
        }
        if !parts.is_empty() {
            msg = format!("Sync finished: {}", parts.join(", "));
        }
    }
    Ok(msg)
}

async fn scrape(app: &AppRef, phase: &str, base: &str) -> Result<Vec<Card>> {
    let mut out = Vec::new();
    let mut page_no = 1u32;
    let mut max_page = 1u32;
    loop {
        check_cancel!(app);
        app.set_phase(phase, format!("Reading {phase} page {page_no}…"), page_no as u64 - 1, max_page as u64);
        let url = if page_no == 1 { base.to_string() } else { format!("{base}?page={page_no}") };
        let html = match app.booth.fetch_account_page(&url).await {
            Ok(Some(h)) => h,
            Ok(None) => break,
            Err(e) => {
                if is_not_logged_in(&e) {
                    *app.logged_in.lock().unwrap() = Some(false);
                }
                return Err(e);
            }
        };
        let page = parse_page(&html);
        if page.cards.is_empty() {
            if page_no == 1 && phase == "library" && html.contains("users/sign_in") {
                *app.logged_in.lock().unwrap() = Some(false);
                return Err(crate::booth::BoothError::NotLoggedIn.into());
            }
            break;
        }
        max_page = max_page.max(page.max_page.unwrap_or(1));
        let before: usize = out.iter().map(|c: &Card| c.downloads.len() + 1).sum();
        for c in page.cards {
            crate::library::merge_card(&mut out, c);
        }
        let after: usize = out.iter().map(|c| c.downloads.len() + 1).sum();
        // Stop when a page adds nothing new (guards against pages that repeat forever).
        if after == before || (!page.has_next && page_no >= max_page) || page_no >= 2000 {
            break;
        }
        page_no += 1;
    }
    Ok(out)
}

/// Upserts library cards. Returns (new items, new downloadables on already known items).
fn record_cards(app: &AppRef, cards: &[(Card, &'static str)]) -> Result<(usize, usize)> {
    let db = app.db();
    let tx = db.unchecked_transaction()?;
    let t = now();
    let mut new_items = 0;
    let mut new_files = 0;
    let seen: HashSet<String> = cards.iter().map(|(c, _)| c.item_id.to_string()).collect();
    for (order, (card, source)) in cards.iter().enumerate() {
        let id = card.item_id.to_string();
        let existing: Option<Option<i64>> = tx
            .query_row("SELECT first_download_at FROM items WHERE id=?", [&id], |r| r.get(0))
            .optional()?;
        let was_downloaded = matches!(existing, Some(Some(_)));
        if existing.is_none() {
            new_items += 1;
            tx.execute(
                "INSERT INTO items(id, booth_id, source, name, shop_name, card_thumb, added_at, library_order, in_library)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
                params![id, card.item_id as i64, source, card.name.clone().unwrap_or_else(|| format!("#{id}")), card.shop, card.thumb, t, order as i64],
            )?;
        } else {
            tx.execute(
                "UPDATE items SET source=CASE WHEN source='custom' THEN source ELSE ?2 END, library_order=?3, in_library=1,
                    card_thumb=COALESCE(?4, card_thumb),
                    name=CASE WHEN meta_at IS NULL AND ?5 IS NOT NULL THEN ?5 ELSE name END,
                    shop_name=COALESCE(shop_name, ?6)
                 WHERE id=?1",
                params![id, source, order as i64, card.thumb, card.name, card.shop],
            )?;
        }
        let mut listed = HashSet::new();
        for (pos, (dl, label)) in card.downloads.iter().enumerate() {
            listed.insert(*dl);
            let n = tx.execute(
                "INSERT OR IGNORE INTO downloadables(id, item_id, label, first_seen, position, is_new) VALUES(?,?,?,?,?,?)",
                params![dl, id, label, t, pos as i64, was_downloaded],
            )?;
            if n > 0 {
                if was_downloaded {
                    new_files += 1;
                }
            } else {
                tx.execute(
                    "UPDATE downloadables SET label=COALESCE(?2, label), position=?3, removed=0, item_id=?4 WHERE id=?1",
                    params![dl, label, pos as i64, id],
                )?;
            }
        }
        // Files no longer offered by Booth (replaced by an update): keep the local copy, flag the row.
        let known: Vec<i64> = {
            let mut st = tx.prepare("SELECT id FROM downloadables WHERE item_id=? AND removed=0")?;
            let v = st.query_map([&id], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
            v
        };
        for k in known.into_iter().filter(|k| !listed.contains(k)) {
            if !card.downloads.is_empty() {
                tx.execute("UPDATE downloadables SET removed=1, is_new=0 WHERE id=?", [k])?;
            }
        }
    }
    // Items that vanished from the library (refunds, account changes): keep, but mark.
    let all: Vec<String> = {
        let mut st = tx.prepare("SELECT id FROM items WHERE in_library=1")?;
        let v = st.query_map([], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        v
    };
    if !cards.is_empty() {
        for id in all.into_iter().filter(|i| !seen.contains(i)) {
            tx.execute("UPDATE items SET in_library=0, library_order=NULL WHERE id=?", [id])?;
        }
    }
    tx.commit()?;
    Ok((new_items, new_files))
}
