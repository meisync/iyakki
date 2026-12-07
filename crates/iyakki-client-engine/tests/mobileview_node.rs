//! Runs the node tests of the page's Mobile view (`js/test/mobileview.test.mjs`, F-MOB-49) against the REAL apps module
//! (`assets/iyakki-mobile-apps.wasm`): the first frame, the calls it asks, an answer drawn, the round trip measured, repeats held back,
//! a refusal in words, the Remote screen asked for. Skipped, loudly, where node is not installed.

use std::process::Command;

#[test]
fn the_page_mobile_view_code_passes_the_node_tests_with_the_built_apps_module() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(iyakki_client_engine::MOBILEVIEW_JS.contains("createMobileView"));
    // the committed module is a WebAssembly module, under the budget of 1.5 MB before compression
    assert_eq!(&iyakki_client_engine::MOBILE_APPS_WASM[..4], b"\0asm");
    assert!(iyakki_client_engine::MOBILE_APPS_WASM.len() < 1536 * 1024, "{}", iyakki_client_engine::MOBILE_APPS_WASM.len());
    let Ok(v) = Command::new("node").arg("--version").output() else {
        eprintln!("SKIPPED: node is not installed, the Mobile view code was not tested");
        return;
    };
    let ver = String::from_utf8_lossy(&v.stdout);
    let major: u32 = ver.trim().trim_start_matches('v').split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    if major < 20 {
        eprintln!("SKIPPED: node {ver} is too old");
        return;
    }
    let out = Command::new("node").arg("--test").arg(dir.join("js/test/mobileview.test.mjs")).output().expect("node ran");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    let passed: u32 = text.lines().find_map(|l| l.strip_prefix("# pass ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    assert!(passed >= 7 && text.contains("# fail 0"), "at least 7 node tests must pass and none fail: {text}");
}
