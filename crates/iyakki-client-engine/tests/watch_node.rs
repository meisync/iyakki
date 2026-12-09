//! Runs the node tests of the phone's background watcher page code (`js/test/watch.test.mjs`, F-MOB-122, F-MOB-123): the summary read into the
//! small object for the app, the quiet watch call, reply and snooze as escaped calls, refusals in words. Skipped, loudly, where node is not installed.

use std::process::Command;

#[test]
fn the_background_watcher_code_passes_the_node_tests() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(iyakki_client_engine::WATCH_JS.contains("createWatch"));
    let Ok(v) = Command::new("node").arg("--version").output() else {
        eprintln!("SKIPPED: node is not installed, the watcher code was not tested");
        return;
    };
    let ver = String::from_utf8_lossy(&v.stdout);
    let major: u32 = ver.trim().trim_start_matches('v').split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    if major < 20 {
        eprintln!("SKIPPED: node {ver} is too old");
        return;
    }
    let out = Command::new("node").arg("--test").arg(dir.join("js/test/watch.test.mjs")).output().expect("node ran");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    let passed: u32 = text.lines().find_map(|l| l.strip_prefix("# pass ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    assert!(passed >= 6 && text.contains("# fail 0"), "at least 6 node tests must pass and none fail: {text}");
}
