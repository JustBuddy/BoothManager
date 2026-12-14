//! Short display names for avatars. Booth titles wrap the name in noise:
//! `オリジナル3Dモデル「ルキフェル -Lucifer-」 #Lucifer3D` should show as "Lucifer" (or "ルキフェル").

use regex::Regex;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// The avatar's name in Latin script (for English titles) and in its original script.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Short {
    pub latin: Option<String>,
    pub native: Option<String>,
}

static HASHTAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#\S+").unwrap());
static NAME_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#([A-Za-z][A-Za-z0-9]+?)_?3D$").unwrap());
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:ver\.?\s*\d[\d.]*\w*|v\d+(?:\.\d+)*!?|gen\s*\d[\d.]*)").unwrap()
});
static EMOJI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Extended_Pictographic}\u{FE0F}\u{200D}]").unwrap());
static NOISE_JA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)オリジナル\s*3\s*D\s*(?:モデル|アバター)|オリジナル\s*モデル|オリジナル|3\s*D\s*(?:モデル|アバター)|VRChat\s*(?:向け|想定)|[^\s【】\[\]〈〉<>()（）/|:：「」『』\x22“”]*対応|無料配布|無料|(?:男性|女性)?アバター|モデル|素体追加|素体|期間限定|セール|改変用?|フェイストラッキング",
    )
    .unwrap()
});
static NOISE_EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)original\s+3d\s+(?:model|avatar)|original\s+model|\b3d\s+model\b|\bfor\s+vrchat\b|\bfree\s+distribution\b|\b(?:male|female)\s+avatar\b|\bcompatible\b").unwrap()
});
/// Quote brackets: whatever is inside is almost always the name.
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[「『"“]([^「『」』"“”]+)[」』"”]"#).unwrap());
/// Everything that separates alternative names or noise from names.
static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[【】\[\]〈〉<>()（）/|:：「」『』\x22“”]").unwrap());
static LATIN_RUN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\p{Latin}[\p{Latin}0-9'’]*(?:[ .\-][\p{Latin}0-9][\p{Latin}0-9'’]*)*").unwrap()
});
static NATIVE_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Hiragana}\p{Katakana}\p{Han}ー々〆][\p{Hiragana}\p{Katakana}\p{Han}ー々〆・]*").unwrap());

/// Latin words that are never (the whole of) a name.
const NOT_NAMES: &[&str] = &[
    "vrchat", "vrc", "vrm", "quest", "pc", "mobile", "resonite", "physbones", "physbone", "original", "model",
    "avatar", "d", "megapack", "remaster", "dlc", "ac", "marubody", "bluestella", "head", "male", "female", "free",
    "version", "ver", "compatible", "for", "and", "the", "of", "set", "full", "pack", "sale", "edition", "new",
    "unity", "fbx", "sdk", "body", "base", "facetracking", "face", "tracking", "support", "distribution",
];

fn normalize(s: &str) -> Cow<'_, str> {
    if !s.chars().any(|c| matches!(c, '\u{FF01}'..='\u{FF5E}' | 'Ⅾ' | '\u{3000}')) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(
        s.chars()
            .map(|c| match c {
                // Full-width ASCII (Ｄ, ３, ／ ...) to plain ASCII.
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                'Ⅾ' => 'D',
                '\u{3000}' => ' ',
                _ => c,
            })
            .collect(),
    )
}

fn usable_latin(run: &str) -> Option<String> {
    let t = run.trim_matches(|c: char| !c.is_alphanumeric()).trim();
    if t.is_empty() || t.chars().count() > 40 || (t.len() <= 3 && t.bytes().any(|b| b.is_ascii_digit())) {
        return None;
    }
    let mut meaningful = false;
    let mut word_count = 0usize;
    let mut w0 = "";
    let mut w1 = "";
    for w in t.split([' ', '-', '.']).filter(|w| !w.is_empty()) {
        if word_count == 0 {
            w0 = w;
        } else if word_count == 1 {
            w1 = w;
        }
        word_count += 1;
        if !meaningful
            && !w.bytes().all(|b| b.is_ascii_digit())
            && w.chars().filter(|c| c.is_alphabetic()).count() >= 2
            && !NOT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(w))
        {
            meaningful = true;
        }
    }
    if !meaningful {
        return None;
    }
    // "Maki-Maki", "Komano Komano": the translation repeats the name.
    let t = if word_count == 2 && w0.eq_ignore_ascii_case(w1) { w0 } else { t };
    // "mao" -> "Mao"
    if t.chars().all(|c| !c.is_uppercase()) {
        let mut c = t.chars();
        return c.next().map(|f| f.to_uppercase().chain(c).collect());
    }
    Some(t.to_string())
}

/// Splits a title into pieces, quoted ones first, after removing noise.
fn pieces(title: &str, noise: &Regex) -> (Vec<String>, Vec<String>) {
    let s = normalize(title);
    let mut tags = Vec::new();
    if s.contains('#') {
        for m in HASHTAG.find_iter(&s) {
            if let Some(c) = NAME_TAG.captures(m.as_str()) {
                tags.push(c[1].to_string());
            }
        }
    }
    let s = if s.contains('#') { HASHTAG.replace_all(&s, " ") } else { s };
    let s = EMOJI.replace_all(&s, " ");
    let s = VERSION.replace_all(&s, " ");
    let s = noise.replace_all(&s, " ");
    // "| 1.12 | DLC 1.1" style suffixes.
    let s = s.split('|').next().unwrap_or("");
    let mut split = Vec::new();
    for c in QUOTED.captures_iter(s) {
        for piece in SEPARATORS.split(&c[1]) {
            if !piece.is_empty() {
                split.push(piece.to_string());
            }
        }
    }
    let rest = QUOTED.replace_all(s, " / ");
    for piece in SEPARATORS.split(&rest) {
        if !piece.is_empty() {
            split.push(piece.to_string());
        }
    }
    (split, tags)
}

/// Cached wrapper around `avatar()` for repeated API queries and relation passes.
pub fn avatar_cached(name: &str, name_en: Option<&str>) -> Short {
    type AvatarCache = HashMap<(String, Option<String>), Short>;
    static CACHE: LazyLock<RwLock<AvatarCache>> = LazyLock::new(|| RwLock::new(HashMap::new()));
    let key = (name.to_string(), name_en.map(str::to_string));
    if let Some(hit) = CACHE.read().unwrap().get(&key) {
        return hit.clone();
    }
    let res = avatar(name, name_en);
    let mut w = CACHE.write().unwrap();
    if w.len() > 16_384 {
        w.clear();
    }
    w.insert(key, res.clone());
    res
}

/// Finds the avatar's name in a Booth title (and its machine translation, if any).
pub fn avatar(name: &str, name_en: Option<&str>) -> Short {
    let (parts, tags) = pieces(name, &NOISE_JA);
    let mut short = Short::default();
    for p in &parts {
        if short.latin.is_none() {
            short.latin = LATIN_RUN.find_iter(p).find_map(|m| usable_latin(m.as_str()));
        }
        if short.native.is_none() {
            short.native = NATIVE_RUN
                .find_iter(p)
                .map(|m| m.as_str().trim_matches('・').to_string())
                .find(|n| !n.is_empty() && !NOISE_JA.is_match(n));
        }
    }
    // The creator's own romanization in a hashtag (#Lantine3D) beats a machine translation.
    if short.latin.is_none() {
        short.latin = tags.into_iter().find_map(|t| usable_latin(&t));
    }
    if short.latin.is_none() {
        if let Some(en) = name_en {
            let (parts, _) = pieces(en, &NOISE_EN);
            short.latin = parts.iter().find_map(|p| LATIN_RUN.find_iter(p).find_map(|m| usable_latin(m.as_str())));
        }
    }
    short
}

#[cfg(test)]
mod tests {
    use super::avatar;

    fn latin(name: &str, en: Option<&str>) -> String {
        avatar(name, en).latin.unwrap_or_default()
    }
    fn native(name: &str) -> String {
        avatar(name, None).native.unwrap_or_default()
    }

    #[test]
    fn latin_names() {
        let cases: &[(&str, Option<&str>, &str)] = &[
            ("オリジナル3Dモデル 「ルキフェル -Lucifer-」 #Lucifer3D", None, "Lucifer"),
            ("オリジナル3Dモデル『ルチカ - Luchika』💎✨️", None, "Luchika"),
            ("【VRChat向け3Dモデル】ルギネア(RUGINEA)", None, "RUGINEA"),
            ("【VRChat想定 オリジナル3Dモデル『ナナセ・ノワール -Nanase Noir-』Gen3.0", None, "Nanase Noir"),
            ("【オリジナル3Dモデル】『SHANI-MUNI』ver.1.5", None, "SHANI-MUNI"),
            ("【VRC / VRM 対応3Dモデル】JUMPY ver4.03", None, "JUMPY"),
            (" 【オリジナル3Dモデル】 Sio / しお / ver.2.5", None, "Sio"),
            ("-ハオラン-HAOLAN【オリジナル3Dモデル】", None, "HAOLAN"),
            ("Marycia マリシア - オリジナル3Dモデル #Marycia3D", None, "Marycia"),
            ("VRChat向けオリジナル3Dモデル「Wolfram」Mobile Resonite対応 ", None, "Wolfram"),
            ("VRChat向けオリジナル3Dモデル「ミュオン」Resonite対応", Some("Original 3D Model \"Muon\" for VRChat, Resonite compatible"), "Muon"),
            ("「神結くれは（Kamusubi Kureha）」オリジナル3Dモデル", None, "Kamusubi Kureha"),
            ("『 -John Smith- 』オリジナル３Dモデル", None, "John Smith"),
            ("『ラテ』 - Latte / オリジナル3Dモデル", None, "Latte"),
            ("【オリジナル3Dモデル】はるか-Haruka-  #BLUESTELLA\u{3000}男性アバター", None, "Haruka"),
            ("【オリジナル3Dモデル】ウルフェリア", Some("[Original 3D Model] Ulfelia"), "Ulfelia"),
            ("【オリジナル3Dモデル】碼希-まき-", Some("[Original 3D Model] Maki-Maki-"), "Maki"),
            ("【オリジナル３Dモデル】龍のヨルちゃん", Some("[Original 3D Model] Dragon's Yoruchan"), "Dragon's Yoruchan"),
            ("【デルタフレア】オリジナル3Dモデル", Some("[Delta Flare] Original 3D Model"), "Delta Flare"),
            ("【無料配布】オリジナル3Dモデル「フェリス」", Some("[Free Distribution] Original 3D Model \"Felis\""), "Felis"),
            ("ちまこぞく Chimaco Tribe  / オリジナル3Dモデル", None, "Chimaco Tribe"),
            ("オリジナル 3D モデル [ランティーネ] #Lantine3D | 1.12 | DLC 1.1", None, "Lantine"),
            ("オリジナル3Dアバター ：Alué（アルエ)", None, "Alué"),
            ("オリジナル3Dモデル「はや」- HAYA -【Quest・フェイストラッキング対応】", None, "HAYA"),
            ("オリジナル3Dモデル「真央」-mao-", None, "Mao"),
            ("オリジナル3Dモデル『雫峰 -Shizune- 』 #雫峰3D #Shizune3D / AC3", None, "Shizune"),
            ("オリジナル3Ⅾモデル【トゥエル】Twel", None, "Twel"),
            ("オリジナル3Ｄモデル「愛莉」Ver.1.01", Some("Original 3D Model \"Airi\" Ver.1.01"), "Airi"),
            ("オリジナル３Dモデル 【ウユ】 - Uyoo", None, "Uyoo"),
            ("森羅 オリジナル3Dモデル #Shinra3D", None, "Shinra"),
            ("霧島／KIRISHIMA", None, "KIRISHIMA"),
            ("💎オリジナル3Dアバター『ルミナ - LUMINA』💎", None, "LUMINA"),
            ("[３Dモデル] ルナ[LUNA] [アバター] MEGAPACK 2026 REMASTER [VRC]", None, "LUNA"),
            ("Very Scary Ghost [とても怖い幽霊] v4!", None, "Very Scary Ghost"),
            ("+Head素体追加【オリジナル3Dモデル】Nakiya〈泣夜〉", None, "Nakiya"),
            ("GodBreaker", None, "GodBreaker"),
            // "…対応" right after a bracket must not take the bracketed name with it.
            ("【オリジナル3Dモデル】Rindo【Quest対応】", None, "Rindo"),
            ("オリジナル3Dモデル「Manuka」Quest対応", None, "Manuka"),
            ("Luna(PC/Quest対応)", None, "Luna"),
        ];
        for (name, en, want) in cases {
            assert_eq!(latin(name, *en), *want, "{name}");
        }
    }

    #[test]
    fn native_names() {
        assert_eq!(native("オリジナル3Dモデル 「ルキフェル -Lucifer-」 #Lucifer3D"), "ルキフェル");
        assert_eq!(native("【VRChat想定 オリジナル3Dモデル『ナナセ・ノワール -Nanase Noir-』Gen3.0"), "ナナセ・ノワール");
        assert_eq!(native("オリジナル3Ｄモデル「萌」Ver.1.02.1"), "萌");
        assert_eq!(native("【オリジナル３Dモデル】龍のヨルちゃん"), "龍のヨルちゃん");
        assert_eq!(native("森羅 オリジナル3Dモデル #Shinra3D"), "森羅");
        assert_eq!(native("+Head素体追加【オリジナル3Dモデル】Nakiya〈泣夜〉"), "泣夜");
        assert_eq!(native("GodBreaker"), "");
        assert_eq!(native("オリジナル3Dモデル「マヌカ」Quest対応"), "マヌカ");
        assert_eq!(native("VRChat向けオリジナル3Dモデル「ミュオン」Resonite対応"), "ミュオン");
        assert_eq!(native("ルナ(PC/Quest対応)"), "ルナ");
    }
}
