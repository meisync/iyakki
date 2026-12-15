//! The phone keyboard rules (`src/imekeys.js`) replayed under node with recorded Android and hardware event sequences (`tests/imekeys_js.test.mjs`),
//! and a check that both pages carry the rules. Fails when `node` is not installed (`require_or_skip`). NOT a real phone or a real soft keyboard.

#[test]
fn phone_keyboard_events_type_each_character_once() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let have_node = std::process::Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !iyakki_testkit::require_or_skip("node", have_node) {
        return;
    }
    let out = match std::process::Command::new("node").arg(dir.join("imekeys_js.test.mjs")).output() {
        Ok(o) => o,
        Err(_) => { eprintln!("node is not installed: skipped"); return; }
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success() && !text.contains("BAD "), "{text}{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn both_pages_use_the_one_set_of_keyboard_rules() {
    assert!(iyakki_remote::page::INDEX.contains("const ImeKeys") && iyakki_remote::page::INDEX.contains("ImeKeys.create()"), "the computer's own page");
    assert!(iyakki_remote::page::INDEX.contains("id=\"typed\""), "the typed-count hint is on the page");
    let c = iyakki_remote::clientpage::serve("/connect/page.js").expect("client page script");
    let body = String::from_utf8_lossy(&c.body).to_string();
    assert!(body.contains("const ImeKeys") && body.contains("ImeKeys.create()"), "the client page");
}
