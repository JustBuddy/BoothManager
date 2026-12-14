//! Custom items created in the app ("Add item" -> "Custom item"): a folder in `Assets/` with an
//! `item_descriptor.json` (the BoothDownloader-web format), images next to it and files in `Binary/`.

use crate::items::is_image;
use crate::state::AppRef;
use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::AsyncWriteExt;

static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(0);
const MAX_IMAGE_BYTES: usize = 30 * 1024 * 1024;

fn slugify(s: &str, max: usize) -> String {
    let mut slug = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.len() >= max {
            break;
        }
    }
    slug.trim_matches('-').to_string()
}

fn make_id_base(author: Option<&str>, name: &str) -> String {
    let creator = author.map(|a| slugify(a, 30)).filter(|s| !s.is_empty() && !crate::config::is_windows_reserved(s));
    let prefix = creator.as_deref().unwrap_or("custom");
    let asset = slugify(name, 40);
    if asset.is_empty() {
        format!("{prefix}.{}", crate::db::now())
    } else {
        format!("{prefix}.{asset}")
    }
}

/// Builds a folder id `<creator>.<asset>` (or `custom.<asset>` without a creator), unique in Assets.
/// Always contains a dot, so it can never be mistaken for a numeric Booth item id.
fn make_id(app: &AppRef, author: Option<&str>, name: &str) -> String {
    let base = make_id_base(author, name);
    let taken = |id: &str| app.paths.item_dir(id).exists() || app.db().query_row("SELECT 1 FROM items WHERE id=?", [id], |_| Ok(())).is_ok();
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|id| !taken(id)).unwrap()
}

fn text(b: &Value, k: &str, max: usize) -> Option<String> {
    b.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(max).collect())
}

/// The descriptor fields the wizard edits. `null` means "not set" (removed from the file).
fn fields(b: &Value) -> Result<serde_json::Map<String, Value>> {
    let name = text(b, "name", 300).context("The item needs a name.")?;
    let tags: Vec<String> = b
        .get("tags")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|t| t.as_str()).map(|t| t.trim().chars().take(100).collect::<String>()).filter(|t| !t.is_empty()).take(100).collect())
        .unwrap_or_default();
    let url = text(b, "url", 2000);
    if let Some(u) = &url {
        if !(u.starts_with("https://") || u.starts_with("http://")) {
            bail!("The link has to start with https:// or http://");
        }
    }
    let mut d = json!({
        "name": name,
        "author": text(b, "author", 200),
        "description": text(b, "description", 50_000),
        "tags": tags,
        "is_avatar": b.get("is_avatar").and_then(Value::as_bool).unwrap_or(false),
        "is_adult": b.get("is_adult").and_then(Value::as_bool).unwrap_or(false),
        "url": url,
        "price": text(b, "price", 40),
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    if b.get("shop_url").is_some() {
        let su = text(b, "shop_url", 2000);
        if let Some(u) = &su {
            if !(u.starts_with("https://") || u.starts_with("http://")) {
                bail!("The shop link has to start with https:// or http://");
            }
        }
        d.insert("shop_url".into(), match su { Some(s) => Value::String(s), None => Value::Null });
    }
    Ok(d)
}

/// Merges the wizard's fields into a descriptor. Empty optional fields are dropped, so the file stays
/// tidy for hand editing; fields the wizard doesn't know (related ids, wish count) are kept.
fn merge(into: &mut serde_json::Map<String, Value>, f: serde_json::Map<String, Value>) {
    for (k, v) in f {
        if v.is_null() {
            into.remove(&k);
        } else {
            into.insert(k, v);
        }
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&tmp, data)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Creates the folder and descriptor from the wizard's answers and returns the new item id.
pub fn create(app: &AppRef, b: &Value) -> Result<String> {
    let f = fields(b)?;
    let name = f.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let author = f.get("author").and_then(Value::as_str).map(str::to_string);
    let mut d = serde_json::Map::new();
    merge(&mut d, f);
    d.insert("related_booth_ids".into(), json!([]));
    let id = make_id(app, author.as_deref(), &name);
    let dir = app.paths.item_dir(&id);
    std::fs::create_dir_all(dir.join("Binary"))?;
    write_atomic(&dir.join("item_descriptor.json"), serde_json::to_string_pretty(&d)?.as_bytes())?;
    crate::scan::scan_item(app, &id)?;
    Ok(id)
}

fn custom_dir(app: &AppRef, id: &str) -> Result<PathBuf> {
    if !crate::config::valid_id(id) {
        bail!("Invalid item id.");
    }
    let source: Option<String> = app.db().query_row("SELECT source FROM items WHERE id=?", [id], |r| r.get(0)).ok();
    if source.as_deref() != Some("custom") {
        bail!("Only custom items can be edited.");
    }
    let dir = app.paths.item_dir(id);
    if !dir.starts_with(&app.paths.assets) || dir == app.paths.assets {
        bail!("Invalid item folder.");
    }
    Ok(dir)
}

/// Saves edited details into the item's descriptor (creating one if the folder had none).
pub fn update(app: &AppRef, id: &str, b: &Value) -> Result<()> {
    let dir = custom_dir(app, id)?;
    let path = dir.join("item_descriptor.json");
    let mut d: serde_json::Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    merge(&mut d, fields(b)?);
    std::fs::create_dir_all(&dir)?;
    write_atomic(&path, serde_json::to_string_pretty(&Value::Object(d))?.as_bytes())?;
    crate::scan::scan_item(app, id)
}

/// Moves one image (item folder) or file (`Binary/`, may be in a subfolder) of a custom item to the Recycle Bin.
pub fn remove_file(app: &AppRef, id: &str, kind: &str, name: &str) -> Result<()> {
    let dir = custom_dir(app, id)?;
    let base = match kind {
        "image" => {
            if name.contains(['/', '\\']) || !is_image(name) {
                bail!("Invalid image name.");
            }
            dir
        }
        "file" => dir.join("Binary"),
        _ => bail!("kind must be image or file"),
    };
    // Every path segment must be a plain name: nothing may point outside the item folder.
    let mut path = base.clone();
    for seg in name.split(['/', '\\']) {
        if safe_file_name(seg).as_deref() != Some(seg) {
            bail!("Invalid file name.");
        }
        path.push(seg);
    }
    if !path.is_file() {
        bail!("{name} is not there anymore.");
    }
    let (canon_base, canon_path) = (std::fs::canonicalize(&base)?, std::fs::canonicalize(&path)?);
    if !canon_path.starts_with(&canon_base) {
        bail!("Invalid file path.");
    }
    if !recycle(&canon_path)? {
        bail!("Cancelled.");
    }
    crate::scan::scan_item(app, id)
}

/// Strips anything that could leave the target folder or that Windows refuses in a file name.
pub fn safe_file_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." || cleaned.starts_with('.') {
        return None;
    }
    let stem = cleaned.split('.').next().unwrap_or("");
    let reserved = crate::config::is_windows_reserved(stem);
    Some(if reserved { format!("_{cleaned}") } else { cleaned })
}

/// Streams an uploaded image or file into a custom item's folder. Images are renamed `image<N>.<ext>`
/// so the wizard's order (the first one is the cover) survives the natural sort used for galleries.
pub async fn upload(app: &AppRef, id: &str, kind: &str, name: &str, index: Option<u32>, body: axum::body::Body) -> Result<Value> {
    let dir = custom_dir(app, id)?;
    let name = safe_file_name(name).context("That file name can't be used.")?;
    let is_img = kind == "image";
    let (dir, name) = match kind {
        "image" => {
            if !is_image(&name) {
                bail!("{name} is not a supported image (JPG, PNG, WebP or GIF).");
            }
            let ext = name.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
            (dir, format!("image{}.{ext}", index.unwrap_or(1)))
        }
        "file" => (dir.join("Binary"), name),
        _ => bail!("kind must be image or file"),
    };
    tokio::fs::create_dir_all(&dir).await?;
    let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!(".{name}.{}.{seq}.upload", std::process::id()));
    let res: Result<u64> = async {
        let mut f = tokio::fs::File::create(&part).await?;
        let mut w = tokio::io::BufWriter::with_capacity(256 * 1024, &mut f);
        let mut size = 0u64;
        let mut head = Vec::with_capacity(16);
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("upload interrupted")?;
            size += chunk.len() as u64;
            if is_img {
                if size > MAX_IMAGE_BYTES as u64 {
                    bail!("Image is larger than 30 MB.");
                }
                if head.len() < 16 {
                    let take = (16 - head.len()).min(chunk.len());
                    head.extend_from_slice(&chunk[..take]);
                }
            }
            w.write_all(&chunk).await?;
        }
        if is_img && detect_image_ext(&head, "").is_none() {
            bail!("{name} is not a supported image (JPG, PNG, WebP or GIF).");
        }
        w.flush().await?;
        Ok(size)
    }
    .await;
    let size = match res {
        Ok(s) => s,
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e);
        }
    };
    let target = {
        let (tmp, want) = (part.clone(), dir.join(&name));
        // Never replaces an existing file; a different one with this name gets "name (n)".
        match tokio::task::spawn_blocking(move || crate::fsx::place(&tmp, &want)).await? {
            Ok(t) => t,
            Err(e) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e.into());
            }
        }
    };
    Ok(json!({ "name": target.file_name().map(|n| n.to_string_lossy().into_owned()), "size": size }))
}

/// Sniffs a supported image format from its header bytes (or Content-Type as fallback).
pub(crate) fn detect_image_ext(bytes: &[u8], content_type: &str) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes.starts_with(b"\xFF\xD8\xFF") {
        return Some("jpg");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("gif");
    }
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match ct.as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

/// Downloads a remote image URL into a custom item's folder as `image<index>.<ext>`.
pub async fn download_image(app: &AppRef, id: &str, url: &str, index: u32) -> Result<Value> {
    let dir = custom_dir(app, id)?;
    let resp = app
        .booth
        .get_public(url.trim(), "image/png,image/jpeg,image/webp,image/gif,*/*;q=0.8", false)
        .await
        .context("Could not download image.")?;
    let st = resp.status();
    if !st.is_success() {
        bail!("Image host answered {st}.");
    }
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("Image download interrupted.")?;
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            bail!("Image is larger than 30 MB.");
        }
        bytes.extend_from_slice(&chunk);
    }
    let ext = detect_image_ext(&bytes, &ct).context("The downloaded file is not a supported image (JPG, PNG, WebP or GIF).")?;
    tokio::fs::create_dir_all(&dir).await?;
    let name = format!("image{index}.{ext}");
    let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!(".{name}.{}.{seq}.upload", std::process::id()));
    tokio::fs::write(&part, &bytes).await?;
    let target = {
        let (tmp, want) = (part.clone(), dir.join(&name));
        // Never replaces an existing file; a different one with this name gets "name (n)".
        match tokio::task::spawn_blocking(move || crate::fsx::place(&tmp, &want)).await? {
            Ok(t) => t,
            Err(e) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e.into());
            }
        }
    };
    Ok(json!({ "name": target.file_name().map(|n| n.to_string_lossy().into_owned()), "size": bytes.len() }))
}

/// Moves a file or folder to the Recycle Bin (Windows), so deleting an item can be undone. Returns Ok(false)
/// when the user cancelled (e.g. declined deleting permanently because the folder is too big for the bin).
#[cfg(windows)]
pub fn recycle(path: &Path) -> Result<bool> {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    use std::os::windows::ffi::OsStrExt;
    // SHFileOperationW needs a full non-verbatim path (it rejects `\\?\` paths).
    let abs = std::path::absolute(path)?;
    let full = crate::config::strip_verbatim_prefix(&abs)
        .context("Network/UNC paths cannot be moved to the Recycle Bin.")?;
    let mut from: Vec<u16> = full.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `from` outlives the call and is double NUL-terminated as the API requires.
    let rc = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted != 0 {
        return Ok(false);
    }
    if rc != 0 {
        bail!("Windows could not move the folder to the Recycle Bin (error {rc:#x}). Is a file in it still open?");
    }
    Ok(true)
}

#[cfg(not(windows))]
pub fn recycle(path: &Path) -> Result<bool> {
    if path.is_file() || path.is_symlink() {
        std::fs::remove_file(path)?;
    } else {
        std::fs::remove_dir_all(path)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{make_id_base, safe_file_name};

    #[test]
    fn custom_ids() {
        assert_eq!(make_id_base(Some("TohruTheDragon"), "Animator Toolkit"), "tohruthedragon.animator-toolkit");
        assert_eq!(make_id_base(Some("DX"), "CroShader"), "dx.croshader");
        assert_eq!(make_id_base(None, "Winter Coat"), "custom.winter-coat");
        assert_eq!(make_id_base(Some("日本語"), "Winter Coat"), "custom.winter-coat");
        assert_eq!(make_id_base(Some("CON"), "Hat"), "custom.hat");
        assert_eq!(make_id_base(Some("123"), "456"), "123.456");
        assert!("123.456".parse::<u64>().is_err());
    }

    #[test]
    fn file_names() {
        assert_eq!(safe_file_name("Hat.unitypackage").as_deref(), Some("Hat.unitypackage"));
        assert_eq!(safe_file_name("C:\\x\\..\\evil.zip").as_deref(), Some("evil.zip"));
        assert_eq!(safe_file_name("../../a.png").as_deref(), Some("a.png"));
        assert_eq!(safe_file_name("..").as_deref(), None);
        assert_eq!(safe_file_name(".hidden").as_deref(), None);
        assert_eq!(safe_file_name("con.txt").as_deref(), Some("_con.txt"));
        assert_eq!(safe_file_name("com1.zip").as_deref(), Some("_com1.zip"));
        assert_eq!(safe_file_name("comp.zip").as_deref(), Some("comp.zip"));
        assert_eq!(safe_file_name("lpta.png").as_deref(), Some("lpta.png"));
        assert_eq!(safe_file_name("a:b?.zip ").as_deref(), Some("a_b_.zip"));
    }
}
