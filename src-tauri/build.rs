#[cfg(target_os = "windows")]
fn compress_asset(src: &std::path::PathBuf, dst: &std::path::PathBuf) {
    use std::fs::File;
    use std::io::{Read, Write};
    let mut input = Vec::new();
    if let Ok(mut f) = File::open(src) {
        let _ = f.read_to_end(&mut input);
    }
    let out = File::create(dst).expect("failed to create embedded asset output");
    let mut encoder = flate2::write::GzEncoder::new(out, flate2::Compression::fast());
    encoder
        .write_all(&input)
        .expect("failed to compress embedded asset");
    encoder.finish().expect("failed to finish gzip stream");
}

fn main() {
    #[cfg(target_os = "windows")]
    {
        let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let mpv_src = manifest_dir.join("lib").join("libmpv-2.dll");

        println!("cargo:rerun-if-changed=lib/libmpv-2.dll");
        println!("cargo:rerun-if-changed=icons/icon.ico");
        println!("cargo:rerun-if-changed=icons/32x32.png");
        println!("cargo:rerun-if-changed=icons/128x128.png");
        println!("cargo:rerun-if-changed=icons/128x128@2x.png");
        if !mpv_src.exists() {
            panic!(
                "Windows build requires src-tauri/lib/libmpv-2.dll (download mpv-dev and copy the DLL)"
            );
        }
        compress_asset(&mpv_src, &out_dir.join("libmpv-2.dll.gz"));
    }

    #[cfg(all(target_os = "linux", feature = "bundle-libmpv"))]
    {
        println!("cargo:rustc-link-lib=mpv");
    }

    tauri_build::build()
}
