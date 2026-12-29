//! HTTP server: JSON API, live events (SSE), media and the embedded web UI.

use crate::config::{normalize_cookie, AutoDownload};
use crate::db::now;
use crate::downloads;
use crate::query;
use crate::state::AppRef;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::{self, Stream, StreamExt};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::services::ServeDir;

#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        let msg = format!("{e:#}");
        let code = if msg.contains("not found") { StatusCode::NOT_FOUND } else { StatusCode::INTERNAL_SERVER_ERROR };
        ApiError(code, msg)
    }
}
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
    }
}

fn bad(msg: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.to_string())
}

/// A 400 carrying the whole error chain.
fn bad_err(e: anyhow::Error) -> ApiError {
    bad(&format!("{e:#}"))
}

fn not_found(msg: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, msg.to_string())
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

type ApiResult = Result<Json<Value>, ApiError>;

/// Runs `f` on the blocking pool; `code` answers a task that could not be joined.
async fn blocking<T: Send + 'static>(code: StatusCode, f: impl FnOnce() -> T + Send + 'static) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError(code, e.to_string()))
}

fn item_exists(db: &rusqlite::Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(db.query_row("SELECT 1 FROM items WHERE id=?", [id], |_| Ok(())).optional()?.is_some())
}

fn require_item(db: &rusqlite::Connection, id: &str) -> Result<(), ApiError> {
    if !item_exists(db, id)? {
        return Err(not_found("item not found"));
    }
    Ok(())
}

fn check_id(id: &str) -> Result<(), ApiError> {
    if !crate::config::valid_id(id) {
        return Err(bad("invalid item"));
    }
    Ok(())
}

fn require_login(app: &AppRef) -> Result<(), ApiError> {
    if !app.booth.has_cookie() {
        return Err(bad("Connect your BOOTH account first (Settings → Account)."));
    }
    Ok(())
}

fn require_translation(app: &AppRef) -> Result<(), ApiError> {
    if !app.cfg().translate_enabled {
        return Err(bad("Turn translation on first."));
    }
    Ok(())
}

/// The details of an item that "Add item" found in the library already.
fn existing_detail(app: &AppRef, id: &str) -> Result<Value, ApiError> {
    let mut d = query::detail(app, id)?;
    d["existing"] = json!(true);
    Ok(d)
}

pub fn router(app: AppRef) -> Router {
    let assets = ServeDir::new(app.paths.assets.clone());
    let media = Router::new()
        .fallback_service(assets)
        .layer(middleware::from_fn_with_state(app.clone(), media_guard));
    Router::new()
        .route("/api/status", get(status))
        .route("/api/window/focus", post(window_focus))
        .route("/api/pick-folder", post(pick_folder))
        .route("/api/translate", get(translate_info))
        .route("/api/translate/start", post(translate_start))
        .route("/api/translate/redo-names", post(translate_redo_names))
        .route("/api/translate/redo-descriptions", post(translate_redo_descriptions))
        .route("/api/translate/local/delete", post(translate_local_delete))
        .route("/api/update/check", post(update_check))
        .route("/api/quit", post(quit))
        .route("/api/events", get(events))
        .route("/api/items", get(items))
        .route("/api/items/{id}", get(item).post(update_item))
        .route("/api/items/{id}/download", post(item_download))
        .route("/api/items/{id}/refresh", post(item_refresh))
        .route("/api/items/{id}/open", post(item_open))
        .route("/api/items/{id}/remove", post(remove_item))
        .route("/api/items/add", post(add_item))
        .route("/api/custom", post(create_custom))
        .route("/api/custom/fetch", post(fetch_custom))
        .route("/api/custom/{id}", post(update_custom))
        .route("/api/custom/{id}/remove-file", post(remove_custom_file))
        .route("/api/custom/{id}/fetch-image", post(fetch_custom_image))
        .route("/api/items/{id}/upload", post(upload_to_item).layer(DefaultBodyLimit::disable()))
        .route("/api/items/{id}/scan", post(rescan_item))
        .route("/api/items/{id}/relations", post(item_relations))
        .route("/api/downloadables/{id}/{action}", post(downloadable_action))
        .route("/api/labels", get(labels_list).post(label_create))
        .route("/api/labels/reorder", post(labels_reorder))
        .route("/api/labels/assign", post(labels_assign))
        .route("/api/labels/{id}", post(label_update))
        .route("/api/labels/{id}/delete", post(label_delete))
        .route("/api/facets", get(facets))
        .route("/api/shops/lookup", get(shop_lookup))
        .route("/shops/icon/{subdomain}", get(shop_icon))
        .route("/api/stats", get(stats))
        .route("/api/downloads", get(download_list))
        .route("/api/downloads/{action}", post(downloads_action))
        .route("/api/sync", post(sync_start))
        .route("/api/sync/cancel", post(sync_cancel))
        .route("/api/settings", get(settings).post(update_settings))
        .route("/api/import", post(import_start))
        .route("/api/import/inspect", post(import_inspect))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/thumbs/img/{id}/{file}", get(thumb_img))
        .route("/thumbs/{file}", get(thumb))
        .nest("/media", media)
        .route("/", get(|h: axum::http::HeaderMap| web_file("index.html", h)))
        .route("/js/{*file}", get(|Path(f): Path<String>, h: axum::http::HeaderMap| async move { web_file(&format!("js/{f}"), h).await }))
        .route("/{file}", get(|Path(f): Path<String>, h: axum::http::HeaderMap| async move { web_file(&f, h).await }))
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

fn valid_local_host(host: &str) -> bool {
    let (hostname, port) = if let Some(rest) = host.strip_prefix('[') {
        let Some((h, after)) = rest.split_once(']') else { return false };
        if after.is_empty() {
            (h, None)
        } else if let Some(p) = after.strip_prefix(':') {
            (h, Some(p))
        } else {
            return false;
        }
    } else if let Some((h, p)) = host.rsplit_once(':') {
        (h, Some(p))
    } else {
        (host, None)
    };
    if let Some(p) = port {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    matches!(hostname, "127.0.0.1" | "localhost" | "::1")
}

/// Prevents untrusted files in `Assets/` (HTML, SVG, scripts) from executing in the app's origin
/// and blocks symlink escapes outside `Assets/`.
async fn media_guard(State(app): State<AppRef>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let rel_raw = path.trim_start_matches('/');
    if !rel_raw.is_empty() {
        let decoded = match percent_encoding::percent_decode_str(rel_raw).decode_utf8() {
            Ok(s) => s.into_owned(),
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        };
        let rel = std::path::Path::new(&decoded);
        if !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            return StatusCode::FORBIDDEN.into_response();
        }
        let canon_assets = app.canon_assets.clone();
        let full = app.paths.assets.join(rel);
        let contained = tokio::task::spawn_blocking(move || match std::fs::canonicalize(&full) {
            Ok(canon_full) => canon_full.starts_with(&canon_assets),
            // Missing file -> let ServeDir return 404.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false,
        })
        .await
        .unwrap_or(false);
        if !contained {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let mut resp = next.run(req).await;
    let ok = resp.status().is_success();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self'; media-src 'self'"),
    );
    if ok && !crate::items::is_image(&path) {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
        h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
    }
    resp
}

/// Rejects requests from other sites (DNS rebinding via Host, CSRF via `X-BM` and `Sec-Fetch-Site`).
async fn guard(req: Request, next: Next) -> Response {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if !valid_local_host(host) {
        return (StatusCode::FORBIDDEN, "forbidden host").into_response();
    }
    let path = req.uri().path();
    if path.starts_with("/api/") || path.starts_with("/thumbs/") || path.starts_with("/media/") || path.starts_with("/shops/") {
        if let Some(sfs) = req.headers().get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            if !matches!(sfs, "same-origin" | "none") {
                return (StatusCode::FORBIDDEN, "cross-site request blocked").into_response();
            }
        }
    }
    if req.method() != Method::GET && req.method() != Method::HEAD && req.headers().get("x-bm").is_none() {
        return (StatusCode::FORBIDDEN, "missing X-BM header").into_response();
    }
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' https: http: data: blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
            ),
        );
    }
    resp
}

// ---------- embedded UI ----------

include!(concat!(env!("OUT_DIR"), "/embedded_web.rs"));

fn safe_web_rel(name: &str) -> Option<&str> {
    let trimmed = name.trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains('\\') {
        return None;
    }
    let rel = std::path::Path::new(trimmed);
    if !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    Some(trimmed)
}

fn dev_web_content_type(rel: &str) -> Option<&'static str> {
    if rel == "favicon.ico" {
        return Some("image/svg+xml");
    }
    let ext = std::path::Path::new(rel).extension().and_then(|e| e.to_str())?;
    Some(match ext {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

fn etag_matches(headers: &axum::http::HeaderMap, etag: &str) -> bool {
    let Some(val) = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    val.split(',').any(|part| {
        let p = part.trim();
        p == "*" || p == etag || p.strip_prefix("W/").is_some_and(|w| w == etag)
    })
}

fn accepts_gzip(headers: &axum::http::HeaderMap) -> bool {
    let Some(val) = headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    val.split(',').any(|part| {
        let mut pieces = part.split(';');
        let enc = pieces.next().unwrap_or("").trim();
        if !enc.eq_ignore_ascii_case("gzip") {
            return false;
        }
        !pieces.any(|param| {
            let p = param.trim();
            p.strip_prefix("q=")
                .or_else(|| p.strip_prefix("Q="))
                .and_then(|q| q.trim().parse::<f32>().ok())
                .is_some_and(|q| q <= 0.0)
        })
    })
}

async fn web_file(name: &str, headers: axum::http::HeaderMap) -> Response {
    let Some(rel) = safe_web_rel(name) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    // Development: serve straight from a folder so UI edits don't need a rebuild.
    if let Ok(dir) = std::env::var("BM_WEB_DIR") {
        if let Some(ct) = dev_web_content_type(rel) {
            let disk_rel = if rel == "favicon.ico" { "icon.svg" } else { rel };
            if let Ok(bytes) = tokio::fs::read(std::path::Path::new(&dir).join(disk_rel)).await {
                return ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "no-store")], bytes).into_response();
            }
        }
    }
    match embedded(rel) {
        Some((ct, bytes, false, etag)) => {
            if etag_matches(&headers, etag) {
                return (
                    StatusCode::NOT_MODIFIED,
                    [(header::ETAG, etag), (header::CACHE_CONTROL, "public, max-age=604800")],
                )
                    .into_response();
            }
            (
                [(header::CONTENT_TYPE, ct), (header::ETAG, etag), (header::CACHE_CONTROL, "public, max-age=604800")],
                bytes,
            )
                .into_response()
        }
        Some((ct, gz, true, etag)) => {
            if etag_matches(&headers, etag) {
                return (
                    StatusCode::NOT_MODIFIED,
                    [
                        (header::ETAG, etag),
                        (header::VARY, "Accept-Encoding"),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                )
                    .into_response();
            }
            if accepts_gzip(&headers) {
                (
                    [
                        (header::CONTENT_TYPE, ct),
                        (header::CONTENT_ENCODING, "gzip"),
                        (header::VARY, "Accept-Encoding"),
                        (header::ETAG, etag),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                    gz,
                )
                    .into_response()
            } else {
                use std::io::Read;
                let mut dec = flate2::read::GzDecoder::new(gz);
                let mut raw = Vec::new();
                let _ = dec.read_to_end(&mut raw);
                (
                    [
                        (header::CONTENT_TYPE, ct),
                        (header::VARY, "Accept-Encoding"),
                        (header::ETAG, etag),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                    raw,
                )
                    .into_response()
            }
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn stream_file_response(path: &std::path::Path, ct: &'static str, cache: &'static str) -> Response {
    let Ok(file) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let s = stream::unfold(file, |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 64 * 1024];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, std::io::Error>(buf), f))
            }
            Err(e) => Some((Err(e), f)),
        }
    });
    ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, cache)], axum::body::Body::from_stream(s)).into_response()
}

const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// The JPEG at `path`, or `None` when it can't be read.
async fn jpeg_file(path: &std::path::Path, cache: &'static str) -> Option<Response> {
    let bytes = tokio::fs::read(path).await.ok()?;
    Some(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, cache)], bytes).into_response())
}

/// Serves a cached 128×128 mini thumbnail (`?s=mini`) or display-sized carousel preview (`?s=view`)
/// for any local item image. For `view`, GIFs and files <= 2 MB are served as-is.
async fn thumb_img(
    State(app): State<AppRef>,
    Path((id, file)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !crate::config::valid_id(&id)
        || crate::custom::safe_file_name(&file).as_deref() != Some(file.as_str())
        || !crate::items::is_image(&file)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let item_dir = app.paths.item_dir(&id);
    let candidate = item_dir.join(&file);
    let src_path = match tokio::task::spawn_blocking(move || {
        let canon_dir = std::fs::canonicalize(&item_dir).ok()?;
        let canon_src = std::fs::canonicalize(&candidate).ok()?;
        canon_src.starts_with(&canon_dir).then_some(canon_src)
    })
    .await
    {
        Ok(Some(p)) => p,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let Some(md) = tokio::fs::metadata(&src_path).await.ok().filter(|md| md.is_file()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let variant = match q.get("s").map(String::as_str) {
        Some("view") => crate::thumbs::Variant::View,
        _ => crate::thumbs::Variant::Mini,
    };
    let len = md.len();
    let is_gif = file.to_ascii_lowercase().ends_with(".gif");
    if variant == crate::thumbs::Variant::View && (is_gif || len <= crate::thumbs::VIEW_THRESHOLD_BYTES) {
        let ct = match file.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "webp" => "image/webp",
            "gif" => "image/gif",
            _ => "image/jpeg",
        };
        return stream_file_response(&src_path, ct, "public, max-age=604800").await;
    }
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out = crate::thumbs::variant_cache_path(&app, &id, &file, variant, len, mtime);
    // Lock-free cache hit.
    if let Some(hit) = jpeg_file(&out, IMMUTABLE).await {
        return hit;
    }
    let _permit = app.thumb_sem.acquire().await;
    let out2 = out.clone();
    let res = tokio::task::spawn_blocking(move || crate::thumbs::ensure_variant(&src_path, &out2, variant)).await;
    match res {
        Ok(Ok(path)) => jpeg_file(&path, IMMUTABLE).await.unwrap_or_else(|| StatusCode::NOT_FOUND.into_response()),
        Ok(Err(e)) => {
            eprintln!("thumb_img {id}/{file}: {e:#}");
            StatusCode::NOT_FOUND.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn thumb(State(app): State<AppRef>, Path(file): Path<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(id) = file.strip_suffix(".jpg").map(str::to_string) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !crate::config::valid_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Lock-free fast path: when non-empty ?v=<stamp> matches the on-disk stamp, serve the JPEG without touching SQLite or thumb_sem.
    if let Some(v) = q.get("v").filter(|v| !v.is_empty()) {
        let stamp_p = crate::thumbs::stamp_path(&app, &id);
        if let Ok(cur) = tokio::fs::read_to_string(&stamp_p).await {
            if cur.trim() == v.as_str() {
                if let Some(hit) = jpeg_file(&crate::thumbs::thumb_path(&app, &id), IMMUTABLE).await {
                    return hit;
                }
            }
        }
    }
    let _permit = app.thumb_sem.acquire().await;
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || crate::thumbs::ensure(&app2, &id)).await;
    match res {
        Ok(Ok(Some(path))) => {
            jpeg_file(&path, "public, max-age=604800").await.unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
        }
        Ok(Err(e)) => {
            eprintln!("thumbnail {file}: {e:#}");
            StatusCode::NOT_FOUND.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---------- status & events ----------

async fn status(State(app): State<AppRef>) -> Json<Value> {
    Json(app.status())
}

async fn events(State(app): State<AppRef>) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    // Subscribe before taking the initial snapshot so events emitted in between are not missed.
    let rx = BroadcastStream::new(app.events.subscribe());
    let initial = SseEvent::default().event("status").data(app.status().to_string());
    let app2 = app.clone();
    let live = rx.flat_map(move |ev| {
        let app3 = app2.clone();
        match ev {
            Ok(e) => stream::iter(vec![Ok(SseEvent::default().event(e.name).data(e.data.to_string()))]),
            // Receiver lagged behind the broadcast buffer: send a full status + item catch-up.
            Err(_) => stream::iter(vec![
                Ok(SseEvent::default().event("status").data(app3.status().to_string())),
                Ok(SseEvent::default().event("item").data(json!({ "id": "*" }).to_string())),
            ]),
        }
    });
    Sse::new(stream::once(async move { Ok(initial) }).chain(live)).keep_alive(KeepAlive::default())
}

// ---------- library ----------

async fn items(State(app): State<AppRef>, Query(p): Query<HashMap<String, String>>) -> ApiResult {
    let list = blocking(StatusCode::INTERNAL_SERVER_ERROR, move || query::filter_items(&app, &p)).await??;
    Ok(Json(json!({ "total": list.len(), "items": list })))
}

async fn item(State(app): State<AppRef>, Path(id): Path<String>) -> ApiResult {
    Ok(Json(blocking(StatusCode::INTERNAL_SERVER_ERROR, move || query::detail(&app, &id)).await??))
}

async fn update_item(State(app): State<AppRef>, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    let mut relink = false;
    let mut visibility_changed = false;
    {
        let db = app.db();
        require_item(&db, &id)?;
        // Rename: a name of the user's choosing, shown instead of the title. null or "" goes back to automatic.
        if let Some(v) = b.get("display_name") {
            let name: Option<String> = v.as_str().map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty());
            if name.as_ref().is_some_and(|n| n.chars().count() > 200) {
                return Err(bad("That name is too long."));
            }
            db.execute("UPDATE items SET display_name=? WHERE id=?", params![name, id])?;
            crate::db::reindex(&db, &id, &app.lang())?;
            relink = true;
        }
        if let Some(f) = b.get("favorite").and_then(Value::as_bool) {
            db.execute("UPDATE items SET favorite=? WHERE id=?", params![f, id])?;
        }
        if let Some(h) = b.get("hidden").and_then(Value::as_bool) {
            // The user decides now, so the scan won't undo it when a missing folder comes back.
            db.execute("UPDATE items SET hidden=?, missing_hid=0 WHERE id=?", params![h, id])?;
            visibility_changed = true;
        }
        if let Some(n) = b.get("note").and_then(Value::as_str) {
            db.execute("UPDATE items SET note=? WHERE id=?", params![n, id])?;
        }
        if let Some(a) = b.get("aliases").and_then(Value::as_array) {
            let list: Vec<String> = a
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            db.execute("UPDATE items SET aliases=? WHERE id=?", params![serde_json::to_string(&list).unwrap(), id])?;
            crate::db::reindex(&db, &id, &app.lang())?;
            relink = true;
        }
        if b.get("dismiss_update").and_then(Value::as_bool) == Some(true) {
            db.execute("UPDATE downloadables SET is_new=0 WHERE item_id=?", [&id])?;
        }
    }
    if relink {
        let app2 = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let lang = app2.lang();
            let _ = crate::relations::recompute(&app2.db(), &lang);
        })
        .await;
    }
    if visibility_changed {
        labels_changed(&app, true);
    } else if relink {
        // Links of other items may have changed too.
        app.emit("item", json!({ "id": "*" }));
    }
    app.item_changed(&id);
    item(State(app), Path(id)).await
}

async fn item_download(State(app): State<AppRef>, Path(id): Path<String>, body: Option<Json<Value>>) -> ApiResult {
    let ids: Vec<i64> = {
        let db = app.db();
        let mut st = db.prepare(
            "SELECT id FROM downloadables WHERE item_id=? AND state IN ('available','failed') AND removed=0 ORDER BY position, id",
        )?;
        let item_dls: Vec<i64> = st.query_map([&id], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        match body.as_ref().and_then(|b| b.get("ids")).and_then(Value::as_array) {
            Some(a) => {
                let wanted: std::collections::HashSet<i64> = a.iter().filter_map(Value::as_i64).collect();
                item_dls.into_iter().filter(|d| wanted.contains(d)).collect()
            }
            None => item_dls,
        }
    };
    require_login(&app)?;
    let n = downloads::enqueue(&app, &ids);
    app.item_changed(&id);
    Ok(Json(json!({ "queued": n })))
}

async fn item_refresh(State(app): State<AppRef>, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    let booth_id: Option<i64> = app
        .db()
        .query_row("SELECT booth_id FROM items WHERE id=?", [&id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| not_found("item not found"))?;
    let mut delisted = false;
    if let Some(b) = booth_id {
        let ok = crate::items::refresh_item(&app, &id, b as u64).await?;
        if !ok {
            delisted = true;
            app.toast("warn", "This item is no longer available on BOOTH.");
        }
    }
    let app2 = app.clone();
    let id2 = id.clone();
    tokio::task::spawn_blocking(move || crate::scan::scan(&app2, Some(&id2))).await.ok();
    app.item_changed(&id);
    Ok(Json(json!({ "ok": true, "delisted": delisted })))
}

/// Parses a Booth item URL (any language prefix or shop subdomain) or a bare item id.
fn booth_item_id(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<u64>() {
        return Some(n);
    }
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^(?:https?://)?(?:[\w-]+\.)?booth\.pm/(?:[a-z]{2}(?:-[a-z]+)?/)?items/(\d+)").unwrap());
    RE.captures(s).and_then(|c| c[1].parse().ok())
}

/// Adds an item by its Booth URL (mainly free items that are not in the purchase library).
async fn add_item(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    // Runs to completion even if the request is dropped (window reload): stopping between the insert and
    // the metadata would leave a "#<id>" stub that later adds report as already existing.
    tokio::spawn(add_item_inner(app, b)).await.map_err(internal)?
}

async fn add_item_inner(app: AppRef, b: Value) -> ApiResult {
    let raw = b.get("url").and_then(Value::as_str).unwrap_or("");
    let booth_id = booth_item_id(raw).ok_or_else(|| bad("That is not a Booth item link, e.g. https://booth.pm/en/items/1234567"))?;
    let id = booth_id.to_string();
    let exists = item_exists(&app.db(), &id)?;
    if exists {
        return Ok(Json(existing_detail(&app, &id)?));
    }
    let Some(raw) = app.booth.item_json(booth_id).await? else {
        return Err(not_found("Booth has no item with that id (deleted or private)."));
    };
    Ok(Json(add_booth_item_from_json(&app, booth_id, &raw).await?))
}

async fn add_booth_item_from_json(app: &AppRef, booth_id: u64, raw: &str) -> Result<Value, ApiError> {
    let id = booth_id.to_string();
    let inserted = app.db().execute(
        "INSERT OR IGNORE INTO items(id, booth_id, source, name, added_at, in_library) VALUES(?1, ?2, 'manual', ?3, ?4, 0)",
        params![id, booth_id as i64, format!("#{id}"), now()],
    )?;
    if inserted == 0 {
        return existing_detail(app, &id);
    }
    if let Err(e) = crate::items::apply_and_download(app, &id, raw).await {
        let _ = app.db().execute("DELETE FROM items WHERE id=? AND meta_at IS NULL", [&id]);
        return Err(e.into());
    }
    // Create an empty Binary/ folder so unowned (or not-yet-downloaded) Booth items still have a
    // ready folder for local extra files.
    if let Err(e) = tokio::fs::create_dir_all(app.paths.item_dir(&id).join("Binary")).await {
        eprintln!("add {id}: could not create Binary folder: {e}");
    }
    {
        let (app2, id2) = (app.clone(), id.clone());
        tokio::task::spawn_blocking(move || {
            let _ = crate::scan::scan(&app2, Some(&id2));
            let _ = crate::thumbs::ensure(&app2, &id2);
            let _ = crate::relations::recompute(&app2.db(), &app2.lang());
        })
        .await
        .ok();
    }
    // Queue the files right away when the download policy allows it (needs a login).
    let mut queued = 0;
    if app.booth.has_cookie() && !matches!(app.cfg().auto_download, crate::config::AutoDownload::Off) {
        queued = downloads::enqueue_where(app, "i.id=?1", &[&id]);
    }
    // Translate the new title and description like a sync would.
    crate::translate::spawn(app);
    app.emit("item", json!({ "id": "*" }));
    let mut d = query::detail(app, &id)?;
    d["queued"] = json!(queued);
    Ok(d)
}

/// Deletes a custom item or one added by link, moving its folder in Assets to the Recycle Bin.
/// Library items come back on sync, so they can't be deleted.
async fn remove_item(State(app): State<AppRef>, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    let source: Option<String> = app.db().query_row("SELECT source FROM items WHERE id=?", [&id], |r| r.get(0)).optional()?;
    match source.as_deref() {
        None => return Err(not_found("item not found")),
        Some("manual" | "custom" | "local") => {}
        Some(_) => return Err(bad("Only custom, imported and added-by-link items can be removed. Purchases come back with the next sync.")),
    }
    let active: bool = {
        let db = app.db();
        db.query_row("SELECT COUNT(*) FROM downloadables WHERE item_id=? AND state IN ('queued','downloading')", [&id], |r| r.get::<_, i64>(0))? > 0
    };
    if active {
        return Err(bad("Cancel this item's downloads first."));
    }
    // The folder first: if Windows can't move it (a file is open) or the user cancels, the item stays.
    let dir = app.paths.item_dir(&id);
    if dir.is_dir() {
        if !(dir.starts_with(&app.paths.assets) && dir != app.paths.assets && !id.contains("..")) {
            return Err(bad("That item's folder is outside Assets."));
        }
        let d = dir.clone();
        let moved = blocking(StatusCode::BAD_REQUEST, move || crate::custom::recycle(&d)).await?.map_err(bad_err)?;
        if !moved {
            return Err(bad("Cancelled. The item was not deleted."));
        }
    }
    {
        let db = app.db();
        let tx = db.unchecked_transaction()?;
        for sql in [
            "DELETE FROM downloadables WHERE item_id=?1",
            "DELETE FROM local_files WHERE item_id=?1",
            "DELETE FROM relations WHERE src=?1 OR dst=?1",
            "DELETE FROM relation_blocks WHERE src=?1 OR dst=?1",
            "DELETE FROM item_labels WHERE item_id=?1",
            "DELETE FROM items_fts WHERE id=?1",
            "DELETE FROM items WHERE id=?1",
        ] {
            tx.execute(sql, [&id])?;
        }
        tx.commit()?;
    }
    let app2 = app.clone();
    let id2 = id.clone();
    let _ = tokio::task::spawn_blocking(move || crate::thumbs::remove(&app2, &id2)).await;
    app.emit("item", json!({ "id": "*" }));
    Ok(Json(json!({ "ok": true })))
}

// ---------- labels ----------

/// Validation messages from `labels` are the user's to read (400); a missing label stays 404.
fn label_err(e: anyhow::Error) -> ApiError {
    let mut err = ApiError::from(e);
    if err.0 != StatusCode::NOT_FOUND {
        err.0 = StatusCode::BAD_REQUEST;
    }
    err
}

fn int_list(b: &Value, key: &str) -> Vec<i64> {
    b.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default()
}

fn str_list(b: &Value, key: &str) -> Vec<String> {
    b.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn labels_json(app: &AppRef) -> ApiResult {
    Ok(Json(json!({ "labels": crate::labels::list(&app.db())?, "palette": crate::labels::PALETTE })))
}

/// Tells open windows that the label list changed; `items` also when items' labels did.
fn labels_changed(app: &AppRef, items: bool) {
    if let Ok(list) = crate::labels::list(&app.db()) {
        app.emit("labels", json!({ "labels": list }));
    }
    if items {
        app.emit("item", json!({ "id": "*" }));
    }
}

async fn labels_list(State(app): State<AppRef>) -> ApiResult {
    labels_json(&app)
}

async fn label_create(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let name = b.get("name").and_then(Value::as_str).unwrap_or("");
    let mut label = crate::labels::create(&app.db(), name, b.get("color").and_then(Value::as_str)).map_err(label_err)?;
    // Optionally put it straight on some items ("Create label" in the picker).
    let items = str_list(&b, "items");
    if !items.is_empty() {
        label.count = crate::labels::assign(&app.db(), &items, &[label.id], &[])? as i64;
    }
    labels_changed(&app, !items.is_empty());
    Ok(Json(json!({ "label": label })))
}

async fn label_update(State(app): State<AppRef>, Path(id): Path<i64>, Json(b): Json<Value>) -> ApiResult {
    crate::labels::update(&app.db(), id, &b).map_err(label_err)?;
    labels_changed(&app, true);
    labels_json(&app)
}

async fn label_delete(State(app): State<AppRef>, Path(id): Path<i64>) -> ApiResult {
    let n = crate::labels::delete(&app.db(), id).map_err(label_err)?;
    labels_changed(&app, n > 0);
    labels_json(&app)
}

async fn labels_reorder(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    crate::labels::reorder(&app.db(), &int_list(&b, "ids"))?;
    labels_changed(&app, true);
    labels_json(&app)
}

/// `{items: [id…], add: [label…], remove: [label…]}`
async fn labels_assign(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let items = str_list(&b, "items");
    if items.is_empty() {
        return Err(bad("No items given."));
    }
    let n = crate::labels::assign(&app.db(), &items, &int_list(&b, "add"), &int_list(&b, "remove"))?;
    if n > 0 {
        labels_changed(&app, false);
        if items.len() == 1 {
            app.item_changed(&items[0]);
        } else {
            app.emit("item", json!({ "id": "*" }));
        }
    }
    Ok(Json(json!({ "changed": n })))
}

async fn item_open(State(app): State<AppRef>, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    require_item(&app.db(), &id)?;
    let dir = app.paths.item_dir(&id);
    if !dir.starts_with(&app.paths.assets) || dir == app.paths.assets {
        return Err(bad("invalid item"));
    }
    let d = dir.clone();
    blocking(StatusCode::INTERNAL_SERVER_ERROR, move || -> anyhow::Result<()> {
        std::fs::create_dir_all(&d)?;
        open::that_detached(&d)?;
        Ok(())
    })
    .await?
    .map_err(internal)?;
    Ok(Json(json!({ "ok": true })))
}

async fn item_relations(State(app): State<AppRef>, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    static REL_ITEM_RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"items/(\d+)").unwrap());
    let target_raw = b.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
    // Accept a full Booth URL too.
    let target = REL_ITEM_RE
        .captures(&target_raw)
        .map(|c| c[1].to_string())
        .unwrap_or(target_raw);
    if target.is_empty() || target == id {
        return Err(bad("invalid target"));
    }
    {
        let db = app.db();
        require_item(&db, &id)?;
        let avatar = |x: &str| -> bool {
            db.query_row("SELECT is_avatar FROM items WHERE id=?", [x], |r| r.get(0)).unwrap_or(false)
        };
        let exists = item_exists(&db, &target)?;
        // Store as (asset, avatar).
        let (src, dst) = if avatar(&target) || !avatar(&id) { (id.clone(), target.clone()) } else { (target.clone(), id.clone()) };
        match b.get("action").and_then(Value::as_str) {
            Some("add") => {
                if !exists {
                    return Err(bad("That item is not in your library."));
                }
                db.execute("DELETE FROM relation_blocks WHERE src=? AND dst=?", params![src, dst])?;
                db.execute("INSERT OR REPLACE INTO relations(src, dst, kind) VALUES(?,?,'manual')", params![src, dst])?;
            }
            Some("remove") => {
                for (s, d) in [(&id, &target), (&target, &id)] {
                    let n = db.execute("DELETE FROM relations WHERE src=? AND dst=?", params![s, d])?;
                    if n > 0 {
                        db.execute("INSERT OR IGNORE INTO relation_blocks(src, dst) VALUES(?,?)", params![s, d])?;
                    }
                }
            }
            _ => return Err(bad("action must be add or remove")),
        }
    }
    app.item_changed(&id);
    app.item_changed(&target);
    Ok(Json(query::detail(&app, &id)?))
}

/// Returns `(canonical_path, shell_path)` for an existing file inside `Assets/<item_id>/Binary`.
/// `canonical_path` keeps `\\?\` so `std::fs::remove_file` works past `MAX_PATH`; `shell_path` keeps
/// the user-facing path (e.g. `Z:\...`) so `explorer.exe /select` can open mapped drives.
fn safe_binary_path(app: &AppRef, item_id: &str, filename: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    if !crate::config::valid_id(item_id) || filename.is_empty() || filename.contains(['\0', '"', '\r', '\n']) {
        return None;
    }
    let rel = std::path::Path::new(filename);
    if !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let base = app.paths.item_dir(item_id).join("Binary");
    let canon_base = std::fs::canonicalize(&base).ok()?;
    let p = base.join(rel);
    let canon_p = std::fs::canonicalize(&p).ok()?;
    if !canon_p.starts_with(&canon_base) {
        return None;
    }
    Some((canon_p, crate::config::shell_path(&p)))
}

async fn downloadable_action(State(app): State<AppRef>, Path((id, action)): Path<(i64, String)>) -> ApiResult {
    let (item_id, filename): (String, Option<String>) = app
        .db()
        .query_row("SELECT item_id, filename FROM downloadables WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| not_found("file not found"))?;
    let file_paths = filename.as_deref().and_then(|f| safe_binary_path(&app, &item_id, f));
    match action.as_str() {
        "download" => {
            require_login(&app)?;
            downloads::enqueue(&app, &[id]);
        }
        "cancel" => downloads::cancel(&app, id),
        "ignore" => {
            downloads::cancel(&app, id);
            app.db().execute("UPDATE downloadables SET state='ignored', is_new=0 WHERE id=? AND state<>'done'", [id])?;
        }
        "unignore" => {
            app.db().execute("UPDATE downloadables SET state='available' WHERE id=? AND state='ignored'", [id])?;
        }
        "reveal" => {
            let (_, shell_p) = file_paths.ok_or_else(|| bad("The file is not on disk."))?;
            reveal(&shell_p);
        }
        "delete" => {
            let state: String = app
                .db()
                .query_row("SELECT state FROM downloadables WHERE id=?", [id], |r| r.get(0))
                .map_err(|_| not_found("file not found"))?;
            if matches!(state.as_str(), "queued" | "downloading") {
                return Err(bad("Cancel this download first."));
            }
            if let Some((canon_p, _)) = file_paths {
                blocking(StatusCode::INTERNAL_SERVER_ERROR, move || std::fs::remove_file(&canon_p)).await?.map_err(internal)?;
            }
            let db = app.db();
            let removed: bool = db
                .query_row("SELECT removed FROM downloadables WHERE id=?", [id], |r| r.get(0))
                .unwrap_or(false);
            if removed {
                db.execute("DELETE FROM downloadables WHERE id=?", [id])?;
            } else {
                db.execute(
                    "UPDATE downloadables SET state='available', bytes_done=0, downloaded_at=NULL WHERE id=? AND state='done'",
                    [id],
                )?;
            }
            if let Some(f) = &filename {
                db.execute("DELETE FROM local_files WHERE item_id=? AND name=?", params![item_id, f])?;
            }
            if removed {
                drop(db);
                app.item_changed(&item_id);
                return Ok(Json(json!({ "id": id, "deleted": true })));
            }
        }
        _ => return Err(bad("unknown action")),
    }
    downloads::emit_dl(&app, id);
    app.item_changed(&item_id);
    Ok(Json(query::downloadable(&app, id)?))
}

pub fn reveal(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let shell = crate::config::shell_path(path);
        let cleaned = shell.to_string_lossy();
        if cleaned.chars().any(|c| c == '"' || c.is_control()) {
            return;
        }
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{cleaned}\"")).spawn();
    }
    #[cfg(not(windows))]
    {
        if let Some(parent) = path.parent() {
            let _ = open::that_detached(parent);
        }
    }
}

async fn shop_lookup(State(app): State<AppRef>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let name = q.get("name").cloned().unwrap_or_default();
    let found = blocking(StatusCode::BAD_REQUEST, move || {
        let lang = app.lang();
        crate::shops::lookup(&app.db(), &lang, &name)
    })
    .await??;
    Ok(Json(found.unwrap_or(Value::Null)))
}

async fn shop_icon(State(app): State<AppRef>, Path(subdomain): Path<String>) -> Response {
    if !crate::shops::valid_subdomain(&subdomain) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match crate::shops::icon(&app.db(), &subdomain) {
        Ok(Some((bytes, mime))) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap_or(HeaderValue::from_static("image/jpeg"))),
                // The URL carries ?v=<icon hash>, so a new icon gets a new URL.
                (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
            ],
            bytes,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn facets(State(app): State<AppRef>) -> ApiResult {
    Ok(Json(blocking(StatusCode::BAD_REQUEST, move || query::facets(&app)).await??))
}

async fn stats(State(app): State<AppRef>) -> ApiResult {
    Ok(Json(blocking(StatusCode::BAD_REQUEST, move || query::stats(&app)).await??))
}

// ---------- downloads ----------

async fn download_list(State(app): State<AppRef>) -> ApiResult {
    let body = blocking(StatusCode::BAD_REQUEST, move || -> Result<Value, ApiError> {
        let lang = app.lang();
        let db = app.db();
        let fetch = |cond: &str, order: &str| -> Result<Vec<Value>, ApiError> {
            let sql = format!(
                "SELECT d.*, i.name AS item_name, t.text AS item_name_en, i.display_name AS item_display_name, i.thumb_src, i.thumb_v, i.images, i.card_thumb
                 FROM downloadables d JOIN items i ON i.id=d.item_id
                 LEFT JOIN translations t ON t.src=i.name AND t.lang=?1
                 WHERE {cond} ORDER BY {order}"
            );
            let mut st = db.prepare(&sql)?;
            let v = st
                .query_map([&lang], |r| {
                    let item_id: String = r.get("item_id")?;
                    let mut v = query::downloadable_json(&app, r, &item_id)?;
                    let thumb_src: Option<String> = r.get("thumb_src")?;
                    let thumb_v: i64 = r.get("thumb_v")?;
                    let images: String = r.get("images")?;
                    let card: Option<String> = r.get("card_thumb")?;
                    let thumb = if thumb_src.is_some() {
                        Some(format!("/thumbs/{}.jpg?v={thumb_v}", query::enc(&item_id)))
                    } else {
                        serde_json::from_str::<Vec<String>>(&images).ok().and_then(|v| v.into_iter().next()).or(card)
                    };
                    let o = v.as_object_mut().unwrap();
                    o.insert("speed_bps".into(), json!(app.downloads.speed_of(r.get("id")?)));
                    o.insert("item_name".into(), json!(r.get::<_, String>("item_name")?));
                    o.insert("item_name_en".into(), json!(r.get::<_, Option<String>>("item_name_en")?));
                    o.insert("item_display_name".into(), json!(r.get::<_, Option<String>>("item_display_name")?));
                    o.insert("thumb_url".into(), json!(thumb));
                    o.insert("item_id".into(), json!(item_id));
                    Ok(v)
                })?
                .filter_map(|r| r.ok())
                .collect();
            Ok(v)
        };
        let active = fetch("d.state='downloading'", "d.id")?;
        let queued = fetch("d.state='queued'", "COALESCE(i.library_order, 1e9), d.position, d.id")?;
        // Files Booth no longer offers can't be retried, so they don't count as failed downloads.
        let failed = fetch("d.state='failed' AND d.removed=0", "d.id")?;
        let recent = fetch("d.state='done' AND d.downloaded_at IS NOT NULL", "d.downloaded_at DESC LIMIT 50")?;
        drop(db);
        Ok(json!({ "paused": app.downloads.is_paused(), "active": active, "queued": queued, "failed": failed, "recent": recent }))
    })
    .await??;
    Ok(Json(body))
}

async fn downloads_action(State(app): State<AppRef>, Path(action): Path<String>) -> ApiResult {
    match action.as_str() {
        "pause" => downloads::set_paused(&app, true),
        "resume" => downloads::set_paused(&app, false),
        "retry-failed" => {
            require_login(&app)?;
            let n = downloads::enqueue_where(&app, "d.state='failed'", &[]);
            return Ok(Json(json!({ "ok": true, "queued": n })));
        }
        "cancel-all" => downloads::cancel_all(&app),
        "all" => {
            require_login(&app)?;
            let n = downloads::enqueue_where(&app, "1", &[]);
            return Ok(Json(json!({ "queued": n })));
        }
        _ => return Err(bad("unknown action")),
    }
    app.emit("item", json!({ "id": "*" }));
    Ok(Json(json!({ "ok": true })))
}

// ---------- sync ----------

async fn sync_start(State(app): State<AppRef>, body: Option<Json<Value>>) -> ApiResult {
    let full = body.and_then(|b| b.get("full").and_then(Value::as_bool)).unwrap_or(false);
    Ok(Json(json!({ "started": crate::sync::start(&app, full) })))
}

async fn sync_cancel(State(app): State<AppRef>) -> ApiResult {
    app.sync_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(Json(json!({ "ok": true })))
}

// ---------- import ----------

async fn import_inspect(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let path = b.get("path").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(Json(blocking(StatusCode::BAD_REQUEST, move || crate::import::inspect(&app, &path)).await?))
}

async fn import_start(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let path = b.get("path").and_then(Value::as_str).unwrap_or("");
    let mode = crate::import::parse_mode(b.get("mode").and_then(Value::as_str).unwrap_or("move"));
    let started = crate::import::start(&app, path, mode).map_err(bad_err)?;
    if !started {
        return Err(bad("A sync or import is already running."));
    }
    Ok(Json(json!({ "started": true })))
}

// ---------- settings ----------

fn settings_json(app: &AppRef) -> Value {
    let c = app.cfg();
    let hint = c.cookie.as_ref().map(|k| {
        let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        format!("…{tail}")
    });
    json!({
        "has_cookie": c.cookie.is_some(),
        "cookie_hint": hint,
        "logged_in": *app.logged_in.lock().unwrap(),
        "auto_download": c.auto_download,
        "max_downloads": c.max_downloads,
        "sync_on_start": c.sync_on_start,
        "sync_interval_hours": c.sync_interval_hours,
        "translate": {
            "enabled": c.translate_enabled, "provider": c.translate_provider,
            "target_lang": c.translate_target, "deepl_key_set": c.deepl_key.is_some(), "langbly_key_set": c.langbly_key.is_some(),
            "local_quality": c.local_quality, "local_gpu": c.local_gpu
        },
        "adult_keywords": c.adult_keywords,
        "check_updates": c.check_updates,
        "onboarding_done": c.onboarding_done,
        "data_dir": app.paths.data.display().to_string(),
        "assets_dir": app.paths.assets.display().to_string(),
        "port": c.port,
    })
}

async fn settings(State(app): State<AppRef>) -> Json<Value> {
    Json(settings_json(&app))
}

/// A second launch asks the running instance to show its window.
async fn window_focus() -> Json<Value> {
    #[cfg(all(windows, feature = "window"))]
    let ok = crate::window::focus();
    #[cfg(not(all(windows, feature = "window")))]
    let ok = false;
    Json(json!({ "ok": ok }))
}

/// "Add item" -> Gumroad / Jinxxy / Payhip link: fetches metadata and image URLs to pre-fill the custom item wizard.
async fn fetch_custom(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let raw = b.get("url").and_then(Value::as_str).unwrap_or("");
    let fetched = crate::external::fetch(&app, raw).await.map_err(|e| {
        let msg = format!("{e:#}");
        let code = if msg.contains("has no item") {
            StatusCode::NOT_FOUND
        } else if msg.contains("not a supported link") || msg == "Cancelled." {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::BAD_GATEWAY
        };
        ApiError(code, msg)
    })?;
    if let Some(id) = &fetched.existing_id {
        return Ok(Json(existing_detail(&app, id)?));
    }
    Ok(Json(serde_json::to_value(fetched).unwrap()))
}

/// Downloads one remote preview image into a custom item's folder. Body: {url, index?}.
async fn fetch_custom_image(State(app): State<AppRef>, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    let url = b.get("url").and_then(Value::as_str).unwrap_or("");
    let index = b.get("index").and_then(Value::as_u64).unwrap_or(1) as u32;
    Ok(Json(crate::custom::download_image(&app, &id, url, index).await.map_err(bad_err)?))
}

/// "Add item" -> "Custom item": creates the folder and descriptor. Images and files follow via upload.
async fn create_custom(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let a = app.clone();
    let id = blocking(StatusCode::BAD_REQUEST, move || crate::custom::create(&a, &b)).await?.map_err(bad_err)?;
    app.emit("item", json!({ "id": "*" }));
    Ok(Json(query::detail(&app, &id)?))
}

/// Saves edited details of a custom item.
async fn update_custom(State(app): State<AppRef>, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    let (a, i) = (app.clone(), id.clone());
    blocking(StatusCode::BAD_REQUEST, move || {
        crate::custom::update(&a, &i, &b)?;
        let _ = crate::relations::recompute(&a.db(), &a.lang());
        anyhow::Ok(())
    })
    .await?
    .map_err(bad_err)?;
    crate::translate::spawn(&app);
    app.item_changed(&id);
    Ok(Json(query::detail(&app, &id)?))
}

/// Removes one image or file of a custom item (to the Recycle Bin). Body: {kind: "image"|"file", name}.
async fn remove_custom_file(State(app): State<AppRef>, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    let kind = b.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    let name = b.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let (a, i) = (app.clone(), id.clone());
    blocking(StatusCode::BAD_REQUEST, move || crate::custom::remove_file(&a, &i, &kind, &name)).await?.map_err(bad_err)?;
    app.item_changed(&id);
    Ok(Json(json!({ "ok": true })))
}

/// Streams one image or file into a custom item. Query: kind=image|file, name, index (images).
async fn upload_to_item(State(app): State<AppRef>, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>, body: axum::body::Body) -> ApiResult {
    let kind = q.get("kind").map(String::as_str).unwrap_or("file");
    let name = q.get("name").map(String::as_str).unwrap_or("");
    let index = q.get("index").and_then(|i| i.parse().ok());
    Ok(Json(crate::custom::upload(&app, &id, kind, name, index, body).await.map_err(bad_err)?))
}

/// Re-reads an item's folder (files, images, descriptor), then refreshes thumbnail and relations.
async fn rescan_item(State(app): State<AppRef>, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    require_item(&app.db(), &id)?;
    let a = app.clone();
    let i = id.clone();
    blocking(StatusCode::BAD_REQUEST, move || {
        let _ = crate::scan::scan_item(&a, &i);
        let _ = crate::thumbs::ensure(&a, &i);
        let _ = crate::relations::recompute(&a.db(), &a.lang());
    })
    .await?;
    crate::translate::spawn(&app);
    app.emit("item", json!({ "id": "*" }));
    Ok(Json(query::detail(&app, &id)?))
}

/// Translation status plus how much is still untranslated (Settings -> Translation).
async fn translate_info(State(app): State<AppRef>) -> ApiResult {
    let a = app.clone();
    let (missing, local) = blocking(StatusCode::BAD_REQUEST, move || -> anyhow::Result<_> {
        let missing = crate::translate::missing(&a)?;
        let local = crate::local::info(&a);
        Ok((missing, local))
    })
    .await??;
    let cfg = app.cfg();
    Ok(Json(json!({
        "enabled": cfg.translate_enabled,
        "provider": cfg.translate_provider,
        "status": app.translate.lock().unwrap().clone(),
        "missing": missing,
        "local": local,
    })))
}

/// "Re-translate names": queues all translated item and shop names for translation again and starts a run.
async fn translate_redo_names(State(app): State<AppRef>) -> ApiResult {
    require_translation(&app)?;
    let a = app.clone();
    let names = blocking(StatusCode::BAD_REQUEST, move || crate::translate::redo_names(&a)).await??;
    crate::translate::spawn(&app);
    Ok(Json(json!({ "ok": true, "names": names })))
}

/// "Re-translate descriptions": queues all translated descriptions for translation again and starts a run.
async fn translate_redo_descriptions(State(app): State<AppRef>) -> ApiResult {
    require_translation(&app)?;
    let a = app.clone();
    let descriptions = blocking(StatusCode::BAD_REQUEST, move || crate::translate::redo_descriptions(&a)).await??;
    crate::translate::spawn(&app);
    Ok(Json(json!({ "ok": true, "descriptions": descriptions })))
}

/// "Delete downloaded models": removes the local translation runtime and models. Refused during a run.
async fn translate_local_delete(State(app): State<AppRef>) -> ApiResult {
    if app.translating.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(bad("Wait until the translation run is finished."));
    }
    crate::local::delete_all(&app).await.map_err(|e| bad(&format!("Could not delete the models: {e:#}")))?;
    Ok(Json(json!({ "ok": true })))
}

/// "Translate now": starts a run (or makes the running one pick up everything new).
async fn translate_start(State(app): State<AppRef>) -> ApiResult {
    require_translation(&app)?;
    crate::translate::spawn(&app);
    Ok(Json(json!({ "ok": true })))
}

/// Opens the native folder picker on this machine (the server only listens on localhost) and
/// returns the chosen folder, or `null` when the user cancels.
async fn pick_folder(Json(b): Json<Value>) -> ApiResult {
    let title = b.get("title").and_then(Value::as_str).unwrap_or("Choose a folder").to_string();
    let start = b
        .get("start")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| !crate::config::is_unc_path(p));
    #[cfg(all(windows, feature = "window"))]
    {
        let picked = blocking(StatusCode::BAD_REQUEST, move || crate::window::pick_folder(&title, start.as_deref()))
            .await?
            .map_err(|e| ApiError(StatusCode::CONFLICT, e.into()))?;
        Ok(Json(json!({ "path": picked.map(|p| p.to_string_lossy().into_owned()) })))
    }
    #[cfg(not(all(windows, feature = "window")))]
    {
        let _ = (title, start);
        Err(ApiError(StatusCode::NOT_IMPLEMENTED, "The folder picker is only available on Windows.".into()))
    }
}

/// "Check for updates": checks GitHub Releases immediately, bypassing the cache.
async fn update_check(State(app): State<AppRef>) -> ApiResult {
    // Spawned so a dropped request can't leave the status stuck on "checking".
    let st = tokio::spawn(async move { crate::update::check(&app, true).await }).await.map_err(internal)?;
    Ok(Json(serde_json::to_value(st).map_err(internal)?))
}

/// Settings -> About -> Quit: ends the app (needed in browser mode, where there is no window to close).
async fn quit(State(app): State<AppRef>) -> Json<Value> {
    downloads::set_paused(&app, true);
    tokio::spawn(async move {
        // Give active downloads a brief moment to flush their BufWriters cleanly.
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        std::process::exit(0);
    });
    Json(json!({ "ok": true }))
}

async fn update_settings(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let valid_api_key = |v: &str| !v.is_empty() && v.len() <= 256 && v.is_ascii() && !v.chars().any(|c| c.is_control());
    for (key, service) in [("deepl_key", "DeepL"), ("langbly_key", "Langbly")] {
        if let Some(v) = b.get(key).and_then(Value::as_str).map(str::trim) {
            if !v.is_empty() && !valid_api_key(v) {
                return Err(bad(&format!("That {service} API key contains invalid characters.")));
            }
        }
    }
    let (lang_changed, translate_on, updates_on, status_changed) = {
        let mut c = app.config.write().unwrap();
        let old_lang = c.translate_target.clone();
        let old_enabled = c.translate_enabled;
        let old_provider = c.translate_provider.clone();
        let old_local = (c.local_quality.clone(), c.local_gpu);
        let old_updates = c.check_updates;
        let old_onboarding = c.onboarding_done;
        if let Some(v) = b.get("auto_download").cloned() {
            c.auto_download = serde_json::from_value::<AutoDownload>(v).map_err(|_| bad("invalid auto_download"))?;
        }
        if let Some(v) = b.get("max_downloads").and_then(Value::as_u64) {
            c.max_downloads = v.min(u32::MAX as u64) as u32;
        }
        if let Some(v) = b.get("sync_on_start").and_then(Value::as_bool) {
            c.sync_on_start = v;
        }
        if let Some(v) = b.get("sync_interval_hours").and_then(Value::as_u64) {
            c.sync_interval_hours = v.min(u32::MAX as u64) as u32;
        }
        if let Some(t) = b.get("translate") {
            if let Some(v) = t.get("enabled").and_then(Value::as_bool) {
                c.translate_enabled = v;
            }
            if let Some(v) = t.get("provider").and_then(Value::as_str) {
                c.translate_provider = v.to_string();
            }
            if let Some(v) = t.get("target_lang").and_then(Value::as_str) {
                c.translate_target = v.trim().to_string();
            }
            if let Some(v) = t.get("local_quality").and_then(Value::as_str) {
                c.local_quality = v.to_string();
            }
            if let Some(v) = t.get("local_gpu").and_then(Value::as_bool) {
                c.local_gpu = v;
            }
        }
        if let Some(v) = b.get("deepl_key").and_then(Value::as_str) {
            c.deepl_key = (!v.trim().is_empty()).then(|| v.trim().to_string());
        }
        if let Some(v) = b.get("langbly_key").and_then(Value::as_str) {
            c.langbly_key = (!v.trim().is_empty()).then(|| v.trim().to_string());
        }
        if let Some(a) = b.get("adult_keywords").and_then(Value::as_array) {
            c.adult_keywords = a
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().chars().take(80).collect::<String>())
                .filter(|s| !s.is_empty())
                .take(200)
                .collect();
        }
        if let Some(v) = b.get("check_updates").and_then(Value::as_bool) {
            c.check_updates = v;
        }
        if let Some(v) = b.get("onboarding_done").and_then(Value::as_bool) {
            c.onboarding_done = v;
        }
        c.clamp();
        // Also restart after a provider or key change: a run that stopped for a missing key resumes.
        let local_changed = old_local != (c.local_quality.clone(), c.local_gpu);
        let restart = !old_enabled || c.translate_target != old_lang || c.translate_provider != old_provider || local_changed
            || b.get("deepl_key").is_some() || b.get("langbly_key").is_some();
        let finished_onboarding = !old_onboarding && c.onboarding_done;
        let updates_on = c.check_updates && c.onboarding_done && (!old_updates || finished_onboarding);
        (c.translate_target != old_lang, c.translate_enabled && restart, updates_on, c.onboarding_done != old_onboarding)
    };
    if let Err(e) = app.save_config() {
        app.toast("error", format!("Settings could not be saved: {e:#}"));
    }
    if status_changed {
        app.mark_status();
    }
    if lang_changed {
        let app2 = app.clone();
        tokio::task::spawn_blocking(move || {
            let lang = app2.lang();
            let _ = crate::db::reindex_all_chunked(&app2, &lang);
            let _ = crate::relations::recompute(&app2.db(), &lang);
        })
        .await
        .ok();
    }
    if translate_on {
        crate::translate::spawn(&app);
    }
    if updates_on {
        let app2 = app.clone();
        tokio::spawn(async move {
            let _ = crate::update::check(&app2, false).await;
        });
    }
    app.downloads.wake();
    app.emit("item", json!({ "id": "*" }));
    Ok(Json(settings_json(&app)))
}

async fn login(State(app): State<AppRef>, Json(b): Json<Value>) -> ApiResult {
    let raw = b.get("cookie").and_then(Value::as_str).unwrap_or("");
    let Some(cookie) = normalize_cookie(raw) else {
        return Ok(Json(json!({ "ok": false, "logged_in": false, "error": "Paste the value of the _plaza_session_nktz7u cookie." })));
    };
    match app.booth.validate_cookie(&cookie).await {
        Ok(Some(c)) => {
            app.config.write().unwrap().cookie = Some(c.clone());
            app.booth.set_cookie(Some(c));
            let saved = app.save_config();
            *app.logged_in.lock().unwrap() = Some(true);
            downloads::resume_after_login(&app);
            app.mark_status();
            let _ = crate::db::kv_set(&app.db(), "login_at", &now().to_string());
            match saved {
                Ok(()) => app.toast("success", "Connected to BOOTH"),
                Err(e) => app.toast("warn", format!("Connected to BOOTH, but the login could not be saved and will be lost on restart: {e:#}")),
            }
            Ok(Json(json!({ "ok": true, "logged_in": true })))
        }
        Ok(None) => Ok(Json(json!({ "ok": false, "logged_in": false, "error": "BOOTH rejected this cookie. Copy a fresh _plaza_session_nktz7u value while logged in." }))),
        Err(e) => Ok(Json(json!({ "ok": false, "logged_in": false, "error": format!("Could not reach BOOTH: {e:#}") }))),
    }
}

async fn logout(State(app): State<AppRef>) -> ApiResult {
    app.config.write().unwrap().cookie = None;
    app.booth.set_cookie(None);
    if let Err(e) = app.save_config() {
        app.toast("error", format!("Logged out, but the settings file could not be updated: {e:#}"));
    }
    *app.logged_in.lock().unwrap() = None;
    app.mark_status();
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Paths};
    use crate::state::App;

    #[tokio::test]
    async fn add_unowned_booth_item_creates_empty_binary_folder() {
        let root = std::env::temp_dir().join(format!("bm_server_add_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let cfg = Config { translate_enabled: false, ..Default::default() };
        let app = App::new(paths, conn, cfg);

        let raw = r#"{
            "name": "Paid Unowned Outfit",
            "price": "1,500 JPY",
            "images": [],
            "variations": [
                { "id": 1, "name": "Standard", "price": 1500, "downloadable": null }
            ]
        }"#;
        let detail = add_booth_item_from_json(&app, 7654321, raw).await.unwrap();
        let dir = app.paths.item_dir("7654321");
        let bin = dir.join("Binary");
        assert!(dir.join("_BoothPage.json").is_file());
        assert!(bin.is_dir(), "expected empty Binary folder to be created");
        let dir_names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        assert_eq!(dir_names, vec!["Binary"]);
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 0);
        assert_eq!(detail["source"], "manual");
        assert_eq!(detail["queued"], 0);
        assert_eq!(detail["dl_state"], "no_files");
        assert_eq!(detail["local_files"].as_array().unwrap().len(), 0);
        let first_dl: Option<i64> = app.db().query_row("SELECT first_download_at FROM items WHERE id='7654321'", [], |r| r.get(0)).unwrap();
        assert!(first_dl.is_none());

        // Dropping a local extra file into that Binary folder is picked up on rescan.
        std::fs::write(bin.join("extra.unitypackage"), b"pkg").unwrap();
        crate::scan::scan(&app, Some("7654321")).unwrap();
        let updated = query::detail(&app, "7654321").unwrap();
        assert_eq!(updated["local_files"].as_array().unwrap().len(), 1);
        assert_eq!(updated["local_files"][0]["name"], "extra.unitypackage");

        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn retry_failed_requires_login() {
        let root = std::env::temp_dir().join(format!("bm_server_retry_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let app = App::new(paths, conn, Config::default());

        let err = downloads_action(State(app.clone()), Path("retry-failed".into())).await.unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn web_file_supports_etag_and_rejects_traversal() {
        assert_eq!(safe_web_rel("js/dom.js"), Some("js/dom.js"));
        assert_eq!(safe_web_rel("../Cargo.toml"), None);
        assert_eq!(safe_web_rel("js\\dom.js"), None);

        let mut h_gz = axum::http::HeaderMap::new();
        h_gz.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip, br"));
        assert!(accepts_gzip(&h_gz));
        let mut h_q0 = axum::http::HeaderMap::new();
        h_q0.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip;q=0, br"));
        assert!(!accepts_gzip(&h_q0));

        let resp = web_file("index.html", h_gz.clone()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let etag = resp.headers().get(header::ETAG).unwrap().to_str().unwrap().to_string();
        assert!(etag.starts_with('"') && etag.ends_with('"'));

        let mut h_cond = h_gz.clone();
        h_cond.insert(header::IF_NONE_MATCH, HeaderValue::from_str(&etag).unwrap());
        let resp304 = web_file("index.html", h_cond).await;
        assert_eq!(resp304.status(), StatusCode::NOT_MODIFIED);

        let js_resp = web_file("js/main.js", h_gz).await;
        assert_eq!(js_resp.status(), StatusCode::OK);
        assert_eq!(js_resp.headers().get(header::CONTENT_TYPE).unwrap(), "text/javascript; charset=utf-8");
        assert_eq!(js_resp.headers().get(header::CONTENT_ENCODING).unwrap(), "gzip");

        let bad = web_file("../Cargo.toml", axum::http::HeaderMap::new()).await;
        assert_eq!(bad.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn router_guards_host_csrf_media_and_thumbs() {
        let root = std::env::temp_dir().join(format!("bm_router_guard_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::new(root.clone()).unwrap();
        let item_dir = paths.item_dir("12345");
        std::fs::create_dir_all(&item_dir).unwrap();
        std::fs::write(item_dir.join("evil.html"), b"<script>alert(1)</script>").unwrap();
        std::fs::write(item_dir.join("preview.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let conn = crate::db::open(&paths.db).unwrap();
        let app = App::new(paths, conn, Config { translate_enabled: false, ..Default::default() });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, router(app)).await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://{addr}");

        // 1. DNS rebinding / invalid Host rejected
        let r = client.get(format!("{base}/api/status")).header("host", "evil.example:4170").send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        // 2. Cross-site Sec-Fetch-Site blocked on /api/*
        let r = client.get(format!("{base}/api/status")).header("sec-fetch-site", "cross-site").send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        // 3. Mutating request without X-BM blocked; valid GET returns security headers
        let r = client.post(format!("{base}/api/sync")).send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        let r = client.get(format!("{base}/api/status")).header("sec-fetch-site", "same-origin").send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        assert_eq!(r.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(r.headers().get("x-frame-options").unwrap(), "DENY");
        assert_eq!(r.headers().get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(r.headers().get("cross-origin-resource-policy").unwrap(), "same-origin");
        assert!(r.headers().get("content-security-policy").unwrap().to_str().unwrap().contains("script-src 'self'"));

        // 4. media_guard: raw traversal rejected (403), HTML forced to download + sandbox CSP, PNG served inline + sandbox CSP
        {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream
                .write_all(format!("GET /media/12345/%2e%2e/database/config.json HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut buf = Vec::new();
            stream.read_to_end(&mut buf).await.unwrap();
            let head = String::from_utf8_lossy(&buf);
            assert!(head.starts_with("HTTP/1.1 403"), "expected 403 for traversal, got: {head}");
        }

        let r = client.get(format!("{base}/media/12345/evil.html")).send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        assert_eq!(r.headers().get("content-type").unwrap(), "application/octet-stream");
        assert_eq!(r.headers().get("content-disposition").unwrap(), "attachment");
        assert!(r.headers().get("content-security-policy").unwrap().to_str().unwrap().starts_with("sandbox;"));

        let r = client.get(format!("{base}/media/12345/preview.png")).send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        assert!(r.headers().get("content-disposition").is_none());
        assert!(r.headers().get("content-security-policy").unwrap().to_str().unwrap().starts_with("sandbox;"));

        // 5. /thumbs/{file} rejects Windows reserved device names (e.g. NUL, CON)
        for bad_thumb in ["NUL.jpg?v=", "CON.jpg?v=1", "..jpg?v=1"] {
            let r = client.get(format!("{base}/thumbs/{bad_thumb}")).send().await.unwrap();
            assert_eq!(r.status(), reqwest::StatusCode::NOT_FOUND, "{bad_thumb} must be 404");
        }

        // 6. Embedded ES module served with ETag and honors If-None-Match -> 304
        let r = client.get(format!("{base}/js/main.js")).send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        let etag = r.headers().get("etag").unwrap().to_str().unwrap().to_string();
        let r304 = client.get(format!("{base}/js/main.js")).header("if-none-match", &etag).send().await.unwrap();
        assert_eq!(r304.status(), reqwest::StatusCode::NOT_MODIFIED);

        server_task.abort();
        let _ = std::fs::remove_dir_all(&root);
    }
}


