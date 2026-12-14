//! Shop profiles: name, Booth subdomain, verified flag and icon, taken from Booth's item JSON
//! (`shop` object). The icon is cached in the database so it shows offline.

use crate::db::now;
use crate::state::AppRef;
use anyhow::Result;
use futures_util::StreamExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// Largest icon accepted from Booth (the 128x128 JPEGs are a few KB).
const ICON_MAX: usize = 512 * 1024;
/// A failed icon download is retried after this long.
const RETRY_SECS: i64 = 24 * 3600;

/// Records the shop of an item from Booth's item JSON.
pub fn upsert_from_json(conn: &Connection, v: &Value) -> Result<()> {
    record(conn, v, true)
}

#[cfg(test)]
pub fn upsert_from_raw(conn: &Connection, raw: &str) -> Result<()> {
    upsert_from_json(conn, &serde_json::from_str(raw)?)
}

/// Adds the shop of an already-parsed item JSON unless it is already known. Saved pages can be years
/// apart, so letting each overwrite the profile would flip it between old names and icons on every scan
/// (and refetch the icon); fresh pages go through `upsert_from_json`.
pub fn insert_from_json(conn: &Connection, v: &Value) -> Result<()> {
    record(conn, v, false)
}

fn record(conn: &Connection, v: &Value, update: bool) -> Result<()> {
    let Some(shop) = v.get("shop") else { return Ok(()) };
    let s = |k: &str| shop.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
    let (Some(url), Some(name)) = (s("url"), s("name")) else { return Ok(()) };
    let subdomain = s("subdomain").filter(|d| valid_subdomain(d));
    let on_conflict = if update {
        // Unchanged shops aren't rewritten; seen_at only needs day precision for picking the most
        // recent profile.
        "DO UPDATE SET subdomain=COALESCE(excluded.subdomain, subdomain), name=excluded.name,
           icon_url=COALESCE(excluded.icon_url, icon_url), verified=excluded.verified, seen_at=excluded.seen_at
         WHERE subdomain IS NOT COALESCE(excluded.subdomain, subdomain) OR name IS NOT excluded.name
           OR icon_url IS NOT COALESCE(excluded.icon_url, icon_url) OR verified IS NOT excluded.verified
           OR seen_at IS NULL OR seen_at < excluded.seen_at - 86400"
    } else {
        "DO NOTHING"
    };
    conn.execute(
        &format!(
            "INSERT INTO shops(url, subdomain, name, icon_url, verified, seen_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(url) {on_conflict}"
        ),
        params![url, subdomain, name, s("thumbnail_url"), shop.get("verified").and_then(Value::as_bool).unwrap_or(false), now()],
    )?;
    Ok(())
}

pub fn valid_subdomain(d: &str) -> bool {
    !d.is_empty() && d.len() <= 64 && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Booth's shop JSON links the 48x48 icon; the same image also exists at 128x128.
fn larger_icon(url: &str) -> Option<String> {
    url.contains("/c/48x48/").then(|| url.replacen("/c/48x48/", "/c/128x128/", 1))
}

async fn fetch_icon(app: &AppRef, url: &str) -> Result<(Vec<u8>, String)> {
    let u = url::Url::parse(url)?;
    if u.scheme() != "https" || !u.host_str().is_some_and(|h| h == "booth.pximg.net" || h.ends_with(".pximg.net")) {
        anyhow::bail!("not a Booth image URL");
    }
    let resp = app.booth.get_public(url, "image/*", false).await?;
    if !resp.status().is_success() {
        anyhow::bail!("HTTP {}", resp.status());
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/gif" | "image/webp") {
        anyhow::bail!("not an image ({mime})");
    }
    if resp.content_length().is_some_and(|n| n as usize > ICON_MAX) {
        anyhow::bail!("icon too large");
    }
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
        if body.len() > ICON_MAX {
            anyhow::bail!("icon too large");
        }
    }
    Ok((body, mime))
}

/// Downloads icons that are missing or changed. Quietly skips failures and retries them a day later.
pub async fn fetch_icons(app: AppRef) {
    let todo: Vec<(String, String)> = {
        let db = app.db();
        let Ok(mut st) = db.prepare(
            "SELECT url, icon_url FROM shops WHERE icon_url IS NOT NULL
               AND (icon_src IS NULL OR icon_src <> icon_url) AND (icon_tried_at IS NULL OR icon_tried_at < ?1)",
        ) else {
            return;
        };
        let rows = st.query_map([now() - RETRY_SECS], |r| Ok((r.get(0)?, r.get(1)?)));
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => return,
        }
    };
    if todo.is_empty() {
        return;
    }
    let fetched = futures_util::stream::iter(todo)
        .map(|(shop, icon_url)| {
            let app = app.clone();
            async move {
                let mut got = None;
                for u in larger_icon(&icon_url).into_iter().chain([icon_url.clone()]) {
                    if let Ok(x) = fetch_icon(&app, &u).await {
                        got = Some(x);
                        break;
                    }
                }
                (shop, icon_url, got)
            }
        })
        .buffer_unordered(4)
        .collect::<Vec<_>>()
        .await;
    let db = app.db();
    if let Ok(tx) = db.unchecked_transaction() {
        let t = now();
        for (shop, icon_url, got) in fetched {
            let _ = match got {
                Some((bytes, mime)) => tx.execute(
                    "UPDATE shops SET icon=?2, icon_mime=?3, icon_src=?4, icon_tried_at=?5 WHERE url=?1",
                    params![shop, bytes, mime, icon_url, t],
                ),
                None => tx.execute("UPDATE shops SET icon_tried_at=?2 WHERE url=?1", params![shop, t]),
            };
        }
        let _ = tx.commit();
    };
}

/// The cached icon of a shop by its Booth subdomain.
pub fn icon(conn: &Connection, subdomain: &str) -> Result<Option<(Vec<u8>, String)>> {
    Ok(conn
        .query_row(
            "SELECT icon, COALESCE(icon_mime, 'image/jpeg') FROM shops WHERE subdomain=? AND icon IS NOT NULL ORDER BY seen_at DESC LIMIT 1",
            [subdomain],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// URL of a cached shop icon. `src` (the icon's Booth URL) versions it, so a new icon gets a new URL.
pub fn icon_path(subdomain: &str, src: &str) -> String {
    // FNV-1a: stable across builds, unlike DefaultHasher.
    let h = src.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("/shops/icon/{subdomain}?v={h:x}")
}

/// Profile of the shop a `shop:` search names: an exact name (or translated name) first, else the one shop
/// whose name contains the text. Shops known only from items (Gumroad etc.) come back without an icon.
pub fn lookup(conn: &Connection, lang: &str, q: &str) -> Result<Option<Value>> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(None);
    }
    type Row = (String, Option<String>, String, bool, Option<String>, Option<String>);
    let read = |r: &rusqlite::Row| -> rusqlite::Result<Row> { Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)) };
    const SEL: &str = "SELECT s.url, s.subdomain, s.name, s.verified, CASE WHEN s.icon IS NOT NULL THEN s.icon_src END, t.text
                       FROM shops s LEFT JOIN translations t ON t.src = s.name AND t.lang = ?1";
    let mut found: Option<Row> = conn
        .query_row(
            &format!("{SEL} WHERE s.name = ?2 COLLATE NOCASE OR t.text = ?2 COLLATE NOCASE ORDER BY s.seen_at DESC LIMIT 1"),
            params![lang, q],
            read,
        )
        .optional()?;
    if found.is_none() {
        let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut st = conn.prepare(&format!(
            "{SEL} WHERE s.name LIKE ?2 ESCAPE '\\' OR t.text LIKE ?2 ESCAPE '\\' ORDER BY s.seen_at DESC LIMIT 2"
        ))?;
        let hits = st.query_map(params![lang, like], read)?.collect::<Result<Vec<_>, _>>()?;
        if hits.len() == 1 {
            found = hits.into_iter().next();
        }
    }
    let Some((url, subdomain, name, verified, icon_src, name_en)) = found else {
        // Not a Booth shop we know: fall back to the items' own shop name.
        let row: Option<(String, Option<String>, i64)> = conn
            .query_row(
                "SELECT shop_name, MAX(shop_url), COUNT(*) FROM items WHERE hidden=0 AND shop_name = ?1 COLLATE NOCASE GROUP BY shop_name LIMIT 1",
                [q],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        return Ok(row.map(|(name, url, n)| json!({ "name": name, "url": url, "items": n })));
    };
    let items: i64 = conn.query_row(
        "SELECT COUNT(*) FROM items WHERE hidden=0 AND (shop_url = ?1 OR shop_name = ?2)",
        params![url, name],
        |r| r.get(0),
    )?;
    let icon = match (&subdomain, &icon_src) {
        (Some(d), Some(src)) => Some(icon_path(d, src)),
        _ => None,
    };
    Ok(Some(json!({
        "name": name, "name_en": name_en, "url": url, "subdomain": subdomain,
        "verified": verified, "icon": icon, "items": items,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let dir = std::env::temp_dir().join(format!("bm-shops-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let _ = std::fs::remove_file(&p);
        crate::db::open(&p).unwrap()
    }

    #[test]
    fn records_and_finds_shops() {
        let c = db();
        let page = r#"{"shop":{"name":"Licoのバーチャル雑貨店","subdomain":"lico-vr","verified":false,
            "thumbnail_url":"https://booth.pximg.net/c/48x48/users/1/icon_image/a.jpg","url":"https://lico-vr.booth.pm/"}}"#;
        upsert_from_raw(&c, page).unwrap();
        upsert_from_raw(&c, page).unwrap();
        c.execute("INSERT INTO items(id, name, shop_name, shop_url, added_at) VALUES('1', 'a', 'Licoのバーチャル雑貨店', 'https://lico-vr.booth.pm/', 0)", []).unwrap();
        c.execute("INSERT INTO items(id, name, shop_name, shop_url, added_at) VALUES('2', 'b', 'Gum Shop', 'https://gum.example/', 0)", []).unwrap();
        c.execute("INSERT INTO translations(src, lang, text) VALUES('Licoのバーチャル雑貨店', 'en', 'Lico''s Virtual Goods')", []).unwrap();

        let s = lookup(&c, "en", "licoのバーチャル雑貨店").unwrap().unwrap();
        assert_eq!(s["subdomain"], "lico-vr");
        assert_eq!(s["items"], 1);
        assert!(s["icon"].is_null(), "no icon downloaded yet");
        assert_eq!(lookup(&c, "en", "Lico's Virtual Goods").unwrap().unwrap()["name"], "Licoのバーチャル雑貨店");
        assert_eq!(lookup(&c, "en", "バーチャル").unwrap().unwrap()["subdomain"], "lico-vr", "the only shop containing it");
        assert_eq!(lookup(&c, "en", "gum shop").unwrap().unwrap()["items"], 1, "falls back to item shop names");
        assert!(lookup(&c, "en", "nothing like this").unwrap().is_none());

        c.execute("UPDATE shops SET icon=x'ffd8', icon_src=icon_url", []).unwrap();
        let s = lookup(&c, "en", "Licoのバーチャル雑貨店").unwrap().unwrap();
        assert!(s["icon"].as_str().unwrap().starts_with("/shops/icon/lico-vr?v="));
        assert_eq!(icon(&c, "lico-vr").unwrap().unwrap().0, vec![0xff, 0xd8]);
        assert_eq!(larger_icon("https://booth.pximg.net/c/48x48/users/1/icon_image/a.jpg").unwrap(), "https://booth.pximg.net/c/128x128/users/1/icon_image/a.jpg");
    }
}
