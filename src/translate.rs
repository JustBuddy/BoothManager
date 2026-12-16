//! Background translation of Japanese names, shop names and descriptions (Google free endpoint, Langbly, DeepL, or a
//! model on this PC, see `crate::local`).

use crate::db::now;
use crate::state::AppRef;
use anyhow::{anyhow, bail, Result};
use rusqlite::params;
use serde_json::Value;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn is_ja_char(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{309F}'
            | '\u{30A0}'..='\u{30FF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{FF66}'..='\u{FF9F}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2FA1F}'
    )
}

pub fn needs_translation(s: &str) -> bool {
    s.chars().any(is_ja_char)
}

/// Translates everything that is missing for the configured target language. Safe to call any time:
/// if a run is already busy, it starts over once more when done, so texts added meanwhile (sync,
/// import, items added by link) are not skipped.
pub fn spawn(app: &AppRef) {
    if !app.cfg().translate_enabled {
        return;
    }
    if app.translating.swap(true, Ordering::SeqCst) {
        app.translate_again.store(true, Ordering::SeqCst);
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        {
            let mut t = app.translate.lock().unwrap();
            t.running = true;
            t.last_error = None;
        }
        app.mark_status();
        let mut count = 0u64;
        let mut error = None;
        loop {
            app.translate_again.store(false, Ordering::SeqCst);
            match run(&app).await {
                Ok(n) => count += n,
                Err(e) => {
                    error = Some(format!("{e:#}"));
                    // Do not start over right away after an error (e.g. a quota): wait for the next trigger.
                    app.translate_again.store(false, Ordering::SeqCst);
                }
            }
            if error.is_some() || !app.translate_again.load(Ordering::SeqCst) || !app.cfg().translate_enabled {
                break;
            }
        }
        {
            let mut t = app.translate.lock().unwrap();
            t.running = false;
            t.phase.clear();
            t.waiting = None;
            t.last_finished = Some(now());
            t.last_count = count;
            t.last_error = error.clone();
        }
        match &error {
            Some(e) => app.toast("warn", format!("Translation stopped: {e}")),
            None if count > 0 => app.toast("success", format!("Translated {count} texts")),
            None => {}
        }
        // Free the model's memory; the next run loads it again in a few seconds.
        crate::local::stop(&app).await;
        app.translating.store(false, Ordering::SeqCst);
        app.mark_status();
        app.emit("item", serde_json::json!({ "id": "*" }));
        // A request that came in between the last check and the flag reset.
        if error.is_none() && app.translate_again.swap(false, Ordering::SeqCst) {
            spawn(&app);
        }
    });
}

/// Texts that still need a translation: (short names and shop names, long descriptions), each with an item id.
type Pending = (Vec<(String, String)>, Vec<(String, String)>);

/// kv key holding the time of the last "Re-translate names" (`what` = "names") or "Re-translate descriptions"
/// (`what` = "descriptions") for a language: those translations older than that count as missing again. Kept in the
/// database so a run cut short (app closed, quota) carries on the next time.
fn redo_key(what: &str, lang: &str) -> String {
    format!("retranslate_{what}:{lang}")
}

fn redo_before(db: &rusqlite::Connection, what: &str, lang: &str) -> i64 {
    crate::db::kv_get(db, &redo_key(what, lang)).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Queues every translated item and shop name in the target language for translation again (Settings ->
/// Translation -> Re-translate names). The current translations stay in place until the new ones replace them.
/// Returns how many names are queued.
pub fn redo_names(app: &AppRef) -> Result<usize> {
    let lang = app.lang();
    crate::db::kv_set(&app.db(), &redo_key("names", &lang), &now().to_string())?;
    Ok(pending(app, &lang)?.0.len())
}

/// Like `redo_names`, for descriptions (Settings -> Translation -> Re-translate descriptions). Descriptions are long,
/// so with a paid or quota-limited provider this is the expensive one; the UI shows `Missing::redo_descriptions_chars`
/// before asking. Returns how many descriptions are queued (untranslated ones included).
pub fn redo_descriptions(app: &AppRef) -> Result<usize> {
    let lang = app.lang();
    crate::db::kv_set(&app.db(), &redo_key("descriptions", &lang), &now().to_string())?;
    Ok(pending(app, &lang)?.1.len())
}

fn pending(app: &AppRef, lang: &str) -> Result<Pending> {
    let db = app.db();
    let names_before = redo_before(&db, "names", lang);
    let descs_before = redo_before(&db, "descriptions", lang);
    // Source text -> when it was translated.
    let have: std::collections::HashMap<String, i64> = {
        let mut st = db.prepare("SELECT src, COALESCE(at, 0) FROM translations WHERE lang=?")?;
        let v = st.query_map([lang], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
        v
    };
    let have_name = |s: &str| have.get(s).is_some_and(|&at| at >= names_before);
    let have_desc = |s: &str| have.get(s).is_some_and(|&at| at >= descs_before);
    let mut st = db.prepare("SELECT id, name, shop_name, description FROM items ORDER BY COALESCE(library_order, 1e9)")?;
    let rows: Vec<(String, String, Option<String>, Option<String>)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.filter_map(|r| r.ok()).collect();
    let mut short = Vec::new();
    let mut long = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (id, name, shop, desc) in rows {
        for s in [Some(name), shop].into_iter().flatten() {
            if needs_translation(&s) && seen.insert(s.clone()) && !have_name(&s) {
                short.push((s, id.clone()));
            }
        }
        if let Some(d) = desc {
            if needs_translation(&d) && seen.insert(d.clone()) && !have_desc(&d) {
                long.push((d, id.clone()));
            }
        }
    }
    Ok((short, long))
}

/// What is still to do, for Settings (`GET /api/translate` -> `missing`).
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Missing {
    /// Names without any translation yet.
    pub names: usize,
    /// Translated names queued by "Re-translate names".
    pub names_redo: usize,
    /// Descriptions without any translation yet.
    pub descriptions: usize,
    /// Translated descriptions queued by "Re-translate descriptions".
    pub descriptions_redo: usize,
    /// What "Re-translate descriptions" would send on top of `descriptions`: the already translated descriptions that
    /// are not queued yet, and their length in characters (what DeepL and Langbly bill or count against the quota).
    pub redo_descriptions_texts: usize,
    pub redo_descriptions_chars: usize,
}

pub fn missing(app: &AppRef) -> Result<Missing> {
    let lang = app.lang();
    let (s, l) = pending(app, &lang)?;
    let db = app.db();
    let mut st = db.prepare_cached("SELECT 1 FROM translations WHERE src=? AND lang=?")?;
    let names_redo = s.iter().filter(|(src, _)| st.exists(params![src, lang]).unwrap_or(false)).count();
    let descriptions_redo = l.iter().filter(|(src, _)| st.exists(params![src, lang]).unwrap_or(false)).count();
    // Translated descriptions that are not queued: the ones a re-translate would add.
    let queued: std::collections::HashSet<&str> = l.iter().map(|(src, _)| src.as_str()).collect();
    let mut st = db.prepare_cached(
        "SELECT DISTINCT i.description FROM items i JOIN translations t ON t.src = i.description AND t.lang = ?",
    )?;
    let (mut texts, mut chars) = (0, 0);
    for d in st.query_map([&lang], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()) {
        if needs_translation(&d) && !queued.contains(d.as_str()) {
            texts += 1;
            chars += d.chars().count();
        }
    }
    Ok(Missing {
        names: s.len() - names_redo,
        names_redo,
        descriptions: l.len() - descriptions_redo,
        descriptions_redo,
        redo_descriptions_texts: texts,
        redo_descriptions_chars: chars,
    })
}

fn progress(app: &AppRef, phase: &str, done: usize, total: usize, failed: u64) {
    {
        let mut t = app.translate.lock().unwrap();
        t.phase = phase.into();
        t.done = done as u64;
        t.total = total as u64;
        t.failed = failed;
    }
    app.mark_status();
}

/// One pass over everything missing. Returns how many texts were translated. Stops early (Ok) when
/// another run was requested, so the caller starts over with the new texts, names first.
async fn run(app: &AppRef) -> Result<u64> {
    let cfg = app.cfg();
    let lang = cfg.translate_target.clone();
    match cfg.translate_provider.as_str() {
        "langbly" if cfg.langbly_key.is_none() => bail!("Langbly is selected but no API key is set"),
        "deepl" if cfg.deepl_key.is_none() => bail!("DeepL is selected but no API key is set"),
        _ => {}
    }
    let (short, long) = {
        let app2 = app.clone();
        let lang2 = lang.clone();
        tokio::task::spawn_blocking(move || pending(&app2, &lang2)).await??
    };
    let total = short.len() + long.len();
    if total == 0 {
        return Ok(0);
    }
    if cfg.translate_provider == "local" {
        if let Err(e) = crate::local::prepare(app).await {
            // Turned off or switched provider during the download: not an error, the part file resumes later.
            if !crate::local::still_wanted(app) {
                return Ok(0);
            }
            return Err(e);
        }
    }
    let mut done = 0usize;
    let mut stored = 0u64;
    let mut failed = 0u64;
    progress(app, "names", 0, total, 0);

    // Short strings in batches of lines.
    for chunk in short.chunks(40) {
        if !app.cfg().translate_enabled || app.translate_again.load(Ordering::SeqCst) {
            return Ok(stored);
        }
        let texts: Vec<String> = chunk.iter().map(|(s, _)| s.replace('\n', " ")).collect();
        let out = translate_lines(app, &texts, &lang).await?;
        {
            let db = app.db();
            let tx = db.unchecked_transaction()?;
            let t_now = now();
            for ((src, _), t) in chunk.iter().zip(out) {
                if !t.trim().is_empty() {
                    tx.execute(
                        "INSERT OR REPLACE INTO translations(src, lang, text, provider, at) VALUES(?,?,?,?,?)",
                        params![src, lang, t.trim(), cfg.translate_provider, t_now],
                    )?;
                    stored += 1;
                }
            }
            tx.commit()?;
        }
        done += chunk.len();
        progress(app, "names", done, total, failed);
        app.emit("item", serde_json::json!({ "id": "*" }));
    }
    if !short.is_empty() {
        // Search and name-based relations use the translated names.
        let app2 = app.clone();
        let lang2 = lang.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let _ = crate::db::reindex_all_chunked(&app2, &lang2);
            let _ = crate::relations::recompute(&app2.db(), &lang2);
        })
        .await;
    }

    // Descriptions: batch multi-text requests for DeepL/Langbly (up to 10 descriptions / ~12k chars),
    // or one-by-one for Google's free endpoint.
    let mut in_a_row = 0;
    let mut desc_stored = 0u64;
    progress(app, "descriptions", done, total, failed);
    if matches!(cfg.translate_provider.as_str(), "deepl" | "langbly") {
        let mut idx = 0usize;
        while idx < long.len() {
            if !app.cfg().translate_enabled || app.translate_again.load(Ordering::SeqCst) {
                break;
            }
            // Group up to 10 descriptions whose total chunks stay within ~25 texts / 12k chars.
            let mut batch_items: Vec<(&str, &str, usize)> = Vec::new();
            let mut batch_chunks: Vec<String> = Vec::new();
            let mut batch_chars = 0usize;
            while idx < long.len() && batch_items.len() < 10 {
                let (src, id) = &long[idx];
                let pieces = split_text(src, 1500);
                let chars: usize = pieces.iter().map(|p| p.chars().count()).sum();
                if !batch_items.is_empty() && (batch_chunks.len() + pieces.len() > 25 || batch_chars + chars > 12_000) {
                    break;
                }
                batch_items.push((src.as_str(), id.as_str(), pieces.len()));
                batch_chunks.extend(pieces);
                batch_chars += chars;
                idx += 1;
            }
            let res = match cfg.translate_provider.as_str() {
                "deepl" => deepl(app, &batch_chunks, &lang).await,
                _ => langbly(app, &batch_chunks, &lang, Kind::Descriptions).await,
            };
            match res {
                Ok(out_chunks) => {
                    let mut pos = 0usize;
                    let mut changed_ids = Vec::new();
                    {
                        let db = app.db();
                        let tx = db.unchecked_transaction()?;
                        let t_now = now();
                        let mut st = tx.prepare(
                            "INSERT OR REPLACE INTO translations(src, lang, text, provider, at) VALUES(?,?,?,?,?)",
                        )?;
                        for (src, id, count) in &batch_items {
                            let mut combined = String::new();
                            for (orig, tr) in batch_chunks[pos..pos + count].iter().zip(&out_chunks[pos..pos + count]) {
                                combined.push_str(tr);
                                if !tr.ends_with('\n') && orig.ends_with('\n') {
                                    combined.push('\n');
                                }
                            }
                            pos += count;
                            if !combined.trim().is_empty() {
                                st.execute(params![src, lang, combined, cfg.translate_provider, t_now])?;
                                stored += 1;
                                desc_stored += 1;
                                changed_ids.push(*id);
                            } else {
                                failed += 1;
                            }
                        }
                        drop(st);
                        tx.commit()?;
                    }
                    in_a_row = 0;
                    for id in changed_ids {
                        app.item_changed(id);
                    }
                }
                Err(e) => {
                    eprintln!("translate batch descriptions: {e:#}");
                    failed += batch_items.len() as u64;
                    in_a_row += 1;
                    if in_a_row >= 3 {
                        return Err(e);
                    }
                }
            }
            done += batch_items.len();
            progress(app, "descriptions", done, total, failed);
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    } else {
        for (src, id) in &long {
            if !app.cfg().translate_enabled || app.translate_again.load(Ordering::SeqCst) {
                break;
            }
            match translate_text(app, src, &lang).await {
                Ok(out) if !out.trim().is_empty() => {
                    {
                        let db = app.db();
                        db.execute(
                            "INSERT OR REPLACE INTO translations(src, lang, text, provider, at) VALUES(?,?,?,?,?)",
                            params![src, lang, out, cfg.translate_provider, now()],
                        )?;
                    }
                    stored += 1;
                    desc_stored += 1;
                    in_a_row = 0;
                    app.item_changed(id);
                }
                Ok(_) => failed += 1,
                Err(e) => {
                    eprintln!("translate description of {id}: {e:#}");
                    failed += 1;
                    in_a_row += 1;
                    if in_a_row >= 3 {
                        return Err(e);
                    }
                }
            }
            done += 1;
            progress(app, "descriptions", done, total, failed);
        }
    }
    if desc_stored > 0 {
        let app2 = app.clone();
        let lang2 = lang.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let _ = crate::db::reindex_all_chunked(&app2, &lang2);
        })
        .await;
    }
    Ok(stored)
}

async fn translate_text(app: &AppRef, src: &str, lang: &str) -> Result<String> {
    let mut out = String::new();
    let max = if app.cfg().translate_provider == "local" { crate::local::CHUNK_CHARS } else { 1500 };
    for p in split_text(src, max) {
        let t = translate_one(app, &p, lang).await?;
        out.push_str(&t);
        if !t.ends_with('\n') && p.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

async fn sleep_or_stop(app: &AppRef, dur: Duration) -> bool {
    let deadline = std::time::Instant::now() + dur;
    while std::time::Instant::now() < deadline {
        if !app.cfg().translate_enabled || app.translate_again.load(Ordering::SeqCst) {
            return false;
        }
        let rem = deadline.saturating_duration_since(std::time::Instant::now());
        tokio::time::sleep(rem.min(Duration::from_millis(500))).await;
    }
    app.cfg().translate_enabled && !app.translate_again.load(Ordering::SeqCst)
}

/// An exhausted quota answers 429 without a `Retry-After`, and waiting for it would take 10 to 40 minutes
/// per run. So we stop after a few such answers (`attempt` counts the tries so far, from 0): the third for
/// Langbly, whose 429 is usually a spent monthly quota, and the fifth (about 75 s of backoff) for Google's
/// free endpoint, which also throttles briefly without a `Retry-After` during large first-time runs.
/// A 429 that says how long to wait is honoured as before, and DeepL signals its quota with 456 instead.
fn give_up_on_429(provider: &str, retry_after: Option<u64>, attempt: u32) -> bool {
    let limit = match provider {
        "DeepL" => return false,
        "Google Translate" => 4,
        _ => 2,
    };
    retry_after.is_none() && attempt >= limit
}

/// Waits out a rate limit (HTTP 429), honouring Retry-After, and shows the wait in the status.
async fn rate_limited(app: &AppRef, provider: &str, resp: &reqwest::Response, attempt: u32) -> Result<()> {
    let retry_after = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if give_up_on_429(provider, retry_after, attempt) {
        bail!("{provider}: quota exhausted or rate limited, try again later");
    }
    let secs = retry_after.unwrap_or(5u64 << attempt.min(5)).clamp(1, 300);
    app.translate.lock().unwrap().waiting = Some(format!("{provider} asks to slow down. Continuing in {secs} s."));
    app.mark_status();
    let keep = sleep_or_stop(app, Duration::from_secs(secs)).await;
    app.translate.lock().unwrap().waiting = None;
    app.mark_status();
    if !keep {
        bail!("translation interrupted");
    }
    Ok(())
}

fn split_text(s: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in s.split_inclusive('\n') {
        if cur.chars().count() + line.chars().count() > max && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if line.chars().count() > max {
            let chars: Vec<char> = line.chars().collect();
            for c in chars.chunks(max) {
                out.push(c.iter().collect());
            }
        } else {
            cur.push_str(line);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

async fn translate_lines(app: &AppRef, lines: &[String], lang: &str) -> Result<Vec<String>> {
    let cfg = app.cfg();
    match cfg.translate_provider.as_str() {
        "deepl" => return deepl(app, lines, lang).await,
        "langbly" => return langbly(app, lines, lang, Kind::Names).await,
        "local" => return crate::local::translate(app, lines, lang, true).await,
        _ => {}
    }
    let joined = lines.join("\n");
    let segs = google_segments(app, &joined, lang).await?;
    if let Some(out) = align_lines(&segs, lines) {
        return Ok(out);
    }
    // Google merged or split lines: one request per line. (Only counting lines is not enough: a merge and a
    // split in the same batch keep the count and shift translations onto the wrong names, permanently.)
    let mut v = Vec::new();
    for l in lines {
        v.push(google(app, l, lang).await?);
    }
    Ok(v)
}

async fn translate_one(app: &AppRef, text: &str, lang: &str) -> Result<String> {
    match app.cfg().translate_provider.as_str() {
        "deepl" => return Ok(deepl(app, &[text.to_string()], lang).await?.pop().unwrap_or_default()),
        "langbly" => {
            return Ok(langbly(app, &[text.to_string()], lang, Kind::Descriptions).await?.pop().unwrap_or_default())
        }
        "local" => return Ok(crate::local::translate(app, &[text.to_string()], lang, false).await?.pop().unwrap_or_default()),
        _ => {}
    }
    google(app, text, lang).await
}

/// Splits Google's sentence segments back into one translation per input line. Each segment carries its
/// source text, which says where the lines end. `None` unless the sources match the input line for line
/// and no segment spans two lines.
fn align_lines(segs: &[(String, String)], lines: &[String]) -> Option<Vec<String>> {
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    let mut out = vec![String::new(); lines.len()];
    let mut src_line = String::new();
    let mut i = 0;
    for (tr, src) in segs {
        let mut used = false;
        for piece in src.split_inclusive('\n') {
            let content = piece.trim_end_matches(['\n', '\r']);
            if !content.trim().is_empty() {
                if used || i >= lines.len() {
                    return None; // one translated sentence covers text from two lines
                }
                out[i].push_str(tr.trim_end_matches(['\n', '\r']));
                used = true;
            }
            src_line.push_str(content);
            if piece.ends_with('\n') {
                if i >= lines.len() || squash(&src_line) != squash(&lines[i]) {
                    return None;
                }
                src_line.clear();
                i += 1;
            }
        }
        if !used && !tr.trim().is_empty() {
            return None;
        }
    }
    // The last line has no trailing newline.
    if i + 1 == lines.len() && squash(&src_line) == squash(&lines[i]) {
        i += 1;
    }
    (i == lines.len()).then(|| out.into_iter().map(|s| s.trim().to_string()).collect())
}

async fn google(app: &AppRef, text: &str, lang: &str) -> Result<String> {
    Ok(google_segments(app, text, lang).await?.into_iter().map(|(tr, _)| tr).collect())
}

/// Google Translate's answer as (translation, source text) per sentence.
async fn google_segments(app: &AppRef, text: &str, lang: &str) -> Result<Vec<(String, String)>> {
    for attempt in 0..8u32 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let resp = app
            .booth
            .anon
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[("client", "gtx"), ("sl", "auto"), ("tl", lang), ("dt", "t")])
            .form(&[("q", text)])
            .send()
            .await;
        let resp = match resp {
            Ok(r) => r,
            Err(e) if attempt < 4 => {
                eprintln!("translate: {e}");
                tokio::time::sleep(Duration::from_secs(3 << attempt)).await;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if resp.status().as_u16() == 429 {
            rate_limited(app, "Google Translate", &resp, attempt).await?;
            continue;
        }
        if resp.status().is_server_error() {
            if !sleep_or_stop(app, Duration::from_secs(5 << attempt.min(4))).await {
                bail!("translation interrupted");
            }
            continue;
        }
        let v: Value = resp.error_for_status()?.json().await?;
        let mut out = Vec::new();
        for seg in v.get(0).and_then(Value::as_array).into_iter().flatten() {
            if let Some(s) = seg.get(0).and_then(Value::as_str) {
                let src = seg.get(1).and_then(Value::as_str).unwrap_or("");
                out.push((s.to_string(), src.to_string()));
            }
        }
        return Ok(out);
    }
    bail!("Google Translate keeps refusing requests (rate limited)")
}

/// What a batch sent to Langbly holds. Only names get the BOOTH context and glossary: tested on descriptions, both
/// made the model restructure long text (bilingual Korean/Japanese lines merged, once a whole description collapsed
/// into one line) for little gain, since descriptions mostly spell avatar names in Latin letters anyway.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Names,
    Descriptions,
}

/// Langbly is an LLM behind a Google v2 style API and takes a free-text `context` (max 500 chars). Tested wordings:
/// asking to "keep" names left Japanese in the output, and extending the rule to shop and product names romanized
/// descriptive shop names ("Yamababa no Musuko no Dōgu-ya") instead of translating them.
const LANGBLY_CONTEXT_NAMES: &str = "Item titles and shop names from BOOTH (booth.pm), a Japanese marketplace for VRChat \
avatars, avatar outfits, hair, textures, shaders, accessories and Unity assets. Titles often name the avatars an item \
fits; avatar names are names, not words, so romanize them instead of translating their meaning.";
/// Appended for English targets; without it the model sometimes left names in Japanese.
const LANGBLY_CONTEXT_EN: &str = " Translate everything else into natural English. Answer in English only.";

/// BOOTH terms the model gets wrong without help, sent to Langbly as a glossary for English targets. Mostly avatar names
/// that are also ordinary words (竜胆 came out as "Gentian", セレスティア as "Cecilia"), spelled as their creators do.
const LANGBLY_GLOSSARY_EN: &[(&str, &str)] = &[
    // Not "VRChat Assumed" or "VRChat Scenario". The whole phrase: a bare 想定→"for" came back as "VRChat for ...".
    ("VRChat想定", "for VRChat"),
    ("VRC想定", "for VRC"),
    ("メカクレ", "eye-covering bangs"),
    ("素体", "base body"),
    ("まめふれんず", "Mamefriends"),
    ("まるぼでぃ", "Marubody"),
    ("桔梗", "Kikyo"),
    ("萌", "Moe"),
    ("竜胆", "Rindo"),
    ("セレスティア", "Selestia"),
    ("ミルティナ", "Milltina"),
    ("クマリ", "Kumaly"),
    // Two different avatars: 舞夜 (Maya) and まよ (Mayo).
    ("舞夜", "Maya"),
    ("まよ", "Mayo"),
    ("愛莉", "Airi"),
    ("しなの", "Shinano"),
    ("マヌカ", "Manuka"),
    ("森羅", "Shinra"),
    ("ルルネ", "Rurune"),
    ("ラシューシャ", "Lasyusha"),
    ("まめひなた", "Mamehinata"),
    ("キプフェル", "Kipfel"),
    ("ミルフィ", "Milfy"),
    ("瑞希", "Mizuki"),
    ("ルミナ", "Lumina"),
    ("ルキフェル", "Lucifer"),
    ("ヴェール", "Velle"),
    ("神結くれは", "Kamusubi Kureha"),
];

/// The BOOTH glossary for English targets, also given to local models for names.
pub fn glossary_en() -> &'static [(&'static str, &'static str)] {
    LANGBLY_GLOSSARY_EN
}

fn is_english(lang: &str) -> bool {
    lang.to_ascii_lowercase().starts_with("en")
}

/// Splits a batch into requests: texts grouped by the glossary entries (indexes into `LANGBLY_GLOSSARY_EN`) they
/// contain, in order of first appearance. The model applies a request's glossary to every text in it, not just to the
/// texts that contain a term: with 舞夜→Maya in the request, "まよちゃん" came back as "Maya-chan". So a text only
/// travels with its own terms, and texts without any go without a glossary. Descriptions and non-English targets get
/// one group without terms.
fn langbly_groups(texts: &[String], lang: &str, kind: Kind) -> Vec<(Vec<usize>, Vec<usize>)> {
    let glossary = kind == Kind::Names && is_english(lang);
    let mut groups: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        let terms: Vec<usize> = if glossary {
            LANGBLY_GLOSSARY_EN.iter().enumerate().filter(|(_, (src, _))| t.contains(src)).map(|(g, _)| g).collect()
        } else {
            Vec::new()
        };
        match groups.iter_mut().find(|(g, _)| *g == terms) {
            Some((_, members)) => members.push(i),
            None => groups.push((terms, vec![i])),
        }
    }
    groups
}

/// The request body for one group: its texts and, for names, the BOOTH context and the group's glossary entries.
fn langbly_body(texts: &[&String], lang: &str, kind: Kind, terms: &[usize]) -> Value {
    let mut body = serde_json::json!({ "q": texts, "target": lang, "format": "text" });
    if kind == Kind::Names {
        let mut context = LANGBLY_CONTEXT_NAMES.to_string();
        if is_english(lang) {
            context.push_str(LANGBLY_CONTEXT_EN);
        }
        body["context"] = Value::String(context);
    }
    if !terms.is_empty() {
        let glossary = terms
            .iter()
            .map(|&g| serde_json::json!({ "source": LANGBLY_GLOSSARY_EN[g].0, "target": LANGBLY_GLOSSARY_EN[g].1 }))
            .collect();
        body["glossary"] = Value::Array(glossary);
    }
    body
}

/// Langbly (langbly.com): a Google Translate v2 compatible API with a free monthly quota. One request per glossary
/// group (see `langbly_groups`), answers put back in the order of `texts`.
async fn langbly(app: &AppRef, texts: &[String], lang: &str, kind: Kind) -> Result<Vec<String>> {
    let key = app.cfg().langbly_key.ok_or_else(|| anyhow!("Langbly is selected but no API key is set"))?;
    let mut out = vec![String::new(); texts.len()];
    for (terms, members) in langbly_groups(texts, lang, kind) {
        let group: Vec<&String> = members.iter().map(|&i| &texts[i]).collect();
        let body = langbly_body(&group, lang, kind, &terms);
        for (i, t) in members.into_iter().zip(langbly_request(app, &key, &body, group.len()).await?) {
            out[i] = t;
        }
    }
    Ok(out)
}

async fn langbly_request(app: &AppRef, key: &str, body: &Value, count: usize) -> Result<Vec<String>> {
    for attempt in 0..8u32 {
        let resp = match app
            .booth
            .anon
            .post("https://api.langbly.com/language/translate/v2")
            .header("Authorization", format!("Bearer {key}"))
            .header("X-API-Key", key)
            .json(body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) if attempt < 4 => {
                eprintln!("langbly: {e}");
                if !sleep_or_stop(app, Duration::from_secs(3 << attempt)).await {
                    bail!("translation interrupted");
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let st = resp.status();
        if st.as_u16() == 429 {
            rate_limited(app, "Langbly", &resp, attempt).await?;
            continue;
        }
        if st.is_server_error() {
            if !sleep_or_stop(app, Duration::from_secs(5 << attempt.min(4))).await {
                bail!("translation interrupted");
            }
            continue;
        }
        if st.as_u16() == 401 || st.as_u16() == 403 {
            bail!("Langbly rejected the API key");
        }
        if !st.is_success() {
            bail!("Langbly answered {st}");
        }
        let v: Value = resp.json().await?;
        let out: Vec<String> = v
            .pointer("/data/translations")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|t| unescape_html(t.get("translatedText").and_then(Value::as_str).unwrap_or(""))).collect())
            .unwrap_or_default();
        if out.len() != count {
            bail!("Langbly returned {} translations for {count} texts", out.len());
        }
        return Ok(out);
    }
    bail!("Langbly keeps refusing requests (rate limited)")
}

/// Google v2 style APIs HTML-escape their output unless format=text is honoured.
fn unescape_html(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&amp;", "&")
}

async fn deepl(app: &AppRef, texts: &[String], lang: &str) -> Result<Vec<String>> {
    let key = app.cfg().deepl_key.ok_or_else(|| anyhow!("DeepL is selected but no API key is set"))?;
    let host = if key.ends_with(":fx") { "api-free.deepl.com" } else { "api.deepl.com" };
    let target = match lang.to_ascii_lowercase().as_str() {
        "en" => "EN-US".to_string(),
        "pt" => "PT-BR".to_string(),
        "zh" | "zh-hans" => "ZH-HANS".to_string(),
        "zh-hant" => "ZH-HANT".to_string(),
        other => other.to_ascii_uppercase(),
    };
    let body = serde_json::json!({ "text": texts, "target_lang": target });
    for attempt in 0..8u32 {
        let resp = match app
            .booth
            .anon
            .post(format!("https://{host}/v2/translate"))
            .header("Authorization", format!("DeepL-Auth-Key {key}"))
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) if attempt < 4 => {
                eprintln!("deepl: {e}");
                if !sleep_or_stop(app, Duration::from_secs(3 << attempt)).await {
                    bail!("translation interrupted");
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let st = resp.status();
        if st.as_u16() == 429 {
            rate_limited(app, "DeepL", &resp, attempt).await?;
            continue;
        }
        if st.is_server_error() {
            if !sleep_or_stop(app, Duration::from_secs(5 << attempt.min(4))).await {
                bail!("translation interrupted");
            }
            continue;
        }
        if st.as_u16() == 456 {
            bail!("DeepL quota exceeded");
        }
        if !st.is_success() {
            bail!("DeepL answered {st}");
        }
        let v: Value = resp.json().await?;
        let out: Vec<String> = v
            .get("translations")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|t| t.get("text").and_then(Value::as_str).unwrap_or("").to_string()).collect())
            .unwrap_or_default();
        if out.len() != texts.len() {
            bail!("DeepL returned {} translations for {} texts", out.len(), texts.len());
        }
        return Ok(out);
    }
    bail!("DeepL keeps refusing requests (rate limited)")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }
    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn redo_names_queues_translated_names_but_not_descriptions() {
        let root = std::env::temp_dir().join(format!("bm_translate_redo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = crate::config::Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        {
            let db = app.db();
            db.execute_batch(
                "INSERT INTO items(id, booth_id, source, name, shop_name, description, added_at, in_library)
                   VALUES('1', 1, 'library', '竜胆用 改変セット', 'ぞうさん屋', '説明です。', 1, 1),
                         ('2', 2, 'library', '新しい衣装', NULL, NULL, 1, 1);
                 INSERT INTO translations(src, lang, text, provider, at) VALUES
                   ('竜胆用 改変セット', 'en', 'Gentian Customization Set', 'langbly', 100),
                   ('ぞうさん屋', 'en', 'Zou-san-ya', 'langbly', 100),
                   ('説明です。', 'en', 'A description.', 'langbly', 100);",
            )
            .unwrap();
        }
        let m = |names, names_redo| Missing {
            names,
            names_redo,
            redo_descriptions_texts: 1,
            redo_descriptions_chars: 5,
            ..Default::default()
        };
        // Only the untranslated name is missing.
        assert_eq!(missing(&app).unwrap(), m(1, 0));
        // Both translated names are queued again; the description is left alone.
        assert_eq!(redo_names(&app).unwrap(), 3);
        assert_eq!(missing(&app).unwrap(), m(1, 2));
        // A new translation of a queued name takes it off the list; the old one stayed in place until then.
        app.db()
            .execute("UPDATE translations SET text='Rindo Customization Set', at=? WHERE src='竜胆用 改変セット'", [now() + 1])
            .unwrap();
        assert_eq!(missing(&app).unwrap(), m(1, 1));
        // Per language: other targets are unaffected.
        assert_eq!(pending(&app, "de").unwrap().0.len(), 3);
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn redo_descriptions_queues_translated_descriptions_but_not_names() {
        let root = std::env::temp_dir().join(format!("bm_translate_redo_desc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = crate::config::Paths::new(root.clone()).unwrap();
        let conn = crate::db::open(&paths.db).unwrap();
        let app = crate::state::App::new(paths, conn, crate::config::Config::default());
        {
            let db = app.db();
            db.execute_batch(
                "INSERT INTO items(id, booth_id, source, name, shop_name, description, added_at, in_library)
                   VALUES('1', 1, 'library', '衣装', NULL, '説明です。', 1, 1),
                         ('2', 2, 'library', '髪型', NULL, '新しい説明', 1, 1),
                         ('3', 3, 'library', 'Hair', NULL, 'English only', 1, 1);
                 INSERT INTO translations(src, lang, text, provider, at) VALUES
                   ('衣装', 'en', 'Outfit', 'deepl', 100),
                   ('髪型', 'en', 'Hairstyle', 'deepl', 100),
                   ('説明です。', 'en', 'A description.', 'deepl', 100);",
            )
            .unwrap();
        }
        // One description is untranslated; a re-translate would add the other one (5 characters).
        let before = missing(&app).unwrap();
        assert_eq!(
            before,
            Missing { descriptions: 1, redo_descriptions_texts: 1, redo_descriptions_chars: 5, ..Default::default() }
        );
        // Both Japanese descriptions are queued (the English one never is); names are left alone.
        assert_eq!(redo_descriptions(&app).unwrap(), 2);
        assert_eq!(missing(&app).unwrap(), Missing { descriptions: 1, descriptions_redo: 1, ..Default::default() });
        // A new translation takes it off the list.
        app.db().execute("UPDATE translations SET at=? WHERE src='説明です。'", [now() + 1]).unwrap();
        assert_eq!(missing(&app).unwrap().descriptions_redo, 0);
        drop(app);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn langbly_body_carries_booth_context_and_only_matching_glossary() {
        // Langbly refuses context over 500 chars and glossaries over 200 entries.
        assert!(LANGBLY_CONTEXT_NAMES.chars().count() + LANGBLY_CONTEXT_EN.chars().count() <= 500);
        assert!(LANGBLY_GLOSSARY_EN.len() <= 200);

        let texts = lines(&[
            "まよちゃん専用ヘア",
            "道にまよう子猫",
            "オリジナル3Ｄモデル「舞夜」",
            "【まよ対応】ニット",
            "シンプルリング",
            "VRChat想定 【舞夜対応】",
        ]);
        let term = |src: &str| LANGBLY_GLOSSARY_EN.iter().position(|(s, _)| *s == src).unwrap();
        let groups = langbly_groups(&texts, "en", Kind::Names);
        // A text never shares a request with another text's terms; texts without terms go without a glossary.
        assert_eq!(
            groups,
            [
                (vec![term("まよ")], vec![0, 1, 3]),
                (vec![term("舞夜")], vec![2]),
                (vec![], vec![4]),
                (vec![term("VRChat想定"), term("舞夜")], vec![5]),
            ]
        );

        let group: Vec<&String> = groups[3].1.iter().map(|&i| &texts[i]).collect();
        let b = langbly_body(&group, "en", Kind::Names, &groups[3].0);
        assert_eq!(b["context"], format!("{LANGBLY_CONTEXT_NAMES}{LANGBLY_CONTEXT_EN}"));
        assert_eq!(b["format"], "text");
        assert_eq!(b["q"], serde_json::json!(["VRChat想定 【舞夜対応】"]));
        let g: Vec<(&str, &str)> = b["glossary"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["source"].as_str().unwrap(), e["target"].as_str().unwrap()))
            .collect();
        assert_eq!(g, [("VRChat想定", "for VRChat"), ("舞夜", "Maya")]);

        let plain: Vec<&String> = groups[2].1.iter().map(|&i| &texts[i]).collect();
        let n = langbly_body(&plain, "en-US", Kind::Names, &groups[2].0);
        assert_eq!(n["context"], format!("{LANGBLY_CONTEXT_NAMES}{LANGBLY_CONTEXT_EN}"));
        assert!(n.get("glossary").is_none(), "no matching terms, no glossary");
        // The glossary spells terms in English, so other targets get one request with only the context.
        let all = [(vec![], (0..texts.len()).collect::<Vec<_>>())];
        assert_eq!(langbly_groups(&texts, "de", Kind::Names), all);
        assert_eq!(langbly_body(&plain, "de", Kind::Names, &[])["context"], LANGBLY_CONTEXT_NAMES);
        // Descriptions go plain: one request, no context, no glossary.
        assert_eq!(langbly_groups(&texts, "en", Kind::Descriptions), all);
        let d = langbly_body(&group, "en", Kind::Descriptions, &[]);
        assert!(d.get("context").is_none() && d.get("glossary").is_none());
    }

    #[test]
    fn gives_up_on_repeated_429_without_retry_after() {
        // Langbly: a 429 without Retry-After is usually a spent quota, so three tries.
        assert!(!give_up_on_429("Langbly", None, 0));
        assert!(!give_up_on_429("Langbly", None, 1));
        assert!(give_up_on_429("Langbly", None, 2));
        // Google's free endpoint throttles briefly, so it gets five.
        for attempt in 0..4 {
            assert!(!give_up_on_429("Google Translate", None, attempt));
        }
        assert!(give_up_on_429("Google Translate", None, 4));
        for provider in ["Google Translate", "Langbly"] {
            // The server said how long to wait: keep waiting.
            assert!(!give_up_on_429(provider, Some(30), 5));
        }
        assert!(!give_up_on_429("DeepL", None, 7));
    }

    #[test]
    fn aligns_google_segments_to_lines() {
        // Shape of a real answer: line 1 split into two sentences, an empty line, no newline at the end.
        let s = segs(&[
            ("Original 3D model. ", "オリジナル3Dモデル。"),
            ("It's summer clothes!\n", "夏の服です！\n"),
            ("blue dress\n\n", "青いドレス\n\n"),
            ("red hat", "赤い帽子"),
        ]);
        let l = lines(&["オリジナル3Dモデル。夏の服です！", "青いドレス", "", "赤い帽子"]);
        assert_eq!(align_lines(&s, &l).unwrap(), ["Original 3D model. It's summer clothes!", "blue dress", "", "red hat"]);
    }

    #[test]
    fn refuses_shifted_batches() {
        let l = lines(&["A", "B", "C"]);
        // As many output lines as input lines, but A and B were merged into one sentence and C split:
        // the old line-count check stored the translation of C under B.
        let merged = segs(&[("ab\n", "A\nB\n"), ("c1\n", "C"), ("c2", "")]);
        assert!(align_lines(&merged, &l).is_none());
        // Sources that do not match the input.
        let wrong = segs(&[("a\n", "A\n"), ("x\n", "X\n"), ("c", "C")]);
        assert!(align_lines(&wrong, &l).is_none());
        // The last line is missing.
        let short = segs(&[("a\n", "A\n"), ("b\n", "B\n")]);
        assert!(align_lines(&short, &l).is_none());
        let ok = segs(&[("a\n", "A\n"), ("b\n", "B\n"), ("c", "C")]);
        assert_eq!(align_lines(&ok, &l).unwrap(), ["a", "b", "c"]);
    }
}
