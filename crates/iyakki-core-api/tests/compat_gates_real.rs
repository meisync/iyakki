//! F-CORE-16 against real parts: the real `dist/release/compat-check.sh` and its real `env.sh` run as a child process (bash) in a
//! real git repository that holds a copy of the real `docs/development/core-surface.txt`. Only `cargo` is replaced by a stub that
//! records its arguments (the gates' own tests are run by their own test files); everything else is real: git, sort, comm, grep and the
//! exit code. The point: a gate must FAIL when it should, not only pass on a clean tree.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SURF: &str = "docs/development/core-surface.txt";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Rig {
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("run git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repository with the real script, the real env.sh and the real surface file committed, and a `cargo` stub in `bin/`.
fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("iyakki-compatgate-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dist/release")).unwrap();
    std::fs::create_dir_all(dir.join("docs/development")).unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    for f in ["compat-check.sh", "env.sh"] {
        std::fs::copy(repo_root().join("dist/release").join(f), dir.join("dist/release").join(f)).unwrap_or_else(|e| panic!("copy {f}: {e}"));
    }
    // the GPU firmware guard (KI-45501) reads the real kernel fragment and agent tests, which this small tree does not hold: it has its own
    // checks, here it stands for a passing guard so the core-surface gates are what these tests judge
    std::fs::write(dir.join("dist/release/gpu-firmware-check.sh"), "#!/bin/sh\necho 'gpu-firmware-check: PASS (stand-in of the small test tree)'\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("dist/release/gpu-firmware-check.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::copy(repo_root().join(SURF), dir.join(SURF)).expect("copy the real surface file");
    // the stub: log the call, fail when STUB_FAIL_ON is a substring of the arguments
    let stub = "#!/bin/sh\necho \"$*\" >> \"$STUB_LOG\"\ncase \"$*\" in *\"$STUB_FAIL_ON\"*) [ -n \"$STUB_FAIL_ON\" ] && { echo \"stub: $* failed\"; exit 1; };; esac\nexit 0\n";
    let p = dir.join("bin/cargo");
    std::fs::write(&p, stub).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", SURF]);
    git(&dir, &["commit", "-q", "-m", "surface"]);
    Rig { dir }
}

impl Rig {
    fn run(&self, fail_on: &str) -> (Output, String) {
        let log = self.dir.join("cargo.log");
        let _ = std::fs::remove_file(&log);
        let path = format!("{}:/usr/bin:/bin", self.dir.join("bin").display());
        let out = Command::new("bash")
            .arg(self.dir.join("dist/release/compat-check.sh"))
            .current_dir(&self.dir)
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("STUB_LOG", &log)
            .env("STUB_FAIL_ON", fail_on)
            .output()
            .expect("run compat-check.sh");
        (out, std::fs::read_to_string(&log).unwrap_or_default())
    }

    fn surface(&self) -> String {
        std::fs::read_to_string(self.dir.join(SURF)).unwrap()
    }

    fn set_surface(&self, text: &str) {
        std::fs::write(self.dir.join(SURF), text).unwrap();
    }
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// The first item line (not a comment, not a `removed` line) of the real file.
fn first_item(s: &str) -> String {
    s.lines().find(|l| !l.starts_with('#') && !l.starts_with("removed\t") && !l.is_empty()).expect("an item line").to_string()
}

#[test]
fn an_unchanged_tree_passes_and_the_script_runs_every_gate_test_it_names() {
    let r = rig("clean");
    let (o, calls) = r.run("");
    let t = text(&o);
    assert!(o.status.success(), "{t}");
    assert!(t.contains("compat-check: all gates pass"), "{t}");
    for gate in ["compat_surfaces", "core_surface", "compat_deprecations", "compat_alpha2", "compat_step6", "test_hygiene"] {
        assert!(calls.contains(&format!("--test {gate}")), "the script never ran {gate}: {calls}");
    }
    assert!(calls.contains("--lib compat_tests"), "{calls}");
    assert!(calls.contains("-p iyakki-webview"), "{calls}");
}

#[test]
fn an_item_that_vanishes_from_the_committed_surface_fails_the_gate_and_is_named() {
    let r = rig("vanish");
    let s = r.surface();
    let item = first_item(&s);
    r.set_surface(&s.replacen(&format!("{item}\n"), "", 1));
    let (o, _) = r.run("");
    let t = text(&o);
    assert_eq!(o.status.code(), Some(1), "{t}");
    assert!(t.contains("FAIL core-surface"), "{t}");
    assert!(t.contains(&item), "the lost line is not named: {t}");
    assert!(t.contains("compat-check: FAILED. What to do:"), "{t}");
}

#[test]
fn a_changed_item_counts_as_a_vanished_one() {
    let r = rig("changed");
    let s = r.surface();
    let item = first_item(&s);
    r.set_surface(&s.replacen(&item, &format!("{item} CHANGED"), 1));
    let (o, _) = r.run("");
    let t = text(&o);
    assert_eq!(o.status.code(), Some(1), "{t}");
    assert!(t.contains(&item), "{t}");
}

#[test]
fn a_vanished_item_with_a_removed_line_and_a_note_passes() {
    let r = rig("noted");
    let s = r.surface();
    let item = first_item(&s);
    let mut next = s.replacen(&format!("{item}\n"), "", 1);
    if !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(&format!("removed\t{item}\tmoved to another name, alias kept\n"));
    r.set_surface(&next);
    let (o, _) = r.run("");
    let t = text(&o);
    assert!(o.status.success(), "{t}");
    assert!(t.contains("compat-check: all gates pass"), "{t}");
}

#[test]
fn a_new_item_is_only_an_addition_and_passes() {
    let r = rig("added");
    let mut s = r.surface();
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s.push_str("crate::probe | pub fn brand_new_item()\n");
    r.set_surface(&s);
    let (o, _) = r.run("");
    assert!(o.status.success(), "{}", text(&o));
}

#[test]
fn a_failing_gate_test_fails_the_script_but_the_other_gates_still_run() {
    let r = rig("gatefail");
    let (o, calls) = r.run("compat_alpha2");
    let t = text(&o);
    assert_eq!(o.status.code(), Some(1), "{t}");
    assert!(t.contains("compat-check: FAIL golden fixtures"), "{t}");
    assert!(t.contains("A fixture test fails: the code stopped reading something a release wrote"), "{t}");
    assert!(!t.contains("all gates pass"), "{t}");
    // gates after the failing one were still run and reported
    assert!(calls.contains("--test test_hygiene"), "{calls}");
    assert!(t.contains("compat-check: PASS test hygiene"), "{t}");
}
