//! F-UPD-33: the layer flags of `iyakki dev patch` and `push-apps` take their value in the spaced form the usage line shows, and
//! `patch build` can carry the layer record (`--record FILE --for-layer NAME [--base-record FILE]`). Written first (TDD-RULE.md).

use super::cli::Args;
use super::patch::*;
use super::tests_layerver::{full, image_records, put, rec};
use iyakki_shared::layerrecord;

fn args(words: &[&str]) -> Args {
    Args::parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
}

#[test]
fn the_layer_flags_take_their_value_after_a_space_and_the_value_is_not_a_positional_word() {
    let a = args(&["patch", "apply", "PACK", "--layer-override", "a developer build", "--shell"]);
    assert_eq!(a.get("--layer-override"), Some("a developer build"));
    assert_eq!(a.pos, vec!["patch", "apply", "PACK"], "the reason must not become a path");
    let b = args(&["patch", "rollback", "core", "--version", "0.1.0-alpha.14", "--commit", "1a2b3c4"]);
    assert_eq!(b.get("--commit"), Some("1a2b3c4"));
    assert_eq!(b.pos, vec!["patch", "rollback", "core"]);
    let c = args(&["push-apps", "--bin", "F", "--record", "R.json", "--base-record", "B.json"]);
    assert_eq!(c.get("--base-record"), Some("B.json"));
    assert_eq!(c.pos, vec!["push-apps"], "the base record must not become a positional word");
    let d = args(&["patch", "build", "DIR", "--for-layer", "core", "-o", "P"]);
    assert_eq!(d.get("--for-layer"), Some("core"));
}

struct Src {
    dir: std::path::PathBuf,
}
impl Drop for Src {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn source(tag: &str) -> Src {
    let dir = std::env::temp_dir().join(format!("iyakki-layerflags-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    put(&dir.join("src/files/usr/bin/helper"), "helper v2\n");
    let op = Op { path: "/usr/bin/helper".into(), action: Action::Replace, kind: Kind::File, mode: Some("0755".into()), uid: 0, gid: 0, size: 0, sha256: String::new(), link: None, delta: None };
    let m = Manifest { format: FORMAT, id: "fix-flags".into(), title: "t".into(), description: String::new(), created: String::new(), base: "*".into(), obsolete_from: None, ops: vec![op], pre: vec![], post: vec![], layer: None };
    std::fs::write(dir.join("src").join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
    // a new build of the core layer, and the records of the image it was built onto
    let mut core = rec("core", "9f8e7d6", "release");
    core.version = "0.1.0-alpha.15".into();
    let new = layerrecord::LayerFile { schema: layerrecord::SCHEMA, layers: vec![rec("base", "1a2b3c4", "release"), core, rec("ui", "1a2b3c4", "release")], extra: Default::default() };
    put(&dir.join("new.json"), &layerrecord::write(&new));
    put(&dir.join("image.json"), &layerrecord::write(&image_records()));
    Src { dir }
}

fn build(s: &Src, extra: &[&str]) -> Result<Pack, String> {
    let out = s.dir.join("p.pack");
    let mut w: Vec<String> = vec!["patch".into(), "build".into(), s.dir.join("src").display().to_string(), "-o".into(), out.display().to_string()];
    w.extend(extra.iter().map(|x| x.to_string()));
    let a = Args::parse(&w).unwrap();
    let mut lines = Vec::new();
    super::cli_patch::build(&a, &mut |l| lines.push(l.to_string()))?;
    decode(&std::fs::read(&out).unwrap())
}

#[test]
fn a_patch_built_with_a_record_carries_that_layers_record_and_the_one_it_was_built_against() {
    let s = source("claim");
    let new = s.dir.join("new.json").display().to_string();
    let old = s.dir.join("image.json").display().to_string();
    let p = build(&s, &["--record", &new, "--for-layer", "core", "--base-record", &old]).unwrap();
    let c = p.manifest.layer.expect("a claim");
    assert_eq!((c.record.layer.as_str(), c.record.commit.as_str()), ("core", "9f8e7d6"));
    let b = c.base.expect("the record it was built against");
    assert_eq!(b.commit, full("1a2b3c4"));
    assert!(c.override_reason.is_none());
}

#[test]
fn a_patch_built_without_a_record_stays_as_before_and_a_bad_request_is_said_in_words() {
    let s = source("plain");
    assert!(build(&s, &[]).unwrap().manifest.layer.is_none());
    let new = s.dir.join("new.json").display().to_string();
    let e = build(&s, &["--record", &new]).unwrap_err();
    assert!(e.contains("--for-layer"), "{e}");
    let e = build(&s, &["--for-layer", "core"]).unwrap_err();
    assert!(e.contains("--record"), "{e}");
    let e = build(&s, &["--record", &new, "--for-layer", "sidebar"]).unwrap_err();
    assert!(e.contains("sidebar"), "{e}");
}

/// KI-41700 (found 2026-12-18 on the real Mac mini 2014: `iyakki dev access-log --n 6` printed all 34 lines): the usage line shows `--n N`,
/// but only `-n` took a value, so `--n 6` became a bare flag, the number a positional word and the log was asked for its default 100 lines.
#[test]
fn the_access_log_line_count_is_read_from_its_spaced_flag() {
    let a = args(&["access-log", "--n", "6"]);
    assert_eq!(a.get("--n"), Some("6"));
    assert_eq!(a.pos, vec!["access-log"], "the count must not become a positional word");
    let b = args(&["access-log", "--n=3"]);
    assert_eq!(b.get("--n"), Some("3"));
}
