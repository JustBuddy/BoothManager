//! Links assets (clothing, hair, accessories) to the avatars they are made for.
//!
//! Sources, strongest first: manual pins, Booth item links in the description, and a name heuristic
//! (ported from BoothDownloader-web) that looks for avatar names in the asset's title, tags and variations.
//! Names the user set (Rename) and aliases count on both sides: as names of an avatar, and as text of an asset.

use aho_corasick::AhoCorasick;
use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const BODY_GROUPS: &[&str] = &["mamefriends", "marubody", "+head", "plushead", "bodyset2", "neobody"];

const FORBIDDEN: &[&str] = &[
    "vrchat", "vrc", "unity", "fbx", "avatar", "3d", "model", "quest", "pc", "original", "character", "boy",
    "girl", "android", "human", "unlisted", "adult", "preview", "cloth", "clothing", "accessory", "hair", "eye",
    "texture", "physbone", "physbones", "blendshape", "blender", "mobile", "compatible", "version", "support",
    "sdk3", "prefab", "fullset", "edition", "sf", "3dcg", "vrm", "mmd", "body", "set", "sale", "release",
    "commemorative", "limited", "seal", "dlc", "face", "tracking", "facial", "facetracking", "free", "new",
    "ver", "the", "and", "for", "with", "full", "pack", "costume", "outfit", "material", "shader", "liltoon",
    "poiyomi", "modular", "head", "kemono", "type", "base", "skin",
];

const FORBIDDEN_JA: &[&str] = &[
    "オリジナル", "モデル", "アバター", "オリジナル3Dモデル", "3Dモデル", "衣装", "対応", "販売", "無料", "セール",
    "VRChat想定", "VRChat", "改変", "素体", "髪型", "ヘア", "テクスチャ", "期間限定", "限定",
];

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[「『"'\[(（](.{2,24}?)[」』"'\])）]"#).unwrap());
static ASCII_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9]{2,}").unwrap());
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)original 3d model|3d model|avatar|ver\.\S*|#\w+|\bchan\b|\bkun\b|\bvrc\b|\bquest\b|\bpc\b|compatible|\bset\b").unwrap()
});
static ITEM_LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"booth\.pm(?:/[\w-]+)?/items/(\d+)").unwrap());

fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    if out.contains("ou") {
        out.replace("ou", "o")
    } else {
        out
    }
}

fn is_cjk_char(c: char) -> bool {
    is_hiragana(c)
        || is_katakana(c)
        || matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{2FA1F}')
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(is_cjk_char)
}

fn usable(term: &str) -> bool {
    let t = term.trim();
    if has_cjk(t) {
        return t.chars().count() >= 2 && !FORBIDDEN_JA.contains(&t);
    }
    let n = norm(t);
    n.len() > 2 && !n.split(' ').all(|w| FORBIDDEN.contains(&w) || w.len() <= 2)
}

struct Avatar {
    id: String,
    group_mask: u8,
    /// Latin terms (normalized, matched on word boundaries)
    latin: HashSet<String>,
    /// CJK terms (matched as substrings)
    cjk: HashSet<String>,
    /// Katakana names that must stand alone: "ルナ" matches "ルナ対応" but not "ルナール".
    kana_words: HashSet<String>,
}

fn is_katakana(c: char) -> bool {
    // Includes the long vowel mark, not the middle dot (a separator).
    matches!(c, '\u{30A1}'..='\u{30FA}' | '\u{30FC}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}')
}

fn is_hiragana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309F}')
}

/// What may follow a hiragana name directly: honorifics and the particles of "はやの衣装", "はやと…".
/// Before it, only と and の ("ルナとはや").
const HIRA_SUFFIXES: &[&str] = &["ちゃん", "くん", "さん", "さま", "の", "と"];

#[cfg(test)]
fn kana_word_in(hay: &str, t: &str) -> bool {
    let hira = t.chars().all(is_hiragana);
    hay.match_indices(t).any(|(i, _)| kana_boundary_ok(hay, i, i + t.len(), hira))
}

fn kana_boundary_ok(hay: &str, start: usize, end: usize, hira: bool) -> bool {
    let same = |c: char| if hira { is_hiragana(c) } else { is_katakana(c) };
    let before = hay[..start].chars().next_back();
    let rest = &hay[end..];
    let after_ok = !rest.chars().next().is_some_and(same) || (hira && HIRA_SUFFIXES.iter().any(|s| rest.starts_with(s)));
    let before_ok = !before.is_some_and(same) || (hira && matches!(before, Some('と' | 'の')));
    before_ok && after_ok
}

/// Hiragana-only names are often everyday words too ("はや", "もも"), so they only match as words.
fn is_hiragana_word(t: &str) -> bool {
    !t.is_empty() && t.chars().all(is_hiragana)
}

/// A name the user typed (alias, Rename): used as is, without the noise filter.
fn add_user_term(av: &mut Avatar, raw: &str) {
    let a = raw.trim();
    if a.chars().count() < 2 {
        return;
    }
    if is_hiragana_word(a) {
        av.kana_words.insert(a.to_string());
    } else if has_cjk(a) {
        av.cjk.insert(a.to_string());
    } else {
        let n = norm(a);
        if n.len() >= 2 {
            av.latin.insert(n);
        }
    }
}

fn add_term(av: &mut Avatar, raw: &str) {
    let cleaned = NOISE.replace_all(raw, " ");
    let t = cleaned.trim().trim_matches(|c: char| !c.is_alphanumeric());
    if has_cjk(t) {
        if t.chars().count() >= 2 && !FORBIDDEN_JA.contains(&t) {
            if is_hiragana_word(t) {
                av.kana_words.insert(t.to_string());
            } else {
                av.cjk.insert(t.to_string());
            }
        }
    } else {
        let n = norm(t);
        if n.len() > 2 && !n.split(' ').all(|w| FORBIDDEN.contains(&w) || w.len() <= 2) {
            av.latin.insert(n);
        }
    }
}

struct Row {
    id: String,
    name: String,
    name_en: Option<String>,
    tags: Vec<String>,
    variations: Vec<String>,
    aliases: Vec<String>,
    display_name: Option<String>,
    description: String,
    is_avatar: bool,
}

pub fn recompute(conn: &Connection, lang: &str) -> Result<usize> {
    let rows: Vec<Row> = {
        let mut st = conn.prepare(
            "SELECT i.id, i.name, t.text, i.tags, i.variations, i.aliases, COALESCE(i.description,''), i.is_avatar, i.display_name
             FROM items i LEFT JOIN translations t ON t.src=i.name AND t.lang=?",
        )?;
        let v = st
            .query_map([lang], |r| {
                let j = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
                Ok(Row {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    name_en: r.get(2)?,
                    tags: j(r.get(3)?),
                    variations: j(r.get(4)?),
                    aliases: j(r.get(5)?),
                    description: r.get(6)?,
                    is_avatar: r.get(7)?,
                    display_name: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let avatar_ids: HashSet<&str> = rows.iter().filter(|r| r.is_avatar).map(|r| r.id.as_str()).collect();

    let mut avatar_list: Vec<String> = Vec::new();
    let mut group_to_avatars: [Vec<usize>; BODY_GROUPS.len()] = Default::default();
    let mut latin_single_idx: HashMap<String, Vec<usize>> = HashMap::new();
    let mut latin_multi_map: HashMap<String, Vec<usize>> = HashMap::new();
    let mut cjk_map: HashMap<String, Vec<usize>> = HashMap::new();
    let mut kana_map: HashMap<String, Vec<usize>> = HashMap::new();

    for r in rows.iter().filter(|r| r.is_avatar) {
        let mut av = Avatar { id: r.id.clone(), group_mask: 0, latin: HashSet::new(), cjk: HashSet::new(), kana_words: HashSet::new() };
        let hay = format!("{} {} {}", r.name, r.name_en.as_deref().unwrap_or(""), r.tags.join(" ")).to_lowercase();
        for (gi, g) in BODY_GROUPS.iter().enumerate() {
            if hay.contains(g) {
                av.group_mask |= 1 << gi;
            }
        }
        for a in r.aliases.iter().chain(r.display_name.iter()) {
            add_user_term(&mut av, a);
        }
        // The avatar's own name as shown in the grid ("Luchika", "ルチカ").
        let short = crate::names::avatar_cached(&r.name, r.name_en.as_deref());
        for t in [short.latin, short.native].into_iter().flatten() {
            if t.chars().all(is_katakana) {
                if usable(&t) {
                    av.kana_words.insert(t);
                }
            } else {
                add_term(&mut av, &t);
            }
        }
        for title in [Some(r.name.as_str()), r.name_en.as_deref()].into_iter().flatten() {
            for c in BRACKETS.captures_iter(title) {
                add_term(&mut av, &c[1]);
            }
        }
        if let Some(en) = &r.name_en {
            // Translated titles are often just the avatar name plus noise.
            let stripped = BRACKETS.replace_all(en, " ");
            if stripped.split_whitespace().count() <= 3 {
                add_term(&mut av, &stripped);
            }
        }
        for m in ASCII_WORD.find_iter(&r.name) {
            let w = m.as_str().to_lowercase();
            let version_like = w.starts_with("ver") && w[3..].bytes().all(|b| b.is_ascii_digit());
            if !FORBIDDEN.contains(&w.as_str()) && !version_like {
                av.latin.insert(norm(&w));
            }
        }
        let av_idx = avatar_list.len();
        avatar_list.push(av.id);
        for (gi, slot) in group_to_avatars.iter_mut().enumerate() {
            if (av.group_mask & (1 << gi)) != 0 {
                slot.push(av_idx);
            }
        }
        for t in av.latin {
            if t.contains(' ') {
                latin_multi_map.entry(format!(" {t} ")).or_default().push(av_idx);
            } else {
                latin_single_idx.entry(t).or_default().push(av_idx);
            }
        }
        for t in av.cjk {
            cjk_map.entry(t).or_default().push(av_idx);
        }
        for t in av.kana_words {
            kana_map.entry(t).or_default().push(av_idx);
        }
    }

    // Build single-pass Aho-Corasick automatons for multi-word Latin, CJK, and kana terms.
    let (latin_multi_ac, latin_multi_owners): (Option<AhoCorasick>, Vec<Vec<usize>>) = if latin_multi_map.is_empty() {
        (None, Vec::new())
    } else {
        let mut pats = Vec::with_capacity(latin_multi_map.len());
        let mut owners = Vec::with_capacity(latin_multi_map.len());
        for (p, o) in latin_multi_map {
            pats.push(p);
            owners.push(o);
        }
        (AhoCorasick::new(&pats).ok(), owners)
    };
    let (cjk_ac, cjk_owners): (Option<AhoCorasick>, Vec<Vec<usize>>) = if cjk_map.is_empty() {
        (None, Vec::new())
    } else {
        let mut pats = Vec::with_capacity(cjk_map.len());
        let mut owners = Vec::with_capacity(cjk_map.len());
        for (p, o) in cjk_map {
            pats.push(p);
            owners.push(o);
        }
        (AhoCorasick::new(&pats).ok(), owners)
    };
    let (kana_ac, kana_meta): (Option<AhoCorasick>, Vec<(bool, Vec<usize>)>) = if kana_map.is_empty() {
        (None, Vec::new())
    } else {
        let mut pats = Vec::with_capacity(kana_map.len());
        let mut meta = Vec::with_capacity(kana_map.len());
        for (p, o) in kana_map {
            let hira = p.chars().all(is_hiragana);
            pats.push(p);
            meta.push((hira, o));
        }
        (AhoCorasick::new(&pats).ok(), meta)
    };
    let body_ac = AhoCorasick::new(BODY_GROUPS).ok();

    let mut pairs: HashMap<(&str, &str), &'static str> = HashMap::new();
    let mut ctx_raw = String::with_capacity(512);
    let mut ctx_norm = String::with_capacity(512);
    for r in rows.iter().filter(|r| !r.is_avatar) {
        // 1. Links in the description to avatars in the library.
        if r.description.contains("booth.pm") {
            for c in ITEM_LINK.captures_iter(&r.description) {
                if let Some(&dst) = avatar_ids.get(&c[1]) {
                    if dst != r.id {
                        pairs.insert((r.id.as_str(), dst), "desc");
                    }
                }
            }
        }
        if avatar_list.is_empty() {
            continue;
        }
        // 2. Name heuristic (inverted index + Aho-Corasick, O(text_len) instead of O(avatars * terms)).
        ctx_raw.clear();
        ctx_raw.push_str(&r.name);
        if let Some(en) = &r.name_en {
            ctx_raw.push(' ');
            ctx_raw.push_str(en);
        }
        for t in &r.tags {
            ctx_raw.push(' ');
            ctx_raw.push_str(t);
        }
        for v in &r.variations {
            ctx_raw.push(' ');
            ctx_raw.push_str(v);
        }
        for a in &r.aliases {
            ctx_raw.push(' ');
            ctx_raw.push_str(a);
        }
        if let Some(d) = &r.display_name {
            ctx_raw.push(' ');
            ctx_raw.push_str(d);
        }

        let mut add_hit = |av_idx: usize| {
            let dst = avatar_list[av_idx].as_str();
            pairs.entry((r.id.as_str(), dst)).or_insert("auto");
        };

        // 2a. Body groups
        if let Some(ac) = &body_ac {
            let ctx_lower = ctx_raw.to_lowercase();
            let mut gmask = 0u8;
            for m in ac.find_overlapping_iter(&ctx_lower) {
                gmask |= 1 << m.pattern().as_usize();
            }
            if gmask != 0 {
                for (gi, avatars) in group_to_avatars.iter().enumerate() {
                    if (gmask & (1 << gi)) != 0 {
                        for &av_idx in avatars {
                            add_hit(av_idx);
                        }
                    }
                }
            }
        }

        // 2b. Single-word & multi-word Latin terms
        let norm_s = norm(&ctx_raw);
        for tok in norm_s.split_whitespace() {
            if let Some(owners) = latin_single_idx.get(tok) {
                for &av_idx in owners {
                    add_hit(av_idx);
                }
            }
        }
        if let Some(ac) = &latin_multi_ac {
            ctx_norm.clear();
            ctx_norm.push(' ');
            ctx_norm.push_str(&norm_s);
            ctx_norm.push(' ');
            for m in ac.find_overlapping_iter(&ctx_norm) {
                for &av_idx in &latin_multi_owners[m.pattern().as_usize()] {
                    add_hit(av_idx);
                }
            }
        }

        // 2c. CJK substrings
        if let Some(ac) = &cjk_ac {
            for m in ac.find_overlapping_iter(&ctx_raw) {
                for &av_idx in &cjk_owners[m.pattern().as_usize()] {
                    add_hit(av_idx);
                }
            }
        }

        // 2d. Kana whole-word matches
        if let Some(ac) = &kana_ac {
            for m in ac.find_overlapping_iter(&ctx_raw) {
                let (hira, owners) = &kana_meta[m.pattern().as_usize()];
                if kana_boundary_ok(&ctx_raw, m.start(), m.end(), *hira) {
                    for &av_idx in owners {
                        add_hit(av_idx);
                    }
                }
            }
        }
    }

    let blocked: HashSet<(String, String)> = {
        let mut st = conn.prepare("SELECT src, dst FROM relation_blocks")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        v
    };
    let blocked_ref: HashSet<(&str, &str)> = blocked.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let want: HashMap<(&str, &str), &str> = pairs.into_iter().filter(|(k, _)| !blocked_ref.contains(k)).collect();
    let existing: HashMap<(String, String), String> = {
        let mut st = conn.prepare("SELECT src, dst, kind FROM relations")?;
        let v = st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?.collect::<Result<_, _>>()?;
        v
    };
    let existing_ref: HashMap<(&str, &str), &str> =
        existing.iter().map(|((s, d), k)| ((s.as_str(), d.as_str()), k.as_str())).collect();

    // Only open a write transaction when there is an actual diff: on a network drive every rewritten
    // page goes over the wire, and this runs after every scan, sync and edit. Manual links are never touched.
    let mut to_update: Vec<(&str, &str, &str)> = Vec::new();
    let mut to_delete: Vec<(&str, &str)> = Vec::new();
    for (&(src, dst), &kind) in &existing_ref {
        if kind == "manual" {
            continue;
        }
        match want.get(&(src, dst)) {
            Some(&k) if k == kind => {}
            Some(&k) => to_update.push((src, dst, k)),
            None => to_delete.push((src, dst)),
        }
    }
    let mut to_insert: Vec<(&str, &str, &str)> = Vec::new();
    let mut n = 0usize;
    for (&(src, dst), &kind) in &want {
        match existing_ref.get(&(src, dst)) {
            Some(&"manual") => {}
            Some(_) => n += 1,
            None => to_insert.push((src, dst, kind)),
        }
    }
    if !to_update.is_empty() || !to_delete.is_empty() || !to_insert.is_empty() {
        let tx = conn.unchecked_transaction()?;
        if !to_update.is_empty() {
            let mut upd = tx.prepare("UPDATE relations SET kind=?3 WHERE src=?1 AND dst=?2")?;
            for (src, dst, k) in to_update {
                upd.execute(params![src, dst, k])?;
            }
        }
        if !to_delete.is_empty() {
            let mut del = tx.prepare("DELETE FROM relations WHERE src=?1 AND dst=?2")?;
            for (src, dst) in to_delete {
                del.execute(params![src, dst])?;
            }
        }
        if !to_insert.is_empty() {
            let mut ins = tx.prepare("INSERT OR IGNORE INTO relations(src, dst, kind) VALUES(?1,?2,?3)")?;
            for (src, dst, kind) in to_insert {
                n += ins.execute(params![src, dst, kind])?;
            }
        }
        tx.commit()?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn setup() -> Connection {
        let dir = std::env::temp_dir().join(format!("bm-rel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let _ = std::fs::remove_file(&p);
        db::open(&p).unwrap()
    }

    /// Recomputes the links of a database copy (path in BM_REL_DB) and prints what changed.
    /// `cargo test relations::tests::diff_copy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn diff_copy() {
        let Ok(p) = std::env::var("BM_REL_DB") else { return };
        let c = db::open(std::path::Path::new(&p)).unwrap();
        let read = |c: &Connection| -> HashSet<(String, String)> {
            c.prepare("SELECT src, dst FROM relations WHERE kind<>'manual'")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        let name = |id: &str| -> String { c.query_row("SELECT name FROM items WHERE id=?", [id], |r| r.get(0)).unwrap_or_default() };
        let before = read(&c);
        recompute(&c, "en").unwrap();
        let after = read(&c);
        println!("before {} after {}", before.len(), after.len());
        for (s, d) in after.difference(&before) {
            println!("+ {} -> {}", name(s), name(d));
        }
        for (s, d) in before.difference(&after) {
            println!("- {} -> {}", name(s), name(d));
        }
    }

    #[test]
    fn kana_words() {
        assert!(kana_word_in("ルナ対応 衣装", "ルナ"));
        assert!(kana_word_in("【ルナ・ルナ】", "ルナ"));
        assert!(kana_word_in("\"ルナ\"", "ルナ"));
        assert!(!kana_word_in("ルナール -Renard-", "ルナ"));
        assert!(!kana_word_in("ミルナ", "ルナ"));
        // Hiragana names: "もはや" (no longer) is not the avatar はや.
        assert!(!kana_word_in("もはや布ですらない", "はや"));
        assert!(kana_word_in("はや用 衣装", "はや"));
        assert!(kana_word_in("「はや」対応", "はや"));
        assert!(kana_word_in("はやちゃん向け", "はや"));
        assert!(kana_word_in("ルナとはやの衣装", "はや"), "particles around the name");
        assert!(!kana_word_in("はやく着たい", "はや"));
    }

    #[test]
    fn links_assets() {
        let c = setup();
        let ins = |id: &str, name: &str, avatar: bool, tags: &str, desc: &str| {
            c.execute(
                "INSERT INTO items(id, name, is_avatar, tags, description, added_at) VALUES(?,?,?,?,?,0)",
                params![id, name, avatar, tags, desc],
            )
            .unwrap();
        };
        ins("1", "オリジナル3Dモデル「マヌカ」", true, "[]", "");
        ins("2", "【3D Model】Original avatar 'Rindo' Ver1.2", true, "[]", "");
        ins("10", "マヌカ対応 ワンピース", false, "[]", "");
        ins("11", "Hoodie for Rindo", false, "[]", "");
        ins("12", "Random hat", false, "[\"帽子\"]", "Compatible: https://booth.pm/ja/items/1");
        ins("13", "Generic shirt (VRChat avatar compatible)", false, "[]", "");
        // Renaming an avatar and giving an asset an alias both create links.
        ins("3", "オリジナル3Dモデル「ﾙﾙﾈ」", true, "[]", "");
        c.execute("UPDATE items SET display_name='Rurune' WHERE id='3'", []).unwrap();
        ins("14", "Rurune Kimono", false, "[]", "");
        ins("15", "Coat", false, "[]", "");
        c.execute(r#"UPDATE items SET aliases='["Coat for Rindo"]' WHERE id='15'"#, []).unwrap();
        let n = recompute(&c, "en").unwrap();
        let pairs: HashSet<(String, String)> = c
            .prepare("SELECT src, dst FROM relations")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(pairs.contains(&("10".into(), "1".into())), "{pairs:?}");
        assert!(pairs.contains(&("11".into(), "2".into())), "{pairs:?}");
        assert!(pairs.contains(&("12".into(), "1".into())), "{pairs:?}");
        assert!(!pairs.iter().any(|(s, _)| s == "13"), "{pairs:?}");
        assert!(pairs.contains(&("14".into(), "3".into())), "{pairs:?}");
        assert!(pairs.contains(&("15".into(), "2".into())), "{pairs:?}");
        assert_eq!(n, 5);
    }
}
