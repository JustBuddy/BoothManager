//! Portable paths and the persisted settings file (`database/config.json`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Everything BoothManager writes lives next to the executable:
///
/// ```text
/// BoothManager.exe
/// Assets/<item id>/            one folder per item (BoothDownloader compatible layout)
///     _BoothPage.json          raw item JSON from Booth
///     <gallery images>
///     Binary/<files>           the purchased downloads
/// database/
///     library.db               SQLite index (items, files, relations, translations)
///     config.json              settings incl. the Booth session cookie
///     thumbs/<id>.jpg          generated thumbnails
/// ```
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub assets: PathBuf,
    pub data: PathBuf,
    pub db: PathBuf,
    pub config: PathBuf,
    pub thumbs: PathBuf,
}

impl Paths {
    pub fn new(root: PathBuf) -> Result<Self> {
        let assets = root.join("Assets");
        let data = root.join("database");
        let p = Paths {
            db: data.join("library.db"),
            config: data.join("config.json"),
            thumbs: data.join("thumbs"),
            root,
            assets,
            data,
        };
        for dir in [&p.assets, &p.data, &p.thumbs] {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Ok(p)
    }

    pub fn item_dir(&self, id: &str) -> PathBuf {
        self.assets.join(id)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoDownload {
    /// After a sync, queue every file that isn't downloaded yet (incl. updates).
    All,
    /// Only queue files of items that were never downloaded before (new purchases).
    NewItems,
    Off,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Value of the `_plaza_session_nktz7u` cookie.
    pub cookie: Option<String>,
    pub auto_download: AutoDownload,
    pub max_downloads: u32,
    pub sync_on_start: bool,
    pub sync_interval_hours: u32,
    pub translate_enabled: bool,
    pub translate_provider: String,
    pub translate_target: String,
    pub deepl_key: Option<String>,
    pub langbly_key: Option<String>,
    pub adult_keywords: Vec<String>,
    pub check_updates: bool,
    pub port: u16,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            cookie: None,
            auto_download: AutoDownload::All,
            max_downloads: 3,
            sync_on_start: false,
            sync_interval_hours: 0,
            translate_enabled: false,
            translate_provider: "google".into(),
            translate_target: "en".into(),
            deepl_key: None,
            langbly_key: None,
            adult_keywords: DEFAULT_ADULT_KEYWORDS.iter().map(|s| s.to_string()).collect(),
            check_updates: true,
            port: 4170,
        }
    }
}

pub const DEFAULT_ADULT_KEYWORDS: &[&str] = &[
    "R-18", "R18", "nsfw", "nude", "sexual", "erotic", "semen", "pussy", "dick", "vagina", "penis",
    "otimpo", "otinpo", "精液", "だぷだぷ", "ヌード", "エロ", "クリトリス", "おまんこ", "おちんぽ", "おてぃんぽ",
];

impl Config {
    pub fn load(path: &Path) -> Config {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                eprintln!("warning: {} is invalid ({e}); using defaults", path.display());
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn clamp(&mut self) {
        self.max_downloads = self.max_downloads.clamp(1, 8);
        self.sync_interval_hours = self.sync_interval_hours.min(24 * 7);
        if !matches!(self.translate_provider.as_str(), "deepl" | "langbly") {
            self.translate_provider = "google".into();
        }
        self.translate_target = self.translate_target.trim().to_ascii_lowercase();
        if self.translate_target.is_empty() {
            self.translate_target = "en".into();
        }
    }
}

/// Accepts the raw cookie value, `name=value`, or a whole `Cookie:` header and returns the session value.
pub fn normalize_cookie(input: &str) -> Option<String> {
    let s = input.trim().trim_start_matches("Cookie:").trim();
    if s.is_empty() {
        return None;
    }
    for part in s.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix(crate::booth::SESSION_COOKIE).and_then(|r| r.strip_prefix('=')) {
            let v = v.trim().trim_matches('"');
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
    if s.contains('=') && s.contains(';') {
        return None; // a cookie header without the session cookie
    }
    Some(s.trim_matches('"').to_string())
}
