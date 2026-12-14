//! Scans `Assets/` so the database always reflects what is on disk:
//! files that were deleted or added by hand, custom items, and rebuilding metadata from `_BoothPage.json`.

use crate::db::{now, parse_price};
use crate::items::{apply_item_json, update_image_info};
use crate::state::AppRef;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Scans every item folder (or just `only`). Returns the number of folders seen.
pub fn scan(app: &AppRef, only: Option<&str>) -> Result<usize> {
    let mut dirs: Vec<String> = Vec::new();
    if let Some(id) = only {
        dirs.push(id.to_string());
    } else {
        for e in std::fs::read_dir(&app.paths.assets)?.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if let Ok(n) = e.file_name().into_string() {
                    if !n.starts_with('.') && !n.starts_with('_') {
                        dirs.push(n);
                    }
                }
            }
        }
        // Items in the DB whose folder is gone still need their file state reset.
        let db_ids: Vec<String> = {
            let db = app.db();
            let mut st = db.prepare("SELECT id FROM items")?;
            let ids = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
            ids
        };
        let set: HashSet<String> = dirs.iter().cloned().collect();
        guard_assets(app, &set)?;
        dirs.extend(db_ids.into_iter().filter(|i| !set.contains(i)));
    }
    // A full scan reindexes only items whose text it changed, plus any item missing from the index.
    let unindexed: HashSet<String> = if only.is_none() {
        let db = app.db();
        let mut st = db.prepare("SELECT id FROM items WHERE id NOT IN (SELECT id FROM items_fts)")?;
        let ids = st.query_map([], |r| r.get(0))?.collect::<Result<HashSet<String>, _>>()?;
        ids
    } else {
        HashSet::new()
    };
    let total = dirs.len();
    for (i, id) in dirs.iter().enumerate() {
        let always = only.is_some() || unindexed.contains(id);
        if let Err(e) = scan_item_with(app, id, always) {
            eprintln!("scan {id}: {e}");
        }
        if i % 10 == 0 {
            app.set_progress(i as u64, total as u64);
        }
    }
    Ok(total)
}

/// A full scan reads a missing item folder as "deleted by hand": downloads go back to "not downloaded"
/// and local/custom items are hidden. When the Assets folder itself is gone or empty (unplugged drive,
/// wrong `--root`, moved folder) that would hit the whole library at once, so the scan stops instead.
fn guard_assets(app: &AppRef, on_disk: &HashSet<String>) -> Result<()> {
    let expected: Vec<String> = {
        let db = app.db();
        let mut st = db.prepare(
            "SELECT id FROM items i WHERE i.source IN ('local', 'custom')
               OR EXISTS(SELECT 1 FROM downloadables d WHERE d.item_id = i.id AND d.state = 'done')",
        )?;
        let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        v
    };
    let missing = expected.iter().filter(|id| !on_disk.contains(*id)).count();
    if assets_look_gone(expected.len(), missing) {
        anyhow::bail!(
            "The Assets folder ({}) looks empty or unreachable: {missing} of {} item folders are missing. \
             Nothing was changed. Check that the drive is connected and that BoothManager uses the right folder.",
            app.paths.assets.display(),
            expected.len()
        );
    }
    Ok(())
}

/// Nearly every folder that should exist is gone: the Assets folder is missing, not a few items.
fn assets_look_gone(expected: usize, missing: usize) -> bool {
    expected >= 5 && missing * 10 >= expected * 9
}

fn list_files(dir: &Path, base: &Path, out: &mut Vec<(String, u64, i64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            list_files(&p, base, out);
        } else if ft.is_file() {
            let name = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            if name.ends_with(".part") || name.ends_with(".bm-import.tmp") || name.split('/').any(|s| s.starts_with('.')) {
                continue;
            }
            let md = e.metadata().ok();
            let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = md
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push((name, size, mtime));
        }
    }
}

pub fn scan_item(app: &AppRef, id: &str) -> Result<()> {
    scan_item_with(app, id, true)
}

/// Writes only what differs from the disk: an unchanged item costs no database writes, which keeps
/// startup fast on a network drive. `always_reindex` rebuilds its search row even if nothing changed.
fn scan_item_with(app: &AppRef, id: &str, always_reindex: bool) -> Result<()> {
    if !crate::config::valid_id(id) {
        anyhow::bail!("invalid item id");
    }
    let dir = app.paths.item_dir(id);
    let exists = dir.is_dir();
    let booth_id: Option<u64> = id.parse().ok();

    // Read the filesystem before taking the DB lock.
    let mut files = Vec::new();
    if exists {
        list_files(&dir.join("Binary"), &dir.join("Binary"), &mut files);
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
        let meta_missing = row.as_ref().is_none_or(|(_, m)| m.is_none());
        if !meta_missing {
            // Shops missing from the table come from the saved page (applying it below records them too).
            if let Some(raw) = &page_json {
                let _ = crate::shops::insert_from_raw(&db, raw);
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
        } else if let Some(raw) = &page_json {
            // Keep free-variation downloadables from _BoothPage.json marked active across library syncs.
            if let Ok(v) = serde_json::from_str::<Value>(raw) {
                let _ = crate::items::sync_page_downloadables(&db, id, &v, false);
            }
        }

        // Local files don't feed the search index; everything above might.
        let text_changed = row.is_none() || db.total_changes() != changes_before;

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
        if always_reindex || text_changed {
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
