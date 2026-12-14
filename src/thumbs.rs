//! Square JPEG thumbnails (`database/thumbs/<id>.jpg`) and an accent colour per item.

use crate::state::AppRef;
use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView};
use rusqlite::{params, OptionalExtension};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

const SIZE: u32 = 400;
const MINI_SIZE: u32 = 128;
const VIEW_MAX: u32 = 1600;
/// Only downscale carousel view images larger than this (keeps normal images & PNG transparency untouched).
pub const VIEW_THRESHOLD_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// 128×128 square JPEG for the carousel thumbnail strip and blurred backdrop.
    Mini,
    /// Up to 1600px JPEG for huge (>2 MB) static images in the main carousel viewport.
    View,
}

pub fn thumb_path(app: &AppRef, id: &str) -> PathBuf {
    app.paths.thumbs.join(format!("{}.jpg", safe(id)))
}

pub fn stamp_path(app: &AppRef, id: &str) -> PathBuf {
    app.paths.thumbs.join(format!("{}.v", safe(id)))
}

/// Marks that the item's cover image (at thumbnail version `v`) can't be decoded, so it isn't decoded again
/// on every request and every startup. A new cover or a changed file bumps `thumb_v` and clears it.
fn bad_path(app: &AppRef, id: &str) -> PathBuf {
    app.paths.thumbs.join(format!("{}.bad", safe(id)))
}

fn known_bad(app: &AppRef, id: &str, v: i64) -> bool {
    std::fs::read_to_string(bad_path(app, id)).ok().and_then(|s| s.trim().parse::<i64>().ok()) == Some(v)
}

/// Remembers a decode failure. Read errors (locked file, network drive) are not remembered: they may pass.
fn note_failure(app: &AppRef, id: &str, v: i64, e: &anyhow::Error) {
    if e.downcast_ref::<Undecodable>().is_some() {
        let _ = std::fs::write(bad_path(app, id), v.to_string());
    }
}

/// The file was read but is not a usable image (corrupt, unsupported, or over the size limits).
#[derive(Debug)]
struct Undecodable(String);

impl std::fmt::Display for Undecodable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Undecodable {}

/// Deletes an item's thumbnail, its version stamp, and any cached mini/view variants.
pub fn remove(app: &AppRef, id: &str) {
    // Variants are `<id>__img_…`; matching only that keeps id `a` from deleting the cache of id `a__b`.
    let prefix = format!("{}__img_", safe(id));
    let _ = std::fs::remove_file(thumb_path(app, id));
    let _ = std::fs::remove_file(app.paths.thumbs.join(format!("{}.v", safe(id))));
    let _ = std::fs::remove_file(bad_path(app, id));
    if let Ok(rd) = std::fs::read_dir(&app.paths.thumbs) {
        for e in rd.flatten() {
            if e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn fnv1a(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for &b in *p {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn variant_cache_path(app: &AppRef, id: &str, file: &str, variant: Variant, len: u64, mtime: u64) -> PathBuf {
    let tag = match variant {
        Variant::Mini => "m",
        Variant::View => "v",
    };
    let h = fnv1a(&[file.as_bytes(), &len.to_le_bytes(), &mtime.to_le_bytes()]);
    app.paths.thumbs.join(format!("{}__img_{tag}_{h:016x}.jpg", safe(id)))
}

fn composite_rgba_on_dark(rgba: &image::RgbaImage) -> image::RgbImage {
    let (w, h) = rgba.dimensions();
    let mut out = image::RgbImage::new(w, h);
    let src = rgba.as_raw();
    let dst = out.as_mut();
    for (p, o) in src.as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<3>().0.iter_mut()) {
        let a = p[3];
        if a == 255 {
            o[0] = p[0];
            o[1] = p[1];
            o[2] = p[2];
        } else if a == 0 {
            o[0] = 0x0b;
            o[1] = 0x0b;
            o[2] = 0x0d;
        } else {
            let af = a as u32;
            let inv = 255 - af;
            let div255 = |v: u32| -> u8 { ((v + 128 + ((v + 128) >> 8)) >> 8) as u8 };
            o[0] = div255(p[0] as u32 * af + 0x0b * inv);
            o[1] = div255(p[1] as u32 * af + 0x0b * inv);
            o[2] = div255(p[2] as u32 * af + 0x0d * inv);
        }
    }
    out
}

fn to_rgb_on_dark(img: DynamicImage) -> image::RgbImage {
    if let DynamicImage::ImageRgb8(rgb) = img {
        return rgb;
    }
    let rgba = img.into_rgba8();
    composite_rgba_on_dark(&rgba)
}

fn open_image_bounded(path: &std::path::Path) -> Result<DynamicImage> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| anyhow!("{}: {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| anyhow!("{}: {e}", path.display()))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|e| match e {
        image::ImageError::IoError(io) => anyhow!("{}: {io}", path.display()),
        e => Undecodable(format!("{}: {e}", path.display())).into(),
    })
}

fn rename_with_retry(tmp: &std::path::Path, out: &std::path::Path) -> std::io::Result<()> {
    let mut last_err = None;
    for i in 0..5 {
        match std::fs::rename(tmp, out) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if i < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
        }
    }
    Err(last_err.unwrap())
}

/// Generates a cached `Mini` (128×128 square) or `View` (<=1600px contain) JPEG for a local item image.
pub fn ensure_variant(src_path: &std::path::Path, out: &std::path::Path, variant: Variant) -> Result<PathBuf> {
    if out.exists() {
        return Ok(out.to_path_buf());
    }
    let img = open_image_bounded(src_path)?;
    let (rgb, quality) = match variant {
        Variant::Mini => (square_rgb(&img, MINI_SIZE), 82),
        Variant::View => {
            let (w, h) = img.dimensions();
            let r = if w > VIEW_MAX || h > VIEW_MAX {
                img.resize(VIEW_MAX, VIEW_MAX, FilterType::Triangle)
            } else {
                img
            };
            (to_rgb_on_dark(r), 88)
        }
    };
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = out.with_extension(format!("jpg.{}.{seq}.tmp", std::process::id()));
    let write_res: Result<()> = (|| {
        let f = std::fs::File::create(&tmp)?;
        let mut w = std::io::BufWriter::new(f);
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, quality);
        rgb.write_with_encoder(enc)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = rename_with_retry(&tmp, out) {
        let _ = std::fs::remove_file(&tmp);
        if !out.exists() {
            return Err(e.into());
        }
    }
    Ok(out.to_path_buf())
}

/// File-name form of an item id, distinct for every id. Plain ASCII ids (all Booth ids) are used as they are;
/// any other id gets a hash suffix, since `衣装セット` and `衣装パック` would otherwise both become `_____`
/// and share (and delete) one thumbnail. `~` never occurs in a plain id, so the two forms cannot collide.
fn safe(id: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_';
    if id.chars().all(plain) {
        return id.to_string();
    }
    let cleaned: String = id.chars().map(|c| if plain(c) { c } else { '_' }).take(40).collect();
    format!("{cleaned}~{:016x}", fnv1a(&[id.as_bytes()]))
}

/// Returns the thumbnail file, generating it if needed. `Ok(None)` when the item has no local image.
pub fn ensure(app: &AppRef, id: &str) -> Result<Option<PathBuf>> {
    let row: Option<(Option<String>, i64, Option<String>)> = app
        .db()
        .query_row("SELECT thumb_src, thumb_v, accent FROM items WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((Some(src), v, accent)) = row else { return Ok(None) };
    if accent.is_none() && known_bad(app, id, v) {
        return Ok(None);
    }
    let out = thumb_path(app, id);
    let stamp = app.paths.thumbs.join(format!("{}.v", safe(id)));
    let current = std::fs::read_to_string(&stamp).ok().and_then(|s| s.trim().parse::<i64>().ok()) == Some(v);
    if out.exists() && current && accent.is_some() {
        return Ok(Some(out));
    }
    let src_path = app.paths.item_dir(id).join(&src);
    let accent = build_thumb_file(&src_path, &out, &stamp, v).inspect_err(|e| note_failure(app, id, v, e))?;
    app.db().execute("UPDATE items SET accent=? WHERE id=?", params![accent, id])?;
    Ok(Some(out))
}

fn build_thumb_file(src_path: &std::path::Path, out: &std::path::Path, stamp: &std::path::Path, v: i64) -> Result<String> {
    let img = open_image_bounded(src_path)?;
    let thumb = square_rgb(&img, SIZE);
    let accent = accent_color(&thumb);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = out.with_extension(format!("jpg.{}.{seq}.tmp", std::process::id()));
    let write_res: Result<()> = (|| {
        let f = std::fs::File::create(&tmp)?;
        let mut w = std::io::BufWriter::new(f);
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 85);
        thumb.write_with_encoder(enc)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = rename_with_retry(&tmp, out) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    std::fs::write(stamp, v.to_string())?;
    Ok(accent)
}

fn square_rgb(img: &DynamicImage, target: u32) -> image::RgbImage {
    let (w, h) = img.dimensions();
    let s = w.min(h);
    let (x, y) = ((w - s) / 2, (h - s) / 2);
    if let DynamicImage::ImageRgb8(rgb) = img {
        let view = rgb.view(x, y, s, s);
        if s > target {
            return image::imageops::resize(&*view, target, target, FilterType::Triangle);
        }
        return view.to_image();
    }
    let view = img.view(x, y, s, s);
    if s > target {
        let resized = image::imageops::resize(&*view, target, target, FilterType::Triangle);
        composite_rgba_on_dark(&resized)
    } else {
        let cropped = view.to_image();
        composite_rgba_on_dark(&cropped)
    }
}

/// Most "vivid" common colour: buckets of a 64×64 downscale, scored by count × saturation × value.
fn accent_color(img: &image::RgbImage) -> String {
    let small = image::imageops::resize(img, 64, 64, FilterType::Triangle);
    let mut buckets: std::collections::HashMap<(u8, u8, u8), (u32, [u64; 3])> = Default::default();
    for p in small.pixels() {
        let [r, g, b] = p.0;
        let key = (r >> 5, g >> 5, b >> 5);
        let e = buckets.entry(key).or_insert((0, [0; 3]));
        e.0 += 1;
        e.1[0] += r as u64;
        e.1[1] += g as u64;
        e.1[2] += b as u64;
    }
    let mut best = (f64::MIN, (253u8, 218u8, 13u8));
    for (count, sum) in buckets.values() {
        let c = *count as u64;
        let (r, g, b) = ((sum[0] / c) as f64 / 255.0, (sum[1] / c) as f64 / 255.0, (sum[2] / c) as f64 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let s = if max > 0.0 { (max - min) / max } else { 0.0 };
        let v = max;
        let mut score = (*count as f64).sqrt() * s * v;
        if v < 0.25 {
            score *= 0.1;
        }
        if s < 0.15 {
            score *= 0.1;
        }
        if score > best.0 {
            best = (score, ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
        }
    }
    let (r, g, b) = best.1;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Generates missing thumbnails in the background (a few at a time) and batches accent DB updates.
pub async fn generate_missing(app: AppRef) {
    let todo: Vec<(String, String, i64)> = {
        let db = app.db();
        let mut st = match db.prepare("SELECT id, thumb_src, thumb_v FROM items WHERE thumb_src IS NOT NULL AND accent IS NULL") {
            Ok(s) => s,
            Err(_) => return,
        };
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map(|m| m.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        v
    };
    let todo: Vec<_> = todo.into_iter().filter(|(id, _, v)| !known_bad(&app, id, *v)).collect();
    if todo.is_empty() {
        return;
    }
    // Each decode may allocate up to 128 MB (an 8K cover), so at most 4 run at once.
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 4);
    let mut set = tokio::task::JoinSet::new();
    let mut updates: Vec<(String, String)> = Vec::with_capacity(todo.len());
    for (id, src, v) in todo {
        let app2 = app.clone();
        set.spawn_blocking(move || {
            let out = thumb_path(&app2, &id);
            let stamp = stamp_path(&app2, &id);
            let src_path = app2.paths.item_dir(&id).join(&src);
            match build_thumb_file(&src_path, &out, &stamp, v) {
                Ok(accent) => Some((id, accent)),
                Err(e) => {
                    eprintln!("thumbnail {id}: {e}");
                    note_failure(&app2, &id, v, &e);
                    None
                }
            }
        });
        while set.len() >= workers {
            if let Some(Ok(Some(u))) = set.join_next().await {
                updates.push(u);
            }
        }
    }
    while let Some(res) = set.join_next().await {
        if let Ok(Some(u)) = res {
            updates.push(u);
        }
    }
    if !updates.is_empty() {
        let app2 = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let db = app2.db();
            if let Ok(tx) = db.unchecked_transaction() {
                if let Ok(mut st) = tx.prepare("UPDATE items SET accent=?1 WHERE id=?2") {
                    for (id, accent) in updates {
                        let _ = st.execute(params![accent, id]);
                    }
                }
                let _ = tx.commit();
            };
        })
        .await;
    }
    app.emit("item", serde_json::json!({ "id": "*" }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_names_are_distinct() {
        // Plain ids keep their existing file names, so current thumbnails stay valid.
        assert_eq!(safe("5541093"), "5541093");
        assert_eq!(safe("creator.winter-coat"), "creator.winter-coat");
        // Ids that only differ in non-ASCII characters used to share `____`.
        let (a, b) = (safe("衣装セット"), safe("衣装パック"));
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || "._-~".contains(c)), "{a}");
        assert_ne!(safe("a b"), safe("a_b"));
    }

    #[test]
    fn generates_mini_and_view_variants() {
        let dir = std::env::temp_dir().join(format!("bm_thumbs_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tall.png");
        let img = image::RgbaImage::from_pixel(2000, 3000, image::Rgba([255, 255, 255, 0]));
        img.save(&src).unwrap();

        let mini = dir.join("mini.jpg");
        ensure_variant(&src, &mini, Variant::Mini).unwrap();
        let m = image::open(&mini).unwrap();
        assert_eq!(m.dimensions(), (MINI_SIZE, MINI_SIZE));
        let px = m.to_rgb8().get_pixel(0, 0).0;
        assert!(px[0] < 25 && px[1] < 25 && px[2] < 25, "transparent pixels should composite onto dark bg, got {px:?}");

        let view = dir.join("view.jpg");
        ensure_variant(&src, &view, Variant::View).unwrap();
        let v = image::open(&view).unwrap();
        assert_eq!(v.dimensions().1, VIEW_MAX);
        assert!(v.dimensions().0 < v.dimensions().1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
