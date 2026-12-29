//! SQLite schema and shared query helpers.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn open(path: &Path) -> Result<Connection> {
    let network = crate::config::is_network_path(path);
    open_with(path, network).map_err(|e| {
        if network {
            e.context("the library is on a network drive, where only one BoothManager can use it at a time; close the other one first")
        } else {
            e
        }
    })
}

fn open_with(path: &Path, network: bool) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    if network {
        // WAL's shared-memory index is a memory-mapped `-shm` file, which SMB can't serve
        // (it stalls the whole system), and every transaction would also round-trip file locks.
        // In exclusive locking mode SQLite keeps the WAL index in heap memory and holds its lock
        // until the connection closes; the app uses one connection, so nothing is lost.
        // Must run before the first access in WAL mode. The larger cache stays valid across
        // transactions in this mode, so most reads never reach the network.
        conn.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA cache_size=-32768;")?;
    }
    conn.execute_batch(
        r#"
        PRAGMA journal_mode=WAL;
        PRAGMA synchronous=NORMAL;
        PRAGMA auto_vacuum=INCREMENTAL;
        CREATE TABLE IF NOT EXISTS items(
            id TEXT PRIMARY KEY,
            booth_id INTEGER,
            source TEXT NOT NULL DEFAULT 'local',
            name TEXT NOT NULL DEFAULT '',
            shop_name TEXT, shop_url TEXT,
            description TEXT, url TEXT,
            price TEXT, price_value REAL, price_currency TEXT,
            category_id INTEGER, category TEXT,
            is_adult INTEGER NOT NULL DEFAULT 0,
            is_avatar INTEGER NOT NULL DEFAULT 0,
            tags TEXT NOT NULL DEFAULT '[]',
            images TEXT NOT NULL DEFAULT '[]',
            variations TEXT NOT NULL DEFAULT '[]',
            wish_count INTEGER, published_at TEXT,
            library_order INTEGER,
            in_library INTEGER NOT NULL DEFAULT 0,
            added_at INTEGER NOT NULL,
            meta_at INTEGER,
            delisted INTEGER NOT NULL DEFAULT 0,
            card_thumb TEXT,
            accent TEXT,
            thumb_src TEXT,
            thumb_v INTEGER NOT NULL DEFAULT 0,
            favorite INTEGER NOT NULL DEFAULT 0,
            hidden INTEGER NOT NULL DEFAULT 0,
            note TEXT NOT NULL DEFAULT '',
            aliases TEXT NOT NULL DEFAULT '[]',
            image_bytes INTEGER NOT NULL DEFAULT 0,
            first_download_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS downloadables(
            id INTEGER PRIMARY KEY,
            item_id TEXT NOT NULL,
            label TEXT, filename TEXT, size INTEGER,
            bytes_done INTEGER NOT NULL DEFAULT 0,
            state TEXT NOT NULL DEFAULT 'available',
            error TEXT,
            removed INTEGER NOT NULL DEFAULT 0,
            is_new INTEGER NOT NULL DEFAULT 0,
            first_seen INTEGER NOT NULL,
            downloaded_at INTEGER,
            position INTEGER NOT NULL DEFAULT 0,
            in_page INTEGER NOT NULL DEFAULT 0,
            in_card INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS dl_item ON downloadables(item_id);
        CREATE INDEX IF NOT EXISTS dl_item_pos ON downloadables(item_id, removed, position, id);
        CREATE INDEX IF NOT EXISTS dl_state ON downloadables(state, removed);
        CREATE INDEX IF NOT EXISTS dl_recent ON downloadables(downloaded_at DESC) WHERE state='done' AND downloaded_at IS NOT NULL;
        CREATE INDEX IF NOT EXISTS dl_new ON downloadables(item_id) WHERE is_new=1 AND removed=0;
        CREATE INDEX IF NOT EXISTS items_shop ON items(shop_name);
        CREATE INDEX IF NOT EXISTS items_shop_nocase ON items(shop_name COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS items_shop_url ON items(shop_url);
        CREATE TABLE IF NOT EXISTS local_files(
            item_id TEXT NOT NULL, name TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
            PRIMARY KEY(item_id, name)
        );
        -- src = asset, dst = avatar it is made for
        CREATE TABLE IF NOT EXISTS relations(src TEXT NOT NULL, dst TEXT NOT NULL, kind TEXT NOT NULL, PRIMARY KEY(src, dst));
        CREATE INDEX IF NOT EXISTS rel_dst ON relations(dst);
        CREATE TABLE IF NOT EXISTS relation_blocks(src TEXT NOT NULL, dst TEXT NOT NULL, PRIMARY KEY(src, dst));
        CREATE TABLE IF NOT EXISTS translations(
            src TEXT NOT NULL, lang TEXT NOT NULL, text TEXT NOT NULL, provider TEXT, at INTEGER,
            PRIMARY KEY(src, lang)
        );
        CREATE INDEX IF NOT EXISTS tr_lang_src ON translations(lang, src);
        CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT);
        CREATE TABLE IF NOT EXISTS shops(
            url TEXT PRIMARY KEY, subdomain TEXT, name TEXT NOT NULL, icon_url TEXT, verified INTEGER NOT NULL DEFAULT 0,
            icon BLOB, icon_mime TEXT, icon_src TEXT, icon_tried_at INTEGER, seen_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS shops_name ON shops(name COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS shops_subdomain ON shops(subdomain);
        CREATE INDEX IF NOT EXISTS shops_url_icon ON shops(url, subdomain, icon_src);
        CREATE TABLE IF NOT EXISTS labels(
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            color TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS item_labels(
            item_id TEXT NOT NULL, label_id INTEGER NOT NULL, added_at INTEGER NOT NULL,
            PRIMARY KEY(item_id, label_id)
        );
        CREATE INDEX IF NOT EXISTS item_labels_label ON item_labels(label_id);
        CREATE VIRTUAL TABLE IF NOT EXISTS items_fts USING fts5(id UNINDEXED, body, tokenize='trigram');
        "#,
    )?;
    // Columns added after the first release.
    add_column(&conn, "items", "display_name", "TEXT")?;
    add_column(&conn, "items", "hidden", "INTEGER NOT NULL DEFAULT 0")?;
    // 1 while the scan keeps a local/custom item hidden because its folder is missing (undone when it is back).
    add_column(&conn, "items", "missing_hid", "INTEGER NOT NULL DEFAULT 0")?;
    add_column(&conn, "downloadables", "in_page", "INTEGER NOT NULL DEFAULT 0")?;
    add_column(&conn, "downloadables", "in_card", "INTEGER NOT NULL DEFAULT 0")?;
    // Size and mtime of the cover image (`items::file_sig`): a cover replaced under the same name gets a new thumbnail.
    add_column(&conn, "items", "thumb_sig", "INTEGER")?;
    // Indexes on added columns go after the migrations: a database from before the column was added would
    // otherwise fail to open with "no such column".
    conn.execute_batch("CREATE INDEX IF NOT EXISTS items_hidden ON items(hidden);")?;
    Ok(conn)
}

fn add_column(conn: &Connection, table: &str, col: &str, ty: &str) -> Result<()> {
    let have: bool = conn
        .prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name=?"))?
        .exists([col])?;
    if !have {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {ty}"))?;
    }
    Ok(())
}

pub fn kv_get(conn: &Connection, k: &str) -> Option<String> {
    conn.query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0)).ok()
}

pub fn kv_set(conn: &Connection, k: &str, v: &str) -> Result<()> {
    conn.execute("INSERT INTO kv(k,v) VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
    Ok(())
}

pub fn translation(conn: &Connection, src: &str, lang: &str) -> Option<String> {
    conn.query_row("SELECT text FROM translations WHERE src=? AND lang=?", params![src, lang], |r| r.get(0)).ok()
}

/// Rebuilds the full-text row of one item (names, translations, shop, tags, description, aliases).
pub fn reindex(conn: &Connection, id: &str, lang: &str) -> Result<()> {
    type Row = (String, Option<String>, Option<String>, String, String, Option<String>);
    let row: Option<Row> = conn
        .query_row(
            "SELECT name, shop_name, description, tags, aliases, display_name FROM items WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    conn.execute("DELETE FROM items_fts WHERE id=?", [id])?;
    let Some((name, shop, desc, tags, aliases, display)) = row else { return Ok(()) };
    let mut body = vec![id.to_string(), name.clone()];
    body.extend(display);
    body.extend(translation(conn, &name, lang));
    if let Some(s) = &shop {
        body.push(s.clone());
        body.extend(translation(conn, s, lang));
    }
    for list in [tags, aliases] {
        body.extend(serde_json::from_str::<Vec<String>>(&list).unwrap_or_default());
    }
    if let Some(d) = &desc {
        body.push(d.clone());
        body.extend(translation(conn, d, lang));
    }
    conn.execute("INSERT INTO items_fts(id, body) VALUES(?, ?)", params![id, body.join("\n")])?;
    Ok(())
}

/// Rebuilds the full-text rows for a batch of items with a single FTS scan and translation lookup.
pub fn reindex_many(conn: &Connection, ids: &[String], lang: &str) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    if ids.len() == 1 {
        return reindex(conn, &ids[0], lang);
    }
    let id_set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let old: Vec<i64> = {
        let mut st = conn.prepare("SELECT rowid, id FROM items_fts")?;
        let v = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|r| r.ok())
            .filter(|(_, id)| id_set.contains(id.as_str()))
            .map(|(rowid, _)| rowid)
            .collect();
        v
    };
    {
        let mut del = conn.prepare("DELETE FROM items_fts WHERE rowid=?")?;
        for r in old {
            del.execute([r])?;
        }
    }
    let tr_map: std::collections::HashMap<String, String> = {
        let mut st = conn.prepare("SELECT src, text FROM translations WHERE lang=?1")?;
        let m = st
            .query_map([lang], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|r| r.ok())
            .collect();
        m
    };
    type Row = (String, Option<String>, Option<String>, String, String, Option<String>);
    let mut sel = conn.prepare("SELECT name, shop_name, description, tags, aliases, display_name FROM items WHERE id=?")?;
    let mut ins = conn.prepare("INSERT INTO items_fts(id, body) VALUES(?1, ?2)")?;
    let mut body_buf = String::with_capacity(4096);
    for id in ids {
        let row: Option<Row> = sel
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .optional()?;
        let Some((name, shop, desc, tags, aliases, display)) = row else { continue };
        body_buf.clear();
        let push = |buf: &mut String, s: &str| {
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(s);
        };
        push(&mut body_buf, id);
        push(&mut body_buf, &name);
        if let Some(d) = &display {
            push(&mut body_buf, d);
        }
        if let Some(t) = tr_map.get(&name) {
            push(&mut body_buf, t);
        }
        if let Some(s) = &shop {
            push(&mut body_buf, s);
            if let Some(t) = tr_map.get(s) {
                push(&mut body_buf, t);
            }
        }
        for list in [&tags, &aliases] {
            for x in serde_json::from_str::<Vec<String>>(list).unwrap_or_default() {
                push(&mut body_buf, &x);
            }
        }
        if let Some(d) = &desc {
            push(&mut body_buf, d);
            if let Some(t) = tr_map.get(d) {
                push(&mut body_buf, t);
            }
        }
        ins.execute(params![id, body_buf])?;
    }
    Ok(())
}

/// Rebuilds the whole search index in one transaction. Holds the connection throughout (about 1.5 ms per item),
/// so code that runs while the app is in use calls `reindex_all_chunked` instead.
pub fn reindex_all(conn: &Connection, lang: &str) -> Result<()> {
    let bodies = fts_bodies(conn, lang)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM items_fts", [])?;
    {
        let mut ins_st = tx.prepare("INSERT INTO items_fts(id, body) VALUES(?1, ?2)")?;
        for (id, body) in &bodies {
            ins_st.execute(params![id, body])?;
        }
    }
    let _ = tx.execute("INSERT INTO items_fts(items_fts) VALUES('optimize')", []);
    tx.commit()?;
    Ok(())
}

/// Rebuilds the whole search index in chunks, taking the database lock per chunk so the window, downloads and
/// status keep working on large libraries (a single pass holds it for seconds). Each item's row is replaced in
/// place, so search stays complete while it runs.
pub fn reindex_all_chunked(app: &crate::state::AppRef, lang: &str) -> Result<()> {
    const CHUNK: usize = 100;
    // Snapshot item bodies and existing FTS rowids once upfront so chunks don't each rescan items_fts.
    let (bodies, mut rowids_by_id, mut last_changes) = {
        let db = app.db();
        let bodies = fts_bodies(&db, lang)?;
        let mut map: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::with_capacity(bodies.len());
        {
            let mut st = db.prepare("SELECT rowid, id FROM items_fts")?;
            for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (rowid, id) = r?;
                map.entry(id).or_default().push(rowid);
            }
        }
        (bodies, map, db.total_changes())
    };
    let mut cache_valid = true;
    for chunk in bodies.chunks(CHUNK) {
        let db = app.db();
        let tx = db.unchecked_transaction()?;
        let old: Vec<i64> = if cache_valid && db.total_changes() == last_changes {
            chunk
                .iter()
                .filter_map(|(id, _)| rowids_by_id.remove(id))
                .flatten()
                .collect()
        } else {
            // Another writer touched the DB between chunks; invalidate the upfront snapshot for all remaining chunks.
            cache_valid = false;
            rowids_by_id.clear();
            let ids: std::collections::HashSet<&str> = chunk.iter().map(|(id, _)| id.as_str()).collect();
            let mut st = tx.prepare("SELECT rowid, id FROM items_fts")?;
            let v = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .filter_map(|r| r.ok())
                .filter(|(_, id)| ids.contains(id.as_str()))
                .map(|(rowid, _)| rowid)
                .collect();
            v
        };
        {
            let mut del = tx.prepare("DELETE FROM items_fts WHERE rowid=?")?;
            for r in old {
                del.execute([r])?;
            }
            let mut ins = tx.prepare("INSERT INTO items_fts(id, body) VALUES(?1, ?2)")?;
            for (id, body) in chunk {
                ins.execute(params![id, body])?;
            }
        }
        tx.commit()?;
        last_changes = db.total_changes();
    }
    // Rows of items deleted meanwhile (by id against the table, so items added meanwhile are kept).
    let db = app.db();
    db.execute("DELETE FROM items_fts WHERE id NOT IN (SELECT id FROM items)", [])?;
    let _ = db.execute("INSERT INTO items_fts(items_fts) VALUES('optimize')", []);
    Ok(())
}

/// The search text of every item: id, names (and translations), shop, tags, aliases, description.
fn fts_bodies(conn: &Connection, lang: &str) -> Result<Vec<(String, String)>> {
    type Row = (String, String, Option<String>, Option<String>, String, String, Option<String>);
    let rows: Vec<Row> = {
        let mut st = conn.prepare(
            "SELECT id, name, shop_name, description, tags, aliases, display_name FROM items",
        )?;
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let tr_map: std::collections::HashMap<String, String> = {
        let mut st = conn.prepare("SELECT src, text FROM translations WHERE lang=?1")?;
        let m = st
            .query_map([lang], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|r| r.ok())
            .collect();
        m
    };
    let mut out = Vec::with_capacity(rows.len());
    {
        let mut body_buf = String::with_capacity(4096);
        let push_part = |buf: &mut String, s: &str| {
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(s);
        };
        for (id, name, shop, desc, tags, aliases, display) in rows {
            body_buf.clear();
            push_part(&mut body_buf, &id);
            if let Some(t) = tr_map.get(&name) {
                push_part(&mut body_buf, t);
            }
            push_part(&mut body_buf, &name);
            if let Some(d) = &display {
                push_part(&mut body_buf, d);
            }
            if let Some(s) = &shop {
                if let Some(t) = tr_map.get(s) {
                    push_part(&mut body_buf, t);
                }
                push_part(&mut body_buf, s);
            }
            for list in [&tags, &aliases] {
                for x in serde_json::from_str::<Vec<String>>(list).unwrap_or_default() {
                    push_part(&mut body_buf, &x);
                }
            }
            if let Some(d) = &desc {
                if let Some(t) = tr_map.get(d) {
                    push_part(&mut body_buf, t);
                }
                push_part(&mut body_buf, d);
            }
            out.push((id, body_buf.clone()));
        }
    }
    Ok(out)
}

/// One-time maintenance for existing databases: merges fragmented FTS5 segments and reclaims dead pages.
pub fn compact_fts(conn: &Connection, _lang: &str) -> Result<()> {
    const COMPACT_V: &str = "2";
    // Also recover if a DB was previously migrated to detail=none (trigram phrase queries need positions).
    let sql: Option<String> = conn
        .query_row("SELECT sql FROM sqlite_master WHERE name='items_fts'", [], |r| r.get(0))
        .optional()?;
    if sql.as_deref().is_some_and(|s| s.contains("detail=none")) {
        conn.execute_batch(
            "DROP TABLE IF EXISTS items_fts;
             CREATE VIRTUAL TABLE items_fts USING fts5(id UNINDEXED, body, tokenize='trigram');",
        )?;
        reindex_all(conn, _lang)?;
    } else if kv_get(conn, "db_compact_v").as_deref() == Some(COMPACT_V) {
        return Ok(());
    } else {
        let _ = conn.execute("INSERT INTO items_fts(items_fts) VALUES('optimize')", []);
    }
    let _ = conn.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM;");
    let _ = kv_set(conn, "db_compact_v", COMPACT_V);
    Ok(())
}

/// Parses "1,250 JPY", "¥500", "$25", "€14.50", "12.5 USD", "FREE" into (value, currency).
pub fn parse_price(p: &str) -> (Option<f64>, Option<String>) {
    let t = p.trim();
    if t.is_empty() {
        return (None, None);
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("free") {
        return (Some(0.0), Some("JPY".into()));
    }
    // Detect currency symbol if present (checked before stripping symbols).
    let sym_cur = if t.contains("CA$") || t.contains("C$") {
        Some("CAD")
    } else if t.contains("A$") || t.contains("AU$") {
        Some("AUD")
    } else if t.contains('$') {
        Some("USD")
    } else if t.contains('€') {
        Some("EUR")
    } else if t.contains('£') {
        Some("GBP")
    } else if t.contains('₩') {
        Some("KRW")
    } else if t.contains('¥') || t.contains('￥') {
        Some("JPY")
    } else {
        None
    };
    let cleaned = t.replace(',', "").replace(['¥', '￥', '$', '€', '£', '₩', '+'], " ");
    let mut num_str: Option<&str> = None;
    let mut code_str: Option<&str> = None;
    for tok in cleaned.split_whitespace() {
        if num_str.is_none() && tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let n: &str = tok.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if !n.is_empty() && n.parse::<f64>().is_ok() {
                num_str = Some(n);
                let tail = &tok[n.len()..];
                if tail.len() == 3 && tail.chars().all(|c| c.is_ascii_alphabetic()) {
                    code_str = Some(tail);
                }
                continue;
            }
        }
        if code_str.is_none() && tok.len() == 3 && tok.chars().all(|c| c.is_ascii_alphabetic()) {
            code_str = Some(tok);
        }
    }
    let val = num_str.and_then(|n| n.parse::<f64>().ok());
    let cur = code_str
        .map(|c| c.to_ascii_uppercase())
        .or_else(|| sym_cur.map(str::to_string))
        .unwrap_or_else(|| "JPY".into());
    (val, Some(cur))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prices() {
        assert_eq!(parse_price("1,250 JPY"), (Some(1250.0), Some("JPY".into())));
        assert_eq!(parse_price("¥500"), (Some(500.0), Some("JPY".into())));
        assert_eq!(parse_price("FREE"), (Some(0.0), Some("JPY".into())));
        assert_eq!(parse_price("12.5 USD"), (Some(12.5), Some("USD".into())));
        assert_eq!(parse_price("$40"), (Some(40.0), Some("USD".into())));
        assert_eq!(parse_price("$12.50+"), (Some(12.5), Some("USD".into())));
        assert_eq!(parse_price("€14"), (Some(14.0), Some("EUR".into())));
        assert_eq!(parse_price("£9.99"), (Some(9.99), Some("GBP".into())));
        assert_eq!(parse_price("USD 25"), (Some(25.0), Some("USD".into())));
    }

    #[test]
    fn chunked_reindex_matches_full_reindex() {
        let dir = std::env::temp_dir().join(format!("bm-chunked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::config::Paths::new(dir.clone()).unwrap();
        let conn = open(&paths.db).unwrap();
        for i in 0..250 {
            conn.execute(
                "INSERT INTO items(id, name, added_at) VALUES(?1, ?2, 1)",
                params![i.to_string(), format!("Item number {i} Winter Coat")],
            )
            .unwrap();
        }
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        let rows = |app: &crate::state::AppRef| -> i64 { app.db().query_row("SELECT COUNT(*) FROM items_fts", [], |r| r.get(0)).unwrap() };
        let hits = |app: &crate::state::AppRef, q: &str| -> i64 {
            app.db().query_row("SELECT COUNT(*) FROM items_fts WHERE items_fts MATCH ?", [q], |r| r.get(0)).unwrap()
        };

        reindex_all_chunked(&app, "en").unwrap();
        assert_eq!(rows(&app), 250);
        // Run again: rows are replaced, not duplicated.
        reindex_all_chunked(&app, "en").unwrap();
        assert_eq!(rows(&app), 250);
        assert_eq!(hits(&app, "\"winter coat\""), 250);
        assert_eq!(hits(&app, "\"number 123 \""), 1);

        // A deleted item leaves the index; the result equals a full rebuild.
        app.db().execute("DELETE FROM items WHERE id='7'", []).unwrap();
        reindex_all_chunked(&app, "en").unwrap();
        assert_eq!(rows(&app), 249);
        reindex_all(&app.db(), "en").unwrap();
        assert_eq!(rows(&app), 249);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opens_a_database_from_the_first_release() {
        let p = std::env::temp_dir().join(format!("bm-upgrade-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            // The 0.1.0-alpha.1 tables, before `hidden`, `display_name`, `missing_hid`, `in_page` and `in_card` existed.
            let old = Connection::open(&p).unwrap();
            old.execute_batch(
                "CREATE TABLE items(
                    id TEXT PRIMARY KEY, booth_id INTEGER, source TEXT NOT NULL DEFAULT 'local', name TEXT NOT NULL DEFAULT '',
                    shop_name TEXT, shop_url TEXT, description TEXT, url TEXT, price TEXT, price_value REAL, price_currency TEXT,
                    category_id INTEGER, category TEXT, is_adult INTEGER NOT NULL DEFAULT 0, is_avatar INTEGER NOT NULL DEFAULT 0,
                    tags TEXT NOT NULL DEFAULT '[]', images TEXT NOT NULL DEFAULT '[]', variations TEXT NOT NULL DEFAULT '[]',
                    wish_count INTEGER, published_at TEXT, library_order INTEGER, in_library INTEGER NOT NULL DEFAULT 0,
                    added_at INTEGER NOT NULL, meta_at INTEGER, delisted INTEGER NOT NULL DEFAULT 0, card_thumb TEXT, accent TEXT,
                    thumb_src TEXT, thumb_v INTEGER NOT NULL DEFAULT 0, favorite INTEGER NOT NULL DEFAULT 0,
                    note TEXT NOT NULL DEFAULT '', aliases TEXT NOT NULL DEFAULT '[]', image_bytes INTEGER NOT NULL DEFAULT 0,
                    first_download_at INTEGER);
                CREATE TABLE downloadables(
                    id INTEGER PRIMARY KEY, item_id TEXT NOT NULL, label TEXT, filename TEXT, size INTEGER,
                    bytes_done INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'available', error TEXT,
                    removed INTEGER NOT NULL DEFAULT 0, is_new INTEGER NOT NULL DEFAULT 0, first_seen INTEGER NOT NULL,
                    downloaded_at INTEGER, position INTEGER NOT NULL DEFAULT 0);
                INSERT INTO items(id, name, added_at) VALUES('1', 'Old item', 1);",
            )
            .unwrap();
        }
        let conn = open(&p).expect("an old library must still open");
        let hidden: i64 = conn.query_row("SELECT hidden FROM items WHERE id='1'", [], |r| r.get(0)).unwrap();
        assert_eq!(hidden, 0);
        drop(conn);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn fts_trigram_search_after_compact() {
        let p = std::env::temp_dir().join(format!("bm-fts-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let conn = open(&p).unwrap();
        conn.execute(
            "INSERT INTO items(id, name, shop_name, description, added_at) VALUES('1', 'オリジナル3Dアバター', 'TestShop', 'VRChat Avatar outfit', 1)",
            [],
        )
        .unwrap();
        reindex_all(&conn, "EN").unwrap();
        compact_fts(&conn, "EN").unwrap();
        for q in ["\"avatar\"", "\"アバター\""] {
            let hit: String = conn.query_row("SELECT id FROM items_fts WHERE items_fts MATCH ?", [q], |r| r.get(0)).unwrap();
            assert_eq!(hit, "1");
        }
        drop(conn);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn reindex_many_replaces_rows_without_duplicates() {
        let p = std::env::temp_dir().join(format!("bm-fts-many-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let conn = open(&p).unwrap();
        for (id, name) in [("1", "Alpha Coat"), ("2", "Beta Shoes"), ("3", "Gamma Hat")] {
            conn.execute("INSERT INTO items(id, name, added_at) VALUES(?1, ?2, 1)", params![id, name]).unwrap();
        }
        reindex_all(&conn, "en").unwrap();
        conn.execute("UPDATE items SET name='Delta Coat' WHERE id='1'", []).unwrap();
        conn.execute("UPDATE items SET name='Epsilon Shoes' WHERE id='2'", []).unwrap();
        reindex_many(&conn, &["1".into(), "2".into()], "en").unwrap();

        let total: i64 = conn.query_row("SELECT count(*) FROM items_fts", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 3);
        let hit: String = conn.query_row("SELECT id FROM items_fts WHERE items_fts MATCH '\"Delta\"'", [], |r| r.get(0)).unwrap();
        assert_eq!(hit, "1");
        let old: i64 = conn.query_row("SELECT count(*) FROM items_fts WHERE items_fts MATCH '\"Alpha\"'", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 0);

        drop(conn);
        let _ = std::fs::remove_file(&p);
    }
}
