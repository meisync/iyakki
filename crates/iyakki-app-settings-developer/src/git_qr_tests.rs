//! F-SDK-391, second slice (2026-12-02, lane C): the QR code of a key's public half (the old page drew it; the SDK page had no QR widget). The
//! port makes the code from the text (`GitKeysPort::qr_of`); the page draws it on the key `q` or the button "QR of public key", with a name for the
//! screen reader and whole modules so every edge stays sharp. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in
//! lib.rs; in ports.rs `Qr`, `GitKeysPort::qr_of` and the fake's override; in git.rs `Act::ShowQr`, the `qr` field, the `q` key and the drawing.

use super::kit_tests::*;
use crate::git::GitPanel;
use crate::ports::*;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::list::Op;

type H = iyakki_ui_sdk::host::Host<PanelApp<GitPanel>>;

fn setup() -> (MemGitKeys, H) {
    let m = MemGitKeys::new();
    m.set_rows(vec![
        GitRow::Conn { id: "work".into(), name: "work".into(), detail: "https://git.example.org . admin".into(), tested: None, default: false, notes: vec![] },
        GitRow::Key { id: "deploy".into(), fingerprint: "SHA256:Zm9vYmFy".into(), public: "ssh-ed25519 AAAAC3 deploy@iyakki".into(), short: "ed25519 Zm9vYmFy...".into(), passphrase: false, remembered: false, used_by: vec![] },
    ]);
    let h = host(GitPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// The picture's region (its action is 0: it is not pressed), found by its name.
fn qr_named(h: &mut H) -> Option<()> {
    h.record().ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name == "QR code of the public key").then_some(()) } else { None })
}

fn dark_modules(h: &mut H) -> usize {
    h.record().ops.iter().filter(|o| matches!(o, Op::Rect(r, _) if (r.w - r.h).abs() < 0.01 && r.w >= 1.0 && r.w <= 12.0)).count()
}

#[test]
fn the_q_key_shows_the_qr_of_the_chosen_keys_public_half_and_a_second_press_hides_it() {
    let (m, mut h) = setup();
    press(&mut h, UiKey::Down); // the key row
    assert!(qr_named(&mut h).is_none(), "nothing before the press");
    key(&mut h, 'q');
    assert!(qr_named(&mut h).is_some(), "a named picture");
    assert_eq!(m.qr_asked(), vec!["ssh-ed25519 AAAAC3 deploy@iyakki".to_string()], "the port made it from the public text, never from the private half");
    assert!(dark_modules(&mut h) > 10, "modules are drawn");
    key(&mut h, 'q');
    assert!(qr_named(&mut h).is_none());
}

#[test]
fn on_a_connection_or_with_no_rows_the_key_says_to_choose_a_key_and_draws_nothing() {
    let (_, mut h) = setup();
    key(&mut h, 'q');
    assert!(qr_named(&mut h).is_none());
    assert!(h.app.p.status().is_some_and(|s| !s.0 && s.1.contains("key")), "{:?}", h.app.p.status());
}

#[test]
fn the_button_does_the_same_as_the_key_and_a_port_that_cannot_make_one_says_so() {
    let (m, mut h) = setup();
    press(&mut h, UiKey::Down);
    tap(&mut h, "More (deploy)");
    tap(&mut h, "QR of public key (deploy)");
    assert!(qr_named(&mut h).is_some());
    m.refuse_qr();
    key(&mut h, 'q'); // off
    key(&mut h, 'q'); // on again: refused
    assert!(qr_named(&mut h).is_none());
    assert!(h.app.p.status().is_some_and(|s| !s.0 && s.1.contains("QR")), "{:?}", h.app.p.status());
}

#[test]
fn the_qr_fits_the_page_at_five_sizes() {
    for size in [(320, 480), (360, 740), (800, 480), (1280, 720), (1600, 900)] {
        let (_, mut h) = setup();
        let mut h2 = host(GitPanel::new(Box::new({
            let m = MemGitKeys::new();
            m.set_rows(vec![GitRow::Key { id: "k".into(), fingerprint: "SHA256:x".into(), public: "ssh-ed25519 AAAA k".into(), short: "s".into(), passphrase: false, remembered: false, used_by: vec![] }]);
            m
        })), size);
        let _ = &mut h;
        key(&mut h2, 'q');
        let l = h2.record();
        let r = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == "QR code of the public key").then_some(*r) } else { None });
        let r = r.unwrap_or_else(|| panic!("no QR at {size:?}"));
        assert!(r.x >= 0.0 && r.right() <= size.0 as f32 + 0.5, "{r:?} inside the width at {size:?}");
    }
}
