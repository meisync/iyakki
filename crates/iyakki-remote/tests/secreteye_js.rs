//! The eye on password boxes (`src/secreteye.js`, F-SDK-7530, F-SDK-7531, F-SDK-7532, F-WEB-60) replayed under node with a pretend document and a clock the test moves
//! (`tests/secreteye_js.test.mjs`), and a check that the computer's pages serve it. Fails when `node` is not installed (`require_or_skip`).
//! NOT a real browser, a real phone or a real password manager.

#[test]
fn the_eye_behaves_under_node_with_a_clock_the_test_moves() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let have_node = std::process::Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !iyakki_testkit::require_or_skip("node", have_node) {
        return;
    }
    let out = match std::process::Command::new("node").arg("--test").arg(dir.join("secreteye_js.test.mjs")).output() {
        Ok(o) => o,
        Err(_) => { eprintln!("node is not installed: skipped"); return; }
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success() && !text.contains("\nnot ok"), "{text}{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn the_sign_in_page_and_the_client_page_serve_the_eye_and_the_policy_keeps_no_inline_style() {
    assert!(iyakki_remote::page::INDEX.contains("<script src=\"/secreteye.js\"></script>"), "the computer's own page loads the script");
    assert!(iyakki_remote::page::INDEX.contains(".eye-btn"), "and carries the style");
    assert!(iyakki_remote::page::SECRETEYE_JS.contains("Show password") && iyakki_remote::page::SECRETEYE_JS.contains("Hide password"));
    let js = iyakki_remote::clientpage::serve("/connect/page.js").expect("client page script");
    let js = String::from_utf8_lossy(&js.body).to_string();
    assert!(js.contains("IyakkiSecretEye") && js.contains("hideSecrets()"), "the client page script carries the eye and closes it on a page change");
    let css = iyakki_remote::clientpage::serve("/connect/page.css").expect("client page style");
    assert!(String::from_utf8_lossy(&css.body).contains(".eye-btn"));
    assert!(!iyakki_remote::clientpage::CSP.contains("unsafe-inline"), "no inline script or style was allowed for the eye");
}
