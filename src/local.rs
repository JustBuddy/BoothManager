//! The "local" translation provider: small translation models that run on this PC. On first use the app downloads a
//! pinned llama.cpp build (its `llama-server.exe`) and the GGUF model of the chosen quality tier into
//! `Paths::local_translation`, verified by SHA-256 and resumable. A translation run starts the server on a free
//! localhost port behind a random API key, talks to its OpenAI style chat endpoint, and stops it when the run ends so
//! the model does not hold gigabytes of RAM while idle.

use crate::state::AppRef;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// One quality tier: a pinned GGUF file on Hugging Face. All tiers are Tencent Hy-MT3 (Apache-2.0), a translation
/// model for 102 languages. Picked in a bake-off on BOOTH names and descriptions (December 2026) over Gemma 4 E2B and
/// Qwen3.5 4B, which left Japanese in their output and dropped lines of bilingual descriptions, and LFM2-350M-ENJP-MT,
/// which looped on descriptions. On a CPU it took about 0.4 s (1.8B) and 1.3 s (7B) per name, and 12 s and 36 s per
/// 1000 characters of description; a few times faster on any graphics card.
#[derive(Debug)]
pub struct Tier {
    pub id: &'static str,
    pub label: &'static str,
    /// One line for Settings.
    pub note: &'static str,
    pub repo: &'static str,
    /// The repo commit the file is pinned to, so it cannot change under the hash.
    pub commit: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

pub const TIERS: &[Tier] = &[
    Tier {
        id: "fast",
        label: "Fast",
        note: "Hy-MT3 1.8B, compressed. Good names and readable descriptions.",
        repo: "tencent/Hy-MT3-1.8B-GGUF",
        commit: "02969629feae5b30a9c084179517a5de188f8862",
        file: "Hy-MT3-1.8B-Q4_K_M.gguf",
        sha256: "bae6e591103654ff43ef0de7d1492f6e6df1f955505f6bb2cc52e86fc399a942",
        size: 1_348_432_160,
    },
    Tier {
        id: "balanced",
        label: "Balanced",
        note: "Hy-MT3 1.8B at full precision. A little more accurate than Fast, a little slower.",
        repo: "tencent/Hy-MT3-1.8B-GGUF",
        commit: "02969629feae5b30a9c084179517a5de188f8862",
        file: "Hy-MT3-1.8B-Q8_0.gguf",
        sha256: "03e246991a57d31fe01ac203331e032eabd327ffd0098e570411b811f6119af8",
        size: 1_908_528_448,
    },
    Tier {
        id: "best",
        label: "Best",
        note: "Hy-MT3 7B. The most natural translations, about three times slower. Needs about 10 GB of free memory; \
               best with a graphics card.",
        repo: "tencent/Hy-MT3-7B-GGUF",
        commit: "4447cb3fa166b0a9b7219fe942a7fa979ac46423",
        file: "Hy-MT3-7B-Q4_K_M.gguf",
        sha256: "e08a5098918c6615e1a84fbe714637237bfdc832e17761bdde4bb65878eb17c9",
        size: 5_145_531_232,
    },
];

pub const DEFAULT_TIER: &str = "balanced";

pub fn tier(id: &str) -> Option<&'static Tier> {
    TIERS.iter().find(|t| t.id == id)
}

/// The pinned llama.cpp release. The Vulkan build runs on any PC: it carries every CPU variant (the best one for this
/// processor is picked at start) and uses AMD, Intel and NVIDIA graphics cards through Vulkan when there is one.
const RUNTIME_TAG: &str = "b13375";
const RUNTIME_URL: &str =
    "https://github.com/ggml-org/llama.cpp/releases/download/b13375/llama-b13375-bin-win-vulkan-x64.zip";
const RUNTIME_SHA256: &str = "6648b367b02b075b0a36b7b2f7033d8489ab95e6390803920d8b93c8cda4952f";
const RUNTIME_SIZE: u64 = 30_733_061;

/// Context size of the server. Descriptions go in pieces of `CHUNK_CHARS`, so prompt plus answer stays well inside.
const CONTEXT: u32 = 8192;
/// Description pieces for local models: shorter than for the cloud providers, small models drift and repeat on long
/// inputs.
pub const CHUNK_CHARS: usize = 800;

/// The running server, if any (`App::local`).
#[derive(Default)]
pub struct Local {
    server: tokio::sync::Mutex<Option<Server>>,
}

struct Server {
    child: tokio::process::Child,
    port: u16,
    key: String,
    /// What it was started with, to restart after a tier or GPU setting change.
    model: PathBuf,
    gpu: bool,
}

fn runtime_dir(app: &AppRef) -> PathBuf {
    app.paths.local_translation.join(format!("llama-{RUNTIME_TAG}"))
}

fn model_path(app: &AppRef, t: &Tier) -> PathBuf {
    app.paths.local_translation.join("models").join(t.file)
}

fn hf_url(t: &Tier) -> String {
    format!("https://huggingface.co/{}/resolve/{}/{}", t.repo, t.commit, t.file)
}

/// For Settings: the tiers with their download state, and how much the folder holds.
pub fn info(app: &AppRef) -> Value {
    let tiers: Vec<Value> = TIERS
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "label": t.label, "note": t.note, "size": t.size,
                "downloaded": model_path(app, t).is_file(),
            })
        })
        .collect();
    json!({
        "tiers": tiers,
        "runtime_size": RUNTIME_SIZE,
        "runtime_downloaded": runtime_dir(app).join("llama-server.exe").is_file(),
        "disk_bytes": dir_size(&app.paths.local_translation),
    })
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(ft) if ft.is_dir() => dir_size(&e.path()),
            Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
            Err(_) => 0,
        })
        .sum()
}

/// Stops the server and deletes the runtime and all models (Settings -> "Delete downloaded models").
pub async fn delete_all(app: &AppRef) -> Result<()> {
    stop(app).await;
    let dir = app.paths.local_translation.clone();
    if !dir.exists() {
        return Ok(());
    }
    let lock = try_lock_dir(&dir)?.ok_or_else(|| anyhow!("another BoothManager window is downloading a model"))?;
    let res = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        // Everything but the lock file, which stays open (and so in place) until the end.
        for e in std::fs::read_dir(&dir)?.flatten() {
            if e.file_name() == LOCK_FILE {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                std::fs::remove_dir_all(&p)?;
            } else {
                std::fs::remove_file(&p)?;
            }
        }
        drop(lock);
        let _ = std::fs::remove_file(dir.join(LOCK_FILE));
        let _ = std::fs::remove_dir(&dir);
        Ok(())
    })
    .await?;
    match res {
        // Libraries on network drives share the folder: another window's model may be loaded right now.
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
            bail!("another BoothManager window is using the model; try again when its translation run is done")
        }
        r => Ok(r?),
    }
}

/// Lock file in `Paths::local_translation`: libraries on network drives share that folder, so BoothManager windows
/// of different libraries take turns downloading and unpacking into it.
const LOCK_FILE: &str = ".lock";
const ERROR_SHARING_VIOLATION: i32 = 32;

/// Holds the folder's lock while alive: the lock file opened without sharing, which Windows releases when the
/// handle closes, crashes included, so a lock can never be left behind.
struct DirLock(#[allow(dead_code)] std::fs::File);

/// The lock, or None while another process holds it.
fn try_lock_dir(dir: &Path) -> Result<Option<DirLock>> {
    std::fs::create_dir_all(dir)?;
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    match o.open(dir.join(LOCK_FILE)) {
        Ok(f) => Ok(Some(DirLock(f))),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Waits for the lock, showing why in the translation status. Gives up when the run is no longer wanted.
async fn lock_dir(app: &AppRef) -> Result<DirLock> {
    let mut waiting = false;
    loop {
        if let Some(l) = try_lock_dir(&app.paths.local_translation)? {
            if waiting {
                set_waiting(app, None);
            }
            return Ok(l);
        }
        if !still_wanted(app) {
            bail!("stopped");
        }
        if !waiting {
            waiting = true;
            set_waiting(app, Some("Waiting for another BoothManager window to finish downloading".into()));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Gets everything ready for a run: downloads what is missing (progress in the translation status) and starts the
/// server, or keeps the running one if it still matches the settings.
pub async fn prepare(app: &AppRef) -> Result<()> {
    let cfg = app.cfg();
    let t = tier(&cfg.local_quality).unwrap_or(&TIERS[0]);
    let model = model_path(app, t);
    let exe = runtime_dir(app).join("llama-server.exe");
    if !exe.is_file() || !model.is_file() {
        // Checked again under the lock: another window may have finished the download meanwhile.
        let _lock = lock_dir(app).await?;
        ensure_runtime(app).await?;
        if !model.is_file() {
            download(app, &hf_url(t), &model, t.sha256, t.size, &format!("{} translation model", t.label)).await?;
        }
    }
    let mut guard = app.local.server.lock().await;
    if let Some(s) = guard.as_mut() {
        let alive = matches!(s.child.try_wait(), Ok(None));
        if alive && s.model == model && s.gpu == cfg.local_gpu {
            return Ok(());
        }
    }
    if let Some(mut s) = guard.take() {
        let _ = s.child.kill().await;
    }
    set_waiting(app, Some("Loading the translation model".into()));
    let started = match start(app, &exe, &model, cfg.local_gpu).await {
        Err(e) if cfg.local_gpu && !e.is::<crate::translate::Interrupted>() => {
            // No usable Vulkan driver, or the card ran out of memory: the CPU always works.
            eprintln!("local translation: GPU start failed, retrying on the CPU: {e:#}");
            start(app, &exe, &model, false).await.map(|mut s| {
                s.gpu = true; // what the settings asked for, so the next run does not try the GPU again
                s
            })
        }
        r => r,
    };
    set_waiting(app, None);
    *guard = Some(started?);
    Ok(())
}

/// Stops the server (end of a run, settings change, deleting the models).
pub async fn stop(app: &AppRef) {
    if let Some(mut s) = app.local.server.lock().await.take() {
        let _ = s.child.kill().await;
    }
}

async fn ensure_runtime(app: &AppRef) -> Result<PathBuf> {
    let dir = runtime_dir(app);
    let exe = dir.join("llama-server.exe");
    if exe.is_file() {
        return Ok(exe);
    }
    let zip = app.paths.local_translation.join(format!("llama-{RUNTIME_TAG}.zip"));
    download(app, RUNTIME_URL, &zip, RUNTIME_SHA256, RUNTIME_SIZE, "translation runtime").await?;
    set_waiting(app, Some("Unpacking the translation runtime".into()));
    let (zip2, dir2) = (zip.clone(), dir.clone());
    let res = tokio::task::spawn_blocking(move || extract(&zip2, &dir2)).await?;
    set_waiting(app, None);
    res?;
    let _ = std::fs::remove_file(&zip);
    if !exe.is_file() {
        bail!("the translation runtime has no llama-server.exe");
    }
    Ok(exe)
}

/// Unpacks into a temporary folder first and renames it into place, so a cut-short unpack is never taken as done.
fn extract(zip: &Path, dest: &Path) -> Result<()> {
    let tmp = dest.with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let reader = std::io::BufReader::with_capacity(512 * 1024, std::fs::File::open(zip)?);
    let mut ar = zip::ZipArchive::new(reader)?;
    for i in 0..ar.len() {
        let mut f = ar.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        let out = tmp.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut w = std::io::BufWriter::with_capacity(512 * 1024, std::fs::File::create(&out)?);
        std::io::copy(&mut f, &mut w)?;
        std::io::Write::flush(&mut w)?;
    }
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&tmp, dest).with_context(|| format!("moving the runtime to {}", dest.display()))?;
    Ok(())
}

fn set_waiting(app: &AppRef, msg: Option<String>) {
    app.translate.lock().unwrap().waiting = msg;
    app.mark_status();
}

/// Download client: no gzip (it would break byte ranges) and no overall timeout (models are gigabytes).
fn download_client() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("BoothManager/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::limited(10))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("download client")
    })
}

/// Client for the local server: a description piece on a slow CPU can take minutes before the answer starts.
fn server_client() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(600)).build().expect("local client")
    })
}

/// Whether the run that started a download still wants it: translation on, provider still local.
pub fn still_wanted(app: &AppRef) -> bool {
    let c = app.cfg();
    c.translate_enabled && c.translate_provider == "local" && !app.translate_again.load(Ordering::SeqCst)
}

/// Downloads `url` to `dest` through `dest.part`, resuming a part left by an earlier attempt, and checks size and
/// SHA-256 before the file gets its real name. Progress goes to the translation status.
async fn download(app: &AppRef, url: &str, dest: &Path, sha256: &str, size: u64, what: &str) -> Result<()> {
    if sha256.is_empty() || size == 0 {
        bail!("no pinned checksum for {what}");
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = dest.with_extension(format!("{}.part", dest.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let mut have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
    if have > size {
        let _ = tokio::fs::remove_file(&part).await;
        have = 0;
    }
    let mut hasher = Sha256::new();
    if have > 0 {
        let p = part.clone();
        hasher = tokio::task::spawn_blocking(move || -> std::io::Result<Sha256> {
            let mut h = Sha256::new();
            let mut r = std::io::BufReader::with_capacity(512 * 1024, std::fs::File::open(p)?);
            std::io::copy(&mut r, &mut h)?;
            Ok(h)
        })
        .await??;
    }
    let mut attempts = 0;
    while have < size {
        if !still_wanted(app) {
            return Err(crate::translate::Interrupted.into());
        }
        attempts += 1;
        let mut req = download_client().get(url);
        if have > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) if attempts < 5 => {
                eprintln!("download {what}: {e:#}, retrying");
                tokio::time::sleep(Duration::from_secs(3 * attempts)).await;
                continue;
            }
            Err(e) => return Err(anyhow!(e).context(format!("downloading the {what}"))),
        };
        let st = resp.status();
        if st == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && have > 0 && attempts < 5 {
            let _ = tokio::fs::remove_file(&part).await;
            have = 0;
            hasher = Sha256::new();
            continue;
        }
        if (st == reqwest::StatusCode::TOO_MANY_REQUESTS || st.is_server_error()) && attempts < 5 {
            let wait = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(3 * attempts)
                .clamp(1, 60);
            eprintln!("download {what}: server answered {st}, retrying in {wait}s");
            tokio::time::sleep(Duration::from_secs(wait)).await;
            continue;
        }
        let mut file = if st == reqwest::StatusCode::PARTIAL_CONTENT && have > 0 {
            let valid_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|cr| crate::downloads::parse_content_range(cr, have))
                .is_some_and(|total| total == size);
            if !valid_range {
                drop(resp);
                let _ = tokio::fs::remove_file(&part).await;
                have = 0;
                hasher = Sha256::new();
                eprintln!("download {what}: unexpected Content-Range on 206, restarting from 0");
                continue;
            }
            tokio::fs::OpenOptions::new().append(true).open(&part).await?
        } else if st.is_success() {
            // A full answer: start over.
            have = 0;
            hasher = Sha256::new();
            tokio::fs::File::create(&part).await?
        } else {
            bail!("downloading the {what} failed: the server answered {st}");
        };
        let mut writer = tokio::io::BufWriter::with_capacity(512 * 1024, &mut file);
        let mut stream = resp.bytes_stream();
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut failed = None;
        use futures_util::StreamExt;
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            };
            if have.saturating_add(chunk.len() as u64) > size {
                drop(writer);
                drop(file);
                let _ = tokio::fs::remove_file(&part).await;
                bail!("the {what} exceeded its expected size ({size} bytes)");
            }
            writer.write_all(&chunk).await?;
            hasher.update(&chunk);
            have += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(500) {
                last = Instant::now();
                if !still_wanted(app) {
                    writer.flush().await?;
                    return Err(crate::translate::Interrupted.into());
                }
                let mb = |b: u64| (b / 1_000_000) as usize;
                set_waiting(
                    app,
                    Some(format!(
                        "Downloading the {what}: {} of {} MB",
                        thousands(mb(have)),
                        thousands(mb(size))
                    )),
                );
            }
        }
        writer.flush().await?;
        drop(writer);
        drop(file);
        if let Some(e) = failed {
            if attempts < 5 {
                eprintln!("download {what}: {e:#}, resuming");
                tokio::time::sleep(Duration::from_secs(3 * attempts)).await;
                continue;
            }
            return Err(anyhow!(e).context(format!("downloading the {what}")));
        }
        if have < size && attempts >= 5 {
            bail!("downloading the {what} kept breaking off");
        }
    }
    set_waiting(app, None);
    let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if have != size || hex != sha256 {
        let _ = tokio::fs::remove_file(&part).await;
        bail!("the downloaded {what} is damaged (checksum mismatch); it will be downloaded again next time");
    }
    tokio::fs::rename(&part, dest).await?;
    Ok(())
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A random API key, so other programs on this PC cannot use the server. std's `RandomState` is seeded from the OS
/// random source; two of them give 128 bits.
fn random_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

async fn start(app: &AppRef, exe: &Path, model: &Path, gpu: bool) -> Result<Server> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let key = random_key();
    // One log per library: libraries on network drives share the folder.
    let log_path = app.paths.local_translation.join(format!("llama-server-{}.log", app.instance_id));
    let log = std::fs::File::create(&log_path)?;
    let mut cmd = tokio::process::Command::new(exe);
    cmd.arg("-m")
        .arg(model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "--api-key", &key])
        .args(["-c", &CONTEXT.to_string(), "-np", "1"])
        // No prompt cache: every request is a different text, and its default of 8 GB of RAM pushed a 1.4 GB model
        // to a 9 GB working set.
        .args(["--cache-ram", "0"]);
    if !gpu {
        cmd.args(["--device", "none"]);
    }
    cmd.current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().with_context(|| format!("starting {}", exe.display()))?;
    #[cfg(windows)]
    kill_with_app(&child);
    // Loading a model from a slow disk takes a while; /health answers 503 until it is ready.
    let health = format!("http://127.0.0.1:{port}/health");
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if !still_wanted(app) {
            let _ = child.kill().await;
            return Err(crate::translate::Interrupted.into());
        }
        if let Ok(Some(code)) = child.try_wait() {
            bail!("the translation model could not be loaded ({code}). {}", log_tail(&log_path));
        }
        if let Ok(r) = server_client().get(&health).timeout(Duration::from_secs(2)).send().await {
            if r.status().is_success() {
                break;
            }
        }
        if Instant::now() > deadline {
            let _ = child.kill().await;
            bail!("the translation model did not finish loading. {}", log_tail(&log_path));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok(Server { child, port, key, model: model.to_path_buf(), gpu })
}

/// The last useful line of the server log, for error messages.
fn log_tail(path: &Path) -> String {
    let s = std::fs::read_to_string(path).unwrap_or_default();
    s.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| format!("Last message: {}", l.chars().take(300).collect::<String>()))
        .unwrap_or_default()
}

/// Puts the server into a job object that kills it when BoothManager exits, crashes included (the job handle closes
/// with the process). Without it a killed app would leave the model loaded in memory.
#[cfg(windows)]
fn kill_with_app(child: &tokio::process::Child) {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        h as usize
    });
    if let (true, Some(raw)) = (job != 0, child.raw_handle()) {
        unsafe {
            AssignProcessToJobObject(job as _, raw as _);
        }
    }
}

/// English names of target languages: Hy-MT and the chat models follow "into German" better than "into de".
fn language_name(code: &str) -> String {
    let c = code.to_ascii_lowercase();
    let name = match c.as_str() {
        "zh-tw" | "zh-hant" => "Traditional Chinese",
        "zh" | "zh-cn" | "zh-hans" => "Simplified Chinese",
        "pt-br" => "Brazilian Portuguese",
        "en-gb" => "British English",
        _ => match c.split(['-', '_']).next().unwrap_or("") {
            "en" => "English",
            "de" => "German",
            "fr" => "French",
            "es" => "Spanish",
            "it" => "Italian",
            "pt" => "Portuguese",
            "nl" => "Dutch",
            "pl" => "Polish",
            "ru" => "Russian",
            "uk" => "Ukrainian",
            "ko" => "Korean",
            "ja" => "Japanese",
            "zh" => "Simplified Chinese",
            "th" => "Thai",
            "vi" => "Vietnamese",
            "id" => "Indonesian",
            "ms" => "Malay",
            "tr" => "Turkish",
            "ar" => "Arabic",
            "he" => "Hebrew",
            "hi" => "Hindi",
            "sv" => "Swedish",
            "da" => "Danish",
            "nb" | "no" => "Norwegian",
            "fi" => "Finnish",
            "cs" => "Czech",
            "sk" => "Slovak",
            "hu" => "Hungarian",
            "ro" => "Romanian",
            "bg" => "Bulgarian",
            "el" => "Greek",
            "tl" | "fil" => "Filipino",
            _ => return code.to_string(),
        },
    };
    name.to_string()
}

/// The prompt for one text, in Hy-MT3's own wording (one user message, no system prompt). `glossary` holds the
/// (source, target) pairs that occur in the text: without them the 1.8B model turned 桔梗 into "Kudzu" and 森羅 into
/// "Mero"; with them both sizes spell the avatar names right. The plain prompt kept the line structure of long and
/// bilingual descriptions in the bake-off, so there is no extra formatting instruction.
fn messages(text: &str, lang: &str, glossary: &[(&str, &str)]) -> Vec<Value> {
    let mut p = String::new();
    if !glossary.is_empty() {
        p.push_str("Reference the following translations:\n");
        for (s, t) in glossary {
            p.push_str(&format!("{s} translates to {t}\n"));
        }
        p.push('\n');
    }
    p.push_str(&format!("Translate the following text into {}, without additional explanation.\n\n", language_name(lang)));
    p.push_str(text);
    vec![json!({ "role": "user", "content": p })]
}

/// Translates each text with the running server (call `prepare` first). `names` makes the answer a single line.
pub async fn translate(app: &AppRef, texts: &[String], lang: &str, names: bool) -> Result<Vec<String>> {
    let (port, key) = {
        let g = app.local.server.lock().await;
        let s = g.as_ref().ok_or_else(|| anyhow!("the translation model is not loaded"))?;
        (s.port, s.key.clone())
    };
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let mut out = Vec::with_capacity(texts.len());
    for text in texts {
        if text.trim().is_empty() || !crate::translate::needs_translation(text) {
            out.push(text.clone());
            continue;
        }
        if names {
            out.push(complete(&url, &key, text, lang, true).await?);
            continue;
        }
        // Descriptions come in pieces cut at line ends; the model drops blank lines at the edges, so they are kept
        // aside and put back.
        let body_text = text.trim_matches(['\n', '\r']);
        let lead = &text[..text.len() - text.trim_start_matches(['\n', '\r']).len()];
        let trail = &text[text.trim_end_matches(['\n', '\r']).len()..];
        let mut t = complete(&url, &key, body_text, lang, false).await?;
        if lost_content(body_text, &t) {
            t = line_by_line(&url, &key, body_text, lang).await?;
        }
        out.push(if t.is_empty() { t } else { format!("{lead}{t}{trail}") });
    }
    Ok(out)
}

/// One request: the translation of `text`, cleaned up.
async fn complete(url: &str, key: &str, text: &str, lang: &str, names: bool) -> Result<String> {
    // For names and descriptions alike: without it, descriptions said "Celery" for 桔梗 in their avatar lists.
    // English only: the glossary also holds English phrases (素体 -> base body), wrong in any other language.
    let glossary: Vec<(&str, &str)> = if crate::translate::is_english(lang) {
        crate::translate::glossary_en().iter().filter(|(s, _)| text.contains(s)).copied().collect()
    } else {
        Vec::new()
    };
    let chars = text.chars().count();
    let body = json!({
        "messages": messages(text, lang, &glossary),
        // Greedy: deterministic, and the model card's sampling (temperature 0.7) made 1.8B names worse
        // ("Cilantro", "Munaqua") without fixing anything.
        "temperature": 0.0,
        "top_k": 1,
        "repeat_penalty": 1.05,
        // Room for a wordy target language, but a model stuck repeating itself stops.
        "max_tokens": (64 + chars * 3).min(4096),
    });
    let resp = server_client().post(url).bearer_auth(key).json(&body).send().await?;
    let st = resp.status();
    if !st.is_success() {
        let msg = resp.text().await.unwrap_or_default();
        bail!("the translation model answered {st}: {}", msg.chars().take(200).collect::<String>());
    }
    let v: Value = resp.json().await?;
    Ok(clean(v["choices"][0]["message"]["content"].as_str().unwrap_or_default(), names))
}

/// Whether a description piece came back with parts missing. Seen in the bake-off: Hy-MT3 7B stopped after the
/// Japanese lines of a piece and dropped the avatar URL list below them, and 1.8B answered a bilingual Japanese and
/// Korean piece with only its glossary names ("Selestia\nManuka\nMoe"). Signs: a URL of the source is gone, the
/// answer is far shorter than the source (English runs longer than Japanese, other targets about as long), or most
/// lines are gone (joining a sentence wrapped over two lines is fine, losing more than half is not).
fn lost_content(src: &str, out: &str) -> bool {
    let urls_lost = src.split_whitespace().filter(|w| w.starts_with("http")).any(|u| !out.contains(u));
    let (sc, oc) = (src.chars().count(), out.chars().count());
    let lines = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).count();
    let (sl, ol) = (lines(src), lines(out));
    urls_lost || (sc >= 80 && oc * 2 < sc) || (sl >= 6 && ol * 5 < sl * 2)
}

/// The fallback for a piece that lost content: one request per line, lines without Japanese kept as they are, so
/// no line can go missing. Slower, and sentences wrapped over two lines are translated in halves.
async fn line_by_line(url: &str, key: &str, text: &str, lang: &str) -> Result<String> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let body = line.trim_end_matches('\r');
        if crate::translate::needs_translation(body) {
            let indent = &body[..body.len() - body.trim_start().len()];
            out.push(format!("{indent}{}", complete(url, key, body.trim(), lang, true).await?));
        } else {
            out.push(body.to_string());
        }
    }
    Ok(out.join("\n"))
}

/// Strips what models add around the translation: a leftover thinking block, quotes around a name, a trailing
/// line break on names.
fn clean(raw: &str, names: bool) -> String {
    let mut s = raw;
    if let Some(end) = s.find("</think>") {
        s = &s[end + "</think>".len()..];
    }
    let s = s.trim_matches(['\n', '\r']);
    if names {
        let s = s.trim();
        let s = s.lines().next().unwrap_or("").trim();
        let unq = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(s);
        return unq.trim().to_string();
    }
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_are_pinned() {
        assert!(tier(DEFAULT_TIER).is_some());
        for t in TIERS {
            assert_eq!(t.sha256.len(), 64, "{}", t.id);
            assert!(t.size > 0, "{}", t.id);
            assert!(t.commit.len() == 40, "{} must be pinned to a commit", t.id);
        }
        assert_eq!(RUNTIME_SHA256.len(), 64);
    }

    #[test]
    fn hymt_prompt_carries_glossary_and_language_name() {
        let m = messages("竜胆用 改変セット", "de", &[("竜胆", "Rindo")]);
        let p = m[0]["content"].as_str().unwrap();
        assert!(p.starts_with("Reference the following translations:\n竜胆 translates to Rindo\n\n"));
        assert!(p.contains("into German"));
        assert!(p.ends_with("\n\n竜胆用 改変セット"));
        assert_eq!(language_name("ZH-TW"), "Traditional Chinese");
        assert_eq!(language_name("xx"), "xx");
    }

    #[test]
    fn folder_lock_is_exclusive_until_dropped() {
        let dir = std::env::temp_dir().join(format!("bm_local_lock_{}", std::process::id()));
        let first = try_lock_dir(&dir).unwrap().expect("free lock");
        if cfg!(windows) {
            assert!(try_lock_dir(&dir).unwrap().is_none(), "a second holder must wait");
        }
        drop(first);
        assert!(try_lock_dir(&dir).unwrap().is_some(), "released when dropped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notices_pieces_that_lost_content() {
        // Hy-MT3 7B in the bake-off: the URL list after the Japanese lines was dropped.
        let src = "Requires original avatar\n元のマップとアバターが必要です\nアバターリンク先\n\n\nMoe:\n\
                   https://kyubihome.booth.pm/items/4667400\n\nShinra:\nhttps://booth.pm/en/items/4707634";
        assert!(lost_content(src, "Requires original avatar\nOriginal map and avatar are required\nAvatar link"));
        // 1.8B answering a bilingual piece with only the glossary names.
        let src = "번역기를 사용하므로 오타가 있을수있습니다.\n翻訳機を使用しているため、誤字がある場合があります。\n\n\
                   달 장식이달린 귀여운느낌의 팔찌입니다.\n月の飾りがついたかわいい感じのブレスレットです。\n\n\
                   6 아바타 모듈러 대응을 하고있습니다.\n6アバターモジュラー対応をしています。";
        assert!(lost_content(src, "Selestia\nManuka\nMoe"));
        // A normal answer that joins a sentence wrapped over two lines is fine.
        let src = "GPU Fireworks は、VRChat ワールド向けに設計された\n高性能・完全 GPU 駆動の花火システムです。\n\n\
                   PC、Quest、その他のモバイルデバイスで動作します！\nhttps://example.booth.pm/items/1";
        let out = "GPU Fireworks is a high-performance, fully GPU-driven fireworks system designed for VRChat worlds.\n\n\
                   It runs on PC, Quest, and other mobile devices!\nhttps://example.booth.pm/items/1";
        assert!(!lost_content(src, out));
    }

    #[test]
    fn cleans_model_output() {
        assert_eq!(clean("<think>\n</think>\n\n\"Rindo Outfit\"\n", true), "Rindo Outfit");
        assert_eq!(clean("Line one\n\nLine two\n", false), "Line one\n\nLine two");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
