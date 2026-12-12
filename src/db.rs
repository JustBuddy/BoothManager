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
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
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
        CREATE INDEX IF NOT EXISTS dl_state ON downloadables(state, removed);
        CREATE INDEX IF NOT EXISTS items_shop ON items(shop_name);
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
        CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT);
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
    add_column(&conn, "downloadables", "in_page", "INTEGER NOT NULL DEFAULT 0")?;
    add_column(&conn, "downloadables", "in_card", "INTEGER NOT NULL DEFAULT 0")?;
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
    conn.query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0)).optional().ok().flatten()
}

pub fn kv_set(conn: &Connection, k: &str, v: &str) -> Result<()> {
    conn.execute("INSERT INTO kv(k,v) VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
    Ok(())
}

pub fn translation(conn: &Connection, src: &str, lang: &str) -> Option<String> {
    conn.query_row("SELECT text FROM translations WHERE src=? AND lang=?", params![src, lang], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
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
    if let Some(t) = translation(conn, &name, lang) {
        body.push(t);
    }
    if let Some(s) = &shop {
        body.push(s.clone());
        if let Some(t) = translation(conn, s, lang) {
            body.push(t);
        }
    }
    let tags: Vec<String> = serde_json::from_str(&tags).unwrap_or_default();
    body.extend(tags);
    let aliases: Vec<String> = serde_json::from_str(&aliases).unwrap_or_default();
    body.extend(aliases);
    if let Some(d) = &desc {
        body.push(d.clone());
        if let Some(t) = translation(conn, d, lang) {
            body.push(t);
        }
    }
    conn.execute("INSERT INTO items_fts(id, body) VALUES(?, ?)", params![id, body.join("\n")])?;
    Ok(())
}

pub fn reindex_all(conn: &Connection, lang: &str) -> Result<()> {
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
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM items_fts", [])?;
    {
        let mut tr_st = tx.prepare("SELECT text FROM translations WHERE src=?1 AND lang=?2")?;
        let mut ins_st = tx.prepare("INSERT INTO items_fts(id, body) VALUES(?1, ?2)")?;
        let lookup = |st: &mut rusqlite::Statement, src: &str| -> Option<String> {
            st.query_row(params![src, lang], |r| r.get(0)).optional().ok().flatten()
        };
        for (id, name, shop, desc, tags, aliases, display) in rows {
            let mut body = Vec::with_capacity(8);
            body.push(id.clone());
            if let Some(t) = lookup(&mut tr_st, &name) {
                body.push(t);
            }
            body.push(name);
            if let Some(d) = display {
                body.push(d);
            }
            if let Some(s) = shop {
                if let Some(t) = lookup(&mut tr_st, &s) {
                    body.push(t);
                }
                body.push(s);
            }
            if let Ok(t) = serde_json::from_str::<Vec<String>>(&tags) {
                body.extend(t);
            }
            if let Ok(a) = serde_json::from_str::<Vec<String>>(&aliases) {
                body.extend(a);
            }
            if let Some(d) = desc {
                if let Some(t) = lookup(&mut tr_st, &d) {
                    body.push(t);
                }
                body.push(d);
            }
            ins_st.execute(params![id, body.join("\n")])?;
        }
    }
    let _ = tx.execute("INSERT INTO items_fts(items_fts) VALUES('optimize')", []);
    tx.commit()?;
    Ok(())
}

/// One-time maintenance for existing databases: merges fragmented FTS5 segments and reclaims dead pages.
pub fn compact_fts(conn: &Connection, _lang: &str) -> Result<()> {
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
        let _ = conn.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM;");
        let _ = kv_set(conn, "db_compact_v", "1");
        return Ok(());
    }
    if kv_get(conn, "db_compact_v").as_deref() == Some("1") {
        return Ok(());
    }
    let _ = conn.execute("INSERT INTO items_fts(items_fts) VALUES('optimize')", []);
    let _ = conn.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM;");
    let _ = kv_set(conn, "db_compact_v", "1");
    Ok(())
}

/// Parses "1,250 JPY", "¥500", "FREE" into (value, currency).
pub fn parse_price(p: &str) -> (Option<f64>, Option<String>) {
    let t = p.trim();
    if t.is_empty() {
        return (None, None);
    }
    if t.to_ascii_lowercase().contains("free") || t == "0" {
        return (Some(0.0), Some("JPY".into()));
    }
    let cleaned: String = t.replace([',', '¥', '￥'], "");
    let num: String = cleaned.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || c.is_whitespace()).collect();
    let rest = cleaned[num.len()..].trim();
    let cur: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    (
        num.trim().parse().ok(),
        Some(if cur.is_empty() { "JPY".into() } else { cur.to_ascii_uppercase() }),
    )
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
}
