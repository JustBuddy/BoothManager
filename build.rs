use flate2::{write::GzEncoder, Compression};
use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/icon.ico");
    #[cfg(windows)]
    embed_resource::compile("res/app.rc", embed_resource::NONE).manifest_optional().unwrap();

    let level = if std::env::var("PROFILE").as_deref() == Ok("debug") {
        Compression::fast()
    } else {
        Compression::best()
    };
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out_dir);
    for name in ["index.html", "app.js", "style.css", "icon.svg", "OFL.txt"] {
        let src = Path::new("web").join(name);
        println!("cargo:rerun-if-changed={}", src.display());
        let raw = std::fs::read(&src).expect("read web asset");
        let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 3), level);
        enc.write_all(&raw).unwrap();
        let gz = enc.finish().unwrap();
        std::fs::write(out.join(format!("{name}.gz")), gz).unwrap();
    }
}
