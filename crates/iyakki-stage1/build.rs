//! Works out which source this first stage is built from (KI-7652): a 64-bit FNV-1a hash of `Cargo.toml` and every `src/*.rs`, in name
//! order, each as `name NUL bytes NUL`. `dist/buildroot/stage1-source-id.py` does the same from the source tree, so the image build can
//! refuse a program that was built from other source (a stale binary left in a target folder). No dependency: own code only.
use std::path::Path;

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let dir = Path::new(&dir);
    let mut files: Vec<(String, std::path::PathBuf)> = vec![("Cargo.toml".to_string(), dir.join("Cargo.toml"))];
    let src = dir.join("src");
    for e in std::fs::read_dir(&src).expect("the src folder").flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".rs") {
            files.push((format!("src/{name}"), e.path()));
        }
    }
    files.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, path) in &files {
        eat(name.as_bytes());
        eat(&[0]);
        eat(&std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
        eat(&[0]);
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=IYAKKI_STAGE1_SOURCE_ID={h:016x}");
}
