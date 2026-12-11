fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/icon.ico");
    #[cfg(windows)]
    embed_resource::compile("res/app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
