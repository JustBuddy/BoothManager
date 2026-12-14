//! Read models for the API: item summaries, search/filter/sort, item details.

use crate::items::local_images;
use crate::state::AppRef;
use anyhow::{anyhow, Result};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const PATH_SET: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

pub fn enc(s: &str) -> String {
    utf8_percent_encode(s, PATH_SET).to_string()
}

pub fn media_url(id: &str, rel: &str) -> String {
    let parts: Vec<String> = rel.split('/').map(enc).collect();
    format!("/media/{}/{}", enc(id), parts.join("/"))
}

#[derive(Serialize, Clone, Debug)]
pub struct Summary {
    pub id: String,
    pub booth_id: Option<i64>,
    pub source: String,
    pub name: String,
    pub name_en: Option<String>,
    pub shop_name: Option<String>,
    pub shop_name_en: Option<String>,
    pub thumb_url: Option<String>,
    /// Original animated GIF URL when the item's cover is a `.gif` (used for hover animation).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb_anim_url: Option<String>,
    pub accent: Option<String>,
    pub is_avatar: bool,
    pub is_adult: bool,
    pub price: Option<String>,
    pub wish_count: Option<i64>,
    pub published_at: Option<String>,
    pub added_at: i64,
    pub library_order: Option<i64>,
    pub size_bytes: i64,
    pub file_count: i64,
    pub dl_state: &'static str,
    pub has_update: bool,
    pub favorite: bool,
    pub hidden: bool,
    /// Hidden by the scan because its folder is missing from Assets.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub folder_missing: bool,
    /// The shop's cached icon (`/shops/icon/<subdomain>?v=...`), once downloaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shop_icon: Option<String>,
    pub delisted: bool,
    pub related_count: i64,
    /// The user's labels on the item (ids), in label order.
    pub labels: Vec<i64>,
    /// The name the user gave the item (Rename). Shown instead of the title and the automatic short name.
    pub display_name: Option<String>,
    /// Avatars only: just the avatar's name, without the title's noise (Latin script preferred).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    /// Avatars only: the name in its original script (for when English titles are off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name_ja: Option<String>,
    /// Set by a search for this avatar's name: listed first and highlighted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(skip)]
    pub tags: Vec<String>,
    #[serde(skip)]
    pub aliases: Vec<String>,
    #[serde(skip)]
    pub price_value: Option<f64>,
}

pub fn adult_regex(keywords: &[String]) -> Option<Regex> {
    let parts: Vec<String> = keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()).map(regex::escape).collect();
    if parts.is_empty() {
        return None;
    }
    Regex::new(&format!("(?i){}", parts.join("|"))).ok()
}

const SUMMARY_SQL: &str = "
SELECT i.id, i.booth_id, i.source, i.name, tn.text, i.shop_name, ts.text,
       i.thumb_src, i.thumb_v, i.card_thumb, i.images, i.accent, i.is_avatar, i.is_adult, i.price, i.wish_count,
       i.published_at, i.added_at, i.library_order, i.favorite, i.delisted,
       COALESCE(lf.bytes, 0), COALESCE(lf.n, 0),
       COALESCE(d.total, 0), COALESCE(d.done, 0), COALESCE(d.active, 0), COALESCE(d.upd, 0),
       COALESCE(rs.n, 0) + COALESCE(rd.n, 0),
       i.tags, i.aliases, i.price_value, i.price_currency, i.image_bytes, i.display_name,
       il.lbls,
       i.hidden, i.missing_hid, CASE WHEN sh.icon_src IS NOT NULL THEN sh.subdomain END, sh.icon_src
FROM items i
LEFT JOIN translations tn ON tn.src = i.name AND tn.lang = ?1
LEFT JOIN translations ts ON ts.src = i.shop_name AND ts.lang = ?1
LEFT JOIN shops sh ON sh.url = i.shop_url
LEFT JOIN (SELECT item_id, SUM(size) bytes, COUNT(*) n FROM local_files GROUP BY item_id) lf ON lf.item_id = i.id
LEFT JOIN (SELECT item_id,
              SUM(CASE WHEN state <> 'ignored' AND (removed = 0 OR state = 'done') THEN 1 ELSE 0 END) total,
              SUM(CASE WHEN state = 'done' THEN 1 ELSE 0 END) done,
              SUM(CASE WHEN state IN ('queued', 'downloading') THEN 1 ELSE 0 END) active,
              SUM(CASE WHEN is_new = 1 AND state NOT IN ('done', 'ignored') AND removed = 0 THEN 1 ELSE 0 END) upd
           FROM downloadables GROUP BY item_id) d ON d.item_id = i.id
LEFT JOIN (SELECT r.src, COUNT(*) n FROM relations r JOIN items j ON j.id = r.dst WHERE j.hidden = 0 GROUP BY r.src) rs ON rs.src = i.id
LEFT JOIN (SELECT r.dst, COUNT(*) n FROM relations r JOIN items j ON j.id = r.src WHERE j.hidden = 0 GROUP BY r.dst) rd ON rd.dst = i.id
LEFT JOIN (SELECT il.item_id, group_concat(il.label_id, ',' ORDER BY l.position, l.id) lbls
           FROM item_labels il JOIN labels l ON l.id = il.label_id GROUP BY il.item_id) il ON il.item_id = i.id
";

fn is_gif_path(s: &str) -> bool {
    // Byte comparison: slicing the str could split a multi-byte character (`…画像`) and panic.
    let clean = s.split(['?', '#']).next().unwrap_or(s).as_bytes();
    clean.len() >= 4 && clean[clean.len() - 4..].eq_ignore_ascii_case(b".gif")
}

fn thumb_urls(id: &str, thumb_src: &Option<String>, v: i64, images: &str, card: &Option<String>) -> (Option<String>, Option<String>) {
    if let Some(src) = thumb_src {
        let thumb = Some(format!("/thumbs/{}.jpg?v={v}", enc(id)));
        let anim = is_gif_path(src).then(|| format!("{}?v={v}", media_url(id, src)));
        return (thumb, anim);
    }
    let first = if images.len() > 2 {
        serde_json::from_str::<Vec<String>>(images).ok().and_then(|v| v.into_iter().next())
    } else {
        None
    }
    .or_else(|| card.clone());
    let anim = first.as_ref().filter(|u| is_gif_path(u)).cloned();
    (first, anim)
}

fn map_summary_rows(st: &mut rusqlite::Statement, args: &[&dyn rusqlite::ToSql], adult: &Option<Regex>) -> Result<Vec<Summary>> {
    // Each row becomes `Ok(Ok(summary))`, or `Ok(Err(message))` when it fails to convert, so the failure can name the item.
    let rows = st.query_map(args, |r| -> rusqlite::Result<std::result::Result<Summary, String>> {
        let log_id: String = r.get::<_, String>(0).unwrap_or_else(|_| "?".into());
        let built = (|| -> rusqlite::Result<Summary> {
        let id: String = r.get(0)?;
        let thumb_src: Option<String> = r.get(7)?;
        let images: String = r.get(10)?;
        let card: Option<String> = r.get(9)?;
        let name: String = r.get(3)?;
        let is_adult_flag: bool = r.get(13)?;
        let lf_n: i64 = r.get(22)?;
        let total: i64 = r.get(23)?;
        let done: i64 = r.get(24)?;
        let active: i64 = r.get(25)?;
        let upd: i64 = r.get(26)?;
        let dl_state = if active > 0 {
            "downloading"
        } else if total == 0 {
            if lf_n > 0 { "complete" } else { "no_files" }
        } else if done >= total {
            "complete"
        } else if done == 0 && lf_n == 0 {
            "none"
        } else {
            "partial"
        };
        let tags_raw: String = r.get(28)?;
        let tags: Vec<String> = if tags_raw.len() > 2 { serde_json::from_str(&tags_raw).unwrap_or_default() } else { Vec::new() };
        let aliases_raw: String = r.get(29)?;
        let aliases: Vec<String> = if aliases_raw.len() > 2 { serde_json::from_str(&aliases_raw).unwrap_or_default() } else { Vec::new() };
        let thumb_v: i64 = r.get(8)?;
        let (thumb_url, thumb_anim_url) = thumb_urls(&id, &thumb_src, thumb_v, &images, &card);
        let source: String = r.get(2)?;
        let name_en: Option<String> = r.get(4)?;
        let is_avatar: bool = r.get(12)?;
        let (short_name, short_name_ja) = if is_avatar && source != "custom" {
            let n = crate::names::avatar_cached(&name, name_en.as_deref());
            let sn = n.latin.clone().or_else(|| n.native.clone());
            let sj = n.native.or(n.latin);
            (sn, sj)
        } else {
            (None, None)
        };
        Ok(Summary {
            thumb_url,
            thumb_anim_url,
            booth_id: r.get(1)?,
            source,
            name_en,
            shop_name: r.get(5)?,
            shop_name_en: r.get(6)?,
            accent: r.get(11)?,
            is_avatar,
            is_adult: is_adult_flag || adult.as_ref().is_some_and(|re| re.is_match(&name)),
            price: r.get(14)?,
            wish_count: r.get(15)?,
            published_at: r.get(16)?,
            added_at: r.get(17)?,
            library_order: r.get(18)?,
            favorite: r.get(19)?,
            hidden: r.get(35)?,
            folder_missing: r.get(36)?,
            shop_icon: match (r.get::<_, Option<String>>(37)?, r.get::<_, Option<String>>(38)?) {
                (Some(d), Some(src)) => Some(crate::shops::icon_path(&d, &src)),
                _ => None,
            },
            delisted: r.get(20)?,
            size_bytes: r.get(21)?,
            file_count: total + (lf_n - done).max(0),
            dl_state,
            has_update: upd > 0,
            related_count: r.get(27)?,
            labels: r
                .get::<_, Option<String>>(34)?
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default(),
            display_name: r.get::<_, Option<String>>(33)?.filter(|s| !s.trim().is_empty()),
            short_name,
            short_name_ja,
            pinned: false,
            tags,
            aliases,
            price_value: r.get(30)?,
            name,
            id,
        })
        })();
        Ok(built.map_err(|e| format!("item {log_id}: {e}")))
    })?;
    // A row that fails to convert is skipped, not fatal, but say so: otherwise the item just vanishes from the grid.
    Ok(rows
        .filter_map(|r| match r {
            Ok(Ok(s)) => Some(s),
            Ok(Err(msg)) => {
                eprintln!("query: skipping an item that could not be read: {msg}");
                None
            }
            Err(e) => {
                eprintln!("query: skipping a row that could not be read: {e}");
                None
            }
        })
        .collect())
}

pub fn summaries(conn: &Connection, lang: &str, adult: &Option<Regex>, where_sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<Summary>> {
    let sql = if where_sql.is_empty() {
        std::borrow::Cow::Borrowed(SUMMARY_SQL)
    } else {
        std::borrow::Cow::Owned(format!("{SUMMARY_SQL} {where_sql}"))
    };
    let mut st = conn.prepare_cached(&sql)?;
    let mut all_args: Vec<&dyn rusqlite::ToSql> = vec![&lang];
    all_args.extend_from_slice(args);
    map_summary_rows(&mut st, all_args.as_slice(), adult)
}

/// Fetches summaries for a specific set of item IDs in one indexed query (no full-table GROUP BY scans).
fn summaries_for_ids(conn: &Connection, lang: &str, adult: &Option<Regex>, ids: &[&str]) -> Result<HashMap<String, Summary>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut uniq: Vec<&str> = Vec::with_capacity(ids.len());
    let mut seen: HashSet<&str> = HashSet::with_capacity(ids.len());
    for &id in ids {
        if seen.insert(id) {
            uniq.push(id);
        }
    }
    let mut map = HashMap::with_capacity(uniq.len());
    for chunk in uniq.chunks(400) {
        let ph: String = (0..chunk.len()).map(|i| format!("?{}", i + 2)).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT i.id, i.booth_id, i.source, i.name, tn.text, i.shop_name, ts.text,
                    i.thumb_src, i.thumb_v, i.card_thumb, i.images, i.accent, i.is_avatar, i.is_adult, i.price, i.wish_count,
                    i.published_at, i.added_at, i.library_order, i.favorite, i.delisted,
                    COALESCE(lf.bytes, 0), COALESCE(lf.n, 0),
                    COALESCE(d.total, 0), COALESCE(d.done, 0), COALESCE(d.active, 0), COALESCE(d.upd, 0),
                    COALESCE(rs.n, 0) + COALESCE(rd.n, 0),
                    i.tags, i.aliases, i.price_value, i.price_currency, i.image_bytes, i.display_name,
                    (SELECT group_concat(il.label_id, ',' ORDER BY l.position, l.id)
                       FROM item_labels il JOIN labels l ON l.id = il.label_id WHERE il.item_id = i.id),
                    i.hidden, i.missing_hid, CASE WHEN sh.icon_src IS NOT NULL THEN sh.subdomain END, sh.icon_src
             FROM items i
             LEFT JOIN translations tn ON tn.src = i.name AND tn.lang = ?1
             LEFT JOIN translations ts ON ts.src = i.shop_name AND ts.lang = ?1
LEFT JOIN shops sh ON sh.url = i.shop_url
             LEFT JOIN (SELECT item_id, SUM(size) bytes, COUNT(*) n FROM local_files WHERE item_id IN ({ph}) GROUP BY item_id) lf ON lf.item_id = i.id
             LEFT JOIN (SELECT item_id,
                           SUM(CASE WHEN state <> 'ignored' AND (removed = 0 OR state = 'done') THEN 1 ELSE 0 END) total,
                           SUM(CASE WHEN state = 'done' THEN 1 ELSE 0 END) done,
                           SUM(CASE WHEN state IN ('queued', 'downloading') THEN 1 ELSE 0 END) active,
                           SUM(CASE WHEN is_new = 1 AND state NOT IN ('done', 'ignored') AND removed = 0 THEN 1 ELSE 0 END) upd
                        FROM downloadables WHERE item_id IN ({ph}) GROUP BY item_id) d ON d.item_id = i.id
             LEFT JOIN (SELECT r.src, COUNT(*) n FROM relations r JOIN items j ON j.id = r.dst WHERE r.src IN ({ph}) AND j.hidden = 0 GROUP BY r.src) rs ON rs.src = i.id
             LEFT JOIN (SELECT r.dst, COUNT(*) n FROM relations r JOIN items j ON j.id = r.src WHERE r.dst IN ({ph}) AND j.hidden = 0 GROUP BY r.dst) rd ON rd.dst = i.id
             WHERE i.id IN ({ph})"
        );
        let mut st = conn.prepare(&sql)?;
        let mut all_args: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(1 + chunk.len());
        all_args.push(&lang);
        for id in chunk {
            all_args.push(id);
        }
        for s in map_summary_rows(&mut st, all_args.as_slice(), adult)? {
            map.insert(s.id.clone(), s);
        }
    }
    Ok(map)
}

// ---------- search ----------

#[derive(Debug, PartialEq)]
struct Term {
    neg: bool,
    key: Option<String>,
    value: String,
}

fn tokenize(q: &str) -> Vec<Term> {
    let mut out = Vec::new();
    let chars: Vec<char> = q.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut neg = false;
        if chars[i] == '-' && i + 1 < chars.len() && !chars[i + 1].is_whitespace() {
            neg = true;
            i += 1;
        }
        let mut tok = String::new();
        let mut key = None;
        while i < chars.len() && !chars[i].is_whitespace() {
            if chars[i] == '"' {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    tok.push(chars[i]);
                    i += 1;
                }
                i += 1;
                continue;
            }
            if chars[i] == ':' && key.is_none() && !tok.is_empty() && tok.chars().all(|c| c.is_ascii_alphabetic()) {
                key = Some(tok.to_ascii_lowercase());
                tok.clear();
                i += 1;
                continue;
            }
            tok.push(chars[i]);
            i += 1;
        }
        if let Some(k) = &key {
            if !["shop", "author", "tag", "rel", "id", "is", "label"].contains(&k.as_str()) {
                tok = format!("{k}:{tok}");
                key = None;
            }
        }
        if !tok.is_empty() {
            out.push(Term { neg, key, value: tok });
        }
    }
    out
}

fn fts_ids(conn: &Connection, text: &str) -> Result<HashSet<String>> {
    let q = format!("\"{}\"", text.replace('"', "\"\""));
    let mut st = conn.prepare("SELECT id FROM items_fts WHERE items_fts MATCH ?")?;
    let v = st.query_map([q], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
    Ok(v)
}

pub fn filter_items(app: &AppRef, p: &HashMap<String, String>) -> Result<Vec<Summary>> {
    let lang = app.lang();
    let db = app.db();
    let mut items = (*app.cached_summaries(&db, &lang)?).clone();
    let get = |k: &str| p.get(k).map(|s| s.as_str()).unwrap_or("");

    let terms = tokenize(get("q"));
    let name_terms: Vec<String> = terms.iter().filter(|t| t.key.is_none() && !t.neg).map(|t| t.value.to_lowercase()).collect();
    let wants_hidden = terms
        .iter()
        .any(|t| !t.neg && t.key.as_deref() == Some("is") && t.value.eq_ignore_ascii_case("hidden"));

    match get("type") {
        "avatar" => items.retain(|i| i.is_avatar),
        "asset" => items.retain(|i| !i.is_avatar),
        _ => {}
    }
    let status = get("status");
    // Hidden items only appear when Status is explicitly "hidden" or the query explicitly asks for `is:hidden`.
    if status == "hidden" {
        items.retain(|i| i.hidden);
    } else {
        if !wants_hidden {
            items.retain(|i| !i.hidden);
        }
        match status {
            "downloaded" => items.retain(|i| i.dl_state == "complete"),
            "not_downloaded" => items.retain(|i| matches!(i.dl_state, "none" | "partial")),
            "updates" => items.retain(|i| i.has_update),
            "favorites" => items.retain(|i| i.favorite),
            "delisted" => items.retain(|i| i.delisted),
            "custom" => items.retain(|i| i.source == "custom"),
            _ => {}
        }
    }
    match get("adult") {
        "hide" => items.retain(|i| !i.is_adult),
        "only" => items.retain(|i| i.is_adult),
        _ => {}
    }
    // labels=3,7 (ids) and/or "none" for items without labels; label_mode=all needs every one, else any.
    let wanted: Vec<&str> = get("labels").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if !wanted.is_empty() {
        let none = wanted.contains(&"none");
        let ids: Vec<i64> = wanted.iter().filter_map(|s| s.parse().ok()).collect();
        if get("label_mode") == "all" {
            items.retain(|i| if none { i.labels.is_empty() && ids.is_empty() } else { ids.iter().all(|l| i.labels.contains(l)) });
        } else {
            items.retain(|i| (none && i.labels.is_empty()) || ids.iter().any(|l| i.labels.contains(l)));
        }
    }

    let mut cached_labels: Option<Vec<crate::labels::Label>> = None;
    for term in terms {
        let v = term.value.to_lowercase();
        let keep: Box<dyn Fn(&Summary) -> bool> = match term.key.as_deref() {
            Some("shop" | "author") => Box::new(move |i: &Summary| {
                i.shop_name.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                    || i.shop_name_en.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
            }),
            Some("tag") => Box::new(move |i: &Summary| i.tags.iter().any(|t| t.to_lowercase() == v)
                || i.tags.iter().any(|t| t.to_lowercase().contains(&v))),
            Some("id") => Box::new(move |i: &Summary| i.id.to_lowercase() == v),
            Some("rel") => {
                let mut set: HashSet<String> = HashSet::from([term.value.clone()]);
                let mut st = db.prepare("SELECT src FROM relations WHERE dst=?1 UNION SELECT dst FROM relations WHERE src=?1")?;
                set.extend(st.query_map([&term.value], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()));
                Box::new(move |i: &Summary| set.contains(&i.id))
            }
            Some("label") => {
                // The label with exactly that name, otherwise every label whose name contains it.
                let all = match &cached_labels {
                    Some(l) => l,
                    None => cached_labels.insert(crate::labels::list(&db)?),
                };
                let exact: Vec<i64> = all.iter().filter(|l| l.name.to_lowercase() == v).map(|l| l.id).collect();
                let ids: HashSet<i64> = if exact.is_empty() {
                    all.iter().filter(|l| l.name.to_lowercase().contains(&v)).map(|l| l.id).collect()
                } else {
                    exact.into_iter().collect()
                };
                Box::new(move |i: &Summary| i.labels.iter().any(|l| ids.contains(l)))
            }
            Some("is") => {
                // An unknown `is:` value is ignored, negated or not: the result below is `keep != neg`,
                // so "keep" must be `!neg` for it to leave every item in.
                let ignore = !term.neg;
                Box::new(move |i: &Summary| match v.as_str() {
                    "avatar" => i.is_avatar,
                    "asset" => !i.is_avatar,
                    "adult" | "nsfw" => i.is_adult,
                    "fav" | "favorite" => i.favorite,
                    "hidden" => i.hidden,
                    "update" | "updates" => i.has_update,
                    "delisted" => i.delisted,
                    "missing" => matches!(i.dl_state, "none" | "partial"),
                    "downloaded" => i.dl_state == "complete",
                    "custom" => i.source == "custom",
                    "gift" => i.source == "gift",
                    "free" => i.source == "free",
                    "manual" | "added" => i.source == "manual",
                    "labeled" | "labelled" => !i.labels.is_empty(),
                    "unlabeled" | "unlabelled" => i.labels.is_empty(),
                    _ => ignore,
                })
            }
            _ => {
                if v.chars().count() >= 3 {
                    let ids = fts_ids(&db, &term.value)?;
                    Box::new(move |i: &Summary| ids.contains(&i.id))
                } else {
                    Box::new(move |i: &Summary| {
                        i.name.to_lowercase().contains(&v)
                            || i.name_en.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                            || i.display_name.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                            || i.short_name.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                            || i.shop_name.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                            || i.shop_name_en.as_deref().is_some_and(|s| s.to_lowercase().contains(&v))
                            || i.tags.iter().any(|t| t.to_lowercase().contains(&v))
                            || i.aliases.iter().any(|t| t.to_lowercase().contains(&v))
                            || i.id == v
                    })
                }
            }
        };
        items.retain(|i| keep(i) != term.neg);
    }
    let label_pos = if get("sort") == "label" { crate::labels::positions(&db)? } else { HashMap::new() };
    drop(db);

    let desc = get("order") != "asc";
    let disp = |i: &Summary| {
        i.display_name.clone().or_else(|| i.short_name.clone()).or_else(|| i.name_en.clone()).unwrap_or_else(|| i.name.clone()).to_lowercase()
    };
    match get("sort") {
        "added" => items.sort_by_key(|i| i.added_at),
        "name" => items.sort_by_cached_key(disp),
        "published" => items.sort_by(|a, b| a.published_at.cmp(&b.published_at)),
        "size" => items.sort_by_key(|i| i.size_bytes),
        "price" => items.sort_by(|a, b| a.price_value.unwrap_or(-1.0).total_cmp(&b.price_value.unwrap_or(-1.0))),
        "wishes" => items.sort_by_key(|i| i.wish_count.unwrap_or(-1)),
        // Booth items by numeric id; custom/local ids (non-numeric) by text, kept last below.
        "id" => items.sort_by_cached_key(|i| match i.id.parse::<u64>() {
            Ok(x) => (0u8, x, String::new()),
            Err(_) => (1u8, 0, i.id.clone()),
        }),
        "shop" => items.sort_by_cached_key(|i| i.shop_name.clone().unwrap_or_default().to_lowercase()),
        "label" => {
            // Grouped by first label in label order, by name inside a group. "desc" is the default order,
            // so the key is built reversed: first label first. Unlabeled items stay last in both directions.
            items.sort_by_cached_key(|i| {
                let first = i.labels.first().map(|l| label_pos.get(l).copied().unwrap_or(i64::MAX));
                (std::cmp::Reverse(first.unwrap_or(i64::MAX)), std::cmp::Reverse(disp(i)))
            });
        }
        _ => {
            // library: 0 = newest purchase. "desc" (default) = newest first; items not in the library last.
            items.sort_by_key(|i| (i.library_order.is_none(), std::cmp::Reverse(i.library_order.unwrap_or(0)), i.added_at));
        }
    }
    if desc {
        items.reverse();
    }
    if get("sort") == "label" {
        let (mut a, b): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| !i.labels.is_empty());
        a.extend(b);
        items = a;
    }
    if get("sort") == "id" {
        // keep non-Booth (custom/local) ids at the end in both directions
        let (mut a, b): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.id.parse::<u64>().is_ok());
        a.extend(b);
        items = a;
    }
    if get("sort") == "library" || get("sort").is_empty() {
        // keep unlisted (local/custom) items at the end in both directions
        let (mut a, b): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.library_order.is_some());
        a.extend(b);
        items = a;
    }
    // Searching an avatar's name puts that avatar first, whatever the sort: an exact name match, then a name
    // that starts with the search, then any other avatar whose names contain every search word. Inside a rank
    // the chosen sort is kept. `pinned` lets the UI highlight them.
    let q = name_terms.join(" ");
    if q.chars().count() >= 2 {
        let rank = |i: &Summary| -> Option<u8> {
            if !i.is_avatar {
                return None;
            }
            let short: Vec<String> = [&i.display_name, &i.short_name, &i.short_name_ja]
                .into_iter()
                .flatten()
                .chain(i.aliases.iter())
                .map(|s| s.to_lowercase())
                .collect();
            let full = [Some(&i.name), i.name_en.as_ref()].into_iter().flatten().map(|s| s.to_lowercase());
            let names: Vec<String> = short.iter().cloned().chain(full).collect();
            if !name_terms.iter().all(|t| names.iter().any(|n| n.contains(t.as_str()))) {
                return None;
            }
            Some(if short.contains(&q) {
                0
            } else if short.iter().any(|s| s.starts_with(&q)) {
                1
            } else {
                2
            })
        };
        let ranks: Vec<Option<u8>> = items.iter().map(rank).collect();
        if ranks.iter().any(Option::is_some) {
            let mut pinned: Vec<(u8, Summary)> = Vec::new();
            let mut rest = Vec::with_capacity(items.len());
            for (mut i, r) in items.into_iter().zip(ranks) {
                match r {
                    Some(r) => {
                        i.pinned = true;
                        pinned.push((r, i));
                    }
                    None => rest.push(i),
                }
            }
            pinned.sort_by_key(|(r, _)| *r);
            items = pinned.into_iter().map(|(_, i)| i).chain(rest).collect();
        }
    }
    Ok(items)
}

// ---------- details ----------

static VRC_AVATAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://vrchat\.com/home/avatar/avtr_[a-f0-9-]+").unwrap());
static VRC_WORLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https://vrchat\.com/home/(?:world/|launch\?worldId=)wrld_[a-f0-9-]+").unwrap());
static FACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)face[\s_-]*tracking|フェイストラッキング|顔トラッキング").unwrap());
static QUEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bquest\b|android|クエスト|モバイル").unwrap());
static MOCHI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)mochifitt|モチフィッタ").unwrap());

fn mini_from_map(map: &HashMap<String, Summary>, ids: &[String]) -> Result<Vec<Value>> {
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(s) = map.get(id) {
            // Full summaries: related tiles get the same context menu as grid cards.
            out.push(serde_json::to_value(s)?);
        }
    }
    Ok(out)
}

pub fn downloadable_json(app: &AppRef, r: &rusqlite::Row, item_id: &str) -> rusqlite::Result<Value> {
    let id: i64 = r.get("id")?;
    let state: String = r.get("state")?;
    let filename: Option<String> = r.get("filename")?;
    let mut bytes_done: i64 = r.get("bytes_done")?;
    let mut size: Option<i64> = r.get("size")?;
    if state == "downloading" {
        if let Some((b, s)) = app.downloads.live_progress(id) {
            bytes_done = b as i64;
            size = s.map(|x| x as i64).or(size);
        }
    }
    let url = (state == "done").then(|| filename.as_deref().map(|f| media_url(item_id, &format!("Binary/{f}")))).flatten();
    Ok(json!({
        "id": id, "label": r.get::<_, Option<String>>("label")?, "filename": filename, "size": size,
        "bytes_done": bytes_done, "state": state, "error": r.get::<_, Option<String>>("error")?,
        "removed": r.get::<_, bool>("removed")?, "is_new": r.get::<_, bool>("is_new")?,
        "first_seen": r.get::<_, i64>("first_seen")?, "downloaded_at": r.get::<_, Option<i64>>("downloaded_at")?,
        "url": url,
    }))
}

pub fn detail(app: &AppRef, id: &str) -> Result<Value> {
    let adult = app.adult_regex();
    let lang = app.lang();
    let dir = app.paths.item_dir(id);
    let db = app.db();
    let s = summaries_for_ids(&db, &lang, &adult, &[id])?.remove(id).ok_or_else(|| anyhow!("item not found"))?;
    let (description, url, shop_url, category, images, note): (Option<String>, Option<String>, Option<String>, Option<String>, String, String) =
        db.query_row(
            "SELECT description, url, shop_url, category, images, note FROM items WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?;
    let description_en = description.as_deref().and_then(|d| crate::db::translation(&db, d, &lang));
    let remote: Vec<String> = serde_json::from_str(&images).unwrap_or_default();

    let downloadables: Vec<Value> = {
        let mut st = db.prepare("SELECT * FROM downloadables WHERE item_id=? ORDER BY removed, position, id")?;
        let v = st.query_map([id], |r| downloadable_json(app, r, id))?.filter_map(|r| r.ok()).collect();
        v
    };
    let claimed: HashSet<String> = downloadables
        .iter()
        .filter(|d| d["state"] == "done")
        .filter_map(|d| d["filename"].as_str().map(str::to_string))
        .collect();
    let local_files: Vec<Value> = {
        let mut st = db.prepare("SELECT name, size FROM local_files WHERE item_id=? ORDER BY name")?;
        let v = st
            .query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .filter_map(|r| r.ok())
            .filter(|(n, _)| !claimed.contains(n))
            .map(|(n, sz)| {
                let base = n.rsplit('/').next().unwrap_or(&n).to_string();
                json!({"name": base, "path": n, "size": sz, "url": media_url(id, &format!("Binary/{n}"))})
            })
            .collect();
        v
    };
    let col = |sql: &str| -> Result<Vec<String>> {
        let mut st = db.prepare(sql)?;
        let v = st.query_map([id], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    };
    let avatar_ids = col("SELECT r.dst FROM relations r JOIN items j ON j.id = r.dst WHERE r.src=? AND j.hidden=0")?;
    let asset_ids = col("SELECT r.src FROM relations r JOIN items j ON j.id = r.src WHERE r.dst=? AND j.hidden=0")?;
    let shop_ids: Vec<String> = match &s.shop_name {
        Some(shop) => {
            let mut st = db.prepare("SELECT id FROM items WHERE shop_name=? AND id<>? AND hidden=0 ORDER BY COALESCE(library_order, 1e9) LIMIT 24")?;
            let v = st.query_map(params![shop, id], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
            v
        }
        None => vec![],
    };
    let all_rel_ids: Vec<&str> = avatar_ids.iter().chain(asset_ids.iter()).chain(shop_ids.iter()).map(String::as_str).collect();
    let rel_map = summaries_for_ids(&db, &lang, &adult, &all_rel_ids)?;
    let avatars = mini_from_map(&rel_map, &avatar_ids)?;
    let assets = mini_from_map(&rel_map, &asset_ids)?;
    let more = mini_from_map(&rel_map, &shop_ids)?;
    drop(db);

    let local = local_images(&dir, &remote);
    let mut imgs: Vec<String> = local.iter().map(|n| media_url(id, n)).collect();
    for r in &remote {
        let present = crate::items::image_file_name(r).is_some_and(|n| local.contains(&n));
        if !present {
            imgs.push(r.clone());
        }
    }

    let desc = description.clone().unwrap_or_default();
    let hay = format!("{} {} {} {}", s.name, s.tags.join(" "), desc, description_en.clone().unwrap_or_default());
    let mut v = serde_json::to_value(&s)?;
    let o = v.as_object_mut().unwrap();
    o.insert("description".into(), json!(description));
    o.insert("description_en".into(), json!(description_en));
    o.insert("url".into(), json!(url.or_else(|| s.booth_id.map(|b| format!("https://booth.pm/items/{b}")))));
    o.insert("shop_url".into(), json!(shop_url));
    o.insert("category".into(), json!(category));
    o.insert("tags".into(), json!(s.tags));
    o.insert("images".into(), json!(imgs));
    o.insert("downloadables".into(), json!(downloadables));
    o.insert("local_files".into(), json!(local_files));
    o.insert("avatars".into(), json!(avatars));
    o.insert("assets".into(), json!(assets));
    o.insert("more_by_shop".into(), json!(more));
    o.insert("vrc_avatar".into(), json!(VRC_AVATAR.find(&desc).map(|m| m.as_str())));
    o.insert("vrc_world".into(), json!(VRC_WORLD.find(&desc).map(|m| m.as_str())));
    o.insert(
        "features".into(),
        json!({"face_tracking": FACE.is_match(&hay), "quest": QUEST.is_match(&hay), "mochi": MOCHI.is_match(&hay)}),
    );
    o.insert("note".into(), json!(note));
    o.insert("aliases".into(), json!(s.aliases));
    o.insert("folder".into(), json!(format!("Assets/{id}")));
    Ok(v)
}

pub fn downloadable(app: &AppRef, id: i64) -> Result<Value> {
    let db = app.db();
    let item_id: String = db
        .query_row("SELECT item_id FROM downloadables WHERE id=?", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| anyhow!("file not found"))?;
    let v = db.query_row("SELECT * FROM downloadables WHERE id=?", [id], |r| downloadable_json(app, r, &item_id))?;
    Ok(v)
}

pub fn stats(app: &AppRef) -> Result<Value> {
    let lang = app.lang();
    let mut total_items = 0usize;
    let mut avatars = 0usize;
    let mut custom = 0usize;
    let mut image_bytes = 0i64;
    let mut oldest_purchase_order: Option<i64> = None;
    let mut spent: HashMap<String, f64> = HashMap::new();
    let mut shops: HashMap<String, i64> = HashMap::new();
    let mut shop_urls: HashMap<String, String> = HashMap::new();
    let mut tags: HashMap<String, i64> = HashMap::new();

    let (total_bytes, file_count, downloaded, top_shops_raw) = {
        let db = app.db();
        {
            let mut st = db.prepare_cached(
                "SELECT source, is_avatar, price_value, price_currency, shop_name, shop_url, tags, image_bytes, library_order FROM items",
            )?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                ))
            })?;
            for row in rows.flatten() {
                let (source, is_avatar, pv, pc, shop_name, shop_url, tags_raw, ib, lo) = row;
                total_items += 1;
                if is_avatar {
                    avatars += 1;
                }
                if source == "custom" {
                    custom += 1;
                }
                image_bytes += ib;
                if let Some(o) = lo {
                    oldest_purchase_order = Some(oldest_purchase_order.map_or(o, |cur| cur.max(o)));
                }
                // Gifts were paid for by someone else.
                if !matches!(source.as_str(), "custom" | "free" | "manual" | "gift") {
                    // Shops set 9,999,999 JPY (Booth's maximum) to stop sales; that is not what anyone paid.
                    if let (Some(v), Some(c)) = (pv.filter(|v| *v < 1_000_000.0), pc) {
                        *spent.entry(c).or_default() += v;
                    }
                }
                if let Some(s) = shop_name {
                    *shops.entry(s.clone()).or_default() += 1;
                    if let Some(u) = shop_url {
                        shop_urls.entry(s).or_insert(u);
                    }
                }
                if tags_raw.len() > 2 {
                    if let Ok(list) = serde_json::from_str::<Vec<String>>(&tags_raw) {
                        for t in list {
                            *tags.entry(t).or_default() += 1;
                        }
                    }
                }
            }
        }
        let total_bytes: i64 = db.query_row(
            "SELECT COALESCE(SUM(lf.size), 0) FROM local_files lf JOIN items i ON i.id = lf.item_id",
            [],
            |r| r.get(0),
        )?;
        // Both counts are over Booth downloadables so "x of y files" compares like with like.
        let (file_count, downloaded): (i64, i64) = db.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN state='done' THEN 1 ELSE 0 END), 0) FROM downloadables WHERE removed=0 OR state='done'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        let mut shop_vec: Vec<(String, i64)> = shops.iter().map(|(k, &v)| (k.clone(), v)).collect();
        shop_vec.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        shop_vec.truncate(15);

        let mut tr_st = db.prepare_cached("SELECT text FROM translations WHERE src=?1 AND lang=?2")?;
        let mut sh_st = db.prepare_cached("SELECT subdomain, icon_src FROM shops WHERE url=?1 AND icon_src IS NOT NULL")?;
        let mut top_shops = Vec::with_capacity(shop_vec.len());
        for (name, count) in shop_vec {
            let name_en: Option<String> = tr_st.query_row(params![&name, &lang], |r| r.get(0)).optional().ok().flatten();
            let icon: Option<String> = shop_urls.get(&name).and_then(|u| {
                sh_st
                    .query_row([u], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)))
                    .optional()
                    .ok()
                    .flatten()
                    .and_then(|(d, src)| Some(crate::shops::icon_path(&d?, &src?)))
            });
            top_shops.push(json!({ "name": name, "count": count, "icon": icon, "name_en": name_en }));
        }
        (total_bytes, file_count, downloaded, top_shops)
    };

    let mut tag_vec: Vec<(String, i64)> = tags.into_iter().collect();
    tag_vec.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top_tags: Vec<Value> = tag_vec.into_iter().take(30).map(|(name, count)| json!({"name": name, "count": count})).collect();

    Ok(json!({
        "items": total_items,
        "avatars": avatars,
        "assets": total_items - avatars,
        "custom": custom,
        "total_bytes": total_bytes,
        "image_bytes": image_bytes,
        "file_count": file_count,
        "downloaded_files": downloaded,
        "spent": spent,
        "shops": shops.len(),
        "top_shops": top_shops_raw,
        "top_tags": top_tags,
        "oldest_purchase_order": oldest_purchase_order,
    }))
}

pub fn facets(app: &AppRef) -> Result<Value> {
    let db = app.db();
    let mut shops: HashMap<String, i64> = HashMap::new();
    let mut tags: HashMap<String, i64> = HashMap::new();
    let mut st = db.prepare("SELECT shop_name, tags FROM items WHERE hidden=0")?;
    for row in st.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)))? {
        let (shop, t) = row?;
        if let Some(s) = shop {
            *shops.entry(s).or_default() += 1;
        }
        for tag in serde_json::from_str::<Vec<String>>(&t).unwrap_or_default() {
            *tags.entry(tag).or_default() += 1;
        }
    }
    let sorted = |m: HashMap<String, i64>, n: usize| -> Vec<Value> {
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().take(n).map(|(name, count)| json!({"name": name, "count": count})).collect()
    };
    Ok(json!({ "shops": sorted(shops, 100000), "tags": sorted(tags, 300) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gif_paths() {
        assert!(is_gif_path("a/b.GIF?x=1"));
        assert!(!is_gif_path("a/b.png"));
        assert!(!is_gif_path("gif"));
        // Used to panic: the last 4 bytes start inside a multi-byte character.
        assert!(!is_gif_path("https://example.com/画像"));
        assert!(!is_gif_path("…画像"));
    }

    #[test]
    fn tokenizes() {
        let t = tokenize(r#"shop:"foo bar" -is:adult hoodie tag:衣装 http://x"#);
        assert_eq!(t[0], Term { neg: false, key: Some("shop".into()), value: "foo bar".into() });
        assert_eq!(t[1], Term { neg: true, key: Some("is".into()), value: "adult".into() });
        assert_eq!(t[2], Term { neg: false, key: None, value: "hoodie".into() });
        assert_eq!(t[3], Term { neg: false, key: Some("tag".into()), value: "衣装".into() });
        assert_eq!(t[4], Term { neg: false, key: None, value: "http://x".into() });
    }

    #[test]
    fn searched_avatar_comes_first_whatever_the_sort() {
        let dir = std::env::temp_dir().join(format!("bm-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::config::Paths::new(dir.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        for (id, name, avatar, added) in [
            ("av1", "Rusk", 1, 1),
            ("as1", "Rusk Hoodie", 0, 5),
            ("as2", "Winter coat [For Rusk]", 0, 9),
            ("av2", "Kikyo", 1, 7),
        ] {
            conn.execute(
                "INSERT INTO items(id, name, shop_name, is_avatar, added_at) VALUES(?1, ?2, 'Shop', ?3, ?4)",
                rusqlite::params![id, name, avatar, added],
            )
            .unwrap();
        }
        crate::db::reindex_all(&conn, "en").unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        for (sort, order) in [("added", "desc"), ("added", "asc"), ("name", "desc"), ("id", "asc")] {
            let mut p = HashMap::new();
            p.insert("q".into(), "rusk".into());
            p.insert("sort".into(), sort.into());
            p.insert("order".into(), order.into());
            let r = filter_items(&app, &p).unwrap();
            assert_eq!(r[0].id, "av1", "sort={sort} {order}");
            assert!(r[0].pinned);
            assert!(r[1..].iter().all(|i| !i.pinned));
            assert_eq!(r.len(), 3);
        }
        // No free-text search: nothing is pinned.
        let mut p = HashMap::new();
        p.insert("q".into(), "is:avatar".into());
        assert!(filter_items(&app, &p).unwrap().iter().all(|i| !i.pinned));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_is_values_are_ignored_even_when_negated() {
        let dir = std::env::temp_dir().join(format!("bm-is-unknown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::config::Paths::new(dir.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        for (id, avatar, added) in [("a1", 1, 1), ("b1", 0, 2)] {
            conn.execute("INSERT INTO items(id, name, is_avatar, added_at) VALUES(?1, 'Thing', ?2, ?3)", rusqlite::params![id, avatar, added])
                .unwrap();
        }
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        let ids = |q: &str| -> Vec<String> {
            let mut p = HashMap::new();
            p.insert("q".into(), q.into());
            let mut v: Vec<String> = filter_items(&app, &p).unwrap().into_iter().map(|i| i.id).collect();
            v.sort();
            v
        };
        assert_eq!(ids("is:bogus"), vec!["a1", "b1"]);
        assert_eq!(ids("-is:bogus"), vec!["a1", "b1"]);
        // Known values still filter, and an unknown one next to them changes nothing.
        assert_eq!(ids("is:avatar"), vec!["a1"]);
        assert_eq!(ids("-is:avatar"), vec!["b1"]);
        assert_eq!(ids("-is:avatar -is:bogus"), vec!["b1"]);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_items_only_in_hidden_status_and_excluded_from_relations() {
        let dir = std::env::temp_dir().join(format!("bm-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = crate::config::Paths::new(dir.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        conn.execute(
            "INSERT INTO items(id, name, shop_name, is_avatar, favorite, hidden, added_at) VALUES('av1', 'Av', 'ShopA', 1, 1, 0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO items(id, name, shop_name, is_avatar, favorite, hidden, added_at) VALUES('as1', 'Visible Hat', 'ShopA', 0, 1, 0, 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO items(id, name, shop_name, is_avatar, favorite, hidden, added_at) VALUES('as2', 'Hidden Hat', 'ShopA', 0, 1, 1, 3)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO relations(src, dst, kind) VALUES('as1', 'av1', 'manual')", []).unwrap();
        conn.execute("INSERT INTO relations(src, dst, kind) VALUES('as2', 'av1', 'manual')", []).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());

        // Normal status & favorites must exclude hidden items.
        for status in ["all", "favorites"] {
            let mut p = HashMap::new();
            p.insert("status".into(), status.into());
            let ids: Vec<String> = filter_items(&app, &p).unwrap().into_iter().map(|i| i.id).collect();
            assert!(!ids.contains(&"as2".to_string()), "hidden leaked into status={status}");
            assert!(ids.contains(&"av1".to_string()));
            assert!(ids.contains(&"as1".to_string()));
        }
        // Status=hidden shows ONLY hidden items; `is:hidden` works under default status too.
        let mut p = HashMap::new();
        p.insert("status".into(), "hidden".into());
        let hidden_ids: Vec<String> = filter_items(&app, &p).unwrap().into_iter().map(|i| i.id).collect();
        assert_eq!(hidden_ids, vec!["as2"]);
        let mut p_q = HashMap::new();
        p_q.insert("q".into(), "is:hidden".into());
        let q_hidden_ids: Vec<String> = filter_items(&app, &p_q).unwrap().into_iter().map(|i| i.id).collect();
        assert_eq!(q_hidden_ids, vec!["as2"]);

        // Relations & more_by_shop & related_count exclude hidden items.
        let d = detail(&app, "av1").unwrap();
        assert_eq!(d["related_count"], 1);
        let asset_ids: Vec<&str> = d["assets"].as_array().unwrap().iter().filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(asset_ids, vec!["as1"]);
        let shop_ids: Vec<&str> = d["more_by_shop"].as_array().unwrap().iter().filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(shop_ids, vec!["as1"]);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
