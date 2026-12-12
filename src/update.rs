//! Checks GitHub Releases for newer versions of BoothManager.
//!
//! Alpha/prerelease builds check both prereleases and stable releases; stable builds only check
//! stable releases. Every start checks GitHub; the last result is kept in SQLite `kv` so the UI has
//! something to show while that check runs (and when it fails).

use crate::db::{kv_get, kv_set, now};
use crate::state::AppRef;
use anyhow::{bail, Result};
use reqwest::header::ACCEPT;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub const REPO: &str = "JustBuddy/BoothManager";
pub const RELEASES_PAGE: &str = "https://github.com/JustBuddy/BoothManager/releases";
const API_URL_LIST: &str = "https://api.github.com/repos/JustBuddy/BoothManager/releases?per_page=30";
const API_URL_LATEST: &str = "https://api.github.com/repos/JustBuddy/BoothManager/releases/latest";
const KV_KEY: &str = "update_cache";
/// Periodic background check interval while the app stays open (12 hours).
pub const PERIODIC_INTERVAL_SECS: i64 = 12 * 3600;
/// Minimum cooldown before retrying a failed background update check (1 hour).
pub const FAILURE_RETRY_SECS: i64 = 3600;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct UpdateStatus {
    #[serde(skip_deserializing)]
    pub checking: bool,
    pub available: bool,
    pub latest: Option<String>,
    pub tag: Option<String>,
    pub name: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub prerelease: bool,
    pub checked_at: Option<i64>,
    #[serde(skip)]
    pub last_attempt: Option<i64>,
    #[serde(skip_deserializing)]
    pub last_error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
}

/// SemVer 2.0 version (`major.minor.patch[-pre]`) with proper precedence ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreId {
    Num(u64),
    Alpha(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreId::Num(a), PreId::Num(b)) => a.cmp(b),
            (PreId::Num(_), PreId::Alpha(_)) => Ordering::Less,
            (PreId::Alpha(_), PreId::Num(_)) => Ordering::Greater,
            (PreId::Alpha(a), PreId::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // Stable > prerelease for the same major.minor.patch.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix(['v', 'V']).unwrap_or(raw.trim());
        let s = s.split('+').next()?;
        let (core, pre_str) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let mut pre = Vec::new();
        if let Some(p) = pre_str {
            if p.is_empty() {
                return None;
            }
            for seg in p.split('.') {
                if seg.is_empty() {
                    return None;
                }
                if seg.chars().all(|c| c.is_ascii_digit()) {
                    pre.push(PreId::Num(seg.parse().ok()?));
                } else {
                    pre.push(PreId::Alpha(seg.to_string()));
                }
            }
        }
        Some(SemVer { major, minor, patch, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

fn is_newer(current: &str, latest: &str) -> bool {
    match (SemVer::parse(current), SemVer::parse(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn safe_release_url(u: &str) -> Option<String> {
    let prefix = format!("https://github.com/{REPO}/");
    u.starts_with(&prefix).then(|| u.to_string())
}

fn trim_notes(body: Option<&str>) -> Option<String> {
    let s = body?.trim();
    if s.is_empty() {
        return None;
    }
    // Keep SSE status payloads lean while preserving full release notes in normal cases.
    let mut out: String = s.chars().take(4000).collect();
    if s.chars().count() > 4000 {
        out.push_str("\n…");
    }
    Some(out)
}

fn pick_release<'a>(current: &str, releases: &'a [GhRelease]) -> Option<(String, &'a GhRelease)> {
    let cur = SemVer::parse(current)?;
    let allow_pre = cur.is_prerelease();
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let sv = SemVer::parse(&r.tag_name)?;
            if !allow_pre && (r.prerelease || sv.is_prerelease()) {
                return None;
            }
            let normalized = r.tag_name.trim().strip_prefix(['v', 'V']).unwrap_or(r.tag_name.trim()).to_string();
            Some((sv, normalized, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, ver, r)| (ver, r))
}

/// Loads the cached check result from SQLite, re-evaluating `available` against the running version.
pub fn load_cached(conn: &Connection) -> UpdateStatus {
    let Some(raw) = kv_get(conn, KV_KEY) else {
        return UpdateStatus::default();
    };
    let Ok(mut st) = serde_json::from_str::<UpdateStatus>(&raw) else {
        return UpdateStatus::default();
    };
    st.checking = false;
    st.last_error = None;
    st.available = st.latest.as_deref().is_some_and(|l| is_newer(env!("CARGO_PKG_VERSION"), l));
    st
}

static IN_FLIGHT: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Checks GitHub Releases. Automatic checks (`force` false) are skipped when the user turned them off.
pub async fn check(app: &AppRef, force: bool) -> UpdateStatus {
    let _guard = IN_FLIGHT.lock().await;
    if !force {
        if !app.cfg().check_updates {
            return app.update.lock().unwrap().clone();
        }
    } else {
        // If an in-flight startup check just finished moments ago, reuse its fresh result.
        let u = app.update.lock().unwrap();
        if u.last_error.is_none() && u.checked_at.is_some_and(|t| now() - t < 5) {
            return u.clone();
        }
    }
    {
        let mut u = app.update.lock().unwrap();
        u.checking = true;
        u.last_error = None;
    }
    app.mark_status();

    let res = fetch_latest(app).await;
    let checked = now();
    let out = {
        let mut u = app.update.lock().unwrap();
        u.checking = false;
        u.last_attempt = Some(checked);
        match res {
            Ok(Some((ver, rel))) => {
                u.latest = Some(ver.clone());
                u.tag = Some(rel.tag_name.clone());
                u.name = rel.name.clone().filter(|s| !s.trim().is_empty());
                u.url = safe_release_url(&rel.html_url).or_else(|| Some(RELEASES_PAGE.to_string()));
                u.notes = trim_notes(rel.body.as_deref());
                u.published_at = rel.published_at.clone();
                u.prerelease = rel.prerelease;
                u.available = is_newer(env!("CARGO_PKG_VERSION"), &ver);
                u.checked_at = Some(checked);
                u.last_error = None;
            }
            Ok(None) => {
                u.available = false;
                u.checked_at = Some(checked);
                u.last_error = None;
            }
            Err(e) => {
                u.last_error = Some(format!("{e:#}"));
            }
        }
        u.clone()
    };

    if out.last_error.is_none() {
        if let Ok(json) = serde_json::to_string(&out) {
            let _ = kv_set(&app.db(), KV_KEY, &json);
        }
    }
    app.mark_status();
    out
}

async fn fetch_latest(app: &AppRef) -> Result<Option<(String, GhRelease)>> {
    let allow_pre = SemVer::parse(env!("CARGO_PKG_VERSION")).is_some_and(|v| v.is_prerelease());
    let api_url = if allow_pre { API_URL_LIST } else { API_URL_LATEST };
    let resp = app
        .booth
        .anon
        .get(api_url)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await?;
    let st = resp.status();
    if st == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if st == reqwest::StatusCode::FORBIDDEN || st == reqwest::StatusCode::TOO_MANY_REQUESTS {
        bail!("GitHub rate limit reached. Try again later.");
    }
    if !st.is_success() {
        bail!("GitHub answered {st}");
    }
    let releases: Vec<GhRelease> = if allow_pre {
        resp.json().await?
    } else {
        vec![resp.json::<GhRelease>().await?]
    };
    let Some((ver, picked)) = pick_release(env!("CARGO_PKG_VERSION"), &releases) else {
        return Ok(None);
    };
    let tag = picked.tag_name.clone();
    let owned = releases.into_iter().find(|r| r.tag_name == tag);
    Ok(owned.map(|r| (ver, r)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, prerelease: bool, draft: bool) -> GhRelease {
        GhRelease {
            tag_name: tag.into(),
            name: Some(format!("BoothManager {tag}")),
            html_url: format!("https://github.com/{REPO}/releases/tag/{tag}"),
            body: Some("Notes".into()),
            draft,
            prerelease,
            published_at: None,
        }
    }

    #[test]
    fn semver_ordering() {
        let v = |s| SemVer::parse(s).unwrap();
        assert!(v("0.1.0-alpha.2") > v("0.1.0-alpha.1"));
        assert!(v("0.1.0-alpha.10") > v("0.1.0-alpha.2"));
        assert!(v("0.1.0-beta.1") > v("0.1.0-alpha.9"));
        assert!(v("0.1.0") > v("0.1.0-alpha.2"));
        assert!(v("v0.2.0") > v("0.1.9"));
        assert_eq!(v("v1.0.0"), v("1.0.0+build.5"));
        assert!(SemVer::parse("not-a-version").is_none());
    }

    #[test]
    fn alpha_tracks_prereleases_and_stable() {
        let list = vec![
            rel("v0.1.0-alpha.3", true, true),  // draft: ignored
            rel("v0.1.0-alpha.2", true, false),
            rel("v0.1.0-alpha.1", true, false),
        ];
        let (ver, r) = pick_release("0.1.0-alpha.1", &list).unwrap();
        assert_eq!(ver, "0.1.0-alpha.2");
        assert_eq!(r.tag_name, "v0.1.0-alpha.2");
        assert!(is_newer("0.1.0-alpha.1", &ver));
        assert!(!is_newer("0.1.0-alpha.2", &ver));

        // Stable supersedes prerelease of the same version.
        let with_stable = vec![rel("v0.1.0-alpha.2", true, false), rel("v0.1.0", false, false)];
        let (ver, _) = pick_release("0.1.0-alpha.2", &with_stable).unwrap();
        assert_eq!(ver, "0.1.0");
        assert!(is_newer("0.1.0-alpha.2", &ver));
    }

    #[test]
    fn stable_ignores_prereleases() {
        let list = vec![
            rel("v0.2.0-alpha.1", true, false),
            rel("v0.1.1", false, false),
            rel("v0.1.0", false, false),
        ];
        let (ver, _) = pick_release("0.1.0", &list).unwrap();
        assert_eq!(ver, "0.1.1");
        assert!(is_newer("0.1.0", &ver));
    }
}
