//! A sync: read the Booth library, record items and their downloadables, refresh metadata,
//! rescan the disk, recompute relations and queue downloads.

use crate::booth::is_not_logged_in;
use crate::config::AutoDownload;
use crate::db::now;
use crate::library::{parse_page, Card};
use crate::state::AppRef;
use anyhow::{bail, Result};
use futures_util::stream::{self, StreamExt};
use rusqlite::{params, OptionalExtension};
use std::collections::{HashMap, HashSet};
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
            s.last_attempt = Some(finished);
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
        tokio::spawn(crate::shops::fetch_icons(app.clone()));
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
        let mut card_idx: HashMap<u64, usize> = HashMap::new();
        for (phase, base, source) in LIBRARY_SECTIONS {
            check_cancel!(app);
            let got = scrape(app, phase, base).await?;
            for c in got {
                // An item can be both purchased and in free downloads: keep one entry, merge files.
                if let Some(&idx) = card_idx.get(&c.item_id) {
                    merge_into(&mut cards[idx].0, c);
                } else {
                    card_idx.insert(c.item_id, cards.len());
                    cards.push((c, source));
                }
            }
        }
        let app2 = app.clone();
        let (ni, nf) = tokio::task::spawn_blocking(move || record_cards(&app2, &cards)).await??;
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
            if done.is_multiple_of(25) {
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

fn merge_into(existing: &mut Card, card: Card) {
    for d in card.downloads {
        match existing.downloads.iter_mut().find(|e| e.0 == d.0) {
            Some(e) if e.1.is_none() => e.1 = d.1,
            Some(_) => {}
            None => existing.downloads.push(d),
        }
    }
    existing.name = existing.name.take().or(card.name);
    existing.shop = existing.shop.take().or(card.shop);
    existing.thumb = existing.thumb.take().or(card.thumb);
}

async fn scrape(app: &AppRef, phase: &str, base: &str) -> Result<Vec<Card>> {
    let mut out: Vec<Card> = Vec::new();
    let mut index: HashMap<u64, usize> = HashMap::new();
    let mut total_entries = 0usize;
    let mut prev_page_ids: Vec<u64> = Vec::new();
    let mut stale_pages = 0u32;
    let mut page_no = 1u32;
    let mut max_page = 1u32;
    loop {
        check_cancel!(app);
        app.set_phase(phase, format!("Reading {phase} page {page_no}…"), page_no as u64 - 1, max_page as u64);
        let url = if page_no == 1 { base.to_string() } else { format!("{base}?page={page_no}") };
        // A page the previous one promised (pagination said there are more) that is missing or empty means the
        // read failed (error or maintenance page), not that the library ended. Stopping there would mark every
        // item on the later pages as no longer in the library.
        let promised = page_no > 1 && page_no <= max_page;
        let html = match app.booth.fetch_account_page(&url).await {
            Ok(Some(h)) => h,
            Ok(None) if promised => bail!("BOOTH did not send {phase} page {page_no} of {max_page}; try the sync again later"),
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
            if promised {
                bail!("{phase} page {page_no} of {max_page} came back without items; try the sync again later");
            }
            break;
        }
        max_page = max_page.max(page.max_page.unwrap_or(1));
        let cur_page_ids: Vec<u64> = page.cards.iter().map(|c| c.item_id).collect();
        let before = total_entries;
        for c in page.cards {
            if let Some(&idx) = index.get(&c.item_id) {
                let old_len = out[idx].downloads.len();
                merge_into(&mut out[idx], c);
                total_entries += out[idx].downloads.len() - old_len;
            } else {
                total_entries += c.downloads.len() + 1;
                index.insert(c.item_id, out.len());
                out.push(c);
            }
        }
        if total_entries == before {
            stale_pages += 1;
        } else {
            stale_pages = 0;
        }
        // Guard against pages that repeat forever while tolerating a single shifted overlap page.
        let exact_repeat = cur_page_ids == prev_page_ids;
        prev_page_ids = cur_page_ids;
        if exact_repeat || stale_pages >= 2 || (!page.has_next && page_no >= max_page) || page_no >= 2000 {
            break;
        }
        page_no += 1;
    }
    Ok(out)
}

/// Upserts library cards. Returns (new items, new downloadables on already known items).
fn record_cards(app: &AppRef, cards: &[(Card, &'static str)]) -> Result<(usize, usize)> {
    // Pre-read `_BoothPage.json` free-variation downloadables before taking the DB lock/transaction.
    let mut disk_page_ids: HashMap<String, HashSet<i64>> = HashMap::new();
    for (card, _) in cards {
        if card.downloads.is_empty() {
            continue;
        }
        let id = card.item_id.to_string();
        if let Ok(raw) = std::fs::read_to_string(app.paths.item_dir(&id).join("_BoothPage.json")) {
            let ids: HashSet<i64> = crate::items::page_downloadables(&raw).into_iter().map(|(d, _)| d).collect();
            if !ids.is_empty() {
                disk_page_ids.insert(id, ids);
            }
        }
    }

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
                "INSERT OR IGNORE INTO downloadables(id, item_id, label, first_seen, position, is_new, in_card) VALUES(?,?,?,?,?,?,1)",
                params![dl, id, label, t, pos as i64, was_downloaded],
            )?;
            if n > 0 {
                if was_downloaded {
                    new_files += 1;
                }
            } else {
                tx.execute(
                    "UPDATE downloadables SET label=COALESCE(?2, label), position=?3, removed=0, in_card=1, item_id=?4 WHERE id=?1",
                    params![dl, label, pos as i64, id],
                )?;
            }
        }
        // Reconcile files not listed on the library card: free variations on the item page stay active,
        // removed files that are already on disk stay flagged, and removed ghosts with no local copy are pruned.
        if !card.downloads.is_empty() {
            let known: Vec<(i64, bool, String)> = {
                let mut st = tx.prepare("SELECT id, in_page, state FROM downloadables WHERE item_id=?")?;
                let v = st.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
                v
            };
            let unlisted: Vec<(i64, bool, String)> = known.into_iter().filter(|(k, _, _)| !listed.contains(k)).collect();
            let page_ids = disk_page_ids.get(&id);
            for (k, in_page, state) in unlisted {
                if in_page || page_ids.is_some_and(|s| s.contains(&k)) {
                    tx.execute("UPDATE downloadables SET in_page=1, in_card=0, removed=0 WHERE id=?", [k])?;
                } else if matches!(state.as_str(), "done" | "queued" | "downloading") {
                    tx.execute("UPDATE downloadables SET in_card=0, removed=1, is_new=0 WHERE id=?", [k])?;
                } else {
                    tx.execute("DELETE FROM downloadables WHERE id=?", [k])?;
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Paths};
    use crate::state::App;
    use std::path::PathBuf;

    fn test_app(tag: &str) -> (AppRef, PathBuf) {
        let root = std::env::temp_dir().join(format!("bm_sync_test_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        (App::new(paths, conn, Config::default()), root)
    }

    const PAID_WITH_FREE_VAR: &str = r#"{
        "name": "HAYA",
        "price": "6,000 JPY",
        "variations": [
            { "id": 1, "name": "HAYA", "price": 6000, "downloadable": null },
            { "id": 2, "name": "MochiFitter", "price": 0, "downloadable": {
                "musics": [],
                "no_musics": [{ "name": "Haya_MochiFitter_Profile.zip", "url": "https://booth.pm/downloadables/9928351?variation_id=2" }]
            } }
        ]
    }"#;

    #[test]
    fn free_variation_on_paid_item_survives_sync_and_ghost_is_pruned() {
        let (app, root) = test_app("free_var");
        let card = Card {
            item_id: 8973619,
            name: Some("HAYA".into()),
            shop: Some("5incerism".into()),
            thumb: None,
            downloads: vec![(9935474, Some("Haya_V1.1.zip".into()))],
        };
        record_cards(&app, &[(card.clone(), "gift")]).unwrap();
        {
            let db = app.db();
            crate::items::apply_item_json(&db, "8973619", PAID_WITH_FREE_VAR).unwrap();
            // Simulate an old defunct downloadable from BoothDownloader import (not on disk)
            // and an old replaced file that IS on disk.
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, filename, state, first_seen) VALUES(9933128, '8973619', 'Haya_V1.1.zip', 'Haya_V1.1.zip', 'available', 1)",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, filename, state, first_seen) VALUES(9930000, '8973619', 'Haya_V1.0.zip', 'Haya_V1.0.zip', 'done', 1)",
                [],
            )
            .unwrap();
        }
        // Second sync: only 9935474 appears on /library/gifts.
        record_cards(&app, &[(card, "gift")]).unwrap();

        let db = app.db();
        let rows: Vec<(i64, String, bool, bool, bool)> = db
            .prepare("SELECT id, state, removed, in_page, in_card FROM downloadables WHERE item_id='8973619' ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            rows,
            vec![
                // Free variation stays active (not removed)
                (9928351, "available".into(), false, true, false),
                // Old local file kept and marked removed
                (9930000, "done".into(), true, false, false),
                // 9933128 (removed ghost with no local file) was pruned!
                // Current gift file stays active
                (9935474, "available".into(), false, false, true),
            ]
        );

        // Now suppose the creator replaces the free variation on the item page:
        // old free variation (9928351, not downloaded) is pruned, new one (9999999) is added,
        // and the paid gift file (9935474, in_card=1) stays untouched.
        let updated_json = PAID_WITH_FREE_VAR.replace("9928351", "9999999");
        crate::items::apply_item_json(&db, "8973619", &updated_json).unwrap();
        let ids: Vec<(i64, bool)> = db
            .prepare("SELECT id, removed FROM downloadables WHERE item_id='8973619' ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ids, vec![(9930000, true), (9935474, false), (9999999, false)]);
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_heals_existing_db_free_variation_and_prunes_ghost() {
        let (app, root) = test_app("heal_scan");
        let dir = app.paths.item_dir("8973619");
        std::fs::create_dir_all(dir.join("Binary")).unwrap();
        std::fs::write(dir.join("_BoothPage.json"), PAID_WITH_FREE_VAR).unwrap();
        std::fs::write(dir.join("Binary").join("Haya_MochiFitter_Profile.zip"), b"profile").unwrap();
        std::fs::write(dir.join("Binary").join("Haya_V1.1.zip"), b"main").unwrap();
        {
            let db = app.db();
            db.execute(
                "INSERT INTO items(id, booth_id, source, name, added_at, meta_at, in_library) VALUES('8973619', 8973619, 'gift', 'HAYA', 1, 100, 1)",
                [],
            )
            .unwrap();
            // Reproduce the exact pre-fix production DB state (in_page=0, in_card=0):
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, filename, state, removed, first_seen) VALUES(9928351, '8973619', 'Haya_MochiFitter_Profile.zip', 'Haya_MochiFitter_Profile.zip', 'done', 1, 1)",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, filename, state, error, removed, first_seen) VALUES(9933128, '8973619', 'Haya_V1.1.zip', 'Haya_V1.1.zip', 'available', 'Not found on BOOTH', 1, 1)",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO downloadables(id, item_id, label, filename, state, removed, first_seen) VALUES(9935474, '8973619', 'Haya_V1.1.zip', 'Haya_V1.1.zip', 'done', 0, 1)",
                [],
            )
            .unwrap();
        }
        crate::scan::scan_item(&app, "8973619").unwrap();
        let db = app.db();
        let rows: Vec<(i64, String, bool, bool)> = db
            .prepare("SELECT id, state, removed, in_page FROM downloadables WHERE item_id='8973619' ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            rows,
            vec![
                (9928351, "done".into(), false, true),
                (9935474, "done".into(), false, false),
            ]
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }
}
