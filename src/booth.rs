//! HTTP access to BOOTH: session validation, library pages, item JSON, downloadable redirects.

use anyhow::{anyhow, bail, Result};
use reqwest::header::{HeaderMap, HeaderValue, COOKIE, LOCATION, RETRY_AFTER, SET_COOKIE, USER_AGENT};
use reqwest::{Client, Response, StatusCode};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SESSION_COOKIE: &str = "_plaza_session_nktz7u";
const UA: &str = concat!("BoothManager/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub enum BoothError {
    NotLoggedIn,
    NotFound,
}

impl std::error::Error for BoothError {}
impl std::fmt::Display for BoothError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BoothError::NotLoggedIn => write!(f, "Not logged in to BOOTH (session cookie missing or expired)"),
            BoothError::NotFound => write!(f, "Not found on BOOTH"),
        }
    }
}

pub struct Booth {
    /// No automatic redirects: we need to see 302s (downloadables, login checks).
    http: Client,
    /// Follows redirects; used for public JSON, images and signed file URLs.
    pub anon: Client,
    cookie: Mutex<Option<String>>,
    rotated: Mutex<Option<String>>,
    last_request: tokio::sync::Mutex<Instant>,
}

impl Booth {
    pub fn new(cookie: Option<String>) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(UA));
        let http = Client::builder()
            .default_headers(headers.clone())
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .gzip(true)
            .build()
            .expect("http client");
        let anon = Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::limited(10))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(90))
            .gzip(true)
            .build()
            .expect("http client");
        Booth {
            http,
            anon,
            cookie: Mutex::new(cookie),
            rotated: Mutex::new(None),
            last_request: tokio::sync::Mutex::new(Instant::now() - Duration::from_secs(5)),
        }
    }

    pub fn set_cookie(&self, cookie: Option<String>) {
        *self.cookie.lock().unwrap() = cookie;
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie.lock().unwrap().is_some()
    }

    /// BOOTH sometimes rotates the session cookie. Returns the new value once, so it can be persisted.
    pub fn take_rotated(&self) -> Option<String> {
        self.rotated.lock().unwrap().take()
    }

    fn cookie_header(&self, with_session: bool) -> HeaderValue {
        let c = self.cookie.lock().unwrap().clone();
        let s = match (with_session, c) {
            (true, Some(c)) => format!("{SESSION_COOKIE}={c}; adult=t"),
            _ => "adult=t".to_string(),
        };
        HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static("adult=t"))
    }

    fn capture_rotation(&self, resp: &Response) {
        for v in resp.headers().get_all(SET_COOKIE) {
            let Ok(v) = v.to_str() else { continue };
            let first = v.split(';').next().unwrap_or("");
            if let Some(val) = first.strip_prefix(SESSION_COOKIE).and_then(|r| r.strip_prefix('=')) {
                if val.is_empty() || val == "deleted" {
                    continue;
                }
                let mut cookie = self.cookie.lock().unwrap();
                if cookie.as_deref() != Some(val) && cookie.is_some() {
                    *cookie = Some(val.to_string());
                    *self.rotated.lock().unwrap() = Some(val.to_string());
                }
            }
        }
    }

    /// Be polite to BOOTH: at most ~3 page/JSON requests per second across the whole app.
    async fn throttle(&self) {
        let mut last = self.last_request.lock().await;
        let min = Duration::from_millis(350);
        let elapsed = last.elapsed();
        if elapsed < min {
            tokio::time::sleep(min - elapsed).await;
        }
        *last = Instant::now();
    }

    /// GET with retries on 429/5xx/network errors. `auth` sends the session cookie and disables redirects.
    async fn get(&self, url: &str, auth: bool) -> Result<Response> {
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            self.throttle().await;
            let client = if auth { &self.http } else { &self.anon };
            let res = client.get(url).header(COOKIE, self.cookie_header(auth)).send().await;
            match res {
                Ok(resp) => {
                    if auth {
                        self.capture_rotation(&resp);
                    }
                    let st = resp.status();
                    if (st == StatusCode::TOO_MANY_REQUESTS || st.is_server_error()) && attempt < 6 {
                        let wait = retry_after(&resp).unwrap_or_else(|| Duration::from_secs(2u64.pow(attempt).min(60)));
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Ok(resp);
                }
                Err(e) if attempt < 4 && (e.is_timeout() || e.is_connect() || e.is_request()) => {
                    tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Checks the session against `accounts.booth.pm/settings` (200 there = logged in, redirect = not).
    pub async fn validate(&self) -> Result<bool> {
        if !self.has_cookie() {
            return Ok(false);
        }
        let mut url = "https://accounts.booth.pm/settings".to_string();
        for _ in 0..5 {
            let resp = self.get(&url, true).await?;
            let st = resp.status();
            if st.is_redirection() {
                let loc = location(&resp, &url)?;
                let u = url::Url::parse(&loc)?;
                // Locale redirects stay on /settings; anything else (sign-in page) means logged out.
                if u.host_str() == Some("accounts.booth.pm") && u.path().trim_end_matches('/').ends_with("/settings") {
                    url = loc;
                    continue;
                }
                return Ok(false);
            }
            if st.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Ok(!body.contains("users/sign_in\" method=\"post\""));
            }
            bail!("BOOTH answered {st} for the account page");
        }
        Ok(false)
    }

    /// Fetches an authenticated HTML page (library, gifts, orders). Redirects mean the session expired.
    pub async fn fetch_account_page(&self, url: &str) -> Result<Option<String>> {
        if !self.has_cookie() {
            return Err(BoothError::NotLoggedIn.into());
        }
        let resp = self.get(url, true).await?;
        let st = resp.status();
        if st.is_redirection() {
            let loc = location(&resp, url).unwrap_or_default();
            if loc.contains("sign_in") || !loc.contains("accounts.booth.pm") {
                return Err(BoothError::NotLoggedIn.into());
            }
            // e.g. locale redirect: follow once
            let resp = self.get(&loc, true).await?;
            if !resp.status().is_success() {
                return Err(BoothError::NotLoggedIn.into());
            }
            return Ok(Some(resp.text().await?));
        }
        if st == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !st.is_success() {
            bail!("BOOTH answered {st} for {url}");
        }
        Ok(Some(resp.text().await?))
    }

    /// Public item JSON (`booth.pm/en/items/<id>.json`). `Ok(None)` = item deleted/private.
    pub async fn item_json(&self, id: u64) -> Result<Option<String>> {
        let url = format!("https://booth.pm/en/items/{id}.json");
        let resp = self.get(&url, false).await?;
        let st = resp.status();
        if st == StatusCode::NOT_FOUND || st == StatusCode::GONE || st == StatusCode::FORBIDDEN {
            return Ok(None);
        }
        if !st.is_success() {
            bail!("BOOTH answered {st} for item {id}");
        }
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = resp.text().await?;
        if !ct.contains("json") || serde_json::from_str::<serde_json::Value>(&body).is_err() {
            return Ok(None);
        }
        Ok(Some(body))
    }

    /// Resolves `booth.pm/downloadables/<id>` to its short-lived signed file URL.
    pub async fn resolve_downloadable(&self, id: i64) -> Result<String> {
        if !self.has_cookie() {
            return Err(BoothError::NotLoggedIn.into());
        }
        let url = format!("https://booth.pm/downloadables/{id}");
        let resp = self.get(&url, true).await?;
        let st = resp.status();
        if st.is_redirection() {
            let loc = location(&resp, &url)?;
            if loc.contains("sign_in") || loc.contains("accounts.booth.pm/users") {
                return Err(BoothError::NotLoggedIn.into());
            }
            return Ok(loc);
        }
        if st == StatusCode::NOT_FOUND || st == StatusCode::FORBIDDEN {
            return Err(BoothError::NotFound.into());
        }
        bail!("BOOTH answered {st} instead of a download link")
    }
}

fn location(resp: &Response, base: &str) -> Result<String> {
    let loc = resp
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| anyhow!("redirect without Location"))?;
    Ok(url::Url::parse(base)?.join(loc)?.to_string())
}

fn retry_after(resp: &Response) -> Option<Duration> {
    let v = resp.headers().get(RETRY_AFTER)?.to_str().ok()?;
    v.trim().parse::<u64>().ok().map(|s| Duration::from_secs(s.min(120)))
}

pub fn is_not_logged_in(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<BoothError>(), Some(BoothError::NotLoggedIn))
}
