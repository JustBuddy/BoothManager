//! Links assets (clothing, hair, accessories) to the avatars they are made for.
//!
//! Sources, strongest first: manual pins, Booth item links in the description, and a name heuristic
//! (ported from BoothDownloader-web) that looks for avatar names in the asset's title, tags and variations.
//! Names the user set (Rename) and aliases count on both sides: as names of an avatar, and as text of an asset.

use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const BODY_GROUPS: &[&str] = &["MameFriends", "MaruBody", "+Head", "Plushead", "Bodyset2", "NeoBody"];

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
static CJK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Hiragana}\p{Katakana}\p{Han}]").unwrap());

fn norm(s: &str) -> String {
    let lower: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    let squashed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    squashed.replace("ou", "o")
}

fn usable(term: &str) -> bool {
    let t = term.trim();
    if CJK.is_match(t) {
        return t.chars().count() >= 2 && !FORBIDDEN_JA.contains(&t);
    }
    let n = norm(t);
    n.len() > 2 && !n.split(' ').all(|w| FORBIDDEN.contains(&w) || w.len() <= 2)
}

struct Avatar {
    id: String,
    groups: Vec<&'static str>,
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

/// True when `t` occurs in `hay` as a word of its own: a katakana name without more katakana right before
/// or after it, a hiragana name without more hiragana around it ("はや" is not in "もはや").
fn kana_word_in(hay: &str, t: &str) -> bool {
    let hira = t.chars().all(is_hiragana);
    let same = |c: char| if hira { is_hiragana(c) } else { is_katakana(c) };
    hay.match_indices(t).any(|(i, _)| {
        let before = hay[..i].chars().next_back();
        let rest = &hay[i + t.len()..];
        let after_ok = !rest.chars().next().is_some_and(same) || (hira && HIRA_SUFFIXES.iter().any(|s| rest.starts_with(s)));
        let before_ok = !before.is_some_and(same) || (hira && matches!(before, Some('と' | 'の')));
        before_ok && after_ok
    })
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
    } else if CJK.is_match(a) {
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
    if !usable(t) {
        return;
    }
    if is_hiragana_word(t) {
        av.kana_words.insert(t.to_string());
    } else if CJK.is_match(t) {
        av.cjk.insert(t.to_string());
    } else {
        av.latin.insert(norm(t));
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

    type AvatarTerms = (String, Vec<String>, Vec<String>, Vec<String>, Vec<String>, Vec<String>);
    let mut avatars: Vec<AvatarTerms> = Vec::new();
    for r in rows.iter().filter(|r| r.is_avatar) {
        let mut av = Avatar { id: r.id.clone(), groups: vec![], latin: HashSet::new(), cjk: HashSet::new(), kana_words: HashSet::new() };
        let hay = format!("{} {} {}", r.name, r.name_en.as_deref().unwrap_or(""), r.tags.join(" ")).to_lowercase();
        for g in BODY_GROUPS {
            if hay.contains(&g.to_lowercase()) {
                av.groups.push(g);
            }
        }
        for a in r.aliases.iter().chain(r.display_name.iter()) {
            add_user_term(&mut av, a);
        }
        // The avatar's own name as shown in the grid ("Luchika", "ルチカ").
        let short = crate::names::avatar(&r.name, r.name_en.as_deref());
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
            let version_like = w.starts_with("ver") && w[3..].chars().all(|c| c.is_ascii_digit());
            if !FORBIDDEN.contains(&w.as_str()) && !version_like {
                av.latin.insert(norm(&w));
            }
        }
        let groups_lc: Vec<String> = av.groups.into_iter().map(|g| g.to_lowercase()).collect();
        let mut latin_single = Vec::new();
        let mut latin_multi = Vec::new();
        for t in av.latin {
            if t.contains(' ') {
                latin_multi.push(format!(" {t} "));
            } else {
                latin_single.push(t);
            }
        }
        let cjk: Vec<String> = av.cjk.into_iter().collect();
        let kana: Vec<String> = av.kana_words.into_iter().collect();
        avatars.push((av.id, groups_lc, latin_single, latin_multi, cjk, kana));
    }

    let mut pairs: HashMap<(&str, &str), &'static str> = HashMap::new();
    for r in rows.iter().filter(|r| !r.is_avatar) {
        // 1. Links in the description to avatars in the library.
        for c in ITEM_LINK.captures_iter(&r.description) {
            if let Some(&dst) = avatar_ids.get(&c[1]) {
                if dst != r.id {
                    pairs.insert((r.id.as_str(), dst), "desc");
                }
            }
        }
        // 2. Name heuristic.
        let ctx_raw = format!(
            "{} {} {} {} {} {}",
            r.name,
            r.name_en.as_deref().unwrap_or(""),
            r.tags.join(" "),
            r.variations.join(" "),
            r.aliases.join(" "),
            r.display_name.as_deref().unwrap_or("")
        );
        let ctx_lower = ctx_raw.to_lowercase();
        let norm_s = norm(&ctx_raw);
        let ctx_tokens: HashSet<&str> = norm_s.split_whitespace().collect();
        let ctx_norm = format!(" {norm_s} ");
        for (av_id, groups_lc, latin_single, latin_multi, cjk, kana) in &avatars {
            let key = (r.id.as_str(), av_id.as_str());
            if pairs.contains_key(&key) {
                continue;
            }
            let hit = groups_lc.iter().any(|g| ctx_lower.contains(g.as_str()))
                || latin_single.iter().any(|t| ctx_tokens.contains(t.as_str()))
                || latin_multi.iter().any(|t| ctx_norm.contains(t.as_str()))
                || cjk.iter().any(|t| ctx_raw.contains(t.as_str()))
                || kana.iter().any(|t| kana_word_in(&ctx_raw, t));
            if hit {
                pairs.insert(key, "auto");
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
    // Only the difference is written: on a network drive every rewritten page goes over the wire,
    // and this runs after every scan, sync and edit. Manual links are never touched.
    let tx = conn.unchecked_transaction()?;
    for ((src, dst), kind) in &existing {
        if kind == "manual" {
            continue;
        }
        match want.get(&(src.as_str(), dst.as_str())) {
            Some(k) if *k == kind.as_str() => {}
            Some(k) => {
                tx.execute("UPDATE relations SET kind=?3 WHERE src=?1 AND dst=?2", params![src, dst, k])?;
            }
            None => {
                tx.execute("DELETE FROM relations WHERE src=?1 AND dst=?2", params![src, dst])?;
            }
        }
    }
    let mut n = 0;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO relations(src, dst, kind) VALUES(?1,?2,?3)")?;
        for (&(src, dst), &kind) in &want {
            match existing.get(&(src.to_string(), dst.to_string())) {
                Some(k) if k == "manual" => {}
                Some(_) => n += 1,
                None => n += ins.execute(params![src, dst, kind])?,
            }
        }
    }
    tx.commit()?;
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
