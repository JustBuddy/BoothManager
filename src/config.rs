//! Portable paths and the persisted settings file (`database/config.json`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf, Prefix};

/// True if `stem` (before the first dot) is a Windows reserved device name.
pub fn is_windows_reserved(stem: &str) -> bool {
    let u = stem.to_ascii_uppercase();
    matches!(u.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((u.starts_with("COM") || u.starts_with("LPT"))
            && u.len() == 4
            && u.as_bytes()[3].is_ascii_digit())
}

/// True if `id` is a safe single path segment for an item directory inside `Assets/`.
pub fn valid_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 255 || id == "." || id == ".." || id.starts_with('.') {
        return false;
    }
    if id.ends_with(['.', ' ']) {
        return false;
    }
    if id
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return false;
    }
    let stem = id.split('.').next().unwrap_or("");
    if is_windows_reserved(stem) {
        return false;
    }
    let mut comps = Path::new(id).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

/// Strips the Windows verbatim prefix (`\\?\`) for local paths so Win32 Shell APIs
/// (`SHFileOperationW`, `ShellExecuteW`, `explorer.exe`) accept them. Returns `None` for
/// verbatim UNC paths (`\\?\UNC\...`).
pub fn strip_verbatim_prefix(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if s.starts_with(r"\\?\UNC\") || s.starts_with(r"\\?\unc\") {
            return None;
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return Some(PathBuf::from(rest));
        }
    }
    Some(path.to_path_buf())
}

/// True if `path` looks like a Windows UNC/network share path (`\\server\share` or `//server/share`).
pub fn is_unc_path(path: &Path) -> bool {
    if let Some(s) = path.to_str() {
        if s.starts_with(r"\\") || s.starts_with("//") {
            return true;
        }
    }
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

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
        static SAVE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let seq = SAVE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
        let data = serde_json::to_vec_pretty(self)?;
        write_private(&tmp, &data)?;
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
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
    let clean = |v: &str| -> Option<String> {
        let v = v.trim().trim_matches('"');
        if v.is_empty() || v.chars().any(|c| c.is_control() || c == ';') {
            return None;
        }
        Some(v.to_string())
    };
    for part in s.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix(crate::booth::SESSION_COOKIE).and_then(|r| r.strip_prefix('=')) {
            return clean(v);
        }
    }
    if s.contains('=') && s.contains(';') {
        return None; // a cookie header without the session cookie
    }
    clean(s)
}

/// Writes `data` to `path` with owner-only permissions (`0600`) on Unix.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        f.write_all(data)?;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ids() {
        assert!(valid_id("5541093"));
        assert!(valid_id("creator.winter-coat"));
        assert!(valid_id("comp.outfit"));
        assert!(!valid_id(""));
        assert!(!valid_id("."));
        assert!(!valid_id(".."));
        assert!(!valid_id(".hidden"));
        assert!(!valid_id("../database"));
        assert!(!valid_id(r"a\b"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("C:foo"));
        assert!(!valid_id("foo\nbar"));
        assert!(!valid_id("CON"));
        assert!(!valid_id("com1.item"));
        assert!(!valid_id("foo."));
        assert!(!valid_id("foo "));
        assert!(!valid_id("bad*name"));
    }

    #[test]
    fn strips_verbatim_prefix() {
        #[cfg(windows)]
        {
            assert_eq!(strip_verbatim_prefix(Path::new(r"\\?\C:\Assets\a.png")), Some(PathBuf::from(r"C:\Assets\a.png")));
            assert_eq!(strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\a.png")), None);
        }
        assert_eq!(strip_verbatim_prefix(Path::new(r"C:\Assets\a.png")), Some(PathBuf::from(r"C:\Assets\a.png")));
    }

    #[test]
    fn detects_unc_paths() {
        assert!(is_unc_path(Path::new(r"\\attacker\share")));
        assert!(is_unc_path(Path::new("//attacker/share")));
        assert!(!is_unc_path(Path::new(r"D:\BoothDownloader")));
        assert!(!is_unc_path(Path::new("/home/user/BoothDownloader")));
    }

    #[test]
    fn normalizes_cookies_safely() {
        assert_eq!(normalize_cookie("abc123").as_deref(), Some("abc123"));
        assert_eq!(normalize_cookie("Cookie: foo=1; _plaza_session_nktz7u=tok_9; bar=2").as_deref(), Some("tok_9"));
        assert_eq!(normalize_cookie("abc\r\nX-Evil: 1"), None);
        assert_eq!(normalize_cookie("abc; evil=1"), None);
    }
}
