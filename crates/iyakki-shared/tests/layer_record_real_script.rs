//! F-UPD-32: the record the image build really writes (`dist/buildroot/layer-record.py`, run as a subprocess on a real folder tree in a real
//! git repository) is read by the device's reader (`iyakki_shared::layerrecord`). Needs `python3` and `git` on the machine (a missing one is a
//! failure, never a skip).

use iyakki_shared::layerrecord;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Work(PathBuf);
impl Work {
    fn new(tag: &str) -> Work {
        let d = std::env::temp_dir().join(format!("iyakki-layerrec-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Work(d)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &mut Command) -> String {
    let o = cmd.output().unwrap_or_else(|e| panic!("cannot start {cmd:?}: {e}"));
    assert!(o.status.success(), "{cmd:?} failed: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// A root with two files, a repo with one commit, the rules text; returns the record file the script wrote.
fn build(tag: &str, rules: &str) -> (Work, PathBuf) {
    let w = Work::new(tag);
    let root = w.0.join("root");
    let repo = w.0.join("repo");
    std::fs::create_dir_all(root.join("usr/bin")).unwrap();
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(root.join("usr/bin/iyakki"), "program\n").unwrap();
    std::fs::write(root.join("usr/lib/libx.so"), "library\n").unwrap();
    std::fs::write(repo.join("README"), "source\n").unwrap();
    let rules_path = w.0.join("layers.txt");
    std::fs::write(&rules_path, rules).unwrap();
    run(Command::new("git").arg("-C").arg(&repo).args(["init", "-q"]));
    run(Command::new("git").arg("-C").arg(&repo).args(["add", "README"]));
    run(Command::new("git").arg("-C").arg(&repo).args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "s"]));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/buildroot/layer-record.py");
    run(Command::new("python3").arg("-I").arg(script).arg(&root).args(["--profile", "device", "--target", "x86_64-unknown-linux-musl", "--version", "0.1.0-alpha.17", "--built", "1764547200", "--host-class", "build-amd", "--repo"]).arg(&repo).arg("--rules").arg(&rules_path));
    let f = root.join("etc/iyakki/layers.json");
    (w, f)
}

const FITS: &str = "layer base provides base_abi=1\nlayer core provides core_iface=1 requires base_abi=1..1\nrule core usr/bin/iyakki\nrule base **\n";

#[test]
fn the_record_the_build_script_writes_is_read_and_written_back_byte_for_byte_by_the_device_reader() {
    let (_w, f) = build("fits", FITS);
    let text = std::fs::read_to_string(&f).unwrap();
    let file = layerrecord::parse(&text).unwrap();
    assert_eq!(file.layers.iter().map(|l| l.layer.as_str()).collect::<Vec<_>>(), ["base", "core"]);
    assert_eq!(file.layers[1].version, "0.1.0-alpha.17");
    assert_eq!(file.layers[1].commit_full.len(), 40);
    assert!(file.layers[1].tree_clean);
    assert_eq!(layerrecord::write(&file), text, "the writer of the build and the writer of the device make the same bytes");
    assert!(layerrecord::mismatches(&file).is_empty(), "{:?}", layerrecord::mismatches(&file));
    let lines = layerrecord::describe(&file, 1764547200 + 7200);
    assert_eq!(lines.len(), 2);
    assert!(lines[1].starts_with("core 0.1.0-alpha.17 "), "{lines:?}");
    assert!(lines[1].contains("age 2 h via image"), "{lines:?}");
}

#[test]
fn a_requirement_the_other_layer_does_not_meet_is_named_in_words_from_the_real_record() {
    let rules = "layer base provides base_abi=1\nlayer core provides core_iface=1 requires base_abi=2..2\nrule core usr/bin/iyakki\nrule base **\n";
    let (_w, f) = build("unmet", rules);
    let file = layerrecord::parse(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let m = layerrecord::mismatches(&file);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].starts_with("core requires base_abi") && m[0].contains("base provides 1"), "{m:?}");
}
