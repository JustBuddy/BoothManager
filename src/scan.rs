//! Scans `Assets/` so the database always reflects what is on disk:
//! files that were deleted or added by hand, custom items, and rebuilding metadata from `_BoothPage.json`.

use crate::db::{now, parse_price};
use crate::items::{apply_item_json, is_image, order_local_images, update_image_info};
use crate::state::AppRef;
use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

struct DbItem {
    source: String,
    meta_at: Option<i64>,
    images: String,
    image_bytes: i64,
    thumb_src: Option<String>,
    thumb_sig: Option<i64>,
    missing_hid: bool,
    first_download_at: Option<i64>,
    shop_url: Option<String>,
}

type DlRow = (i64, Option<String>, Option<String>, String, bool, bool);

struct DiskScan {
    id: String,
    exists: bool,
    booth_id: Option<u64>,
    files: Vec<(String, u64, i64)>,
    descriptor: Option<Value>,
    page_raw: Option<String>,
    page_val: Option<Value>,
    legacy_card: Option<crate::library::Card>,
    created: i64,
    img_present: Vec<String>,
    /// `items::file_sig` of each image, to notice a cover replaced under the same name.
    img_sigs: HashMap<String, i64>,
    img_bytes: u64,
}

fn norm_key(s: &str) -> String {
    #[cfg(windows)]
    {
        s.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.to_string()
    }
}

/// Scans every item folder (or just `only`). Returns the number of folders seen.
pub fn scan(app: &AppRef, only: Option<&str>) -> Result<usize> {
    if let Some(id) = only {
        if let Err(e) = scan_item_with(app, id, true) {
            eprintln!("scan {id}: {e}");
        }
        app.mark_counts_dirty();
        return Ok(1);
    }

    let mut dirs: Vec<String> = Vec::new();
    for e in std::fs::read_dir(&app.paths.assets)?.flatten() {
        if e.file_type().is_ok_and(|t| is_dir_or_link_to_dir(&t, &e.path())) {
            if let Ok(n) = e.file_name().into_string() {
                if !n.starts_with('.') && !n.starts_with('_') {
                    dirs.push(n);
                }
            }
        }
    }
    let on_disk_dirs: HashSet<String> = dirs.iter().cloned().collect();

    // Stage 1: Bulk-preload all relevant DB state in one lock acquisition.
    let (db_items, mut db_files, mut db_dls, known_shops, unindexed) = {
        let db = app.db();
        let mut items_map: HashMap<String, DbItem> = HashMap::new();
        {
            let mut st = db.prepare(
                "SELECT id, source, meta_at, images, image_bytes, thumb_src, missing_hid, first_download_at, shop_url, thumb_sig FROM items",
            )?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    DbItem {
                        source: r.get(1)?,
                        meta_at: r.get(2)?,
                        images: r.get(3)?,
                        image_bytes: r.get(4)?,
                        thumb_src: r.get(5)?,
                        thumb_sig: r.get(9)?,
                        missing_hid: r.get(6)?,
                        first_download_at: r.get(7)?,
                        shop_url: r.get(8)?,
                    },
                ))
            })?;
            for row in rows {
                let (id, item) = row?;
                items_map.insert(id, item);
            }
        }
        let mut files_map: HashMap<String, HashSet<(String, i64, i64)>> = HashMap::new();
        {
            let mut st = db.prepare("SELECT item_id, name, size, mtime FROM local_files")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))?;
            for row in rows {
                let (item_id, name, size, mtime) = row?;
                files_map.entry(item_id).or_default().insert((name, size, mtime));
            }
        }
        let mut dls_map: HashMap<String, Vec<DlRow>> = HashMap::new();
        {
            let mut st = db.prepare(
                "SELECT item_id, id, filename, label, state, removed, in_page FROM downloadables ORDER BY item_id, removed, position, id",
            )?;
            let rows = st.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            })?;
            for row in rows {
                let (item_id, dl) = row?;
                dls_map.entry(item_id).or_default().push(dl);
            }
        }
        let known_shops: HashSet<String> = {
            let mut st = db.prepare("SELECT url FROM shops")?;
            let v = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            v
        };
        let unindexed: HashSet<String> = {
            let mut st = db.prepare("SELECT id FROM items WHERE id NOT IN (SELECT id FROM items_fts)")?;
            let v = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            v
        };
        (items_map, files_map, dls_map, known_shops, unindexed)
    };

    // Guard against an unplugged drive or wrong folder before mutating anything.
    let expected: Vec<&String> = db_items
        .iter()
        .filter(|(id, item)| {
            matches!(item.source.as_str(), "local" | "custom")
                || db_dls.get(*id).is_some_and(|v| v.iter().any(|d| d.3 == "done"))
        })
        .map(|(id, _)| id)
        .collect();
    let missing = expected.iter().filter(|id| !on_disk_dirs.contains(**id)).count();
    if assets_look_gone(expected.len(), missing) {
        anyhow::bail!(
            "The Assets folder ({}) looks empty or unreachable: {missing} of {} item folders are missing. \
             Nothing was changed. Check that the drive is connected and that BoothManager uses the right folder.",
            app.paths.assets.display(),
            expected.len()
        );
    }

    // Items in the DB whose folder is gone still need their file state reset.
    for id in db_items.keys() {
        if !on_disk_dirs.contains(id) {
            dirs.push(id.clone());
        }
    }
    let total = dirs.len();
    if total == 0 {
        return Ok(0);
    }

    // Stage 2: Parallel filesystem scan (single read_dir per folder, skip unchanged _BoothPage.json).
    // On network drives, cap concurrency at 4 to get SMB pipelining without thrashing a remote HDD.
    let max_workers = if crate::config::is_network_path(&app.paths.assets) { 4 } else { 16 };
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(4, max_workers).min(total);
    let next_idx = AtomicUsize::new(0);
    let done_cnt = AtomicUsize::new(0);
    let mut results: Vec<Option<DiskScan>> = (0..total).map(|_| None).collect();

    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let dirs = &dirs;
            let db_items = &db_items;
            let db_dls = &db_dls;
            let known_shops = &known_shops;
            let next_idx = &next_idx;
            let done_cnt = &done_cnt;
            handles.push(s.spawn(move || {
                let mut local_out: Vec<(usize, DiskScan)> = Vec::new();
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= dirs.len() {
                        break;
                    }
                    let id = &dirs[idx];
                    if !crate::config::valid_id(id) {
                        continue;
                    }
                    let db_item = db_items.get(id);
                    let dls = db_dls.get(id);
                    match scan_dir_fs(app, id, db_item, dls, known_shops) {
                        Ok(scanned) => local_out.push((idx, scanned)),
                        // Leave the item as it is: an unreadable folder is not an empty or missing one.
                        Err(e) => eprintln!("scan {id}: skipped, folder could not be read: {e}"),
                    }
                    let done = done_cnt.fetch_add(1, Ordering::Relaxed) + 1;
                    if done.is_multiple_of(16) || done == total {
                        app.set_progress(done as u64, total as u64);
                    }
                }
                local_out
            }));
        }
        for h in handles {
            if let Ok(chunk) = h.join() {
                for (idx, item) in chunk {
                    results[idx] = Some(item);
                }
            }
        }
    });

    // Stage 3: Apply only real diffs in a single SQLite transaction (0 writes on an unchanged library).
    let mut needs_write: Vec<DiskScan> = Vec::new();
    for ds in results.into_iter().flatten() {
        let id = &ds.id;
        let db_item = db_items.get(id);
        let stored_files = db_files.get(id);
        let dls = db_dls.get(id);
        let must_reindex = unindexed.contains(id);

        if is_unchanged(&ds, db_item, stored_files, dls, must_reindex) {
            continue;
        }
        needs_write.push(ds);
    }

    if !needs_write.is_empty() {
        let lang = app.lang();
        let db = app.db();
        let changes_start = db.total_changes();
        let tx = db.unchecked_transaction()?;
        let mut to_reindex: Vec<String> = Vec::new();
        for ds in needs_write {
            let id = ds.id.clone();
            let db_item = db_items.get(&id);
            let stored_files = db_files.remove(&id).unwrap_or_default();
            let dls = db_dls.remove(&id).unwrap_or_default();
            let must_reindex = unindexed.contains(&id);
            tx.execute_batch("SAVEPOINT scan_item")?;
            match apply_scanned_item(&tx, &ds, db_item, stored_files, dls, must_reindex) {
                Ok(reindex) => {
                    tx.execute_batch("RELEASE scan_item")?;
                    if reindex {
                        to_reindex.push(id);
                    }
                }
                Err(e) => {
                    // Undo this item's partial writes; the others in the batch still commit.
                    tx.execute_batch("ROLLBACK TO scan_item; RELEASE scan_item")?;
                    eprintln!("scan {id}: {e}");
                }
            }
        }
        for id in &to_reindex {
            if let Err(e) = crate::db::reindex(&tx, id, &lang) {
                eprintln!("reindex {id}: {e}");
            }
        }
        tx.commit()?;
        if db.total_changes() != changes_start {
            app.mark_counts_dirty();
        }
    }
    Ok(total)
}

fn scan_dir_fs(
    app: &AppRef,
    id: &str,
    db_item: Option<&DbItem>,
    dls: Option<&Vec<DlRow>>,
    known_shops: &HashSet<String>,
) -> std::io::Result<DiskScan> {
    let dir = app.paths.item_dir(id);
    let booth_id: Option<u64> = id.parse().ok();
    let mut has_binary = false;
    let mut has_descriptor = false;
    let mut has_page_json = false;
    let mut has_legacy_card = false;
    let mut img_present = Vec::new();
    let mut img_sigs = HashMap::new();
    let mut img_bytes = 0u64;

    let exists = match std::fs::read_dir(&dir) {
        Ok(rd) => {
            for e in rd {
                let e = e?;
                let ft = e.file_type()?;
                let Ok(name) = e.file_name().into_string() else { continue };
                if is_dir_or_link_to_dir(&ft, &e.path()) {
                    if name == "Binary" {
                        has_binary = true;
                    }
                } else if ft.is_file() {
                    match name.as_str() {
                        "item_descriptor.json" => has_descriptor = true,
                        "_BoothPage.json" => has_page_json = true,
                        "_BoothInnerHtmlList.json" => has_legacy_card = true,
                        _ if !name.starts_with('.') && is_image(&name) => {
                            if let Ok(md) = e.metadata() {
                                img_bytes += md.len();
                                img_sigs.insert(name.clone(), crate::items::file_sig(&md));
                            }
                            img_present.push(name);
                        }
                        _ => {}
                    }
                }
            }
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };

    let mut files = Vec::new();
    if exists && has_binary {
        let bin = dir.join("Binary");
        list_files(&bin, &bin, &mut files)?;
    }

    let descriptor = if exists && has_descriptor {
        std::fs::read_to_string(dir.join("item_descriptor.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    } else {
        None
    };

    let meta_missing = db_item.is_none_or(|i| i.meta_at.is_none());
    let shop_missing = db_item.is_some_and(|i| {
        i.shop_url.as_deref().is_some_and(|u| !known_shops.contains(u))
            || (i.shop_url.is_none() && known_shops.is_empty())
    });
    let needs_page_heal = dls.is_some_and(|list| list.iter().any(|d| d.4 && !d.5));
    let need_page = exists && booth_id.is_some() && has_page_json && (meta_missing || shop_missing || needs_page_heal);

    let (page_raw, page_val) = if need_page {
        match std::fs::read_to_string(dir.join("_BoothPage.json")).ok() {
            Some(raw) => {
                let val = serde_json::from_str::<Value>(&raw).ok();
                (Some(raw), val)
            }
            None => (None, None),
        }
    } else {
        (None, None)
    };

    let legacy_card = if exists && booth_id.is_some() && meta_missing && !has_page_json && has_legacy_card {
        std::fs::read_to_string(dir.join("_BoothInnerHtmlList.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .and_then(|parts| {
                let html = format!("<html><body><div>{}</div></body></html>", parts.join(""));
                crate::library::parse_page(&html).cards.into_iter().find(|c| Some(c.item_id) == booth_id)
            })
    } else {
        None
    };

    let need_created = db_item.is_none() || (!files.is_empty() && db_item.is_some_and(|i| i.first_download_at.is_none()));
    let created = if exists && need_created {
        std::fs::metadata(&dir)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_else(now)
    } else {
        0
    };

    Ok(DiskScan {
        id: id.to_string(),
        exists,
        booth_id,
        files,
        descriptor,
        page_raw,
        page_val,
        legacy_card,
        created,
        img_present,
        img_sigs,
        img_bytes,
    })
}

fn is_unchanged(
    ds: &DiskScan,
    db_item: Option<&DbItem>,
    stored_files: Option<&HashSet<(String, i64, i64)>>,
    dls: Option<&Vec<DlRow>>,
    must_reindex: bool,
) -> bool {
    if must_reindex || !ds.exists || ds.descriptor.is_some() || ds.page_raw.is_some() || ds.legacy_card.is_some() {
        return false;
    }
    let Some(item) = db_item else { return false };
    if item.missing_hid || item.meta_at.is_none() {
        return false;
    }
    if !ds.files.is_empty() && item.first_download_at.is_none() {
        return false;
    }
    // Check local_files match
    let stored_len = stored_files.map_or(0, HashSet::len);
    if ds.files.len() != stored_len {
        return false;
    }
    if let Some(sf) = stored_files {
        for (n, s, m) in &ds.files {
            if !sf.contains(&(n.clone(), *s as i64, *m)) {
                return false;
            }
        }
    }
    // Check downloadables state against files on disk
    if let Some(dls) = dls {
        let present: HashSet<String> = ds.files.iter().map(|(n, _, _)| norm_key(n)).collect();
        let mut claimed: HashSet<String> = HashSet::new();
        for (_, filename, _, state, _, _) in dls {
            if state == "done" {
                if let Some(f) = filename {
                    claimed.insert(norm_key(f));
                }
            }
        }
        for (_, filename, label, state, removed, _) in dls {
            match state.as_str() {
                "done" => {
                    if !filename.as_deref().is_some_and(|f| present.contains(&norm_key(f))) {
                        return false;
                    }
                }
                "available" | "failed" if !*removed => {
                    let can_adopt = filename.iter().chain(label.iter()).any(|n| {
                        let k = norm_key(n);
                        !claimed.contains(&k) && present.contains(&k)
                    });
                    if can_adopt {
                        return false;
                    }
                }
                _ => {}
            }
            if *removed && !matches!(state.as_str(), "done" | "queued" | "downloading") {
                return false;
            }
        }
    }
    // Check image_bytes and thumb_src
    if ds.img_bytes as i64 != item.image_bytes {
        return false;
    }
    let remote: Vec<String> = if item.images.len() > 2 { serde_json::from_str(&item.images).unwrap_or_default() } else { Vec::new() };
    let ordered = order_local_images(ds.img_present.clone(), &remote);
    let cover = ordered.first();
    cover == item.thumb_src.as_ref() && cover.and_then(|c| ds.img_sigs.get(c)).copied() == item.thumb_sig
}

fn apply_scanned_item(
    tx: &rusqlite::Transaction<'_>,
    ds: &DiskScan,
    db_item: Option<&DbItem>,
    stored: HashSet<(String, i64, i64)>,
    dls: Vec<DlRow>,
    must_reindex: bool,
) -> Result<bool> {
    let id = ds.id.as_str();
    if !ds.exists {
        match db_item {
            None => return Ok(false),
            Some(item) if item.source == "local" || item.source == "custom" => {
                tx.execute("UPDATE items SET hidden=1, missing_hid=1 WHERE id=? AND hidden=0", [id])?;
                return Ok(false);
            }
            _ => {}
        }
    }
    if ds.exists && db_item.is_some_and(|i| i.missing_hid) {
        tx.execute("UPDATE items SET hidden=0, missing_hid=0 WHERE id=? AND missing_hid=1", [id])?;
    }
    if db_item.is_none() {
        let source = if ds.descriptor.is_some() || ds.booth_id.is_none() { "custom" } else { "local" };
        tx.execute(
            "INSERT INTO items(id, booth_id, source, name, added_at) VALUES(?,?,?,?,?)",
            params![id, ds.booth_id.map(|b| b as i64), source, id, ds.created],
        )?;
    }
    let meta_missing = db_item.is_none_or(|i| i.meta_at.is_none());
    if !meta_missing {
        if let Some(v) = &ds.page_val {
            let _ = crate::shops::insert_from_json(tx, v);
        }
    }
    let changes_before = tx.total_changes();
    let mut images_updated = false;
    if let Some(d) = &ds.descriptor {
        apply_descriptor(tx, id, d)?;
    } else if ds.booth_id.is_none() && db_item.is_none() {
        tx.execute("UPDATE items SET meta_at=? WHERE id=?", params![now(), id])?;
    } else if meta_missing {
        if let Some(raw) = &ds.page_raw {
            if apply_item_json(tx, id, raw).is_ok() {
                tx.execute("UPDATE items SET meta_at=NULL WHERE id=?", [id])?;
                images_updated = true;
            }
        } else if let Some(card) = &ds.legacy_card {
            tx.execute(
                "UPDATE items SET name=COALESCE(?2, name), shop_name=COALESCE(?3, shop_name),
                    card_thumb=COALESCE(?4, card_thumb), delisted=1 WHERE id=?1",
                params![id, card.name, card.shop, card.thumb],
            )?;
            for (pos, (dl, label)) in card.downloads.iter().enumerate() {
                tx.execute(
                    "INSERT INTO downloadables(id, item_id, label, first_seen, position) VALUES(?,?,?,?,?)
                     ON CONFLICT(id) DO UPDATE SET label=COALESCE(downloadables.label, excluded.label)",
                    params![dl, id, label, now(), pos as i64],
                )?;
            }
        }
    } else if let Some(v) = &ds.page_val {
        let _ = crate::items::sync_page_downloadables(tx, id, v, false);
    }

    let text_changed = db_item.is_none() || tx.total_changes() != changes_before;

    let on_disk: HashSet<(String, i64, i64)> = ds.files.iter().map(|(n, s, m)| (n.clone(), *s as i64, *m)).collect();
    for (name, _, _) in stored.difference(&on_disk) {
        tx.execute("DELETE FROM local_files WHERE item_id=? AND name=?", params![id, name])?;
    }
    for (name, size, mtime) in on_disk.difference(&stored) {
        tx.execute(
            "INSERT OR REPLACE INTO local_files(item_id, name, size, mtime) VALUES(?,?,?,?)",
            params![id, name, size, mtime],
        )?;
    }

    let present: HashMap<String, (&str, u64)> = ds.files.iter().map(|(n, s, _)| (norm_key(n), (n.as_str(), *s))).collect();
    let mut claimed: HashSet<String> = HashSet::new();
    for (_, filename, _, state, _, _) in &dls {
        if state == "done" {
            if let Some(f) = filename {
                claimed.insert(norm_key(f));
            }
        }
    }
    for (dl_id, filename, label, state, removed, _) in &dls {
        match state.as_str() {
            "done" => {
                let ok = filename.as_deref().is_some_and(|f| present.contains_key(&norm_key(f)));
                if !ok {
                    if *removed {
                        tx.execute("DELETE FROM downloadables WHERE id=?", [dl_id])?;
                    } else {
                        tx.execute(
                            "UPDATE downloadables SET state='available', bytes_done=0, downloaded_at=NULL WHERE id=?",
                            [dl_id],
                        )?;
                    }
                }
            }
            "available" | "failed" if !*removed => {
                let cand = filename.iter().chain(label.iter()).find_map(|n| {
                    let k = norm_key(n);
                    (!claimed.contains(&k)).then(|| present.get(&k).copied().map(|(actual, sz)| (k, actual, sz))).flatten()
                });
                if let Some((k, actual, size)) = cand {
                    tx.execute(
                        "UPDATE downloadables SET state='done', filename=?2, size=COALESCE(size, ?3), bytes_done=?3, error=NULL,
                            is_new=0 WHERE id=?1",
                        params![dl_id, actual, size as i64],
                    )?;
                    claimed.insert(k);
                }
            }
            _ => {}
        }
    }
    tx.execute(
        "DELETE FROM downloadables WHERE item_id=? AND removed=1 AND state NOT IN ('done','queued','downloading')",
        [id],
    )?;
    if !ds.files.is_empty() && db_item.is_none_or(|i| i.first_download_at.is_none()) {
        tx.execute("UPDATE items SET first_download_at=?2 WHERE id=?1 AND first_download_at IS NULL", params![id, ds.created])?;
    }

    // Update image_bytes & thumb_src from the already-read directory entries.
    let images_raw: String = if images_updated {
        tx.query_row("SELECT images FROM items WHERE id=?", [id], |r| r.get(0)).unwrap_or_default()
    } else {
        db_item.map(|i| i.images.clone()).unwrap_or_default()
    };
    let remote: Vec<String> = if images_raw.len() > 2 { serde_json::from_str(&images_raw).unwrap_or_default() } else { Vec::new() };
    let local = order_local_images(ds.img_present.clone(), &remote);
    let src = local.first().cloned();
    let sig = src.as_ref().and_then(|s| ds.img_sigs.get(s)).copied();
    crate::items::write_cover(tx, id, ds.img_bytes as i64, src.as_deref(), sig)?;

    Ok(must_reindex || text_changed)
}

/// Nearly every folder that should exist is gone: the Assets folder is missing, not a few items.
fn assets_look_gone(expected: usize, missing: usize) -> bool {
    expected >= 5 && missing * 10 >= expected * 9
}

/// A folder, or a junction/symlink to one (an item folder moved to another drive). `DirEntry::file_type`
/// does not follow links, and junctions are not `is_dir()` there. Links inside an item are not followed
/// by `list_files`, which keeps loops out.
fn is_dir_or_link_to_dir(ft: &std::fs::FileType, path: &Path) -> bool {
    ft.is_dir() || (ft.is_symlink() && path.is_dir())
}

/// Lists the files under `dir`. A missing `dir` has no files; any other read error is returned, because
/// treating an unreadable folder as empty would reset the item's downloads (SMB hiccup, antivirus lock).
fn list_files(dir: &Path, base: &Path, out: &mut Vec<(String, u64, i64)>) -> std::io::Result<()> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && dir == base => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in rd {
        let e = e?;
        let p = e.path();
        let ft = e.file_type()?;
        if ft.is_dir() {
            list_files(&p, base, out)?;
        } else if ft.is_file() {
            let name = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            if name.ends_with(".part") || name.ends_with(".bm-import.tmp") || name.split('/').any(|s| s.starts_with('.')) {
                continue;
            }
            let md = e.metadata()?;
            let size = md.len();
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push((name, size, mtime));
        }
    }
    Ok(())
}

pub fn scan_item(app: &AppRef, id: &str) -> Result<()> {
    scan_item_with(app, id, true)
}

/// Scans one item without rebuilding its FTS row (for bulk callers like `import::run` that call `reindex_all` next).
pub fn scan_item_no_reindex(app: &AppRef, id: &str) -> Result<()> {
    scan_item_with(app, id, false)
}

/// Writes only what differs from the disk: an unchanged item costs no database writes, which keeps
/// startup fast on a network drive. `do_reindex` rebuilds its search row when true.
fn scan_item_with(app: &AppRef, id: &str, do_reindex: bool) -> Result<()> {
    if !crate::config::valid_id(id) {
        anyhow::bail!("invalid item id");
    }
    let dir = app.paths.item_dir(id);
    let exists = match std::fs::metadata(&dir) {
        Ok(m) => m.is_dir(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(anyhow::Error::from(e).context("item folder could not be read")),
    };
    let booth_id: Option<u64> = id.parse().ok();

    // Read the filesystem before taking the DB lock. An unreadable folder changes nothing.
    let mut files = Vec::new();
    if exists {
        list_files(&dir.join("Binary"), &dir.join("Binary"), &mut files).context("item folder could not be read")?;
    }
    let descriptor: Option<Value> = std::fs::read_to_string(dir.join("item_descriptor.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let page_json = if booth_id.is_some() { std::fs::read_to_string(dir.join("_BoothPage.json")).ok() } else { None };
    let legacy_card = if booth_id.is_some() && page_json.is_none() {
        std::fs::read_to_string(dir.join("_BoothInnerHtmlList.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .and_then(|parts| {
                let html = format!("<html><body><div>{}</div></body></html>", parts.join(""));
                crate::library::parse_page(&html).cards.into_iter().find(|c| Some(c.item_id) == booth_id)
            })
    } else {
        None
    };
    let created = std::fs::metadata(&dir)
        .and_then(|m| m.created().or_else(|_| m.modified()))
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or_else(now);

    {
        let db = app.db();
        let row: Option<(String, Option<i64>)> = db
            .query_row("SELECT source, meta_at FROM items WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;

        if !exists {
            match row {
                None => return Ok(()),
                Some((src, _)) if src == "local" || src == "custom" => {
                    // Hidden, not deleted: links, labels, names and notes come back with the folder.
                    // Deleting for good is "Remove from library" / "Delete item".
                    db.execute("UPDATE items SET hidden=1, missing_hid=1 WHERE id=? AND hidden=0", [id])?;
                    return Ok(());
                }
                _ => {}
            }
        }

        if exists {
            // Its folder is back: undo the scan's own hiding (never one the user chose).
            db.execute("UPDATE items SET hidden=0, missing_hid=0 WHERE id=? AND missing_hid=1", [id])?;
        }
        if row.is_none() {
            let source = if descriptor.is_some() || booth_id.is_none() { "custom" } else { "local" };
            db.execute(
                "INSERT INTO items(id, booth_id, source, name, added_at) VALUES(?,?,?,?,?)",
                params![id, booth_id.map(|b| b as i64), source, id, created],
            )?;
        }
        let page_val: Option<Value> = page_json.as_deref().and_then(|raw| serde_json::from_str(raw).ok());
        let meta_missing = row.as_ref().is_none_or(|(_, m)| m.is_none());
        if !meta_missing {
            // Shops missing from the table come from the saved page (applying it below records them too).
            if let Some(v) = &page_val {
                let _ = crate::shops::insert_from_json(&db, v);
            }
        }
        // Only the item's own text feeds the search index; a new row always needs one.
        let changes_before = db.total_changes();

        if let Some(d) = &descriptor {
            apply_descriptor(&db, id, d)?;
        } else if booth_id.is_none() && row.is_none() {
            db.execute("UPDATE items SET meta_at=? WHERE id=?", params![now(), id])?;
        } else if meta_missing {
            if let Some(raw) = &page_json {
                if apply_item_json(&db, id, raw).is_ok() {
                    // Metadata from disk, but still refresh from Booth on the next sync.
                    db.execute("UPDATE items SET meta_at=NULL WHERE id=?", [id])?;
                }
            } else if let Some(card) = &legacy_card {
                // BoothDownloader saved the library card because the item page was gone.
                db.execute(
                    "UPDATE items SET name=COALESCE(?2, name), shop_name=COALESCE(?3, shop_name),
                        card_thumb=COALESCE(?4, card_thumb), delisted=1 WHERE id=?1",
                    params![id, card.name, card.shop, card.thumb],
                )?;
                for (pos, (dl, label)) in card.downloads.iter().enumerate() {
                    db.execute(
                        "INSERT INTO downloadables(id, item_id, label, first_seen, position) VALUES(?,?,?,?,?)
                         ON CONFLICT(id) DO UPDATE SET label=COALESCE(downloadables.label, excluded.label)",
                        params![dl, id, label, now(), pos as i64],
                    )?;
                }
            }
        } else if let Some(v) = &page_val {
            // Keep free-variation downloadables from _BoothPage.json marked active across library syncs.
            let _ = crate::items::sync_page_downloadables(&db, id, v, false);
        }

        // Local files don't feed the search index; everything above might.
        let _text_changed = row.is_none() || db.total_changes() != changes_before;

        // Local files: only the rows that differ from the disk.
        let tx = db.unchecked_transaction()?;
        let stored: HashSet<(String, i64, i64)> = {
            let mut st = tx.prepare("SELECT name, size, mtime FROM local_files WHERE item_id=?")?;
            let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
            rows
        };
        let on_disk: HashSet<(String, i64, i64)> = files.iter().map(|(n, s, m)| (n.clone(), *s as i64, *m)).collect();
        for (name, _, _) in stored.difference(&on_disk) {
            tx.execute("DELETE FROM local_files WHERE item_id=? AND name=?", params![id, name])?;
        }
        for (name, size, mtime) in on_disk.difference(&stored) {
            tx.execute(
                "INSERT OR REPLACE INTO local_files(item_id, name, size, mtime) VALUES(?,?,?,?)",
                params![id, name, size, mtime],
            )?;
        }
        let norm_key = |s: &str| -> String {
            #[cfg(windows)]
            {
                s.to_ascii_lowercase()
            }
            #[cfg(not(windows))]
            {
                s.to_string()
            }
        };
        let present: HashMap<String, (&str, u64)> = files.iter().map(|(n, s, _)| (norm_key(n), (n.as_str(), *s))).collect();

        // Downloads whose file disappeared go back to "available" (or are pruned if removed from Booth).
        type DlRow = (i64, Option<String>, Option<String>, String, bool);
        let dls: Vec<DlRow> = {
            let mut st = tx.prepare("SELECT id, filename, label, state, removed FROM downloadables WHERE item_id=? ORDER BY removed, position, id")?;
            let rows = st
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let mut claimed: HashSet<String> = HashSet::new();
        for (_, filename, _, state, _) in &dls {
            if state == "done" {
                if let Some(f) = filename {
                    claimed.insert(norm_key(f));
                }
            }
        }
        for (dl_id, filename, label, state, removed) in &dls {
            match state.as_str() {
                "done" => {
                    let ok = filename.as_deref().is_some_and(|f| present.contains_key(&norm_key(f)));
                    if !ok {
                        if *removed {
                            tx.execute("DELETE FROM downloadables WHERE id=?", [dl_id])?;
                        } else {
                            tx.execute(
                                "UPDATE downloadables SET state='available', bytes_done=0, downloaded_at=NULL WHERE id=?",
                                [dl_id],
                            )?;
                        }
                    }
                }
                "available" | "failed" if !*removed => {
                    // Adopt a file that is already there (e.g. downloaded earlier by another tool).
                    let cand = filename
                        .iter()
                        .chain(label.iter())
                        .find_map(|n| {
                            let k = norm_key(n);
                            (!claimed.contains(&k)).then(|| present.get(&k).copied().map(|(actual, sz)| (k, actual, sz))).flatten()
                        });
                    if let Some((k, actual, size)) = cand {
                        tx.execute(
                            // downloaded_at stays NULL: adopted files are not downloads and
                            // must not flood the "Recently completed" list after an import.
                            "UPDATE downloadables SET state='done', filename=?2, size=COALESCE(size, ?3), bytes_done=?3, error=NULL,
                                is_new=0 WHERE id=?1",
                            params![dl_id, actual, size as i64],
                        )?;
                        claimed.insert(k);
                    }
                }
                _ => {}
            }
        }
        // Prune rows that Booth no longer offers and that have no local copy on disk.
        tx.execute(
            "DELETE FROM downloadables WHERE item_id=? AND removed=1 AND state NOT IN ('done','queued','downloading')",
            [id],
        )?;
        if !files.is_empty() {
            tx.execute("UPDATE items SET first_download_at=?2 WHERE id=?1 AND first_download_at IS NULL", params![id, created])?;
        }
        tx.commit()?;
        if do_reindex {
            crate::db::reindex(&db, id, &app.lang())?;
        }
    }
    update_image_info(app, id);
    Ok(())
}

/// `item_descriptor.json` for items that don't come from Booth (same format as BoothDownloader-web).
fn apply_descriptor(db: &rusqlite::Connection, id: &str, d: &Value) -> Result<()> {
    let s = |k: &str| d.get(k).and_then(Value::as_str).map(str::to_string);
    let price = match d.get("price") {
        Some(Value::Number(n)) => Some(format!("{n} JPY")),
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let (pv, pc) = price.as_deref().map(parse_price).unwrap_or((None, None));
    let tags: Vec<String> = d
        .get("tags")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|t| t.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    db.execute(
        "UPDATE items SET source='custom', name=?2, shop_name=?3, shop_url=?4, description=?5, tags=?6, is_avatar=?7, is_adult=?8,
            price=?9, price_value=?10, price_currency=?11, url=?12, wish_count=?13, meta_at=?14 WHERE id=?1
            AND (source IS NOT 'custom' OR name IS NOT ?2 OR shop_name IS NOT ?3 OR shop_url IS NOT ?4 OR description IS NOT ?5
              OR tags IS NOT ?6 OR is_avatar IS NOT ?7 OR is_adult IS NOT ?8 OR price IS NOT ?9 OR price_value IS NOT ?10
              OR price_currency IS NOT ?11 OR url IS NOT ?12 OR wish_count IS NOT ?13 OR meta_at IS NULL)",
        params![
            id,
            s("name").unwrap_or_else(|| id.to_string()),
            s("author"),
            s("shop_url").or_else(|| s("author_url")),
            s("description"),
            serde_json::to_string(&tags)?,
            d.get("is_avatar").and_then(Value::as_bool).unwrap_or(false),
            d.get("is_adult").and_then(Value::as_bool).unwrap_or(false),
            price,
            pv,
            pc,
            s("url"),
            d.get("wish_count").and_then(Value::as_i64),
            now(),
        ],
    )?;
    if let Some(rel) = d.get("related_booth_ids").and_then(Value::as_array) {
        for r in rel {
            let t = match r {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            db.execute("INSERT OR IGNORE INTO relations(src, dst, kind) VALUES(?,?,'manual')", params![id, t])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_folder_is_an_error_not_empty() {
        let dir = std::env::temp_dir().join(format!("bm-listfiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.zip"), b"a").unwrap();
        std::fs::write(dir.join("sub").join("b.zip"), b"b").unwrap();
        let mut out = Vec::new();
        list_files(&dir, &dir, &mut out).unwrap();
        out.sort();
        assert_eq!(out.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["a.zip", "sub/b.zip"]);

        // No Binary folder at all: no files.
        let missing = dir.join("missing");
        assert!(list_files(&missing, &missing, &mut Vec::new()).is_ok());
        // A folder that can't be read (here: not a folder) must not look like an empty one.
        let file = dir.join("a.zip");
        assert!(list_files(&file, &file, &mut Vec::new()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn app_with(dir_name: &str, ids: &[&str]) -> (AppRef, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("bm-{dir_name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::config::Paths::new(dir.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        for id in ids {
            conn.execute("INSERT INTO items(id, source, name, added_at) VALUES(?1, 'local', ?1, 1)", [id]).unwrap();
        }
        (crate::state::App::new(paths, conn, crate::config::Config::default()), dir)
    }
    fn hidden(app: &AppRef, id: &str) -> (bool, bool) {
        app.db().query_row("SELECT hidden, missing_hid FROM items WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    }

    #[test]
    fn replaced_cover_gets_a_new_thumbnail() {
        let (app, dir) = app_with("scancover", &["cover1"]);
        let item = app.paths.item_dir("cover1");
        std::fs::create_dir_all(&item).unwrap();
        let cover = item.join("cover.png");
        let set_mtime = |secs: u64| {
            let f = std::fs::OpenOptions::new().write(true).open(&cover).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
        };
        let thumb = |app: &AppRef| -> (i64, Option<String>) {
            app.db().query_row("SELECT thumb_v, thumb_src FROM items WHERE id='cover1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
        };
        std::fs::write(&cover, b"AAAA").unwrap();
        set_mtime(1_000_000);
        scan(&app, None).unwrap();
        let (v1, src) = thumb(&app);
        assert_eq!(src.as_deref(), Some("cover.png"));

        // Nothing changed: no rebuild.
        scan(&app, None).unwrap();
        assert_eq!(thumb(&app).0, v1);

        // Same name, same size, new content (new mtime): the thumbnail must be rebuilt.
        std::fs::write(&cover, b"BBBB").unwrap();
        set_mtime(2_000_000);
        scan(&app, None).unwrap();
        assert_eq!(thumb(&app).0, v1 + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn junctioned_item_folder_is_found() {
        let (app, dir) = app_with("scanlink", &[]);
        // The item folder lives elsewhere and Assets holds a link to it.
        let real = dir.join("elsewhere").join("2002");
        std::fs::create_dir_all(real.join("Binary")).unwrap();
        std::fs::write(real.join("Binary").join("a.zip"), b"x").unwrap();
        let link = app.paths.item_dir("2002");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .is_ok_and(|o| o.status.success());
        if !made {
            eprintln!("skipping: could not create a junction");
            return;
        }
        scan(&app, None).unwrap();
        let n: i64 = app.db().query_row("SELECT COUNT(*) FROM local_files WHERE item_id='2002'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guard_threshold() {
        assert!(!assets_look_gone(4, 4), "too few items to judge");
        assert!(assets_look_gone(5, 5));
        assert!(assets_look_gone(100, 90));
        assert!(!assets_look_gone(100, 89));
        assert!(!assets_look_gone(253, 3));
    }

    #[test]
    fn missing_folder_hides_and_comes_back() {
        let (app, dir) = app_with("scanhide", &["1001", "1002"]);
        std::fs::create_dir_all(app.paths.item_dir("1001")).unwrap();
        scan(&app, None).unwrap();
        assert_eq!(hidden(&app, "1001"), (false, false));
        assert_eq!(hidden(&app, "1002"), (true, true), "missing folder hides, never deletes");

        std::fs::create_dir_all(app.paths.item_dir("1002")).unwrap();
        scan(&app, None).unwrap();
        assert_eq!(hidden(&app, "1002"), (false, false), "folder back: shown again");

        // An item the user hid stays hidden when its folder goes and comes back.
        app.db().execute("UPDATE items SET hidden=1 WHERE id='1001'", []).unwrap();
        std::fs::remove_dir_all(app.paths.item_dir("1001")).unwrap();
        scan(&app, None).unwrap();
        std::fs::create_dir_all(app.paths.item_dir("1001")).unwrap();
        scan(&app, None).unwrap();
        assert_eq!(hidden(&app, "1001"), (true, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rescan_of_unchanged_library_writes_nothing() {
        let (app, dir) = app_with("scanidle", &["3001", "3003"]);
        app.db().execute("UPDATE items SET meta_at=1", []).unwrap();
        let booth = app.paths.item_dir("3001");
        std::fs::create_dir_all(booth.join("Binary")).unwrap();
        std::fs::write(booth.join("Binary/a.zip"), b"zip").unwrap();
        // Two saved pages of the same shop, from before and after it changed its icon.
        for (id, icon) in [("3001", "old.jpg"), ("3003", "new.jpg")] {
            let d = app.paths.item_dir(id);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("_BoothPage.json"),
                format!(r#"{{"shop":{{"url":"https://x.booth.pm/","name":"Shop X","subdomain":"x","thumbnail_url":"https://booth.pximg.net/{icon}"}}}}"#),
            )
            .unwrap();
        }
        let custom = app.paths.item_dir("3002");
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(custom.join("item_descriptor.json"), r#"{"name":"Custom Thing","tags":["hat"],"price":500}"#).unwrap();

        scan(&app, None).unwrap();
        crate::relations::recompute(&app.db(), "en").unwrap();
        let before = app.db().total_changes();
        scan(&app, None).unwrap();
        crate::relations::recompute(&app.db(), "en").unwrap();
        assert_eq!(app.db().total_changes(), before, "an unchanged library must not be rewritten");

        let fts = |q: &str| -> i64 {
            app.db().query_row("SELECT count(*) FROM items_fts WHERE items_fts MATCH ?", [q], |r| r.get(0)).unwrap()
        };
        assert_eq!(fts("\"Custom Thing\""), 1);

        // Real changes still land: a new file, and a renamed custom item reaches the search index.
        std::fs::write(booth.join("Binary/b.zip"), b"zip2").unwrap();
        std::fs::write(custom.join("item_descriptor.json"), r#"{"name":"Renamed Thing","tags":["hat"],"price":500}"#).unwrap();
        scan(&app, None).unwrap();
        let files: i64 = app.db().query_row("SELECT count(*) FROM local_files WHERE item_id='3001'", [], |r| r.get(0)).unwrap();
        assert_eq!(files, 2);
        assert_eq!(fts("\"Renamed Thing\""), 1);
        assert_eq!(fts("\"Custom Thing\""), 0);

        // A missing search row is rebuilt by the next full scan.
        app.db().execute("DELETE FROM items_fts WHERE id='3001'", []).unwrap();
        scan(&app, None).unwrap();
        assert_eq!(fts("3001"), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_assets_folder_changes_nothing() {
        let ids = ["2001", "2002", "2003", "2004", "2005", "2006"];
        let (app, dir) = app_with("scanguard", &ids);
        assert!(scan(&app, None).is_err(), "the scan must refuse");
        for id in ids {
            assert_eq!(hidden(&app, id), (false, false));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
