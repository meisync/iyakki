//! Runs the node tests of the phone's Find computers rules (`dist/mobile/test/finder.test.mjs`): the same vectors as the Rust rules in
//! `iyakki-mobile-proto::discover` (private ranges only, the bounds, 32 at a time, cancel, the five facts of an answer). Skipped, loudly, where node
//! is not installed.

use std::process::Command;

#[test]
fn the_phones_find_computers_rules_pass_the_node_tests() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/mobile");
    let script = root.join("test/finder.test.mjs");
    assert!(script.is_file() && root.join("app/finder.js").is_file());
    let Ok(v) = Command::new("node").arg("--version").output() else {
        eprintln!("SKIPPED: node is not installed, the Find computers rules were not tested");
        return;
    };
    let ver = String::from_utf8_lossy(&v.stdout);
    let major: u32 = ver.trim().trim_start_matches('v').split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    if major < 20 {
        eprintln!("SKIPPED: node {ver} is too old");
        return;
    }
    let out = Command::new("node").arg("--test").arg(&script).output().expect("node ran");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    let passed: u32 = text.lines().find_map(|l| l.strip_prefix("# pass ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    assert!(passed >= 8 && text.contains("# fail 0"), "at least 8 node tests must pass and none fail: {text}");
}
