//! Fetching item metadata from external stores (Gumroad, Jinxxy, Payhip) to pre-fill custom items.

use crate::state::AppRef;
use anyhow::{anyhow, bail, Result};
use futures_util::StreamExt;
use reqwest::StatusCode;
use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

const MAX_HTML_BYTES: usize = 15 * 1024 * 1024;
const MAX_WALK_DEPTH: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Gumroad,
    Jinxxy,
    Payhip,
}

impl Store {
    pub fn label(self) -> &'static str {
        match self {
            Store::Gumroad => "Gumroad",
            Store::Jinxxy => "Jinxxy",
            Store::Payhip => "Payhip",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FetchedItem {
    pub store: Store,
    pub store_name: &'static str,
    pub url: String,
    pub name: String,
    pub author: Option<String>,
    pub shop_url: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub is_avatar: bool,
    pub is_adult: bool,
    pub price: Option<String>,
    pub images: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

const JINXXY_RESERVED: &[&str] = &[
    "market", "marketplace", "explore", "search", "login", "logout", "signup", "register",
    "settings", "account", "cart", "checkout", "library", "inventory", "messages",
    "notifications", "about", "help", "support", "terms", "privacy", "legal", "api",
    "blog", "docs", "creators", "categories", "tags", "wishlist", "wishlists", "orders",
    "dashboard", "sell", "pricing",
];

/// Recognizes a Gumroad, Jinxxy, or Payhip product link and returns `(store, normalized_url)`.
pub fn detect(raw: &str) -> Option<(Store, String)> {
    let s = raw.trim();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    let with_scheme = if s.starts_with("https://") || s.starts_with("http://") {
        s.to_string()
    } else {
        format!("https://{s}")
    };
    let mut u = url::Url::parse(&with_scheme).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host_str()?.to_ascii_lowercase();
    let segs: Vec<String> = u
        .path_segments()
        .map(|it| it.filter(|p| !p.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();

    let store = if ((host == "gumroad.com" || host.ends_with(".gumroad.com"))
        && segs.len() >= 2
        && segs[0].eq_ignore_ascii_case("l"))
        || ((host == "gum.co" || host == "www.gum.co") && !segs.is_empty())
    {
        Store::Gumroad
    } else if (host == "jinxxy.com" || host.ends_with(".jinxxy.com"))
        && segs.len() >= 2
        && !JINXXY_RESERVED.contains(&segs[0].to_ascii_lowercase().as_str())
    {
        Store::Jinxxy
    } else if (host == "payhip.com" || host.ends_with(".payhip.com"))
        && ((segs.len() >= 2 && segs[0].eq_ignore_ascii_case("b"))
            || (segs.len() >= 3 && segs[1].eq_ignore_ascii_case("b")))
    {
        Store::Payhip
    } else {
        return None;
    };

    if u.scheme() == "http" {
        let _ = u.set_scheme("https");
    }
    u.set_fragment(None);
    Some((store, u.to_string()))
}

/// Normalizes a store URL for duplicate comparison (ignores scheme, `www.`, Jinxxy locale subdomains, query, fragment, trailing slash).
fn canonical_key(raw: &str) -> Option<String> {
    let u = url::Url::parse(raw.trim()).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let host = if host.ends_with(".jinxxy.com") {
        "jinxxy.com"
    } else {
        host.strip_prefix("www.").unwrap_or(&host)
    };
    let path = u.path().trim_end_matches('/').to_ascii_lowercase();
    // One Gumroad product is reachable as `creator.gumroad.com/l/x`, `gumroad.com/l/x` and `gum.co/x`.
    if host == "gum.co" && !path.is_empty() {
        return Some(format!("gumroad.com/l{path}"));
    }
    if (host == "gumroad.com" || host.ends_with(".gumroad.com")) && path.starts_with("/l/") {
        return Some(format!("gumroad.com{path}"));
    }
    Some(format!("{host}{path}"))
}

/// Looks for an item already in the library whose saved URL matches any of `urls`.
pub fn find_existing_by_url(app: &AppRef, urls: &[&str]) -> Option<String> {
    let keys: HashSet<String> = urls.iter().filter_map(|u| canonical_key(u)).collect();
    if keys.is_empty() {
        return None;
    }
    let db = app.db();
    let mut st = db.prepare("SELECT id, url FROM items WHERE url IS NOT NULL AND url <> ''").ok()?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).ok()?;
    for row in rows.flatten() {
        if let Some(k) = canonical_key(&row.1) {
            if keys.contains(&k) {
                return Some(row.0);
            }
        }
    }
    None
}

/// True when the HTTP response is a Cloudflare anti-bot / browser-verification gate.
pub fn is_cloudflare_challenge(status: StatusCode, cf_mitigated: Option<&str>, server: Option<&str>, body: &str) -> bool {
    if cf_mitigated.is_some_and(|v| !v.trim().is_empty()) {
        return true;
    }
    if status == StatusCode::FORBIDDEN || status == StatusCode::SERVICE_UNAVAILABLE {
        if server.is_some_and(|v| v.to_ascii_lowercase().contains("cloudflare")) {
            return true;
        }
        let head: String = body.chars().take(4096).collect();
        return head.contains("<title>Just a moment...</title>")
            || head.contains("Attention Required")
            || head.contains("cdn-cgi/challenge-platform")
            || head.contains("cf-browser-verification")
            || head.contains("cf-turnstile");
    }
    false
}

/// Fetches and parses metadata for a Gumroad, Jinxxy, or Payhip product link.
pub async fn fetch(app: &AppRef, raw_url: &str) -> Result<FetchedItem> {
    let (store, norm_url) = detect(raw_url).ok_or_else(|| {
        anyhow!("That is not a supported link. Paste a Booth, Gumroad, Jinxxy, or Payhip item URL.")
    })?;

    if let Some(existing_id) = find_existing_by_url(app, &[&norm_url]) {
        return Ok(FetchedItem {
            store,
            store_name: store.label(),
            url: norm_url,
            name: String::new(),
            author: None,
            shop_url: None,
            description: None,
            tags: Vec::new(),
            is_avatar: false,
            is_adult: false,
            price: None,
            images: Vec::new(),
            existing_id: Some(existing_id),
            warning: None,
        });
    }

    let resp = app
        .booth
        .get_public_with_lang(
            &norm_url,
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            Some("en-US,en;q=0.9"),
            false,
        )
        .await
        .map_err(|e| anyhow!("Could not reach {}: {e}", store.label()))?;

    let status = resp.status();
    let final_url = resp.url().to_string();
    let cf_mitigated = resp
        .headers()
        .get("cf-mitigated")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let server = resp
        .headers()
        .get(reqwest::header::SERVER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut raw_bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        // A read error mid-stream means a truncated page; don't parse it as if it were complete.
        let chunk = chunk.map_err(|e| anyhow!("Could not finish reading the page from {}: {e}", store.label()))?;
        if raw_bytes.len() + chunk.len() > MAX_HTML_BYTES {
            bail!("{} returned a page larger than 15 MB.", store.label());
        }
        raw_bytes.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&raw_bytes).into_owned();

    let (page_url, html) = if is_cloudflare_challenge(status, cf_mitigated.as_deref(), server.as_deref(), &body) {
        #[cfg(all(windows, feature = "window"))]
        {
            if crate::window::has_window() {
                match crate::window::fetch_page(&norm_url, store.label()).await {
                    Ok((u, h)) => (u, h),
                    Err(e) if e == "Cancelled." => bail!("Cancelled."),
                    Err(e) => {
                        return Ok(manual_fallback(
                            store,
                            norm_url,
                            format!(
                                "{} could not be loaded automatically ({e}). You can still fill in the details below.",
                                store.label()
                            ),
                        ));
                    }
                }
            } else {
                return Ok(manual_fallback(
                    store,
                    norm_url,
                    format!(
                        "{} requires browser verification, so details could not be fetched automatically. You can still fill them in below.",
                        store.label()
                    ),
                ));
            }
        }
        #[cfg(not(all(windows, feature = "window")))]
        {
            return Ok(manual_fallback(
                store,
                norm_url,
                format!(
                    "{} requires browser verification, so details could not be fetched automatically. You can still fill them in below.",
                    store.label()
                ),
            ));
        }
    } else if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
        bail!("{} has no item at that link.", store.label());
    } else if !status.is_success() {
        bail!("{} answered {} for that link.", store.label(), status);
    } else {
        (final_url, body)
    };

    let mut item = tokio::task::spawn_blocking(move || match store {
        Store::Gumroad => parse_gumroad(&html, &page_url),
        Store::Jinxxy => parse_jinxxy(&html, &page_url),
        Store::Payhip => parse_payhip(&html, &page_url),
    })
    .await
    .map_err(|e| anyhow!("Parser failed: {e}"))??;

    let app2 = app.clone();
    let norm2 = norm_url.clone();
    let item_url2 = item.url.clone();
    if let Some(existing_id) = tokio::task::spawn_blocking(move || find_existing_by_url(&app2, &[&norm2, &item_url2]))
        .await
        .ok()
        .flatten()
    {
        item.existing_id = Some(existing_id);
    }
    Ok(item)
}

fn manual_fallback(store: Store, url: String, warning: String) -> FetchedItem {
    FetchedItem {
        store,
        store_name: store.label(),
        url,
        name: String::new(),
        author: None,
        shop_url: None,
        description: None,
        tags: Vec::new(),
        is_avatar: false,
        is_adult: false,
        price: None,
        images: Vec::new(),
        existing_id: None,
        warning: Some(warning),
    }
}

// ---------- Gumroad ----------

pub fn parse_gumroad(html: &str, page_url: &str) -> Result<FetchedItem> {
    let doc = Html::parse_document(html);
    let ld = extract_json_ld_products(&doc).into_iter().next();

    // Primary: Inertia `data-page` JSON containing `props.product`.
    let page_sel = Selector::parse("[data-page]").unwrap();
    let page_json: Option<Value> = doc
        .select(&page_sel)
        .filter_map(|el| el.value().attr("data-page"))
        .find_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(|v| v.pointer("/props/product").is_some());

    let prod = page_json.as_ref().and_then(|v| v.pointer("/props/product"));
    let creator_profile = page_json.as_ref().and_then(|v| v.pointer("/props/creator_profile"));

    let name = prod
        .and_then(|p| str_field(p, "name"))
        .or_else(|| ld.as_ref().and_then(|l| str_field(l, "name")))
        .or_else(|| meta_content(&doc, "property", "og:title"))
        .or_else(|| title_text(&doc));
    let Some(name) = name else {
        bail!("Could not read product details from that Gumroad page.");
    };

    let author = prod
        .and_then(|p| p.get("seller"))
        .and_then(|s| str_field(s, "name"))
        .or_else(|| creator_profile.and_then(|c| str_field(c, "name")))
        .or_else(|| ld_author(ld.as_ref()));

    let shop_url = prod
        .and_then(|p| p.get("seller"))
        .and_then(|s| str_field(s, "profile_url"))
        .filter(|u| is_http_url(u));

    let url = prod
        .and_then(|p| str_field(p, "long_url"))
        .filter(|u| is_http_url(u))
        .or_else(|| meta_content(&doc, "property", "og:url").filter(|u| is_http_url(u)))
        .unwrap_or_else(|| page_url.to_string());

    let description = prod
        .and_then(|p| str_field(p, "description_html"))
        .map(|h| html_to_text(&h))
        .filter(|s| !s.is_empty())
        .or_else(|| prod.and_then(|p| str_field(p, "summary")))
        .or_else(|| meta_content(&doc, "property", "og:description"))
        .or_else(|| meta_content(&doc, "name", "description"))
        .or_else(|| ld.as_ref().and_then(|l| str_field(l, "description")));

    let price = ld_price(ld.as_ref()).or_else(|| {
        let cents = prod?.get("price_cents").and_then(Value::as_i64)?;
        let cur = prod?.get("currency_code").and_then(Value::as_str).unwrap_or("USD");
        Some(format_cents(cents, cur))
    });

    let mut images = Vec::new();
    let mut seen = HashSet::new();
    // Gumroad stores a dedicated square cover in `thumbnail_url` separately from the page carousel `covers`.
    // Putting it first makes it the default square cover in the library grid while keeping all gallery covers after it.
    if let Some(thumb) = prod.and_then(|p| str_field(p, "thumbnail_url")).filter(|s| is_http_url(s)) {
        if seen.insert(thumb.clone()) {
            images.push(thumb);
        }
    }
    if let Some(covers) = prod.and_then(|p| p.get("covers")).and_then(Value::as_array) {
        let main_id = prod.and_then(|p| p.get("main_cover_id")).and_then(Value::as_str);
        // Put the main cover first if present, then the remaining image covers in order.
        let ordered = covers
            .iter()
            .filter(|c| main_id.is_some() && c.get("id").and_then(Value::as_str) == main_id)
            .chain(covers.iter().filter(|c| main_id.is_none() || c.get("id").and_then(Value::as_str) != main_id));
        for c in ordered {
            let kind = c.get("type").and_then(Value::as_str).unwrap_or("");
            if !kind.eq_ignore_ascii_case("image") {
                continue;
            }
            let u = str_field(c, "original_url").or_else(|| str_field(c, "url"));
            if let Some(u) = u.filter(|s| is_http_url(s)) {
                if seen.insert(u.clone()) {
                    images.push(u);
                }
            }
        }
    }
    if images.is_empty() {
        for u in ld_images(ld.as_ref()) {
            if seen.insert(u.clone()) {
                images.push(u);
            }
        }
    }
    if images.is_empty() {
        if let Some(u) = meta_content(&doc, "property", "og:image").filter(|s| is_http_url(s)) {
            images.push(u);
        }
    }

    let tags: Vec<String> = prod
        .and_then(|p| p.get("tags"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();

    let is_adult = prod.and_then(|p| p.get("is_adult")).and_then(Value::as_bool).unwrap_or(false)
        || has_adult_tag(&tags);

    Ok(FetchedItem {
        store: Store::Gumroad,
        store_name: Store::Gumroad.label(),
        url,
        name,
        author,
        shop_url,
        description,
        tags,
        is_avatar: false,
        is_adult,
        price,
        images,
        existing_id: None,
        warning: None,
    })
}

// ---------- Jinxxy ----------

pub fn parse_jinxxy(html: &str, page_url: &str) -> Result<FetchedItem> {
    let doc = Html::parse_document(html);
    let ld = extract_json_ld_products(&doc).into_iter().next();

    // Primary: Next.js App Router RSC payload (`self.__next_f.push([1,"..."])`).
    let rsc = extract_next_f_stream(html);
    let prod = rsc.as_deref().and_then(extract_jinxxy_product);

    if prod.is_none() && ld.is_none() {
        let title = title_text(&doc).unwrap_or_default().to_ascii_lowercase();
        if title.contains("not found") || title == "jinxxy" {
            bail!("Jinxxy has no item at that link.");
        }
    }

    let user = prod.as_ref().and_then(|p| p.get("user"));
    let username = user.and_then(|u| str_field(u, "username"));
    let author = user
        .and_then(|u| str_field(u, "name"))
        .or_else(|| username.clone())
        .or_else(|| ld_author(ld.as_ref()));

    let name = prod
        .as_ref()
        .and_then(|p| str_field(p, "name"))
        .or_else(|| ld.as_ref().and_then(|l| str_field(l, "name")))
        .or_else(|| {
            meta_content(&doc, "property", "og:title")
                .map(|t| strip_jinxxy_title_suffix(&t, author.as_deref()))
                .filter(|t| !t.is_empty())
        });
    let Some(name) = name else {
        bail!("Could not read product details from that Jinxxy page.");
    };

    let shop_url = username
        .as_deref()
        .map(|u| format!("https://jinxxy.com/{u}"))
        .or_else(|| ld_seller_url(ld.as_ref()));

    let url = match (username.as_deref(), prod.as_ref().and_then(|p| str_field(p, "url"))) {
        (Some(u), Some(slug)) => format!("https://jinxxy.com/{u}/{slug}"),
        _ => ld
            .as_ref()
            .and_then(|l| str_field(l, "url"))
            .filter(|u| is_http_url(u))
            .or_else(|| meta_content(&doc, "property", "og:url").filter(|u| is_http_url(u)))
            .unwrap_or_else(|| page_url.to_string()),
    };

    let price = prod
        .as_ref()
        .and_then(|p| {
            let cents = p.get("base_price").and_then(Value::as_i64)?;
            let cur = p.get("currency_code").and_then(Value::as_str).unwrap_or("USD");
            Some(format_cents(cents, cur))
        })
        .or_else(|| ld_price(ld.as_ref()));

    let description = prod
        .as_ref()
        .and_then(|p| p.get("description").and_then(Value::as_str))
        .and_then(|d| {
            let resolved = if let Some(ref_id) = d.strip_prefix('$') {
                rsc.as_deref().and_then(|s| resolve_rsc_text_ref(s, ref_id))
            } else {
                Some(d.to_string())
            }?;
            let trimmed = resolved.trim();
            if trimmed.starts_with('{') {
                serde_json::from_str::<Value>(trimmed).ok().map(|v| lexical_to_text(&v))
            } else {
                Some(trimmed.to_string())
            }
        })
        .filter(|s| !s.is_empty())
        .or_else(|| ld.as_ref().and_then(|l| str_field(l, "description")))
        .or_else(|| meta_content(&doc, "property", "og:description"));

    let tags: Vec<String> = prod
        .as_ref()
        .and_then(|p| p.get("tags"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let is_avatar = prod
        .as_ref()
        .and_then(|p| p.get("category").and_then(Value::as_str))
        .is_some_and(|c| c.eq_ignore_ascii_case("avatars") || c.eq_ignore_ascii_case("avatar"));

    let is_adult = prod
        .as_ref()
        .and_then(|p| p.get("restrictions").and_then(Value::as_array))
        .is_some_and(|arr| arr.iter().filter_map(Value::as_str).any(is_adult_restriction))
        || has_adult_tag(&tags);

    let mut images = Vec::new();
    let mut seen = HashSet::new();
    let mut push_preview = |obj: &Value| {
        let ct = obj.get("content_type").and_then(Value::as_str).unwrap_or("");
        if !ct.is_empty() && !ct.to_ascii_lowercase().starts_with("image/") {
            return;
        }
        if let Some(u) = str_field(obj, "url").filter(|s| is_http_url(s) && !looks_like_video(s)) {
            if seen.insert(u.clone()) {
                images.push(u);
            }
        }
    };
    if let Some(p) = &prod {
        if let Some(cover) = p.get("cover") {
            push_preview(cover);
        }
        if let Some(previews) = p.get("previews").and_then(Value::as_array) {
            for pr in previews {
                push_preview(pr);
            }
        }
    }
    if images.is_empty() {
        for u in ld_images(ld.as_ref()) {
            if !looks_like_video(&u) && seen.insert(u.clone()) {
                images.push(u);
            }
        }
    }
    if images.is_empty() {
        if let Some(u) = meta_content(&doc, "property", "og:image").filter(|s| is_http_url(s)) {
            images.push(u);
        }
    }

    Ok(FetchedItem {
        store: Store::Jinxxy,
        store_name: Store::Jinxxy.label(),
        url,
        name,
        author,
        shop_url,
        description,
        tags,
        is_avatar,
        is_adult,
        price,
        images,
        existing_id: None,
        warning: None,
    })
}

// ---------- Payhip ----------

pub fn parse_payhip(html: &str, page_url: &str) -> Result<FetchedItem> {
    let doc = Html::parse_document(html);
    let ld = extract_json_ld_products(&doc).into_iter().next();

    let raw_title = title_text(&doc).unwrap_or_default();
    let lower_title = raw_title.to_ascii_lowercase();
    if ld.is_none() && (lower_title.contains("not found") || lower_title.contains("unavailable")) {
        bail!("Payhip has no item at that link.");
    }

    let name = ld
        .as_ref()
        .and_then(|l| str_field(l, "name"))
        .or_else(|| meta_content(&doc, "property", "og:title").map(|t| strip_payhip_suffix(&t)))
        .or_else(|| first_text(&doc, "h1.product-title, .product-title h1, h1"))
        .or_else(|| (!raw_title.is_empty()).then(|| strip_payhip_suffix(&raw_title)))
        .filter(|s| !s.is_empty());
    let Some(name) = name else {
        bail!("Could not read product details from that Payhip page.");
    };

    let author = ld_author(ld.as_ref())
        .or_else(|| {
            meta_content(&doc, "property", "og:site_name")
                .filter(|s| !s.eq_ignore_ascii_case("payhip"))
        })
        .or_else(|| first_text(&doc, ".store-name, .navbar-brand, header a[href*='payhip.com/']"))
        .filter(|s| !s.eq_ignore_ascii_case("payhip"));

    let shop_url = ld_seller_url(ld.as_ref()).or_else(|| payhip_store_link(&doc, page_url));

    let url = meta_content(&doc, "property", "og:url")
        .filter(|u| is_http_url(u))
        .or_else(|| {
            let sel = Selector::parse("link[rel='canonical']").unwrap();
            doc.select(&sel)
                .next()
                .and_then(|e| e.value().attr("href"))
                .map(str::trim)
                .filter(|u| is_http_url(u))
                .map(str::to_string)
        })
        .unwrap_or_else(|| page_url.to_string());

    let price = ld_price(ld.as_ref())
        .or_else(|| {
            let amt = meta_content(&doc, "property", "product:price:amount")?;
            let cur = meta_content(&doc, "property", "product:price:currency").unwrap_or_else(|| "USD".into());
            parse_amount(&amt).map(|v| format_amount(v, &cur))
        })
        .or_else(|| {
            first_text(&doc, ".product-price, .price, [data-product-price], .buy-price")
                .and_then(|t| normalize_payhip_price(&t))
        });

    let dom_desc = {
        let sel = Selector::parse(".product-description, .description-content, #product-description, [class*='product-desc']").unwrap();
        doc.select(&sel)
            .map(|el| html_to_text(&el.inner_html()))
            .find(|s| !s.is_empty())
    };
    let description = dom_desc
        .or_else(|| ld.as_ref().and_then(|l| str_field(l, "description")))
        .or_else(|| meta_content(&doc, "property", "og:description"))
        .or_else(|| meta_content(&doc, "name", "description"));

    let mut images = Vec::new();
    let mut seen = HashSet::new();
    let base = url::Url::parse(&url).ok();
    let add_img = |raw: &str, images: &mut Vec<String>, seen: &mut HashSet<String>| {
        let resolved = resolve_url(raw, base.as_ref());
        if let Some(u) = resolved {
            if !looks_like_video(&u) && !looks_like_ui_icon(&u) && seen.insert(u.clone()) {
                images.push(u);
            }
        }
    };

    for u in ld_images(ld.as_ref()) {
        add_img(&u, &mut images, &mut seen);
    }
    if let Some(u) = meta_content(&doc, "property", "og:image") {
        add_img(&u, &mut images, &mut seen);
    }
    // Also collect product gallery images from DOM (carousels, lightboxes, product image containers).
    let gallery_sel = Selector::parse(
        ".product-image img, .product-images img, .product-gallery img, .carousel-item img, .slick-slide img, a[data-lightbox] img, .preview-image img, img[src*='pe56d.s3'], img[src*='payhip']",
    )
    .unwrap();
    for img in doc.select(&gallery_sel) {
        for attr in ["data-zoom-image", "data-large", "data-src", "src"] {
            if let Some(v) = img.value().attr(attr) {
                if !v.trim().is_empty() && !v.starts_with("data:") {
                    add_img(v, &mut images, &mut seen);
                    break;
                }
            }
        }
    }
    if images.is_empty() {
        if let Some(u) = meta_content(&doc, "name", "twitter:image") {
            add_img(&u, &mut images, &mut seen);
        }
    }

    Ok(FetchedItem {
        store: Store::Payhip,
        store_name: Store::Payhip.label(),
        url,
        name,
        author,
        shop_url,
        description,
        tags: Vec::new(),
        is_avatar: false,
        is_adult: false,
        price,
        images,
        existing_id: None,
        warning: None,
    })
}

// ---------- shared parsers & helpers ----------

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn is_http_url(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

fn resolve_url(raw: &str, base: Option<&url::Url>) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.starts_with("data:") {
        return None;
    }
    if is_http_url(t) {
        return Some(t.to_string());
    }
    if t.starts_with("//") {
        return Some(format!("https:{t}"));
    }
    base?.join(t).ok().map(|u| u.to_string()).filter(|u| is_http_url(u))
}

fn looks_like_video(u: &str) -> bool {
    let path = u.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    path.ends_with(".mp4") || path.ends_with(".webm") || path.ends_with(".mov") || path.ends_with(".m4v")
}

fn looks_like_ui_icon(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    l.ends_with(".svg")
        || l.ends_with(".ico")
        || l.contains("favicon")
        || l.contains("/logo")
        || l.contains("payhip-logo")
        || l.contains("avatar_placeholder")
}

fn has_adult_tag(tags: &[String]) -> bool {
    tags.iter().any(|t| {
        let l = t.trim().to_ascii_lowercase();
        matches!(l.as_str(), "nsfw" | "r18" | "r-18" | "18+" | "adult" | "explicit")
    })
}

fn format_cents(cents: i64, currency: &str) -> String {
    if cents <= 0 {
        return "FREE".to_string();
    }
    let cur = currency.trim().to_ascii_uppercase();
    let cur = if cur.is_empty() { "USD".to_string() } else { cur };
    if matches!(cur.as_str(), "JPY" | "KRW" | "VND" | "CLP") {
        return format!("{cents} {cur}");
    }
    if cents % 100 == 0 {
        format!("{} {cur}", cents / 100)
    } else {
        format!("{:.2} {cur}", cents as f64 / 100.0)
    }
}

/// Parses a price amount, rejecting `NaN`, `inf` and negative numbers (which `f64::from_str` accepts).
fn parse_amount(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

fn format_amount(amount: f64, currency: &str) -> String {
    if amount <= 0.0 {
        return "FREE".to_string();
    }
    let cur = currency.trim().to_ascii_uppercase();
    let cur = if cur.is_empty() { "USD".to_string() } else { cur };
    if (amount - amount.round()).abs() < 1e-6 {
        format!("{} {cur}", amount.round() as i64)
    } else {
        format!("{amount:.2} {cur}")
    }
}

fn normalize_payhip_price(text: &str) -> Option<String> {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return None;
    }
    if t.to_ascii_lowercase().contains("free") {
        return Some("FREE".to_string());
    }
    let (val, cur) = crate::db::parse_price(&t);
    match (val, cur) {
        (Some(v), Some(c)) => Some(format_amount(v, &c)),
        _ => Some(t.chars().take(40).collect()),
    }
}

fn meta_content(doc: &Html, attr: &str, name: &str) -> Option<String> {
    let sel = Selector::parse(&format!("meta[{attr}='{name}']")).ok()?;
    doc.select(&sel)
        .filter_map(|el| el.value().attr("content"))
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn title_text(doc: &Html) -> Option<String> {
    let sel = Selector::parse("title").unwrap();
    let t: String = doc.select(&sel).next()?.text().collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

fn first_text(doc: &Html, css: &str) -> Option<String> {
    let sel = Selector::parse(css).ok()?;
    for el in doc.select(&sel) {
        let t: String = el.text().collect::<Vec<_>>().join(" ");
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            return Some(t);
        }
    }
    None
}

/// Turns a page title like `Name by Creator on Jinxxy` into `Name`. Only the trailing
/// ` by <creator>` is removed: the known creator when there is one, else the last ` by `
/// (and only when the Jinxxy site suffix was there), so titles containing "by" survive.
fn strip_jinxxy_title_suffix(t: &str, creator: Option<&str>) -> String {
    let t = t.trim();
    let stripped = t.strip_suffix(" on Jinxxy").or_else(|| t.strip_suffix(" - Jinxxy"));
    let had_suffix = stripped.is_some();
    let t = stripped.unwrap_or(t).trim();
    let creator = creator.map(str::trim).filter(|c| !c.is_empty());
    let left = match creator {
        Some(c) => {
            let suffix = format!(" by {c}");
            t.len()
                .checked_sub(suffix.len())
                .filter(|&at| t.get(at..).is_some_and(|tail| tail.eq_ignore_ascii_case(&suffix)))
                .map(|at| &t[..at])
        }
        None if had_suffix => t.rsplit_once(" by ").map(|(left, _)| left),
        None => None,
    };
    match left.map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) => l.to_string(),
        None => t.to_string(),
    }
}

/// True for Jinxxy restriction text that is a real age rating (R-18, R18, 18+, "over 18", adult, NSFW...),
/// not any text that happens to contain the digits 18.
fn is_adult_restriction(text: &str) -> bool {
    let l = text.to_ascii_lowercase();
    if ["nsfw", "adult", "mature", "explicit", "r18"].iter().any(|k| l.contains(k)) {
        return true;
    }
    let words: Vec<&str> = l.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.iter().enumerate().any(|(i, w)| {
        *w == "18"
            && (l.contains("18+")
                || (i > 0 && matches!(words[i - 1], "r" | "over" | "age" | "ages" | "aged" | "rated"))
                || words.get(i + 1).is_some_and(|n| matches!(*n, "plus" | "and" | "or" | "only" | "older" | "years" | "yo")))
    })
}

fn strip_payhip_suffix(t: &str) -> String {
    let t = t.trim();
    t.strip_suffix(" - Payhip")
        .or_else(|| t.strip_suffix(" | Payhip"))
        .unwrap_or(t)
        .trim()
        .to_string()
}

fn payhip_store_link(doc: &Html, page_url: &str) -> Option<String> {
    let base = url::Url::parse(page_url).ok();
    let sel = Selector::parse("header a[href], nav a[href], .store-name a[href], a.navbar-brand[href]").unwrap();
    for a in doc.select(&sel) {
        let Some(href) = a.value().attr("href") else { continue };
        let Some(u) = resolve_url(href, base.as_ref()) else { continue };
        let Ok(parsed) = url::Url::parse(&u) else { continue };
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let segs: Vec<&str> = parsed.path_segments().map(|s| s.filter(|x| !x.is_empty()).collect()).unwrap_or_default();
        if (host == "payhip.com" || host == "www.payhip.com") && segs.len() == 1 && !matches!(segs[0], "b" | "auth" | "pricing" | "features" | "blog") {
            return Some(u);
        }
    }
    None
}

fn extract_json_ld_products(doc: &Html) -> Vec<Value> {
    let sel = Selector::parse("script[type='application/ld+json']").unwrap();
    let mut out = Vec::new();
    for el in doc.select(&sel) {
        let raw: String = el.text().collect();
        let Ok(v) = serde_json::from_str::<Value>(raw.trim()) else { continue };
        collect_products(&v, &mut out);
    }
    out
}

fn is_product_type(v: &Value) -> bool {
    match v.get("@type") {
        Some(Value::String(s)) => s.eq_ignore_ascii_case("Product"),
        Some(Value::Array(a)) => a.iter().any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case("Product"))),
        _ => false,
    }
}

fn collect_products(v: &Value, out: &mut Vec<Value>) {
    fn walk(v: &Value, out: &mut Vec<Value>, depth: usize) {
        if depth > MAX_WALK_DEPTH {
            return;
        }
        match v {
            Value::Array(arr) => {
                for x in arr {
                    walk(x, out, depth + 1);
                }
            }
            Value::Object(map) => {
                if is_product_type(v) {
                    out.push(v.clone());
                }
                if let Some(graph) = map.get("@graph") {
                    walk(graph, out, depth + 1);
                }
            }
            _ => {}
        }
    }
    walk(v, out, 0);
}

fn ld_author(ld: Option<&Value>) -> Option<String> {
    let l = ld?;
    l.pointer("/offers/seller/name")
        .or_else(|| l.pointer("/offers/0/seller/name"))
        .or_else(|| l.pointer("/brand/name"))
        .or_else(|| l.pointer("/author/name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn ld_seller_url(ld: Option<&Value>) -> Option<String> {
    let l = ld?;
    l.pointer("/offers/seller/url")
        .or_else(|| l.pointer("/offers/0/seller/url"))
        .or_else(|| l.pointer("/brand/url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| is_http_url(u))
        .map(str::to_string)
}

fn ld_price(ld: Option<&Value>) -> Option<String> {
    let offers = ld?.get("offers")?;
    let offer = match offers {
        Value::Array(a) => a.first()?,
        Value::Object(_) => offers,
        _ => return None,
    };
    let price_val = match offer.get("price").or_else(|| offer.get("lowPrice"))? {
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite() && *v >= 0.0)?,
        Value::String(s) => parse_amount(s)?,
        _ => return None,
    };
    let cur = offer.get("priceCurrency").and_then(Value::as_str).unwrap_or("USD");
    Some(format_amount(price_val, cur))
}

fn ld_images(ld: Option<&Value>) -> Vec<String> {
    let Some(img) = ld.and_then(|l| l.get("image")) else { return Vec::new() };
    let mut out = Vec::new();
    match img {
        Value::String(s) if is_http_url(s) => out.push(s.clone()),
        Value::Object(o) => {
            if let Some(u) = o.get("url").and_then(Value::as_str).filter(|u| is_http_url(u)) {
                out.push(u.to_string());
            }
        }
        Value::Array(arr) => {
            for x in arr {
                match x {
                    Value::String(s) if is_http_url(s) => out.push(s.clone()),
                    Value::Object(o) => {
                        if let Some(u) = o.get("url").and_then(Value::as_str).filter(|u| is_http_url(u)) {
                            out.push(u.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

// ---------- Next.js App Router RSC helpers (Jinxxy) ----------

static NEXT_F_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"self\.__next_f\.push\(\[1,"((?:\\.|[^"\\])*)"\]\)"#).unwrap()
});

fn extract_next_f_stream(html: &str) -> Option<String> {
    let mut combined = String::new();
    for cap in NEXT_F_RE.captures_iter(html) {
        let quoted = format!("\"{}\"", &cap[1]);
        if let Ok(decoded) = serde_json::from_str::<String>(&quoted) {
            combined.push_str(&decoded);
        }
    }
    (!combined.is_empty()).then_some(combined)
}

fn extract_jinxxy_product(stream: &str) -> Option<Value> {
    let marker = r#""product":{"__typename":"PublicProduct""#;
    let start = stream.find(marker)?;
    // Move to the `{` of the product object itself.
    let obj_start = start + r#""product":"#.len();
    let slice = extract_balanced_json(&stream[obj_start..])?;
    serde_json::from_str(slice).ok()
}

fn extract_balanced_json(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if esc {
            esc = false;
            continue;
        }
        if in_str {
            if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Resolves a Next.js RSC text chunk reference like `78:T1a2b,<utf8 bytes>`.
fn resolve_rsc_text_ref(stream: &str, ref_id: &str) -> Option<String> {
    let needle = format!("{ref_id}:T");
    let mut search_from = 0;
    while let Some(pos) = stream[search_from..].find(&needle) {
        let abs = search_from + pos;
        let at_line_start = abs == 0 || stream.as_bytes()[abs - 1] == b'\n';
        search_from = abs + needle.len();
        if !at_line_start {
            continue;
        }
        let rest = &stream[search_from..];
        let Some(comma) = rest.find(',') else { continue };
        let len_hex = &rest[..comma];
        let Ok(byte_len) = usize::from_str_radix(len_hex, 16) else { continue };
        let data = &rest[comma + 1..];
        if byte_len <= data.len() && data.is_char_boundary(byte_len) {
            return Some(data[..byte_len].to_string());
        }
        // Fallback if length is in UTF-16 code units or slightly off: balance JSON if it starts with '{'.
        if let Some(json_slice) = extract_balanced_json(data) {
            return Some(json_slice.to_string());
        }
    }
    None
}

// ---------- Rich text -> plain text ----------

/// Converts Lexical editor JSON (used by Jinxxy) into readable plain text.
pub fn lexical_to_text(v: &Value) -> String {
    let mut out = String::new();
    fn walk(node: &Value, out: &mut String, list_type: Option<&str>, list_idx: &mut usize, depth: usize) {
        if depth > MAX_WALK_DEPTH {
            return;
        }
        let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "text" => {
                if let Some(t) = node.get("text").and_then(Value::as_str) {
                    out.push_str(t);
                }
            }
            "linebreak" => out.push('\n'),
            "tab" => out.push('\t'),
            "link" | "autolink" => {
                let mut inner = String::new();
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    let mut dummy = 0;
                    for c in children {
                        walk(c, &mut inner, None, &mut dummy, depth + 1);
                    }
                }
                let text = inner.trim();
                let url = node.get("url").and_then(Value::as_str).map(str::trim).unwrap_or("");
                if !text.is_empty() && !url.is_empty() && !text.contains(url) && is_http_url(url) {
                    out.push_str(text);
                    out.push_str(" (");
                    out.push_str(url);
                    out.push(')');
                } else if !text.is_empty() {
                    out.push_str(text);
                } else if is_http_url(url) {
                    out.push_str(url);
                }
            }
            "list" => {
                ensure_blank_line(out);
                let lt = node.get("listType").and_then(Value::as_str);
                let mut idx = 0;
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    for c in children {
                        walk(c, out, lt, &mut idx, depth + 1);
                    }
                }
                ensure_newline(out);
            }
            "listitem" => {
                ensure_newline(out);
                *list_idx += 1;
                if list_type == Some("number") {
                    out.push_str(&format!("{}. ", *list_idx));
                } else {
                    out.push_str("- ");
                }
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    let mut nested = 0;
                    for c in children {
                        walk(c, out, None, &mut nested, depth + 1);
                    }
                }
                ensure_newline(out);
            }
            "paragraph" | "heading" | "quote" | "code" => {
                let before = out.len();
                if !out.is_empty() {
                    ensure_blank_line(out);
                }
                let start = out.len();
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    let mut dummy = 0;
                    for c in children {
                        walk(c, out, None, &mut dummy, depth + 1);
                    }
                }
                if out[start..].trim().is_empty() {
                    out.truncate(before);
                } else {
                    ensure_newline(out);
                }
            }
            "media" | "horizontalrule" => {}
            _ => {
                if let Some(root) = node.get("root") {
                    walk(root, out, None, list_idx, depth + 1);
                } else if let Some(children) = node.get("children").and_then(Value::as_array) {
                    for c in children {
                        walk(c, out, list_type, list_idx, depth + 1);
                    }
                }
            }
        }
    }
    let mut idx = 0;
    walk(v, &mut out, None, &mut idx, 0);
    clean_text(&out)
}

/// Converts HTML (used by Gumroad and Payhip descriptions) into readable plain text.
pub fn html_to_text(html: &str) -> String {
    let frag = Html::parse_fragment(html);
    let mut out = String::new();
    fn walk_el(el: ElementRef<'_>, out: &mut String, depth: usize) {
        if depth > MAX_WALK_DEPTH {
            return;
        }
        let tag = el.value().name().to_ascii_lowercase();
        if matches!(tag.as_str(), "script" | "style" | "noscript" | "svg" | "iframe" | "template") {
            return;
        }
        match tag.as_str() {
            "br" => {
                out.push('\n');
                return;
            }
            "hr" => {
                ensure_blank_line(out);
                return;
            }
            "a" => {
                let mut inner = String::new();
                for child in el.children() {
                    match child.value() {
                        Node::Text(t) => inner.push_str(t),
                        Node::Element(_) => {
                            if let Some(ce) = ElementRef::wrap(child) {
                                walk_el(ce, &mut inner, depth + 1);
                            }
                        }
                        _ => {}
                    }
                }
                let text = inner.trim();
                let href = el.value().attr("href").map(str::trim).unwrap_or("");
                if !text.is_empty() && is_http_url(href) && !text.contains(href) {
                    out.push_str(text);
                    out.push_str(" (");
                    out.push_str(href);
                    out.push(')');
                } else if !text.is_empty() {
                    out.push_str(text);
                } else if is_http_url(href) {
                    out.push_str(href);
                }
                return;
            }
            "li" => {
                ensure_newline(out);
                out.push_str("- ");
            }
            "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre" | "section" | "article" | "ul" | "ol" => {
                if !out.is_empty() {
                    ensure_blank_line(out);
                }
            }
            "tr" => ensure_newline(out),
            "td" | "th" if !out.is_empty() && !out.ends_with(['\n', ' ', '\t']) => {
                out.push(' ');
            }
            _ => {}
        }

        for child in el.children() {
            match child.value() {
                Node::Text(t) => out.push_str(t),
                Node::Element(_) => {
                    if let Some(ce) = ElementRef::wrap(child) {
                        walk_el(ce, out, depth + 1);
                    }
                }
                _ => {}
            }
        }

        if matches!(
            tag.as_str(),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre" | "ul" | "ol" | "li" | "tr" | "div" | "section" | "article"
        ) {
            ensure_newline(out);
        }
    }

    for child in frag.root_element().children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(_) => {
                if let Some(ce) = ElementRef::wrap(child) {
                    walk_el(ce, &mut out, 0);
                }
            }
            _ => {}
        }
    }
    clean_text(&out)
}

fn ensure_newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn ensure_blank_line(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn clean_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.replace("\r\n", "\n").split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !lines.is_empty() && blank_run == 0 {
                lines.push(String::new());
                blank_run += 1;
            }
        } else {
            blank_run = 0;
            lines.push(trimmed.to_string());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_detection() {
        assert_eq!(
            detect("https://dx30.gumroad.com/l/CroShader"),
            Some((Store::Gumroad, "https://dx30.gumroad.com/l/CroShader".into()))
        );
        assert_eq!(
            detect("gumroad.com/l/hi-tech?layout=profile#top"),
            Some((Store::Gumroad, "https://gumroad.com/l/hi-tech?layout=profile".into()))
        );
        assert_eq!(
            detect("https://gum.co/demo"),
            Some((Store::Gumroad, "https://gum.co/demo".into()))
        );
        assert_eq!(
            detect("https://jinxxy.com/RubricGem/PuppyFighter"),
            Some((Store::Jinxxy, "https://jinxxy.com/RubricGem/PuppyFighter".into()))
        );
        assert_eq!(
            detect("https://de.jinxxy.com/TohruTheDragon/at"),
            Some((Store::Jinxxy, "https://de.jinxxy.com/TohruTheDragon/at".into()))
        );
        assert_eq!(
            canonical_key("https://de.jinxxy.com/TohruTheDragon/at"),
            canonical_key("https://jinxxy.com/TohruTheDragon/at")
        );
        assert_eq!(detect("https://jinxxy.com/market/avatars"), None);
        assert_eq!(detect("https://jinxxy.com/RubricGem"), None);
        assert_eq!(
            detect("https://payhip.com/b/pzfb2"),
            Some((Store::Payhip, "https://payhip.com/b/pzfb2".into()))
        );
        assert_eq!(
            detect("https://www.payhip.com/myshop/b/abc12"),
            Some((Store::Payhip, "https://www.payhip.com/myshop/b/abc12".into()))
        );
        assert_eq!(detect("https://payhip.com/myshop"), None);
        assert_eq!(detect("https://booth.pm/en/items/123456"), None);
    }

    #[test]
    fn gumroad_canonical_key_is_shared() {
        let k = canonical_key("https://creator.gumroad.com/l/Abc?x=1");
        assert_eq!(k.as_deref(), Some("gumroad.com/l/abc"));
        assert_eq!(canonical_key("https://gumroad.com/l/abc/"), k);
        assert_eq!(canonical_key("http://www.gum.co/Abc"), k);
        assert_ne!(canonical_key("https://gumroad.com/l/other"), k);
        assert_eq!(canonical_key("https://payhip.com/b/pzfb2").as_deref(), Some("payhip.com/b/pzfb2"));
    }

    #[test]
    fn price_amount_must_be_finite_and_non_negative() {
        assert_eq!(parse_amount(" 12.5 "), Some(12.5));
        assert_eq!(parse_amount("0"), Some(0.0));
        for bad in ["NaN", "nan", "inf", "-inf", "infinity", "-3", "abc", ""] {
            assert_eq!(parse_amount(bad), None, "{bad}");
        }
        let ld = serde_json::json!({ "offers": { "price": "NaN", "priceCurrency": "USD" } });
        assert_eq!(ld_price(Some(&ld)), None);
        let ld = serde_json::json!({ "offers": { "price": "15.00", "priceCurrency": "USD" } });
        assert_eq!(ld_price(Some(&ld)).as_deref(), Some("15 USD"));
    }

    #[test]
    fn adult_restriction_matches_real_ratings_only() {
        for yes in ["NSFW", "Adult content", "R-18", "R18", "18+", "Age 18+", "Over 18", "18 and over", "Mature"] {
            assert!(is_adult_restriction(yes), "{yes}");
        }
        for no in ["Includes 18 files", "Works with 2018 SDK", "VRChat Quest", "18 bones", ""] {
            assert!(!is_adult_restriction(no), "{no}");
        }
    }

    #[test]
    fn jinxxy_title_suffix_only_drops_the_creator() {
        assert_eq!(strip_jinxxy_title_suffix("Fox Avatar by FoxMaker on Jinxxy", Some("FoxMaker")), "Fox Avatar");
        assert_eq!(strip_jinxxy_title_suffix("Fox Avatar by foxmaker on Jinxxy", Some("FoxMaker")), "Fox Avatar");
        assert_eq!(strip_jinxxy_title_suffix("Dance by Night by Foo on Jinxxy", Some("Foo")), "Dance by Night");
        assert_eq!(strip_jinxxy_title_suffix("Dance by Night on Jinxxy", Some("Foo")), "Dance by Night");
        assert_eq!(strip_jinxxy_title_suffix("Dance by Night by Foo on Jinxxy", None), "Dance by Night");
        assert_eq!(strip_jinxxy_title_suffix("Plain Title - Jinxxy", None), "Plain Title");
        assert_eq!(strip_jinxxy_title_suffix("Plain Title", None), "Plain Title");
    }

    #[test]
    fn gumroad_data_page_parse() {
        let data = serde_json::json!({
            "props": {
                "product": {
                    "name": "Winter Coat",
                    "long_url": "https://creator.gumroad.com/l/winter-coat",
                    "seller": { "name": "CreatorName", "profile_url": "https://creator.gumroad.com/" },
                    "price_cents": 1250,
                    "currency_code": "usd",
                    "description_html": "<h2>About</h2><p>Cozy coat.<br>Works with <a href=\"https://example.com\">SDK3</a>.</p><ul><li>FBX</li><li>Prefab</li></ul>",
                    "thumbnail_url": "https://public-files.gumroad.com/sq-thumb",
                    "main_cover_id": "img2",
                    "covers": [
                        { "id": "vid1", "type": "video", "url": "https://public-files.gumroad.com/v1" },
                        { "id": "img1", "type": "image", "url": "https://public-files.gumroad.com/s1", "original_url": "https://public-files.gumroad.com/o1" },
                        { "id": "img2", "type": "image", "url": "https://public-files.gumroad.com/s2", "original_url": "https://public-files.gumroad.com/o2" }
                    ]
                }
            }
        });
        let escaped = data.to_string().replace('&', "&amp;").replace('"', "&quot;");
        let html = format!(r#"<!doctype html><html><body><div id="app" data-page="{escaped}"></div></body></html>"#);
        let item = parse_gumroad(&html, "https://creator.gumroad.com/l/winter-coat").unwrap();
        assert_eq!(item.name, "Winter Coat");
        assert_eq!(item.author.as_deref(), Some("CreatorName"));
        assert_eq!(item.shop_url.as_deref(), Some("https://creator.gumroad.com/"));
        assert_eq!(item.price.as_deref(), Some("12.50 USD"));
        assert_eq!(
            item.images,
            vec![
                "https://public-files.gumroad.com/sq-thumb",
                "https://public-files.gumroad.com/o2",
                "https://public-files.gumroad.com/o1"
            ]
        );
        let desc = item.description.unwrap();
        assert!(desc.contains("About"));
        assert!(desc.contains("SDK3 (https://example.com)"));
        assert!(desc.contains("- FBX"));
    }

    #[test]
    fn jinxxy_rsc_parse() {
        let lex = serde_json::json!({
            "root": {
                "type": "root",
                "children": [
                    { "type": "heading", "children": [{ "type": "text", "text": "Overview" }] },
                    { "type": "paragraph", "children": [{ "type": "text", "text": "PC & Quest ready" }] },
                    { "type": "list", "listType": "bullet", "children": [
                        { "type": "listitem", "children": [{ "type": "text", "text": "PhysBones" }] }
                    ]}
                ]
            }
        })
        .to_string();
        let prod = serde_json::json!({
            "product": {
                "__typename": "PublicProduct",
                "name": "Fox Avatar",
                "url": "FoxAvatar",
                "user": { "name": "FoxMaker", "username": "foxmaker" },
                "base_price": 4000,
                "currency_code": "USD",
                "category": "avatars",
                "tags": ["vrchat", "furry"],
                "restrictions": ["nsfw"],
                "description": "$78",
                "cover": { "url": "https://cdn.example/cover.png", "content_type": "image/png" },
                "previews": [
                    { "url": "https://cdn.example/turnaround.mp4", "content_type": "video/mp4" },
                    { "url": "https://cdn.example/p1.png", "content_type": "image/png" }
                ]
            }
        })
        .to_string();
        let chunk = format!("78:T{:x},{lex}\n79:[{prod}]\n", lex.len());
        let encoded = serde_json::to_string(&chunk).unwrap();
        let html = format!(r#"<!doctype html><html><body><script>self.__next_f.push([1,{encoded}])</script></body></html>"#);
        let item = parse_jinxxy(&html, "https://jinxxy.com/foxmaker/FoxAvatar").unwrap();
        assert_eq!(item.name, "Fox Avatar");
        assert_eq!(item.author.as_deref(), Some("FoxMaker"));
        assert_eq!(item.shop_url.as_deref(), Some("https://jinxxy.com/foxmaker"));
        assert_eq!(item.price.as_deref(), Some("40 USD"));
        assert!(item.is_avatar);
        assert!(item.is_adult);
        assert_eq!(item.tags, vec!["vrchat", "furry"]);
        assert_eq!(item.images, vec!["https://cdn.example/cover.png", "https://cdn.example/p1.png"]);
        let desc = item.description.unwrap();
        assert!(desc.contains("Overview"));
        assert!(desc.contains("PC & Quest ready"));
        assert!(desc.contains("- PhysBones"));
    }

    #[test]
    fn payhip_json_ld_and_dom_parse() {
        let html = r#"<!doctype html>
        <html>
        <head>
          <title>Cyber Jacket - Payhip</title>
          <meta property="og:title" content="Cyber Jacket - Payhip">
          <meta property="og:site_name" content="Neon Atelier">
          <meta property="og:image" content="https://pe56d.s3.amazonaws.com/jacket1.jpg">
          <meta property="og:url" content="https://payhip.com/b/pzfb2">
          <script type="application/ld+json">
          {
            "@context": "https://schema.org",
            "@type": "Product",
            "name": "Cyber Jacket",
            "description": "Short summary",
            "image": ["https://pe56d.s3.amazonaws.com/jacket1.jpg", "https://pe56d.s3.amazonaws.com/jacket2.jpg"],
            "brand": { "@type": "Brand", "name": "Neon Atelier" },
            "offers": { "@type": "Offer", "price": "15.00", "priceCurrency": "USD" }
          }
          </script>
        </head>
        <body>
          <div class="product-description"><p>Full description here.</p><ul><li>Unitypackage</li></ul></div>
        </body>
        </html>"#;
        let item = parse_payhip(html, "https://payhip.com/b/pzfb2").unwrap();
        assert_eq!(item.name, "Cyber Jacket");
        assert_eq!(item.author.as_deref(), Some("Neon Atelier"));
        assert_eq!(item.price.as_deref(), Some("15 USD"));
        assert_eq!(
            item.images,
            vec!["https://pe56d.s3.amazonaws.com/jacket1.jpg", "https://pe56d.s3.amazonaws.com/jacket2.jpg"]
        );
        let desc = item.description.unwrap();
        assert!(desc.contains("Full description here."));
        assert!(desc.contains("- Unitypackage"));
    }
}
