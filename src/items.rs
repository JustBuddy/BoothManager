//! Item metadata: applying Booth's item JSON, gallery images and local image listing.

use crate::booth::{header, read_limited};
use crate::custom::MAX_IMAGE_BYTES;
use crate::db::{now, parse_price};
use crate::library::DL_RE;
use crate::state::AppRef;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static IMG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif"];
pub const AVATAR_CATEGORY_ID: i64 = 208;

pub fn is_image(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Last path segment of an image URL, used as the local file name (BoothDownloader compatible).
pub fn image_file_name(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let name = u.path_segments()?.next_back()?.to_string();
    (!name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != "..").then_some(name)
}

/// Writes Booth's item JSON into the item row.
pub fn apply_item_json(conn: &Connection, id: &str, raw: &str) -> Result<()> {
    apply_item_json_inner(conn, id, raw).map(|_| ())
}

fn apply_item_json_inner(conn: &Connection, id: &str, raw: &str) -> Result<Vec<String>> {
    let v: Value = serde_json::from_str(raw)?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    // A JSON error body (or a truncated `_BoothPage.json`) must not blank the item's name.
    let Some(name) = s("name").filter(|n| !n.trim().is_empty()) else {
        anyhow::bail!("item JSON for {id} has no name");
    };
    let price = s("price");
    let (pv, pc) = price.as_deref().map(parse_price).unwrap_or((None, None));
    let cat = v.get("category");
    let category_id = cat.and_then(|c| c.get("id")).and_then(Value::as_i64);
    let category = cat.and_then(|c| c.get("name")).and_then(Value::as_str).map(str::to_string);
    let is_avatar = category_id == Some(AVATAR_CATEGORY_ID)
        || matches!(category.as_deref(), Some("3D Characters" | "3Dキャラクター" | "3D캐릭터"));
    let names = |k: &str| -> Vec<String> {
        v.get(k)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|t| t.get("name").and_then(Value::as_str)).map(str::to_string).collect())
            .unwrap_or_default()
    };
    let images: Vec<String> = v
        .get("images")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|i| {
                    i.get("original")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .or_else(|| i.get("resized").and_then(Value::as_str))
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let shop = v.get("shop");
    let shop_name = shop.and_then(|s| s.get("name")).and_then(Value::as_str);
    let shop_url = shop.and_then(|s| s.get("url")).and_then(Value::as_str);
    conn.execute(
        "UPDATE items SET name=?2, description=?3, url=?4, price=?5, price_value=?6, price_currency=?7,
            category_id=?8, category=?9, is_adult=?10, is_avatar=?11, tags=?12, images=?13, variations=?14,
            wish_count=?15, published_at=?16, shop_name=COALESCE(?17, shop_name), shop_url=COALESCE(?18, shop_url),
            meta_at=?19, delisted=0
         WHERE id=?1",
        params![
            id,
            name,
            s("description"),
            s("url").unwrap_or_else(|| format!("https://booth.pm/items/{id}")),
            price,
            pv,
            pc,
            category_id,
            category,
            v.get("is_adult").and_then(Value::as_bool).unwrap_or(false),
            is_avatar,
            serde_json::to_string(&names("tags"))?,
            serde_json::to_string(&images)?,
            serde_json::to_string(&names("variations"))?,
            v.get("wish_lists_count").and_then(Value::as_i64),
            s("published_at"),
            shop_name,
            shop_url,
            now(),
        ],
    )?;

    crate::shops::upsert_from_json(conn, &v)?;
    // Free items (and free variations on paid/gifted items) list their files in the JSON.
    sync_page_downloadables(conn, id, &v, true)?;
    Ok(images)
}

/// Extracts free-variation `(downloadable_id, file_name)` pairs from Booth's item JSON.
pub fn page_downloadables_from_value(v: &Value) -> Vec<(i64, Option<String>)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for var in v.get("variations").and_then(Value::as_array).into_iter().flatten() {
        let Some(dl) = var.get("downloadable") else { continue };
        for key in ["no_musics", "musics"] {
            for f in dl.get(key).and_then(Value::as_array).into_iter().flatten() {
                let url = f.get("url").and_then(Value::as_str).unwrap_or("");
                let Some(dl_id) = DL_RE.captures(url).and_then(|c| c[1].parse::<i64>().ok()) else { continue };
                if seen.insert(dl_id) {
                    out.push((dl_id, f.get("name").and_then(Value::as_str).map(str::to_string)));
                }
            }
        }
    }
    out
}

/// Parses `_BoothPage.json` text and returns its free-variation downloadable IDs and labels.
pub fn page_downloadables(raw: &str) -> Vec<(i64, Option<String>)> {
    serde_json::from_str::<Value>(raw).map(|v| page_downloadables_from_value(&v)).unwrap_or_default()
}

/// Updates `downloadables` from an item's public JSON (`variations[].downloadable`).
/// When `insert_and_prune` is true (full metadata apply), new free variations are inserted and
/// ones that disappeared from the page (and aren't on the library card) are marked removed or pruned.
/// When false (local disk scan), existing rows still present in `_BoothPage.json` are marked active.
pub fn sync_page_downloadables(conn: &Connection, id: &str, v: &Value, insert_and_prune: bool) -> Result<()> {
    let dls = page_downloadables_from_value(v);
    let listed: HashSet<i64> = dls.iter().map(|(dl_id, _)| *dl_id).collect();
    if insert_and_prune {
        let was_downloaded: bool = conn
            .query_row("SELECT first_download_at IS NOT NULL FROM items WHERE id=?", [id], |r| r.get(0))
            .unwrap_or(false);
        let t = now();
        for (pos, (dl_id, name)) in dls.iter().enumerate() {
            conn.execute(
                "INSERT INTO downloadables(id, item_id, label, first_seen, position, is_new, in_page)
                 VALUES(?,?,?,?,?,?,1)
                 ON CONFLICT(id) DO UPDATE SET
                     label=COALESCE(downloadables.label, excluded.label),
                     in_page=1,
                     removed=0",
                params![dl_id, id, name, t, 1000 + pos as i64, was_downloaded],
            )?;
        }
        // Free variations that disappeared from the item page: keep local copies as removed, prune ghosts.
        let prev: Vec<(i64, bool, String)> = {
            let mut st = conn.prepare("SELECT id, in_card, state FROM downloadables WHERE item_id=? AND in_page=1")?;
            let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
            rows
        };
        for (dl_id, in_card, state) in prev {
            if listed.contains(&dl_id) {
                continue;
            }
            if in_card {
                conn.execute("UPDATE downloadables SET in_page=0 WHERE id=?", [dl_id])?;
            } else if matches!(state.as_str(), "done" | "queued" | "downloading") {
                conn.execute("UPDATE downloadables SET in_page=0, removed=1, is_new=0 WHERE id=?", [dl_id])?;
            } else {
                conn.execute("DELETE FROM downloadables WHERE id=?", [dl_id])?;
            }
        }
    } else {
        for (dl_id, name) in &dls {
            conn.execute(
                "UPDATE downloadables SET in_page=1, removed=0, label=COALESCE(label, ?2) WHERE id=?1 AND item_id=?3
                   AND (in_page IS NOT 1 OR removed IS NOT 0 OR (label IS NULL AND ?2 IS NOT NULL))",
                params![dl_id, name, id],
            )?;
        }
    }
    Ok(())
}

/// Applies already-fetched item JSON, writes `_BoothPage.json` atomically, downloads gallery images,
/// and updates image metadata.
pub async fn apply_and_download(app: &AppRef, id: &str, raw: &str) -> Result<()> {
    let dir = app.paths.item_dir(id);
    tokio::fs::create_dir_all(&dir).await?;
    write_via_tmp(&dir, "_BoothPage.json", raw.as_bytes()).await?;
    let (app2, id2, raw2) = (app.clone(), id.to_string(), raw.to_string());
    let images: Vec<String> = tokio::task::spawn_blocking(move || -> Result<Vec<String>> {
        let lang = app2.lang();
        let db = app2.db();
        let images = apply_item_json_inner(&db, &id2, &raw2)?;
        crate::db::reindex(&db, &id2, &lang)?;
        Ok(images)
    })
    .await??;
    download_images(app, id, &images).await;
    let (app2, id2) = (app.clone(), id.to_string());
    let _ = tokio::task::spawn_blocking(move || update_image_info_with(&app2, &id2, &images)).await;
    Ok(())
}

/// Fetches item JSON + gallery images for one Booth item. Returns false if the item page is gone.
pub async fn refresh_item(app: &AppRef, id: &str, booth_id: u64) -> Result<bool> {
    let raw = app.booth.item_json(booth_id).await?;
    let Some(raw) = raw else {
        let db = app.db();
        db.execute("UPDATE items SET delisted=1, meta_at=? WHERE id=?", params![now(), id])?;
        return Ok(false);
    };
    apply_and_download(app, id, &raw).await?;
    Ok(true)
}

/// Writes `dir/name` through a temporary file, so a half-written file never takes its place.
async fn write_via_tmp(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<()> {
    let seq = IMG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    tokio::fs::write(&tmp, data).await?;
    if let Err(e) = tokio::fs::rename(&tmp, dir.join(name)).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// Safe local image filename derived from a remote gallery URL.
pub fn local_image_name(url: &str) -> Option<String> {
    let raw_name = image_file_name(url)?;
    crate::custom::safe_file_name(&raw_name).filter(|n| is_image(n))
}

/// Platform-appropriate lookup key for comparing local image filenames.
pub fn image_key(name: &str) -> String {
    #[cfg(windows)]
    {
        name.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        name.to_string()
    }
}

async fn download_images(app: &AppRef, id: &str, urls: &[String]) {
    let dir = app.paths.item_dir(id);
    let mut seen = HashSet::new();
    let tasks: Vec<(String, String)> = urls
        .iter()
        .filter_map(|url| {
            let name = local_image_name(url)?;
            seen.insert(image_key(&name)).then(|| (url.clone(), name))
        })
        .collect();
    futures_util::stream::iter(tasks)
        .map(|(url, name)| {
            let app = app.clone();
            let dir = dir.clone();
            async move {
                let target = dir.join(&name);
                if tokio::fs::try_exists(&target).await.unwrap_or(false) {
                    return;
                }
                let res = async {
                    let resp = app
                        .booth
                        .get_public(&url, "image/png,image/jpeg,image/webp,image/gif,*/*;q=0.8", true)
                        .await?
                        .error_for_status()?;
                    let ct = header(&resp, reqwest::header::CONTENT_TYPE).unwrap_or("").to_string();
                    let bytes = read_limited(resp, MAX_IMAGE_BYTES).await?.context("image exceeds 30 MB limit")?;
                    if crate::custom::detect_image_ext(&bytes, &ct).is_none() {
                        anyhow::bail!("response is not a supported image");
                    }
                    write_via_tmp(&dir, &name, &bytes).await?;
                    anyhow::Ok(())
                }
                .await;
                if let Err(e) = res {
                    eprintln!("image {url}: {e}");
                }
            }
        })
        .buffer_unordered(4)
        .collect::<Vec<()>>()
        .await;
}

/// Orders already-discovered image file names: Booth's order first, then extras sorted naturally.
pub fn order_local_images(mut present: Vec<String>, remote: &[String]) -> Vec<String> {
    present.sort_by_cached_key(|n| natural_key(n));
    let mut by_key: std::collections::HashMap<String, String> = std::collections::HashMap::with_capacity(present.len());
    for n in &present {
        by_key.entry(image_key(n)).or_insert_with(|| n.clone());
    }
    let mut picked: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(present.len());
    for url in remote {
        if let Some(n) = local_image_name(url) {
            let key = image_key(&n);
            if let Some(actual) = by_key.get(&key) {
                if picked.insert(actual.clone()) {
                    out.push(actual.clone());
                }
            }
        }
    }
    out.extend(present.into_iter().filter(|n| !picked.contains(n)));
    out
}

/// Local gallery images in display order: Booth's order first, then any extra images sorted by name.
pub fn local_images(dir: &Path, remote: &[String]) -> Vec<String> {
    let present: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| is_image(n) && !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    order_local_images(present, remote)
}

/// Recomputes image_bytes and the thumbnail source after images changed.
pub fn update_image_info(app: &AppRef, id: &str) {
    let images: String = app
        .db()
        .query_row("SELECT images FROM items WHERE id=?", [id], |r| r.get(0))
        .unwrap_or_default();
    let remote: Vec<String> = serde_json::from_str(&images).unwrap_or_default();
    update_image_info_with(app, id, &remote);
}

pub fn update_image_info_with(app: &AppRef, id: &str, remote: &[String]) {
    let dir = app.paths.item_dir(id);
    let mut present = Vec::new();
    let mut sigs = std::collections::HashMap::new();
    let mut bytes = 0u64;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let Ok(name) = e.file_name().into_string() else { continue };
            if !name.starts_with('.') && is_image(&name) {
                if let Ok(md) = e.metadata() {
                    bytes += md.len();
                    sigs.insert(name.clone(), file_sig(&md));
                }
                present.push(name);
            }
        }
    }
    let local = order_local_images(present, remote);
    let src = local.first().cloned();
    let sig = src.as_ref().and_then(|s| sigs.get(s)).copied();
    let db = app.db();
    let _ = write_cover(&db, id, bytes as i64, src.as_deref(), sig);
}

/// Identifies a cover file's content cheaply: size and modification time.
pub fn file_sig(md: &std::fs::Metadata) -> i64 {
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    fnv1a(md.len().to_le_bytes().into_iter().chain(mtime.to_le_bytes())) as i64
}

/// FNV-1a: stable across builds, unlike DefaultHasher.
pub(crate) fn fnv1a(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Records the item's cover and total image size. The thumbnail is rebuilt (`thumb_v` bumped, accent reset)
/// when the cover is a different file, or the same file name with new content. An item without a recorded
/// signature (libraries from before it existed) just records it, so upgrading doesn't rebuild every thumbnail.
pub fn write_cover(conn: &Connection, id: &str, image_bytes: i64, src: Option<&str>, sig: Option<i64>) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE items SET image_bytes=?2,
            thumb_v = CASE WHEN thumb_src IS ?3 AND (thumb_sig IS NULL OR thumb_sig IS ?4) THEN thumb_v ELSE thumb_v + 1 END,
            accent = CASE WHEN thumb_src IS ?3 AND (thumb_sig IS NULL OR thumb_sig IS ?4) THEN accent ELSE NULL END,
            thumb_src=?3, thumb_sig=?4
         WHERE id=?1 AND (image_bytes IS NOT ?2 OR thumb_src IS NOT ?3 OR thumb_sig IS NOT ?4)",
        params![id, image_bytes, src, sig],
    )
}

/// Sort key that orders "Image (2)" before "Image (10)".
pub fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((1, 0, std::mem::take(&mut txt).to_lowercase()));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((0, num.parse().unwrap_or(u64::MAX), String::new()));
                num.clear();
            }
            txt.push(c);
        }
    }
    if !num.is_empty() {
        out.push((0, num.parse().unwrap_or(u64::MAX), String::new()));
    }
    if !txt.is_empty() {
        out.push((1, 0, txt.to_lowercase()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_local_images_matches_sanitized_names() {
        let remote = vec![
            "https://booth.pximg.net/a/con.png".to_string(),
            "https://booth.pximg.net/a/cover:1.jpg".to_string(),
            "https://booth.pximg.net/a/extra.webp".to_string(),
        ];
        // `download_images` saves through `safe_file_name`: `con.png` -> `_con.png`, `cover:1.jpg` -> `cover_1.jpg`.
        let present = vec!["z_other.png".to_string(), "cover_1.jpg".to_string(), "_con.png".to_string()];
        let ordered = order_local_images(present, &remote);
        assert_eq!(ordered, vec!["_con.png", "cover_1.jpg", "z_other.png"]);
    }
}
