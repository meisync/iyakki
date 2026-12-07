//! F-SDK-1544 / F-SDK-8404 (lane Y4, 2026-12-02): Add setting takes a dotted name (a setting inside a group, such as `headers.accept`) and a credential only by vault
//! reference: a name that says token, password, secret, authorization or api key takes `vault:name`, and a literal secret is refused in words that do not repeat it.
//! Written first and seen to fail before the code existed (TDD-RULE.md). To remove: delete this file, its `mod` line and the code marked F-SDK-8404 in editor.rs.

use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::flows::{MemFlows, PropKind};
use iyakki_ui_sdk::host::Host;

use super::slice_tests::{has_text, host, key, press, tap, typed};
use super::FlowsApp;

fn editor(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    key(&mut h, 'e');
    h
}

fn add(h: &mut Host<FlowsApp>, name: &str, value: &str) {
    tap(h, "Add setting");
    typed(h, name);
    press(h, UiKey::Tab);
    typed(h, value);
    tap(h, "Add");
}

#[test]
fn a_setting_in_a_group_is_added_by_its_dotted_name_and_a_bad_dotted_name_is_refused_in_words() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    add(&mut h, "headers.accept", "text/plain");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    key(&mut h, 's');
    let props = mem.saved_draft("f1").unwrap().steps[0].props.clone();
    assert_eq!(props.iter().find(|p| p.key == "headers.accept").map(|p| (p.value.as_str(), p.kind)), Some(("text/plain", PropKind::Text)));
    for bad in ["a..b", ".a", "a.", "a.b.c.d"] {
        let mem = MemFlows::demo();
        let mut h = editor(&mem);
        add(&mut h, bad, "x");
        let shown = h.record().texts().join(" ");
        let said = format!("{} {shown}", h.app.edit_error());
        assert!(said.contains("letters, digits and _") && said.contains("dots"), "{bad}: {said}");
        assert!(!h.app.edit_dirty(), "{bad}: nothing changed");
    }
}

#[test]
fn a_credential_is_added_only_as_a_vault_reference_and_a_secret_is_never_shown_back() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    add(&mut h, "headers.Authorization", "Bearer abc123xyz");
    let shown = h.record().texts().join(" ");
        let said = format!("{} {shown}", h.app.edit_error());
    assert!(said.contains("headers.Authorization") && said.contains("vault"), "{said}");
    assert!(!said.contains("abc123xyz"), "the secret is not repeated: {said}");
    assert!(!h.app.edit_dirty(), "nothing changed");
    assert!(!has_text(&h.record(), "abc123xyz"));
    add(&mut h, "headers.Authorization", "vault:api-bearer");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    key(&mut h, 's');
    assert!(mem.saved_draft("f1").unwrap().steps[0].props.iter().any(|p| p.key == "headers.Authorization" && p.value == "vault:api-bearer"));
}
