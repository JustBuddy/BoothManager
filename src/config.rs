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

/// A form of `path` that Explorer and `ShellExecuteW` accept: absolute and without the verbatim prefix.
/// `\\?\C:\x` becomes `C:\x` and `\\?\UNC\server\share\x` becomes `\\server\share\x`.
pub fn shell_path(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        let s = abs.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\").or_else(|| s.strip_prefix(r"\\?\unc\")) {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    abs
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

/// True if `path` is on a network share, including a drive letter mapped to one.
/// SQLite's WAL shared memory and WebView2 profiles both stall badly over SMB.
pub fn is_network_path(path: &Path) -> bool {
    if is_unc_path(path) {
        return true;
    }
    // Canonicalizing resolves a mapped drive to `\\?\UNC\server\share\...`. Use the closest
    // existing ancestor so this also works for a file or folder that isn't created yet.
    // (Not `is_unc_path`: local canonical paths start with `\\?\C:\`, which its string check counts.)
    path.ancestors().find_map(|a| std::fs::canonicalize(a).ok()).is_some_and(|c| {
        matches!(
            c.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        )
    })
}

/// `%LOCALAPPDATA%\BoothManager`: state that must stay on a local disk when the library is on a network drive.
fn local_app_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(base).join("BoothManager"))
}

/// A per-library folder under `%LOCALAPPDATA%\BoothManager`.
fn local_profile_dir(root: &Path) -> Option<PathBuf> {
    Some(local_app_dir()?.join(root_instance_id(root)))
}

/// A stable id for a library folder, telling running instances (and their local profiles) apart.
pub fn root_instance_id(root: &Path) -> String {
    let canon = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let s = canon.to_string_lossy().to_ascii_lowercase();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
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
    /// Parent of the WebView2 profiles: `database/`, or a local folder when the library is
    /// on a network drive, since WebView2 stalls (and may corrupt its profile) on a share.
    #[cfg_attr(not(all(windows, feature = "window")), allow(dead_code))]
    pub webview: PathBuf,
    /// The Local LLM runtime and models (created on first use): `database/local-translation`, or for a library on a
    /// network drive `%LOCALAPPDATA%\BoothManager\local-translation`, one folder per PC that every library on a share
    /// uses (`crate::local` locks it while downloading). Gigabytes of model are read at every start, and Windows may
    /// refuse to run the downloaded `llama-server.exe` from a share.
    pub local_translation: PathBuf,
}

impl Paths {
    pub fn new(root: PathBuf) -> Result<Self> {
        let assets = root.join("Assets");
        let data = root.join("database");
        let network = is_network_path(&root);
        let webview = if network {
            local_profile_dir(&root).unwrap_or_else(|| data.clone())
        } else {
            data.clone()
        };
        let local_translation = match local_app_dir() {
            Some(dir) if network => dir.join("local-translation"),
            _ => data.join("local-translation"),
        };
        let p = Paths {
            local_translation,
            db: data.join("library.db"),
            config: data.join("config.json"),
            thumbs: data.join("thumbs"),
            webview,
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

fn default_onboarding_done() -> bool {
    true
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
    /// Model tier of the "local" provider: an id from `crate::local::TIERS`.
    pub local_quality: String,
    /// Let the local provider use the graphics card (Vulkan); off runs on the CPU only.
    pub local_gpu: bool,
    pub adult_keywords: Vec<String>,
    pub check_updates: bool,
    pub port: u16,
    /// Whether the first-run onboarding view has been completed or skipped.
    /// Existing config files that predate this field deserialize as `true` so upgrades are not interrupted.
    #[serde(default = "default_onboarding_done")]
    pub onboarding_done: bool,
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
            local_quality: crate::local::DEFAULT_TIER.into(),
            local_gpu: true,
            adult_keywords: DEFAULT_ADULT_KEYWORDS.iter().map(|s| s.to_string()).collect(),
            check_updates: true,
            port: 4170,
            onboarding_done: false,
        }
    }
}

pub const DEFAULT_ADULT_KEYWORDS: &[&str] = &[
    "R-18", "R18", "nsfw", "nude", "sexual", "erotic", "semen", "pussy", "dick", "vagina", "penis",
    "otimpo", "otinpo", "精液", "だぷだぷ", "ヌード", "エロ", "クリトリス", "おまんこ", "おちんぽ", "おてぃんぽ",
];

impl Config {
    /// Loads the config. An unreadable file is moved aside to `config.json.bad` first (so the next save cannot
    /// destroy the login and API keys in it) and a warning for the user is returned with the defaults.
    pub fn load(path: &Path) -> (Config, Option<String>) {
        let s = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), None),
            Err(e) => {
                // Not corrupt, just unreadable right now (locked, permissions): keep the file and don't save over it.
                return (Config::default(), Some(format!("{} could not be read ({e}); using default settings.", path.display())));
            }
        };
        match serde_json::from_str(&s) {
            Ok(c) => (c, None),
            Err(e) => {
                let bad = path.with_extension("json.bad");
                let kept = std::fs::copy(path, &bad).is_ok();
                let msg = if kept {
                    format!(
                        "{} could not be read ({e}), so BoothManager started with default settings. \
                         The old file was kept as {}; fix it there and rename it back, or log in again.",
                        path.display(),
                        bad.display()
                    )
                } else {
                    format!("{} could not be read ({e}); using default settings.", path.display())
                };
                eprintln!("warning: {msg}");
                (Config::default(), Some(msg))
            }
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
        if !matches!(self.translate_provider.as_str(), "deepl" | "langbly" | "local") {
            self.translate_provider = "google".into();
        }
        if crate::local::tier(&self.local_quality).is_none() {
            self.local_quality = crate::local::DEFAULT_TIER.into();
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
    fn broken_config_is_kept() {
        let dir = std::env::temp_dir().join(format!("bm-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let broken = b"{ \"port\": 4170, }";
        std::fs::write(&path, broken).unwrap();
        let (cfg, warning) = Config::load(&path);
        assert_eq!(cfg.port, Config::default().port);
        assert!(warning.is_some_and(|w| w.contains("config.json.bad")));
        assert_eq!(std::fs::read(dir.join("config.json.bad")).unwrap(), broken);

        let (_, warning) = Config::load(&dir.join("missing.json"));
        assert!(warning.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn onboarding_flag_defaults() {
        // Fresh config starts with onboarding pending.
        let fresh = Config::default();
        assert!(!fresh.onboarding_done);

        // Existing config file from before this field existed must not trigger onboarding on upgrade.
        let upgraded: Config = serde_json::from_str(r#"{ "port": 4170 }"#).unwrap();
        assert!(upgraded.onboarding_done);

        // Persisted fresh config keeps onboarding_done = false until completed.
        let saved = serde_json::to_string(&fresh).unwrap();
        let reloaded: Config = serde_json::from_str(&saved).unwrap();
        assert!(!reloaded.onboarding_done);

        let completed: Config = serde_json::from_str(r#"{ "onboarding_done": true }"#).unwrap();
        assert!(completed.onboarding_done);
    }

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
        #[cfg(windows)]
        {
            assert_eq!(shell_path(Path::new(r"\\?\C:\Assets\a.png")), PathBuf::from(r"C:\Assets\a.png"));
            assert_eq!(shell_path(Path::new(r"\\?\UNC\server\share\a.png")), PathBuf::from(r"\\server\share\a.png"));
            assert_eq!(shell_path(Path::new(r"Z:\Apps\a.png")), PathBuf::from(r"Z:\Apps\a.png"));
            assert_eq!(shell_path(Path::new(r"\\server\share\a.png")), PathBuf::from(r"\\server\share\a.png"));
        }
    }

    #[test]
    fn detects_unc_paths() {
        assert!(is_unc_path(Path::new(r"\\attacker\share")));
        assert!(is_unc_path(Path::new("//attacker/share")));
        assert!(!is_unc_path(Path::new(r"D:\BoothDownloader")));
        assert!(!is_unc_path(Path::new("/home/user/BoothDownloader")));
    }

    #[test]
    fn detects_network_paths() {
        assert!(is_network_path(Path::new(r"\\server\share\BoothManager")));
        let local = std::env::temp_dir().join("bm-not-created-yet").join("database");
        assert!(!is_network_path(&local));
        let p = Paths::new(std::env::temp_dir().join(format!("bm-paths-{}", std::process::id()))).unwrap();
        assert_eq!(p.webview, p.data);
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn normalizes_cookies_safely() {
        assert_eq!(normalize_cookie("abc123").as_deref(), Some("abc123"));
        assert_eq!(normalize_cookie("Cookie: foo=1; _plaza_session_nktz7u=tok_9; bar=2").as_deref(), Some("tok_9"));
        assert_eq!(normalize_cookie("abc\r\nX-Evil: 1"), None);
        assert_eq!(normalize_cookie("abc; evil=1"), None);
    }
}
