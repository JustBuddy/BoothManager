//! Square JPEG thumbnails (`database/thumbs/<id>.jpg`) and an accent colour per item.

use crate::state::AppRef;
use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView};
use rusqlite::{params, OptionalExtension};
use std::path::PathBuf;

const SIZE: u32 = 400;

pub fn thumb_path(app: &AppRef, id: &str) -> PathBuf {
    app.paths.thumbs.join(format!("{}.jpg", safe(id)))
}

pub fn stamp_path(app: &AppRef, id: &str) -> PathBuf {
    app.paths.thumbs.join(format!("{}.v", safe(id)))
}

/// Deletes an item's thumbnail and its version stamp.
pub fn remove(app: &AppRef, id: &str) {
    let _ = std::fs::remove_file(thumb_path(app, id));
    let _ = std::fs::remove_file(app.paths.thumbs.join(format!("{}.v", safe(id))));
}

fn safe(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Returns the thumbnail file, generating it if needed. `Ok(None)` when the item has no local image.
pub fn ensure(app: &AppRef, id: &str) -> Result<Option<PathBuf>> {
    let row: Option<(Option<String>, i64, Option<String>)> = app
        .db()
        .query_row("SELECT thumb_src, thumb_v, accent FROM items WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((Some(src), v, accent)) = row else { return Ok(None) };
    let out = thumb_path(app, id);
    let stamp = app.paths.thumbs.join(format!("{}.v", safe(id)));
    let current = std::fs::read_to_string(&stamp).ok().and_then(|s| s.trim().parse::<i64>().ok()) == Some(v);
    if out.exists() && current && accent.is_some() {
        return Ok(Some(out));
    }
    let src_path = app.paths.item_dir(id).join(&src);
    let img = image::open(&src_path).map_err(|e| anyhow!("{}: {e}", src_path.display()))?;
    let thumb = square(&img).to_rgb8();
    let accent = accent_color(&thumb);
    let tmp = out.with_extension("jpg.tmp");
    {
        let f = std::fs::File::create(&tmp)?;
        let mut w = std::io::BufWriter::new(f);
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 85);
        thumb.write_with_encoder(enc)?;
    }
    std::fs::rename(&tmp, &out)?;
    std::fs::write(&stamp, v.to_string())?;
    app.db().execute("UPDATE items SET accent=? WHERE id=?", params![accent, id])?;
    Ok(Some(out))
}

fn square(img: &DynamicImage) -> DynamicImage {
    let (w, h) = img.dimensions();
    let s = w.min(h);
    let cropped = img.crop_imm((w - s) / 2, (h - s) / 2, s, s);
    if s > SIZE {
        cropped.resize_exact(SIZE, SIZE, FilterType::CatmullRom)
    } else {
        cropped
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

/// Generates missing thumbnails in the background (a few at a time).
pub async fn generate_missing(app: AppRef) {
    let ids: Vec<String> = {
        let db = app.db();
        let mut st = match db.prepare("SELECT id FROM items WHERE thumb_src IS NOT NULL AND accent IS NULL") {
            Ok(s) => s,
            Err(_) => return,
        };
        let v = st.query_map([], |r| r.get(0)).map(|m| m.filter_map(|r| r.ok()).collect()).unwrap_or_default();
        v
    };
    if ids.is_empty() {
        return;
    }
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
    let mut set = tokio::task::JoinSet::new();
    for id in ids {
        let app2 = app.clone();
        set.spawn_blocking(move || {
            if let Err(e) = ensure(&app2, &id) {
                eprintln!("thumbnail {id}: {e}");
            }
        });
        while set.len() >= workers {
            set.join_next().await;
        }
    }
    while set.join_next().await.is_some() {}
    app.emit("item", serde_json::json!({ "id": "*" }));
}
