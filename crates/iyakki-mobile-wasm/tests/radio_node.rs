//! Runs the node tests of the phone Radio page's pure rules (`dist/mobile/test/radio.test.mjs`, F-MOB-150): the language list and filter, the remembered choice,
//! the drawer machine with Back, the waveform bars and the analyser decision. Skipped, loudly, where node
//! is not installed.

use std::process::Command;

#[test]
fn the_phones_radio_page_rules_pass_the_node_tests() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/mobile");
    let script = root.join("test/radio.test.mjs");
    assert!(script.is_file() && root.join("app/radio-logic.js").is_file());
    let Ok(v) = Command::new("node").arg("--version").output() else {
        eprintln!("SKIPPED: node is not installed, the Radio page rules were not tested");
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
    assert!(passed >= 13 && text.contains("# fail 0"), "at least 13 node tests must pass and none fail: {text}");
}
