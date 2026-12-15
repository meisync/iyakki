//! Runs the node tests of "Keep this phone signed in" on the client page (`js/test/resume.test.mjs`, D-CONN-1): the ticket is kept only where the host can keep it, shown
//! once per connection, rotated at every use, forgotten on every refusal that ends it, never printed. Skipped, loudly, where node is not installed.

use std::process::Command;

#[test]
fn the_page_keep_signed_in_code_passes_the_node_tests() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(iyakki_client_engine::RESUME_JS.contains("createResume"));
    assert!(iyakki_client_engine::KEYS_JS.contains("saveTicket"), "the browser's keys module keeps the ticket beside the device key");
    let Ok(v) = Command::new("node").arg("--version").output() else {
        eprintln!("SKIPPED: node is not installed, the keep-signed-in code was not tested");
        return;
    };
    let ver = String::from_utf8_lossy(&v.stdout);
    let major: u32 = ver.trim().trim_start_matches('v').split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    if major < 20 {
        eprintln!("SKIPPED: node {ver} is too old");
        return;
    }
    let out = Command::new("node").arg("--test").arg(dir.join("js/test/resume.test.mjs")).output().expect("node ran");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    let passed: u32 = text.lines().find_map(|l| l.strip_prefix("# pass ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    assert!(passed >= 10 && text.contains("# fail 0"), "at least 10 node tests must pass and none fail: {text}");
}
