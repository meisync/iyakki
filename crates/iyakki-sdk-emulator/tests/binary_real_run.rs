//! The real `iyakki-sdk-emulator` program, started as a child process (not the library called in-process), on a real project folder in a temp
//! directory: real exit codes, real standard output, real golden and shot files on disk, and the shot read back by readers that are not ours
//! (Python's `zlib`, and `sips` on a Mac). The tile is the WASM of `iyakki-tile-example`. F-SDK-02.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tmp(tag: &str) -> PathBuf {
    // A private testkit root; kept past this call (the kit sweeps the folder of a finished run).
    let root = iyakki_testkit::TestRoot::new(tag);
    let d = root.path().to_path_buf();
    std::mem::forget(root);
    d
}

fn project(tag: &str) -> PathBuf {
    let d = tmp(tag);
    std::fs::write(d.join("tile.wat"), iyakki_tile_example::TILE_WAT).unwrap();
    std::fs::write(d.join("iyakki-app.json"), r#"{"kind":"tile","name":"t","version":"1.2.3","tile":{"abi":1,"name":"demo","caps":[]}}"#).unwrap();
    d
}

fn run(args: &[&str]) -> (i32, String) {
    let o: Output = Command::new(env!("CARGO_BIN_EXE_iyakki-sdk-emulator")).args(args).output().expect("the emulator program starts");
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr))
}

const PY_SIZE: &str = "import sys,zlib,struct\nd=open(sys.argv[1],'rb').read()\nassert d[:8]==b'\\x89PNG\\r\\n\\x1a\\n'\nw,h=struct.unpack('>II',d[16:24])\ni=8;idat=b''\nwhile i<len(d):\n n,t=struct.unpack('>I4s',d[i:i+8]);b=d[i+8:i+8+n]\n assert zlib.crc32(t+b)&0xffffffff==struct.unpack('>I',d[i+8+n:i+12+n])[0]\n if t==b'IDAT': idat+=b\n i+=12+n\nraw=zlib.decompress(idat)\nprint(w,h,len(raw))\n";

#[test]
fn the_real_program_checks_records_goldens_compares_and_writes_a_shot_other_readers_can_open() {
    let d = project("flow");
    let t = d.to_str().unwrap();
    let (c, o) = run(&["check", t]);
    assert_eq!(c, 0, "{o}");
    assert!(o.contains("permissions: none") && o.contains("starts at 800x480"), "{o}");
    // no script yet: the test command says so and exits 1
    let (c, o) = run(&["test", t]);
    assert_eq!(c, 1, "{o}");
    assert!(o.contains("no scripts"), "{o}");
    // a script on disk; with no golden picture it fails, with --update it writes the golden file, then it passes
    std::fs::create_dir_all(d.join("tests/emulator")).unwrap();
    std::fs::write(d.join("tests/emulator/count.json"), r#"{"steps":[{"tap":[30,80]},{"expect_text":"1"},{"shot":"one"}]}"#).unwrap();
    let (c, o) = run(&["test", t]);
    assert_eq!(c, 1, "{o}");
    let (c, o) = run(&["test", t, "--update"]);
    assert_eq!(c, 0, "{o}");
    let golden = std::fs::read_dir(d.join("tests/emulator/golden")).expect("the golden folder exists").filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.extension().map_or(false, |x| x == "png")).expect("a golden PNG was written");
    let (c, o) = run(&["test", t]);
    assert_eq!(c, 0, "{o}");
    assert!(o.contains("ok   count") && o.contains("picture one: sha256"), "{o}");
    // a damaged golden file is caught by the next real run
    let good = std::fs::read(&golden).unwrap();
    let mut bad = good.clone();
    let n = bad.len();
    bad[n / 2] ^= 0xff;
    std::fs::write(&golden, &bad).unwrap();
    let (c, o) = run(&["test", t]);
    assert_eq!(c, 1, "a changed golden file must fail: {o}");
    std::fs::write(&golden, &good).unwrap();
    // a shot at another size, read back by Python's zlib
    let png = d.join("shot.png");
    let (c, o) = run(&["shot", t, "--out", png.to_str().unwrap(), "--size", "1024x600", "--dark"]);
    assert_eq!(c, 0, "{o}");
    if let Ok(p) = Command::new("python3").args(["-I", "-c", PY_SIZE]).arg(&png).output() {
        let text = String::from_utf8_lossy(&p.stdout).to_string();
        assert!(p.status.success(), "{text} {}", String::from_utf8_lossy(&p.stderr));
        let mut it = text.split_whitespace();
        assert_eq!((it.next(), it.next()), (Some("1024"), Some("600")), "{text}");
    } else {
        eprintln!("skipped the Python read: no python3");
    }
    if cfg!(target_os = "macos") {
        let s = Command::new("sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(&png).output().expect("sips on a Mac");
        let text = String::from_utf8_lossy(&s.stdout).to_string();
        assert!(text.contains("pixelWidth: 1024") && text.contains("pixelHeight: 600"), "{text}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_program_refuses_a_bad_manifest_a_wrong_abi_and_a_wrong_size_with_exit_one_and_a_reason() {
    let d = project("bad");
    let t = d.to_str().unwrap();
    assert_eq!(run(&["check", t, "--size", "5x5"]).0, 1);
    assert_eq!(run(&[]).0, 1);
    let m = d.join("iyakki-app.json");
    std::fs::write(&m, r#"{"kind":"tile","name":"t","version":"1","tile":{"abi":9,"name":"demo","caps":[]}}"#).unwrap();
    let (c, o) = run(&["check", t]);
    assert_eq!(c, 1, "{o}");
    assert!(!o.trim().is_empty(), "a reason is printed");
    std::fs::write(&m, "{ not json").unwrap();
    let (c, o) = run(&["check", t]);
    assert_eq!(c, 1, "{o}");
    assert!(!Path::new(&d).join("tests/emulator/golden").exists());
    let _ = std::fs::remove_dir_all(&d);
}
