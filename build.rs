use flate2::{write::GzEncoder, Compression};
use std::io::Write;
use std::path::{Path, PathBuf};

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn web_asset_meta(rel: &str) -> Option<(&'static str, bool)> {
    let ext = Path::new(rel).extension().and_then(|e| e.to_str())?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" => ("text/html; charset=utf-8", true),
        "js" => ("text/javascript; charset=utf-8", true),
        "css" => ("text/css; charset=utf-8", true),
        "svg" => ("image/svg+xml", true),
        "txt" => ("text/plain; charset=utf-8", true),
        "woff2" => ("font/woff2", false),
        _ => return None,
    })
}

fn collect_web_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read web dir")
        .map(|e| e.expect("web dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_web_files(root, &path, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == "mock.js" {
                continue;
            }
            if web_asset_meta(&rel).is_some() {
                println!("cargo:rerun-if-changed={}", path.display());
                out.push(rel);
            }
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/icon.ico");
    println!("cargo:rerun-if-changed=res/app.manifest");
    #[cfg(windows)]
    embed_resource::compile("res/app.rc", embed_resource::NONE).manifest_required().unwrap();

    let level = if std::env::var("PROFILE").as_deref() == Ok("debug") {
        Compression::fast()
    } else {
        Compression::best()
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let _ = std::fs::remove_dir_all(out_dir.join("web"));
    let web_root = Path::new("web");
    let mut files = Vec::new();
    collect_web_files(web_root, web_root, &mut files);

    let mut table = String::from(
        "fn embedded(name: &str) -> Option<(&'static str, &'static [u8], bool, &'static str)> {\n    Some(match name {\n",
    );

    for rel in &files {
        let (ct, compress) = web_asset_meta(rel).unwrap();
        let src = web_root.join(rel);
        let raw = std::fs::read(&src).expect("read web asset");
        let etag = format!("\"{:016x}\"", fnv1a64(&raw));
        let expr = if compress {
            let dst = out_dir.join("web").join(format!("{rel}.gz"));
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 3), level);
            enc.write_all(&raw).unwrap();
            std::fs::write(&dst, enc.finish().unwrap()).unwrap();
            let suffix = format!("/web/{rel}.gz");
            format!("include_bytes!(concat!(env!(\"OUT_DIR\"), {suffix:?}))")
        } else {
            let suffix = format!("/web/{rel}");
            format!("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {suffix:?}))")
        };
        let pat = if rel == "icon.svg" && !files.iter().any(|f| f == "favicon.ico") {
            "\"icon.svg\" | \"favicon.ico\"".to_string()
        } else {
            format!("{rel:?}")
        };
        table.push_str(&format!("        {pat} => ({ct:?}, {expr}, {compress}, {etag:?}),\n"));
    }

    table.push_str("        _ => return None,\n    })\n}\n");
    std::fs::write(out_dir.join("embedded_web.rs"), table).unwrap();
}
