//! One-time import of a BoothDownloader output folder (and BoothDownloader-web caches) into `Assets/`.

use crate::db::now;
use crate::state::AppRef;
use anyhow::{bail, Context, Result};
use regex::Regex;
use rusqlite::params;
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Move,
    Copy,
}

enum Entry {
    Dir(String, PathBuf),
    Zip(String, PathBuf),
}

/// Accepts the BoothDownloader folder or its `BoothDownloaderOut` subfolder.
fn resolve(path: &Path) -> Result<PathBuf> {
    if crate::config::is_unc_path(path) {
        bail!("Network/UNC paths are not supported for import.");
    }
    let p = path.to_path_buf();
    if !p.is_dir() {
        bail!("Folder not found: {}", p.display());
    }
    let sub = p.join("BoothDownloaderOut");
    Ok(if sub.is_dir() { sub } else { p })
}

/// Refuses BoothManager's own Assets folder and folders inside it: importing them would move items onto themselves.
fn not_assets(app: &AppRef, out: &Path) -> Result<()> {
    if let (Ok(o), Ok(a)) = (fs::canonicalize(out), fs::canonicalize(&app.paths.assets)) {
        if o.starts_with(&a) {
            bail!("That is BoothManager's own Assets folder (or inside it). Choose the BoothDownloader folder instead.");
        }
    }
    Ok(())
}

/// Resolves and validates the folder to import from. Every entry point (UI and command line) goes through this.
pub fn prepare(app: &AppRef, path: &str) -> Result<PathBuf> {
    let out = resolve(Path::new(path.trim().trim_matches('"')))?;
    not_assets(app, &out)?;
    Ok(out)
}

/// Refuses a transfer whose source and target overlap: moving a folder onto itself deletes every file in it.
fn overlapping(src: &Path, dst: &Path) -> bool {
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (s, d) = (canon(src), canon(dst));
    s.starts_with(&d) || d.starts_with(&s)
}

fn entries(out: &Path) -> Result<Vec<Entry>> {
    let zip_re = Regex::new(r"^(\d+)\.zip$").unwrap();
    let mut v = Vec::new();
    for e in fs::read_dir(out)?.flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        if name.starts_with('.') || name.starts_with('_') || !crate::config::valid_id(&name) {
            continue;
        }
        let ft = e.file_type()?;
        if ft.is_dir() {
            let p = e.path();
            // Item folders contain metadata, images or a Binary folder.
            let looks_like_item = name.chars().all(|c| c.is_ascii_digit())
                || p.join("item_descriptor.json").exists()
                || p.join("_BoothPage.json").exists()
                || p.join("Binary").is_dir();
            if looks_like_item {
                v.push(Entry::Dir(name, p));
            }
        } else if let Some(c) = zip_re.captures(&name) {
            v.push(Entry::Zip(c[1].to_string(), e.path()));
        }
    }
    Ok(v)
}

fn drive_of(p: &Path) -> Option<String> {
    let c = fs::canonicalize(p).ok()?;
    match c.components().next()? {
        Component::Prefix(pre) => Some(pre.as_os_str().to_string_lossy().to_ascii_lowercase()),
        _ => Some("/".into()),
    }
}

/// Describes what an import from `path` would do (shown before the user confirms).
pub fn inspect(app: &AppRef, path: &str) -> Value {
    let res = (|| -> Result<Value> {
        let out = prepare(app, path)?;
        let es = entries(&out)?;
        let folders = es.iter().filter(|e| matches!(e, Entry::Dir(..))).count();
        let zips = es.len() - folders;
        let root = out.parent().unwrap_or(&out);
        let existing = es
            .iter()
            .filter(|e| {
                let id = match e {
                    Entry::Dir(id, _) | Entry::Zip(id, _) => id,
                };
                app.paths.item_dir(id).exists()
            })
            .count();
        Ok(json!({
            "ok": true,
            "folder": out.display().to_string(),
            "folders": folders,
            "zips": zips,
            "existing": existing,
            "has_cache": out.join("_BoothDownloadCache.json").exists(),
            "has_web_data": root.join("web_data").is_dir(),
            "same_drive": drive_of(&out).is_some() && drive_of(&out) == drive_of(&app.paths.assets),
        }))
    })();
    res.unwrap_or_else(|e| json!({ "ok": false, "error": format!("{e:#}") }))
}

/// Starts the import in the background (shares the sync slot so both never run at once).
pub fn start(app: &AppRef, path: &str, mode: Mode) -> Result<bool> {
    let out = prepare(app, path)?;
    {
        let mut s = app.sync.lock().unwrap();
        if s.running {
            return Ok(false);
        }
        s.running = true;
        s.last_error = None;
    }
    app.sync_cancel.store(false, Ordering::Relaxed);
    app.set_phase("import", "Preparing import…", 0, 0);
    let app2 = app.clone();
    tokio::spawn(async move {
        let a = app2.clone();
        let res = tokio::task::spawn_blocking(move || run(&a, &out, mode)).await;
        let res = match res {
            Ok(r) => r,
            Err(e) => Err(anyhow::anyhow!("import crashed: {e}")),
        };
        {
            let mut s = app2.sync.lock().unwrap();
            s.running = false;
            s.phase = "idle".into();
            s.message.clear();
            s.done = 0;
            s.total = 0;
            if let Err(e) = &res {
                s.last_error = Some(format!("{e:#}"));
            }
        }
        match res {
            Ok(msg) => app2.toast("success", msg),
            Err(e) => app2.toast("error", format!("Import failed: {e:#}")),
        }
        app2.emit("item", json!({ "id": "*" }));
        app2.mark_status();
        // Imported names and descriptions are usually Japanese.
        crate::translate::spawn(&app2);
        crate::thumbs::generate_missing(app2.clone()).await;
    });
    Ok(true)
}

/// Synchronous import, also used by the `import` command line mode.
pub fn run(app: &AppRef, out: &Path, mode: Mode) -> Result<String> {
    let es = entries(out)?;
    let total = es.len() as u64;
    let verb = if mode == Mode::Move { "Moving" } else { "Copying" };
    app.set_phase("import", format!("{verb} {total} items into Assets…"), 0, total);
    let mut imported = Vec::new();
    let mut failed = 0;
    for (i, e) in es.iter().enumerate() {
        if app.cancelled() {
            bail!("cancelled after {} items", imported.len());
        }
        let (id, res) = match e {
            Entry::Dir(id, p) => (id, transfer_dir(p, &app.paths.item_dir(id), mode)),
            Entry::Zip(id, p) => (id, extract_zip(p, &app.paths.item_dir(id), mode)),
        };
        match res {
            Ok(()) => imported.push(id.clone()),
            Err(err) => {
                failed += 1;
                eprintln!("import {id}: {err:#}");
            }
        }
        app.set_progress(i as u64 + 1, total);
    }

    // BoothDownloader's cache knows which downloadable id produced which file.
    let imported_set: std::collections::HashSet<&str> = imported.iter().map(String::as_str).collect();
    let cache = read_json(&out.join("_BoothDownloadCache.json"));
    let dl_re = Regex::new(r"downloadables/(\d+)").unwrap();
    if let Some(items) = cache.as_ref().and_then(|c| c.get("Items")).and_then(Value::as_object) {
        let db = app.db();
        let tx = db.unchecked_transaction()?;
        let t = now();
        for (id, v) in items {
            if !crate::config::valid_id(id) || !imported_set.contains(id.as_str()) {
                continue;
            }
            let mut seen = Vec::new();
            if let Some(files) = v.get("DownloadableFiles").and_then(Value::as_object) {
                for (pos, (url, f)) in files.iter().enumerate() {
                    let (Some(c), Some(f)) = (dl_re.captures(url), f.as_str().and_then(crate::custom::safe_file_name)) else { continue };
                    let Ok(dl) = c[1].parse::<i64>() else { continue };
                    seen.push(dl);
                    tx.execute(
                        "INSERT INTO downloadables(id, item_id, label, filename, first_seen, position) VALUES(?,?,?,?,?,?)
                         ON CONFLICT(id) DO UPDATE SET filename=COALESCE(downloadables.filename, excluded.filename)",
                        params![dl, id, f, f, t, pos as i64],
                    )?;
                }
            }
            if let Some(list) = v.get("Downloadables").and_then(Value::as_array) {
                for (pos, url) in list.iter().filter_map(Value::as_str).enumerate() {
                    if let Some(c) = dl_re.captures(url) {
                        let Ok(dl) = c[1].parse::<i64>() else { continue };
                        if !seen.contains(&dl) {
                            tx.execute(
                                "INSERT OR IGNORE INTO downloadables(id, item_id, first_seen, position) VALUES(?,?,?,?)",
                                params![dl, id, t, pos as i64],
                            )?;
                        }
                    }
                }
            }
        }
        tx.commit()?;
    }

    app.set_phase("scan", "Indexing imported items…", 0, imported.len() as u64);
    for (i, id) in imported.iter().enumerate() {
        if let Err(e) = crate::scan::scan_item_no_reindex(app, id) {
            eprintln!("scan {id}: {e:#}");
        }
        if i % 10 == 0 {
            app.set_progress(i as u64, imported.len() as u64);
        }
    }

    // BoothDownloader-web caches next to the output folder: English translations and aliases.
    let mut extras = Vec::new();
    if let Some(root) = out.parent() {
        let web = root.join("web_data");
        let n = import_web_data(app, &web).unwrap_or(0);
        if n > 0 {
            extras.push(format!("{n} translations/aliases"));
        }
    }
    {
        let lang = app.lang();
        let db = app.db();
        crate::db::reindex_all(&db, &lang)?;
        crate::relations::recompute(&db, &lang)?;
    }
    let mut msg = format!("Imported {} item{}", imported.len(), if imported.len() == 1 { "" } else { "s" });
    if !extras.is_empty() {
        msg.push_str(&format!(" and {}", extras.join(", ")));
    }
    if failed > 0 {
        msg.push_str(&format!(" ({failed} failed, see the console window)"));
    }
    Ok(msg)
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

fn import_web_data(app: &AppRef, web: &Path) -> Result<usize> {
    if !web.is_dir() {
        return Ok(0);
    }
    let bad = |s: &str| s.contains("Error 500") || s.contains("That's an error") || s.trim().is_empty();
    // Read JSON files before taking the DB lock.
    let tr_cache = read_json(&web.join("cache").join("translation_cache.json"));
    let desc_cache = read_json(&web.join("cache").join("descriptions_cache.json"));
    let alias_cache = read_json(&web.join("alias.json"));

    let db = app.db();
    let tx = db.unchecked_transaction()?;
    let t = now();
    let mut n = 0;
    if let Some(Value::Object(m)) = tr_cache {
        let mut st = tx.prepare("INSERT OR IGNORE INTO translations(src, lang, text, provider, at) VALUES(?, 'en', ?, 'import', ?)")?;
        for (src, v) in m {
            if let Some(en) = v.as_str().filter(|s| !bad(s)) {
                n += st.execute(params![src, en, t])?;
            }
        }
    }
    if let Some(Value::Object(m)) = desc_cache {
        let mut sel = tx.prepare("SELECT description FROM items WHERE id=?")?;
        let mut ins = tx.prepare("INSERT OR IGNORE INTO translations(src, lang, text, provider, at) VALUES(?, 'en', ?, 'import', ?)")?;
        for (id, v) in m {
            let Some(en) = v.as_str().filter(|s| !bad(s)) else { continue };
            let desc: Option<String> = sel.query_row([&id], |r| r.get(0)).ok().flatten();
            if let Some(d) = desc {
                n += ins.execute(params![d, en, t])?;
            }
        }
    }
    if let Some(Value::Object(m)) = alias_cache {
        for (id, v) in m {
            let mut list: Vec<String> = match v {
                Value::String(s) => vec![s],
                Value::Array(a) => a.into_iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                _ => continue,
            };
            let cur: Option<String> = tx.query_row("SELECT aliases FROM items WHERE id=?", [&id], |r| r.get(0)).ok();
            let Some(cur) = cur else { continue };
            let mut have: Vec<String> = serde_json::from_str(&cur).unwrap_or_default();
            list.retain(|a| !have.contains(a));
            if list.is_empty() {
                continue;
            }
            n += list.len();
            have.extend(list);
            tx.execute("UPDATE items SET aliases=? WHERE id=?", params![serde_json::to_string(&have)?, id])?;
        }
    }
    tx.commit()?;
    Ok(n)
}

/// Moves (rename when possible) or copies an item folder, merging into an existing one without overwriting.
fn transfer_dir(src: &Path, dst: &Path, mode: Mode) -> Result<()> {
    if overlapping(src, dst) {
        bail!("{} and {} overlap; refusing to import a folder onto itself", src.display(), dst.display());
    }
    if mode == Mode::Move && !dst.exists() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(src, dst).is_ok() {
            return Ok(());
        }
    }
    copy_tree(src, dst, mode == Mode::Move).with_context(|| format!("{} -> {}", src.display(), dst.display()))?;
    if mode == Mode::Move {
        remove_empty_dirs(src);
    }
    Ok(())
}

fn import_tmp_path(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(format!(".{}.bm-import.tmp", std::process::id()));
    PathBuf::from(os)
}

fn safe_zip_rel_path(rel: &Path) -> bool {
    let mut any = false;
    for comp in rel.components() {
        let Component::Normal(os) = comp else { return false };
        let Some(s) = os.to_str() else { return false };
        if s.is_empty()
            || s == "."
            || s == ".."
            || s.ends_with(['.', ' '])
            || s.chars().any(|c| c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return false;
        }
        let stem = s.split('.').next().unwrap_or("");
        if crate::config::is_windows_reserved(stem) {
            return false;
        }
        any = true;
    }
    any
}

fn copy_tree(src: &Path, dst: &Path, remove_src: bool) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let ft = e.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        let from = e.path();
        let to = dst.join(e.file_name());
        if ft.is_dir() {
            copy_tree(&from, &to, remove_src)?;
        } else if ft.is_file() {
            let src_len = e.metadata()?.len();
            let dst_len = fs::metadata(&to).ok().map(|m| m.len());
            let same = dst_len == Some(src_len);
            if dst_len.is_none() {
                let tmp = import_tmp_path(&to);
                let res = fs::copy(&from, &tmp).and_then(|_| fs::rename(&tmp, &to));
                if let Err(err) = res {
                    let _ = fs::remove_file(&tmp);
                    return Err(err);
                }
            }
            if remove_src && (same || fs::metadata(&to)?.len() == src_len) {
                fs::remove_file(&from)?;
            }
        }
    }
    Ok(())
}

fn remove_empty_dirs(p: &Path) {
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                remove_empty_dirs(&e.path());
            }
        }
    }
    let _ = fs::remove_dir(p); // only succeeds when empty
}

fn extract_zip(zip_path: &Path, dst: &Path, mode: Mode) -> Result<()> {
    const MAX_ENTRIES: usize = 5_000;
    const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024 * 1024; // 20 GiB
    let f = fs::File::open(zip_path)?;
    let mut z = zip::ZipArchive::new(io::BufReader::new(f))?;
    if z.len() > MAX_ENTRIES {
        bail!("Archive has too many entries ({})", z.len());
    }
    fs::create_dir_all(dst)?;
    let mut created_dirs: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    created_dirs.insert(dst.to_path_buf());
    let mut total_bytes = 0u64;
    for i in 0..z.len() {
        let entry = z.by_index(i)?;
        // Skip symlinks stored in zip archives.
        if entry.unix_mode().is_some_and(|m| (m & 0o170000) == 0o120000) {
            continue;
        }
        let Some(rel) = entry.enclosed_name() else { continue };
        if !safe_zip_rel_path(&rel) {
            continue;
        }
        let target = dst.join(rel);
        if entry.is_dir() {
            if created_dirs.insert(target.clone()) {
                fs::create_dir_all(&target)?;
            }
            continue;
        }
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            if created_dirs.insert(parent.to_path_buf()) {
                fs::create_dir_all(parent)?;
            }
        }
        let remaining = MAX_TOTAL_BYTES.saturating_sub(total_bytes);
        if remaining == 0 {
            bail!("Archive exceeds maximum extracted size.");
        }
        let tmp = import_tmp_path(&target);
        let copied = {
            let out = fs::File::create(&tmp)?;
            let mut writer = io::BufWriter::with_capacity(256 * 1024, out);
            let mut limited = io::Read::take(entry, remaining.saturating_add(1));
            let n = io::copy(&mut limited, &mut writer)?;
            io::Write::flush(&mut writer)?;
            Ok::<u64, io::Error>(n)
        };
        match copied {
            Ok(n) if n <= remaining => {
                total_bytes += n;
                fs::rename(&tmp, &target)?;
            }
            Ok(_) => {
                let _ = fs::remove_file(&tmp);
                bail!("Archive exceeds maximum extracted size.");
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
    }
    if mode == Mode::Move {
        fs::remove_file(zip_path)?;
    }
    Ok(())
}

pub fn parse_mode(s: &str) -> Mode {
    if s.eq_ignore_ascii_case("copy") { Mode::Copy } else { Mode::Move }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_moving_a_folder_onto_itself() {
        let root = std::env::temp_dir().join(format!("bm-import-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let item = root.join("Assets").join("123");
        fs::create_dir_all(item.join("Binary")).unwrap();
        fs::write(item.join("Binary").join("Model.zip"), b"data").unwrap();

        // `import <root>/Assets` used to reach here with src == dst and delete every file.
        assert!(transfer_dir(&item, &item, Mode::Move).is_err());
        assert!(transfer_dir(&root.join("Assets"), &item, Mode::Move).is_err());
        assert!(transfer_dir(&item.join("Binary"), &item, Mode::Copy).is_err());
        assert_eq!(fs::read(item.join("Binary").join("Model.zip")).unwrap(), b"data");

        // A real import still works.
        let src = root.join("BoothDownloaderOut").join("456");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"x").unwrap();
        let dst = root.join("Assets").join("456");
        transfer_dir(&src, &dst, Mode::Move).unwrap();
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"x");

        let _ = fs::remove_dir_all(&root);
    }
}
