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
        dirs.extend(db_ids.into_iter().filter(|i| !set.contains(i)));
    }
    let total = dirs.len();
    for (i, id) in dirs.iter().enumerate() {
        if let Err(e) = scan_item(app, id) {
            eprintln!("scan {id}: {e}");
        }
        if i % 10 == 0 {
            app.set_progress(i as u64, total as u64);
        }
    }
    Ok(total)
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
                    let tx = db.unchecked_transaction()?;
                    tx.execute("DELETE FROM items WHERE id=?", [id])?;
                    tx.execute("DELETE FROM local_files WHERE item_id=?", [id])?;
                    tx.execute("DELETE FROM downloadables WHERE item_id=?", [id])?;
                    tx.execute("DELETE FROM relations WHERE src=?1 OR dst=?1", [id])?;
                    tx.execute("DELETE FROM relation_blocks WHERE src=?1 OR dst=?1", [id])?;
                    tx.execute("DELETE FROM items_fts WHERE id=?", [id])?;
                    tx.commit()?;
                    drop(db);
                    crate::thumbs::remove(app, id);
                    return Ok(());
                }
                _ => {}
            }
        }

        if row.is_none() {
            let source = if descriptor.is_some() || booth_id.is_none() { "custom" } else { "local" };
            db.execute(
                "INSERT INTO items(id, booth_id, source, name, added_at) VALUES(?,?,?,?,?)",
                params![id, booth_id.map(|b| b as i64), source, id, created],
            )?;
        }
        let meta_missing = row.as_ref().is_none_or(|(_, m)| m.is_none());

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

        // Local files.
        let tx = db.unchecked_transaction()?;
        tx.execute("DELETE FROM local_files WHERE item_id=?", [id])?;
        for (name, size, mtime) in &files {
            tx.execute(
                "INSERT INTO local_files(item_id, name, size, mtime) VALUES(?,?,?,?)",
                params![id, name, *size as i64, mtime],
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
            tx.execute("UPDATE items SET first_download_at=COALESCE(first_download_at, ?2) WHERE id=?1", params![id, created])?;
        }
        tx.commit()?;
        crate::db::reindex(&db, id, &app.lang())?;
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
            price=?9, price_value=?10, price_currency=?11, url=?12, wish_count=?13, meta_at=?14 WHERE id=?1",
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
