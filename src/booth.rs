//! HTTP access to BOOTH: session validation, library pages, item JSON, downloadable redirects.

use anyhow::{anyhow, bail, Result};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use futures_util::StreamExt;
use reqwest::header::{AsHeaderName, HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, COOKIE, LOCATION, RETRY_AFTER, SET_COOKIE, USER_AGENT};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SESSION_COOKIE: &str = "_plaza_session_nktz7u";
const UA: &str = concat!("BoothManager/", env!("CARGO_PKG_VERSION"));
const SETTINGS_URL: &str = "https://accounts.booth.pm/settings";

/// Be polite to BOOTH: at most ~3 page/JSON requests per second across the whole app…
const REQUEST_GAP: Duration = Duration::from_millis(350);
/// …except the library pages, of which there are only a few dozen: ~5 per second.
const LIBRARY_GAP: Duration = Duration::from_millis(200);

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

/// DNS resolver that validates every resolved IP against `is_public_ip` once and hands those exact
/// socket addresses to reqwest/hyper, eliminating DNS-rebinding TOCTOU.
struct PublicDnsResolver;

impl Resolve for PublicDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let h = host.trim_end_matches('.').to_ascii_lowercase();
            if is_local_name(&h) {
                return Err(dns_error(std::io::ErrorKind::PermissionDenied, "Refusing to fetch from local host."));
            }
            let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((h.as_str(), 0)).await?.collect();
            if addrs.is_empty() {
                return Err(dns_error(std::io::ErrorKind::NotFound, "Could not resolve host."));
            }
            if addrs.iter().any(|addr| !is_public_ip(addr.ip())) {
                return Err(dns_error(std::io::ErrorKind::PermissionDenied, "Refusing to fetch from a local or private address."));
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn dns_error(kind: std::io::ErrorKind, msg: &str) -> Box<dyn std::error::Error + Send + Sync> {
    std::io::Error::new(kind, msg).into()
}

/// `host` is lowercase and has no trailing dot.
fn is_local_name(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local")
}

pub struct Booth {
    /// No automatic redirects: we need to see 302s (downloadables, login checks).
    http: Client,
    /// No automatic redirects + SSRF-safe DNS resolver: used for untrusted external URLs/images.
    public_http: Client,
    /// Follows redirects; used for public JSON, images and signed file URLs.
    pub anon: Client,
    cookie: Mutex<Option<String>>,
    rotated: Mutex<Option<String>>,
    last_request: tokio::sync::Mutex<Option<Instant>>,
}

impl Booth {
    pub fn new(cookie: Option<String>) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(UA));
        let client = |redirect, read_secs| {
            Client::builder()
                .default_headers(headers.clone())
                .redirect(redirect)
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(read_secs))
                .gzip(true)
        };
        let http = client(Policy::none(), 60).build().expect("http client");
        let public_http = client(Policy::none(), 60).dns_resolver(Arc::new(PublicDnsResolver)).build().expect("public http client");
        let anon = client(Policy::limited(10), 90).build().expect("http client");
        Booth {
            http,
            public_http,
            anon,
            cookie: Mutex::new(cookie),
            rotated: Mutex::new(None),
            last_request: tokio::sync::Mutex::new(None),
        }
    }

    pub fn set_cookie(&self, cookie: Option<String>) {
        *self.cookie.lock().unwrap() = cookie;
        *self.rotated.lock().unwrap() = None;
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie.lock().unwrap().is_some()
    }

    /// BOOTH sometimes rotates the session cookie. Returns the new value once, so it can be persisted.
    pub fn take_rotated(&self) -> Option<String> {
        self.rotated.lock().unwrap().take()
    }

    fn make_cookie_header(session: Option<&str>) -> HeaderValue {
        let s = match session {
            Some(c) => format!("{SESSION_COOKIE}={c}; adult=t"),
            None => "adult=t".to_string(),
        };
        HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static("adult=t"))
    }

    fn cookie_header(&self, with_session: bool) -> HeaderValue {
        let c = if with_session { self.cookie.lock().unwrap().clone() } else { None };
        Self::make_cookie_header(c.as_deref())
    }

    fn extract_rotated(resp: &Response) -> Option<String> {
        for v in resp.headers().get_all(SET_COOKIE) {
            let Ok(v) = v.to_str() else { continue };
            let first = v.split(';').next().unwrap_or("");
            if let Some(val) = first.strip_prefix(SESSION_COOKIE).and_then(|r| r.strip_prefix('=')) {
                if val.is_empty() || val == "deleted" || val.chars().any(|c| c.is_control() || c == ';') {
                    continue;
                }
                return Some(val.to_string());
            }
        }
        None
    }

    fn capture_rotation(&self, resp: &Response) {
        if let Some(val) = Self::extract_rotated(resp) {
            let mut cookie = self.cookie.lock().unwrap();
            if cookie.as_deref() != Some(val.as_str()) && cookie.is_some() {
                *cookie = Some(val.clone());
                *self.rotated.lock().unwrap() = Some(val);
            }
        }
    }

    /// Starts a request at least `gap` after the previous one, whatever that was for.
    /// Reserves a slot under the lock and sleeps outside it so concurrent tasks aren't head-of-line blocked.
    async fn throttle(&self, gap: Duration) {
        let wait = {
            let mut last = self.last_request.lock().await;
            let now = Instant::now();
            let slot = match *last {
                Some(prev) if prev + gap > now => prev + gap,
                _ => now,
            };
            *last = Some(slot);
            slot.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    /// GET with retries on 429/5xx/network errors. `auth` sends the session cookie and disables redirects.
    async fn get(&self, url: &str, auth: bool) -> Result<Response> {
        self.get_paced(url, auth, REQUEST_GAP).await
    }

    async fn get_paced(&self, url: &str, auth: bool, gap: Duration) -> Result<Response> {
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            self.throttle(gap).await;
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

    /// Checks a candidate session cookie without mutating the active session.
    /// Returns `Ok(Some(effective_cookie))` if logged in (incorporating any rotation), `Ok(None)` if not.
    pub async fn validate_cookie(&self, candidate: &str) -> Result<Option<String>> {
        let mut current = candidate.to_string();
        let mut url = SETTINGS_URL.to_string();
        for _ in 0..5 {
            self.throttle(REQUEST_GAP).await;
            let resp = self
                .http
                .get(&url)
                .header(COOKIE, Self::make_cookie_header(Some(&current)))
                .send()
                .await?;
            if let Some(rot) = Self::extract_rotated(&resp) {
                current = rot;
            }
            let st = resp.status();
            if st.is_redirection() {
                let Some(next) = settings_redirect(&resp, &url)? else { return Ok(None) };
                url = next;
                continue;
            }
            if st.is_success() {
                return Ok(is_signed_in_page(resp).await.then_some(current));
            }
            bail!("BOOTH answered {st} for the account page");
        }
        Ok(None)
    }

    /// Checks the session against `accounts.booth.pm/settings` (200 there = logged in, redirect = not).
    pub async fn validate(&self) -> Result<bool> {
        if !self.has_cookie() {
            return Ok(false);
        }
        let mut url = SETTINGS_URL.to_string();
        for _ in 0..5 {
            let resp = self.get(&url, true).await?;
            let st = resp.status();
            if st.is_redirection() {
                let Some(next) = settings_redirect(&resp, &url)? else { return Ok(false) };
                url = next;
                continue;
            }
            if st.is_success() {
                return Ok(is_signed_in_page(resp).await);
            }
            bail!("BOOTH answered {st} for the account page");
        }
        Ok(false)
    }

    fn require_cookie(&self) -> Result<()> {
        if !self.has_cookie() {
            return Err(BoothError::NotLoggedIn.into());
        }
        Ok(())
    }

    /// Fetches an authenticated HTML page (library, gifts, orders). Redirects mean the session expired.
    pub async fn fetch_account_page(&self, url: &str) -> Result<Option<String>> {
        self.require_cookie()?;
        let mut resp = self.get_paced(url, true, LIBRARY_GAP).await?;
        if resp.status().is_redirection() {
            let loc = location(&resp, url).unwrap_or_default();
            if !url::Url::parse(&loc).is_ok_and(|u| is_https_accounts(&u) && !u.path().contains("sign_in")) {
                return Err(BoothError::NotLoggedIn.into());
            }
            // e.g. locale redirect: follow once
            resp = self.get_paced(&loc, true, LIBRARY_GAP).await?;
            if resp.status().is_redirection() {
                return Err(BoothError::NotLoggedIn.into());
            }
        }
        let st = resp.status();
        if st == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !st.is_success() {
            bail!("BOOTH answered {st} for {url}");
        }
        Ok(Some(resp.text().await?))
    }

    /// Public item JSON (`booth.pm/en/items/<id>.json`). `Ok(None)` = item deleted/private.
    ///
    /// Only 404/410 count as gone. A 403 or a non-JSON page is usually a block, challenge or maintenance page
    /// (for every item at once), so it is an error: marking items delisted on it would hide them for 30 days.
    pub async fn item_json(&self, id: u64) -> Result<Option<String>> {
        let url = format!("https://booth.pm/en/items/{id}.json");
        let resp = self.get(&url, false).await?;
        let st = resp.status();
        if st == StatusCode::NOT_FOUND || st == StatusCode::GONE {
            return Ok(None);
        }
        if !st.is_success() {
            bail!("BOOTH answered {st} for item {id}");
        }
        let ct = header(&resp, CONTENT_TYPE).unwrap_or("").to_ascii_lowercase();
        let body = resp.text().await?;
        if !ct.contains("json") || serde_json::from_str::<serde_json::Value>(&body).is_err() {
            bail!("BOOTH sent a page instead of the details of item {id} (blocked or under maintenance?)");
        }
        Ok(Some(body))
    }

    /// Resolves `booth.pm/downloadables/<id>` to its short-lived signed file URL.
    pub async fn resolve_downloadable(&self, id: i64) -> Result<String> {
        self.require_cookie()?;
        let url = format!("https://booth.pm/downloadables/{id}");
        let resp = self.get(&url, true).await?;
        let st = resp.status();
        if st.is_redirection() {
            let loc = location(&resp, &url)?;
            let u = url::Url::parse(&loc)?;
            if is_booth_login_redirect(&u) {
                return Err(BoothError::NotLoggedIn.into());
            }
            if u.scheme() != "https" {
                bail!("BOOTH returned a non-HTTPS download link");
            }
            return Ok(loc);
        }
        if st == StatusCode::NOT_FOUND || st == StatusCode::FORBIDDEN {
            return Err(BoothError::NotFound.into());
        }
        bail!("BOOTH answered {st} instead of a download link")
    }

    /// Fetches a public URL (e.g. preview image) while blocking SSRF to loopback/private/link-local
    /// addresses on both the initial request and every redirect hop.
    pub async fn get_public(&self, url: &str, accept: &str, adult_cookie: bool) -> Result<Response> {
        self.get_public_with_lang(url, accept, None, adult_cookie).await
    }

    /// Fetches a public URL with optional `Accept-Language`, blocking SSRF on every hop via `PublicDnsResolver`.
    pub async fn get_public_with_lang(
        &self,
        url: &str,
        accept: &str,
        accept_language: Option<&str>,
        adult_cookie: bool,
    ) -> Result<Response> {
        let mut cur = url.to_string();
        for _ in 0..=8 {
            let parsed = validate_public_url_syntax(&cur)?;
            let mut req = self.public_http.get(parsed).header(ACCEPT, accept);
            if let Some(lang) = accept_language {
                req = req.header(ACCEPT_LANGUAGE, lang);
            }
            if adult_cookie {
                req = req.header(COOKIE, "adult=t");
            }
            let resp = req.send().await?;
            if resp.status().is_redirection() {
                cur = location(&resp, &cur)?;
                continue;
            }
            return Ok(resp);
        }
        bail!("Too many redirects.")
    }
}

pub fn header(resp: &Response, name: impl AsHeaderName) -> Option<&str> {
    resp.headers().get(name).and_then(|v| v.to_str().ok())
}

/// Reads a response body of at most `max` bytes. `Ok(None)` = the body is larger.
pub async fn read_limited(resp: Response, max: usize) -> reqwest::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if bytes.len() + chunk.len() > max {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

fn is_https_accounts(u: &url::Url) -> bool {
    u.scheme() == "https" && u.host_str() == Some("accounts.booth.pm")
}

/// Where a redirect from the settings page leads, if it stays on the settings page.
/// Locale redirects stay on /settings over HTTPS; anything else (sign-in page) means logged out: `None`.
fn settings_redirect(resp: &Response, url: &str) -> Result<Option<String>> {
    let loc = location(resp, url)?;
    let u = url::Url::parse(&loc)?;
    Ok((is_https_accounts(&u) && u.path().trim_end_matches('/').ends_with("/settings")).then_some(loc))
}

fn is_signed_in_html(body: &str) -> bool {
    !body.trim().is_empty() && !body.contains("users/sign_in\" method=\"post\"")
}

async fn is_signed_in_page(resp: Response) -> bool {
    let Ok(body) = resp.text().await else { return false };
    is_signed_in_html(&body)
}

fn is_booth_login_redirect(u: &url::Url) -> bool {
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    let is_booth = host == "accounts.booth.pm" || host == "booth.pm";
    is_booth && (u.path().contains("sign_in") || u.path().starts_with("/users"))
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || (a == 100 && (b & 0xc0) == 64)
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19))
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            // IPv4-mapped IPv6 (::ffff:a.b.c.d) or deprecated IPv4-compatible (::a.b.c.d)
            if let Some(v4) = v6.to_ipv4() {
                // `to_ipv4` also accepts `::` and `::1`, which are judged as IPv6 below;
                // `::ffff:0.0.0.0` and `::ffff:0.0.0.1` have `segs[5] == 0xffff` and must still go through IPv4 checks.
                if segs[5] == 0xffff || segs[6] != 0 || segs[7] > 1 {
                    return is_public_ip(IpAddr::V4(v4));
                }
            }
            // NAT64 well-known prefix (64:ff9b::/96) and local-use (64:ff9b:1::/48)
            if segs[0] == 0x0064 && segs[1] == 0xff9b && (segs[2] == 0x0001 || segs[2..6] == [0, 0, 0, 0]) {
                return false;
            }
            // 6to4 (2002::/16) and Teredo (2001:0000::/32) and documentation (2001:db8::/32)
            if segs[0] == 0x2002 || (segs[0] == 0x2001 && (segs[1] == 0x0000 || segs[1] == 0x0db8)) {
                return false;
            }
            let s0 = segs[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s0 & 0xfe00) == 0xfc00
                || (s0 & 0xffc0) == 0xfe80
                || (s0 & 0xffc0) == 0xfec0)
        }
    }
}

fn validate_public_url_syntax(raw: &str) -> Result<url::Url> {
    let parsed = url::Url::parse(raw).map_err(|_| anyhow!("Invalid URL."))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        bail!("URL must use https:// or http://.");
    }
    let host = parsed.host().ok_or_else(|| anyhow!("URL has no host."))?;
    let ip = match host {
        url::Host::Ipv4(v4) => Some(IpAddr::V4(v4)),
        url::Host::Ipv6(v6) => Some(IpAddr::V6(v6)),
        url::Host::Domain(d) => {
            if is_local_name(&d.trim_end_matches('.').to_ascii_lowercase()) {
                bail!("Refusing to fetch from local host.");
            }
            None
        }
    };
    if ip.is_some_and(|ip| !is_public_ip(ip)) {
        bail!("Refusing to fetch from a local or private address.");
    }
    Ok(parsed)
}

fn location(resp: &Response, base: &str) -> Result<String> {
    let loc = header(resp, LOCATION).ok_or_else(|| anyhow!("redirect without Location"))?;
    Ok(url::Url::parse(base)?.join(loc)?.to_string())
}

fn retry_after(resp: &Response) -> Option<Duration> {
    let v = header(resp, RETRY_AFTER)?;
    v.trim().parse::<u64>().ok().map(|s| Duration::from_secs(s.min(120)))
}

pub fn is_not_logged_in(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<BoothError>(), Some(BoothError::NotLoggedIn))
}

#[cfg(test)]
mod tests {
    use super::{is_booth_login_redirect, is_public_ip, is_signed_in_html};
    use std::net::IpAddr;

    #[test]
    fn public_ip_filter() {
        assert!(is_public_ip("8.8.8.8".parse::<IpAddr>().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse::<IpAddr>().unwrap()));
        for bad in [
            "127.0.0.1",
            "127.0.0.2",
            "0.0.0.0",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "::ffff:0.0.0.0",
            "::ffff:0.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.1",
            "64:ff9b::127.0.0.1",
            "2002:7f00:1::1",
            "2001:0::1",
        ] {
            assert!(!is_public_ip(bad.parse::<IpAddr>().unwrap()), "{bad} should be rejected");
        }
    }

    #[test]
    fn login_redirect_ignores_signed_filenames() {
        assert!(is_booth_login_redirect(&url::Url::parse("https://accounts.booth.pm/users/sign_in").unwrap()));
        assert!(is_booth_login_redirect(&url::Url::parse("https://booth.pm/users/sign_in").unwrap()));
        assert!(!is_booth_login_redirect(
            &url::Url::parse("https://booth.pximg.net/dl/1234/sign_in_ui_pack.zip?sig=abc").unwrap()
        ));
    }

    #[test]
    fn signed_in_page_rejects_empty_and_login_form() {
        assert!(!is_signed_in_html(""));
        assert!(!is_signed_in_html("   \n\t "));
        assert!(!is_signed_in_html(r#"<form action="/users/sign_in" method="post"></form>"#));
        assert!(is_signed_in_html("<html><body>Account settings</body></html>"));
    }
}
