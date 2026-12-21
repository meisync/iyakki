//! The Git and SSH keys panel on the in-memory port: making and importing keys, the public half to copy, unlocking, the host table, tokens, forgetting a
//! known host, the connections (add, edit, test, default, remove), the type-the-name confirmations, secrets that are never drawn, and the page at five sizes.

use std::path::Path;

use super::kit_tests::*;
use crate::git::{GitForm, GitPanel};
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<GitPanel>>;

fn rows() -> Vec<GitRow> {
    vec![
        GitRow::Conn { id: "work".into(), name: "work".into(), detail: "https://git.example.org . admin".into(), tested: None, default: false, notes: vec!["Your code and sign-in go to git.example.org (this machine's network).".into()] },
        GitRow::Key { id: "deploy".into(), fingerprint: "SHA256:Zm9vYmFy".into(), public: "ssh-ed25519 AAAAC3 deploy@iyakki".into(), short: "ed25519 Zm9vYmFy...".into(), passphrase: true, remembered: false, used_by: vec!["github.com".into()] },
        GitRow::Host { host: "github.com".into(), what: "ssh: key deploy".into(), has_key: true, has_token: false },
        GitRow::Known { host: "github.com".into(), port: 22, kind: "ssh-ed25519".into(), fingerprint: "SHA256:abc".into() },
    ]
}

fn git(with_rows: bool) -> (MemGitKeys, H) {
    let m = MemGitKeys::new();
    if with_rows {
        m.set_rows(rows());
    }
    let h = host(GitPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn typ(h: &mut H, t: &str) {
    type_text(h, t);
}

fn enter(h: &mut H) {
    press(h, UiKey::Enter);
}

/// F-SDK-7804: the first three steps of the wizard "Connect Git or Gitea" with a Gitea host and a token: kind and name, address and account, sign in. Enter walks the
/// fields and the last one goes on. Step four (the test) is the test's own.
fn wizard_to_the_test(h: &mut H, name: &str, url: &str, token: &str) {
    press(h, UiKey::Right);
    press(h, UiKey::Right);
    enter(h);
    typ(h, name);
    enter(h);
    typ(h, url);
    enter(h);
    enter(h);
    enter(h);
    typ(h, token);
    enter(h);
    enter(h);
}

fn confirm(h: &mut H) {
    press(h, UiKey::Right);
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_keeps_the_old_names_its_deep_links_and_search_words() {
    let p = GitPanel::new(Box::new(MemGitKeys::new()));
    assert_eq!((p.id(), p.aliases(), p.deep_links(), p.port(), p.title().as_str()), ("gitkeys", &["git"][..], &["git:add"][..], "GitKeysPort", "Git and SSH keys"));
    assert!(!p.gate().admin_only, "listed for accounts the host lets use the IDE");
    assert!(p.keywords().contains("ed25519") && p.keywords().contains("known hosts") && p.keywords().contains("passphrase"));
    assert!(p.runs_tools() && p.tool_specs().len() == 16, "the page has its own chat tools now (F-SDK-2900)");
    let m = MemGitKeys::new();
    m.set_rows(rows());
    assert_eq!(GitPanel::new(Box::new(m)).summary().unwrap(), "1 connection(s), 1 SSH key(s)");
}

#[test]
fn a_key_is_made_in_a_form_that_stays_open_with_the_reason_when_the_port_refuses() {
    let (m, mut h) = git(false);
    assert!(has_text(&h.record(), "No connections or keys yet"));
    assert!(has_text(&h.record(), "Choose Add connection to connect Git or Gitea, or Import key to bring in a key you already use."), "the empty line names the buttons, with no key letters");
    key(&mut h, 'n');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::NewKey));
    typ(&mut h, "work");
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls(), vec!["generate work me@iyakki".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Made the key work"));
    assert!(has_text(&h.record(), "work"), "the page lists it");
    key(&mut h, 'n');
    typ(&mut h, "work");
    enter(&mut h);
    enter(&mut h);
    assert!(h.app.p.modal_open(), "the form stays open with the error");
    assert!(has_text(&h.record(), "exists already"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && m.rows().len() == 1, "Esc leaves the form, no second key");
}

#[test]
fn a_key_is_imported_from_text_or_from_a_file_and_a_bad_one_is_refused_plainly_and_never_drawn() {
    let (m, mut h) = git(false);
    key(&mut h, 'i');
    typ(&mut h, "imp");
    enter(&mut h);
    typ(&mut h, "-----BEGIN OPENSSH PRIVATE KEY----- abc");
    enter(&mut h);
    typ(&mut h, "s3cret-pass");
    assert!(!has_text(&h.record(), "s3cret-pass"), "a typed passphrase is drawn as bullets");
    enter(&mut h);
    press(&mut h, UiKey::Right);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls(), vec!["import imp text pass=true remember=true".to_string()]);
    assert!(!has_text(&h.record(), "PRIVATE KEY"), "only the public half is ever on the page");
    // a file the account may read
    key(&mut h, 'i');
    typ(&mut h, "fromfile");
    enter(&mut h);
    typ(&mut h, "/keys/id_ed25519");
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert_eq!(m.calls().last().unwrap(), "import fromfile file pass=false remember=false");
    // nonsense is refused with the reason and the form stays
    key(&mut h, 'i');
    typ(&mut h, "bad");
    enter(&mut h);
    typ(&mut h, "hello");
    for _ in 0..3 {
        enter(&mut h);
    }
    assert!(h.app.p.modal_open() && has_text(&h.record(), "not an OpenSSH private key"));
}

#[test]
fn the_public_key_is_copied_and_never_the_private_half_and_a_wrong_row_says_what_to_choose() {
    let (m, mut h) = git(true);
    key(&mut h, 'c');
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("Choose a key first"), "the first row is a connection");
    tap(&mut h, "deploy");
    let l = h.record();
    assert!(has_text(&l, "Public key (add this to the git site)") && has_text(&l, "ssh-ed25519 AAAAC3 deploy@iyakki") && has_text(&l, "Short form: ed25519 Zm9vYmFy..."));
    key(&mut h, 'c');
    assert_eq!(m.copied(), vec!["ssh-ed25519 AAAAC3 deploy@iyakki".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Copied the public key"));
    tap(&mut h, "Copy public key (deploy)");
    assert_eq!(m.copied().len(), 2, "the button does the same");
}

#[test]
fn a_passphrase_is_asked_for_a_key_that_has_one_and_a_wrong_one_is_refused_in_the_form() {
    let (m, mut h) = git(true);
    tap(&mut h, "deploy");
    key(&mut h, 'u');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Passphrase("deploy".into())));
    typ(&mut h, "wrong");
    enter(&mut h);
    enter(&mut h);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "does not open the key"));
    press(&mut h, UiKey::Up);
    for _ in 0.."wrong".len() {
        press(&mut h, UiKey::Backspace);
    }
    typ(&mut h, "right");
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open() && h.app.p.status().unwrap().0);
    assert_eq!(m.calls().last().unwrap(), "unlock deploy false");
    m.set_rows(vec![GitRow::Key { id: "plain".into(), fingerprint: "SHA256:x".into(), public: "ssh-ed25519 B".into(), short: "s".into(), passphrase: false, remembered: false, used_by: vec![] }]);
    h.app.p.reload();
    key(&mut h, 'u');
    assert!(h.app.p.status().unwrap().1.contains("no passphrase") && !h.app.p.modal_open());
}

#[test]
fn deleting_a_key_needs_its_name_typed_and_a_wrong_name_deletes_nothing() {
    let (m, mut h) = git(true);
    tap(&mut h, "deploy");
    key(&mut h, 'd');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::DeleteKey("deploy".into())));
    typ(&mut h, "other");
    enter(&mut h);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Type deploy exactly"));
    assert!(!m.calls().iter().any(|c| c.starts_with("delete")));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'd');
    typ(&mut h, "deploy");
    enter(&mut h);
    assert_eq!(m.calls().last().unwrap(), "delete deploy");
    assert!(action_of(&h.record(), "More (deploy)").is_none(), "the key card is gone");
    key(&mut h, 'd');
    assert!(!h.app.p.modal_open() && !h.app.p.status().unwrap().0, "the chosen row is no key now");
}

#[test]
fn a_host_is_given_a_key_or_a_token_and_the_secret_is_kept_out_of_every_frame() {
    let (m, mut h) = git(false);
    key(&mut h, 'h');
    assert!(h.app.p.status().unwrap().1.contains("Make or import a key first") && !h.app.p.modal_open());
    m.set_rows(rows());
    h.app.p.reload();
    tap(&mut h, "github.com");
    key(&mut h, 'h');
    assert!(has_text(&h.record(), "Which key does a git host use?"));
    enter(&mut h);
    enter(&mut h);
    assert_eq!(m.calls().last().unwrap(), "hostkey github.com deploy", "the host of the chosen row is filled in and the first key chosen");
    key(&mut h, 't');
    press(&mut h, UiKey::Tab);
    typ(&mut h, "bot");
    press(&mut h, UiKey::Tab);
    typ(&mut h, "tok-123456");
    let l = h.record();
    assert!(!has_text(&l, "tok-123456"), "a token is drawn as bullets");
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls().last().unwrap(), "token github.com bot len=10");
    assert!(!has_text(&h.record(), "tok-123456") && !h.app.p.status().unwrap().1.contains("tok-123456"));
}

#[test]
fn a_host_rule_is_removed_and_a_known_host_forgotten_only_after_a_question_and_the_forget_is_audited() {
    let (m, mut h) = git(true);
    key(&mut h, 'x');
    assert!(h.app.p.status().unwrap().1.contains("Choose a host rule first"));
    tap(&mut h, "github.com");
    key(&mut h, 'x');
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(!m.calls().iter().any(|c| c.starts_with("rule-remove")));
    key(&mut h, 'x');
    confirm(&mut h);
    assert_eq!(m.calls().last().unwrap(), "rule-remove github.com");
    assert!(action_of(&h.record(), "More (github.com)").is_none(), "the rule card is gone");
    tap(&mut h, "trusted github.com");
    key(&mut h, 'f');
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.audit_lines().is_empty());
    tap(&mut h, "More (trusted github.com)");
    tap(&mut h, "Forget host (trusted github.com)");
    confirm(&mut h);
    assert_eq!(m.calls().last().unwrap(), "forget github.com:22");
    assert_eq!(m.audit_lines(), vec![("git.host.forget".to_string(), "github.com:22".to_string())]);
    key(&mut h, 'f');
    assert!(h.app.p.status().unwrap().1.contains("Choose a known host first"), "nothing is chosen now or it is not a known host");
}

#[test]
fn a_connection_is_added_edited_made_the_default_and_removed_by_typing_its_name() {
    let (m, mut h) = git(false);
    key(&mut h, 'a');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(0)));
    wizard_to_the_test(&mut h, "work", "https://git.example.org", "ghp_secret");
    assert!(!has_text(&h.record(), "ghp_secret"), "the token is never drawn");
    // step four: the host's own API is asked before anything is stored
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(3)));
    assert_eq!(m.calls().last().unwrap(), "test-spec work https://git.example.org method=0 token=true");
    m.finish_test("", Ok("Signed in as admin; can read and write repositories.".into()));
    h.tick(100);
    enter(&mut h);
    // step five: both fields empty skip the commit identity; Enter, Enter (name, then email) saves
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(4)));
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls().last().unwrap(), "conn-save None work https://git.example.org method=0 token=true");
    assert!(has_text(&h.record(), "work") && has_text(&h.record(), "Not tested yet"));
    key(&mut h, 'e');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Conn(Some("work".into()))));
    assert!(has_text(&h.record(), "Edit the connection"));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "More (work)");
    tap(&mut h, "Make default (work)");
    assert_eq!(m.calls().last().unwrap(), "default work");
    assert!(has_text(&h.record(), "default"));
    key(&mut h, 'R');
    typ(&mut h, "wrong");
    enter(&mut h);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Type work exactly"));
    for _ in 0.."wrong".len() {
        press(&mut h, UiKey::Backspace);
    }
    typ(&mut h, "work");
    enter(&mut h);
    assert_eq!(m.calls().last().unwrap(), "conn-remove work");
    assert!(m.rows().is_empty());
    // a connection with no name is refused with the reason, on the first step
    key(&mut h, 'a');
    enter(&mut h);
    enter(&mut h);
    assert!(h.app.p.modal_open() && h.app.p.form_error().is_some_and(|e| e.contains("needs a name")), "{:?}", h.app.p.form_error());
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(0)));
}

// ---- F-SDK-7804: the wizard (four steps: kind, where, sign in, test; the old page had a fifth for the commit name, which the host's git keeps)

#[test]
fn the_wizard_goes_back_one_step_with_esc_keeps_what_was_typed_and_cancels_on_the_first_step_without_storing_anything() {
    let (m, mut h) = git(false);
    key(&mut h, 'a');
    assert!(has_text(&h.record(), "step 1 of 5"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Right);
    enter(&mut h);
    typ(&mut h, "home");
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(1)));
    assert!(has_text(&h.record(), "step 2 of 5"));
    typ(&mut h, "https://gitlab.example.org");
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(0)), "Esc goes back one step");
    // the name typed on the first step is still there
    assert!(has_text(&h.record(), "home"), "{:?}", h.record().texts());
    enter(&mut h);
    enter(&mut h);
    assert!(has_text(&h.record(), "https://gitlab.example.org"), "the address typed before going back is kept");
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open(), "Esc on the first step ends the wizard");
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save") && !c.starts_with("test-spec")), "nothing was stored or tested: {:?}", m.calls());
}

#[test]
fn a_bad_address_and_a_missing_token_or_key_are_refused_in_words_on_their_own_step() {
    let (_m, mut h) = git(false);
    key(&mut h, 'a');
    enter(&mut h);
    typ(&mut h, "work");
    enter(&mut h);
    // step two: an address that is not a web address
    typ(&mut h, "git.example.org");
    enter(&mut h);
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(1)));
    assert!(h.app.p.form_error().is_some_and(|e| e.contains("http:// or https://")), "{:?}", h.app.p.form_error());
    // the person goes back to the address and corrects it
    press(&mut h, UiKey::Tab);
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    for _ in 0.."git.example.org".len() {
        press(&mut h, UiKey::Backspace);
    }
    typ(&mut h, "https://git.example.org");
    enter(&mut h);
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(2)));
    // step three: a token connection with no token is refused, and so is an SSH key connection with no key named
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(2)));
    assert!(h.app.p.form_error().is_some_and(|e| e.contains("needs its token")), "{:?}", h.app.p.form_error());
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right);
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(2)));
    assert!(h.app.p.form_error().is_some_and(|e| e.contains("name of a key")), "{:?}", h.app.p.form_error());
}

#[test]
fn the_test_step_says_the_plain_http_risk_shows_a_failed_test_and_saves_only_on_save_anyway() {
    let (m, mut h) = git(false);
    key(&mut h, 'a');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    enter(&mut h);
    typ(&mut h, "lab");
    enter(&mut h);
    typ(&mut h, "http://192.168.1.5:3000");
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    typ(&mut h, "tok-1");
    enter(&mut h);
    enter(&mut h);
    assert!(h.app.p.form_note().is_some_and(|n| n.contains("plain http") && n.contains("unencrypted")), "{:?}", h.app.p.form_note());
    // the test has not answered: Enter waits, nothing is saved
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(3)));
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save")));
    m.finish_test("", Err("The host answered 401: the token is refused.".into()));
    h.tick(100);
    assert!(h.app.p.form_note().is_some_and(|n| n.contains("did not pass") && n.contains("401")), "{:?}", h.app.p.form_note());
    assert!(has_text(&h.record(), "Next anyway"), "the button says what it does: {:?}", h.record().texts());
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(4)), "a failed test still goes on: the person decides on the last step");
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert!(m.calls().last().unwrap().starts_with("conn-save None lab http://192.168.1.5:3000"));
}

#[test]
fn a_port_that_cannot_test_before_saving_says_so_and_the_wizard_still_saves() {
    let m = MemGitKeys::new();
    m.refuse_spec_test();
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "solo", "https://git.example.org", "tok");
    assert!(h.app.p.form_note().is_some_and(|n| n.contains("Not tested") && n.contains("before it is saved")), "{:?}", h.app.p.form_note());
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert!(m.calls().last().unwrap().starts_with("conn-save None solo"));
}

#[test]
fn a_connection_test_runs_in_the_background_is_audited_and_its_answer_is_shown_when_it_arrives() {
    let (m, mut h) = git(true);
    key(&mut h, 'T');
    assert_eq!(m.calls().last().unwrap(), "test work");
    assert_eq!(m.audit_lines(), vec![("git.connect.test.start".to_string(), "work https://git.example.org".to_string())]);
    assert!(h.app.p.status().unwrap().1.contains("Testing work"));
    key(&mut h, 'T');
    assert!(h.app.p.status().unwrap().1.contains("still running") && m.calls().iter().filter(|c| c.starts_with("test")).count() == 1);
    h.tick(100);
    assert!(h.app.p.status().unwrap().1.contains("still running"), "no answer yet: still waiting");
    m.finish_test("work", Err("work: the host answered 401 (the token is refused)".into()));
    h.tick(200);
    assert_eq!(h.app.p.status(), Some(&(false, "work: the host answered 401 (the token is refused)".to_string())));
    key(&mut h, 'T');
    m.finish_test("work", Ok("work: signed in as admin".into()));
    h.tick(300);
    assert_eq!(h.app.p.status(), Some(&(true, "work: signed in as admin".to_string())));
    tap(&mut h, "deploy");
    key(&mut h, 'T');
    assert!(h.app.p.status().unwrap().1.contains("Choose a connection first"));
}

#[test]
fn the_deep_link_git_add_opens_the_connection_form_and_esc_closes_the_form_before_it_leaves_the_page() {
    let (_m, mut h) = git(false);
    h.app.p.open_item("git:add");
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(0)));
    assert!(has_text(&h.record(), "Connect Git or Gitea"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    h.app.p.open_item("matrix:add");
    assert!(!h.app.p.modal_open(), "an item that is not this page's changes nothing");
}

#[test]
fn up_and_down_choose_a_row_and_the_page_lists_connections_keys_host_rules_and_known_hosts() {
    let (_m, mut h) = git(true);
    let l = h.record();
    for n in ["work", "deploy", "github.com", "trusted github.com"] {
        assert!(action_of(&l, n).is_some(), "{n}");
    }
    assert!(has_text(&l, "Not tested yet") && has_text(&l, "used for github.com") && has_text(&l, "ssh: key deploy") && has_text(&l, "ssh-ed25519 SHA256:abc"));
    assert!(has_text(&l, "Your code and sign-in go to git.example.org"), "the first row is chosen and its notes are shown");
    press(&mut h, UiKey::Down);
    assert!(has_text(&h.record(), "Public key (add this to the git site)"));
    press(&mut h, UiKey::Up);
    assert!(!has_text(&h.record(), "Public key (add this to the git site)"));
}

#[test]
fn the_page_draws_at_five_sizes_scrolls_and_every_pressed_part_is_big_enough() {
    for size in SIZES {
        let (_m, mut h) = git(true);
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "Add connection") && has_text(&l, "work"), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        for _ in 0..40 {
            h.event(&iyakki_ui_sdk::event::UiEvent::Wheel(-3));
        }
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'n');
        let f = h.record();
        assert!(has_text(&f, "Generate") && big_enough(&f), "{size:?}: the form");
        press(&mut h, UiKey::Esc);
        let (_e, mut empty) = git(false);
        empty.resize(size.0 as f32, size.1 as f32);
        assert!(has_text(&empty.record(), "No connections or keys yet"), "{size:?}");
    }
}

#[test]
fn the_first_frame_matches_its_golden_file() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let (_m, mut h) = git(true);
    h.resize(800.0, 480.0);
    let got = h.record().to_text();
    let file = dir.join("git_800x480.txt");
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the Git frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

/// F-SDK-7804 (fifth step): after the test step, the wizard asks the name and email of commits. Save on this step stores the connection (the test answered and
/// passed here). Written test first: before the fifth step existed the test step saved and nothing asked for the name of a commit.
#[test]
fn the_wizard_asks_the_name_and_email_of_commits_on_its_fifth_step_before_it_saves() {
    let m = MemGitKeys::new();
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "lab", "https://git.example.org", "tok");
    m.finish_test("", Ok("Signed in as ada".into()));
    h.tick(100);
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(4)), "the test step goes on to the fifth step");
    assert!(has_text(&h.record(), "step 5 of 5"), "{:?}", h.record().texts());
    typ(&mut h, "Ada Lovelace");
    enter(&mut h);
    typ(&mut h, "ada@example.org");
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    let calls = m.calls();
    let id = calls.iter().position(|c| c == "identity Ada Lovelace ada@example.org").expect("the commit identity is asked of the port");
    let save = calls.iter().position(|c| c.starts_with("conn-save None lab")).expect("the connection is saved");
    assert!(id < save, "the identity is set before the connection is stored: {calls:?}");
}

/// F-SDK-7804 (fifth step): an email that is not an address is refused on its own step and nothing is stored; a name with no email is refused too.
#[test]
fn a_commit_email_that_is_not_an_address_is_refused_on_its_step_and_nothing_is_saved() {
    let m = MemGitKeys::new();
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "lab", "https://git.example.org", "tok");
    m.finish_test("", Ok("ok".into()));
    h.tick(100);
    enter(&mut h);
    typ(&mut h, "Ada");
    enter(&mut h);
    typ(&mut h, "ada-at-example");
    enter(&mut h);
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Wizard(4)));
    assert!(h.app.p.form_error().is_some_and(|e| e.contains("@")), "{:?}", h.app.p.form_error());
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save") && !c.starts_with("identity")), "{:?}", m.calls());
}

/// F-SDK-7804 (fifth step): a port that cannot set the identity says so on the form and the connection is not stored; leaving both fields empty skips it.
#[test]
fn a_port_that_cannot_set_the_commit_identity_says_so_and_stores_nothing_and_empty_fields_skip_it() {
    let m = MemGitKeys::new();
    m.refuse_identity();
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "lab", "https://git.example.org", "tok");
    m.finish_test("", Ok("ok".into()));
    h.tick(100);
    enter(&mut h);
    typ(&mut h, "Ada");
    enter(&mut h);
    typ(&mut h, "ada@example.org");
    enter(&mut h);
    assert!(h.app.p.modal_open(), "the form stays open");
    assert!(h.app.p.form_error().is_some_and(|e| e.contains("cannot")), "{:?}", h.app.p.form_error());
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save")), "{:?}", m.calls());
    // the same wizard without the identity: both fields empty skip the step's question (Enter, Enter, Enter: test, name, email)
    let m2 = MemGitKeys::new();
    m2.refuse_identity();
    let mut h2 = host(GitPanel::new(Box::new(m2.clone())), TALL);
    key(&mut h2, 'a');
    wizard_to_the_test(&mut h2, "lab", "https://git.example.org", "tok");
    m2.finish_test("", Ok("ok".into()));
    h2.tick(100);
    enter(&mut h2);
    enter(&mut h2);
    enter(&mut h2);
    assert!(!h2.app.p.modal_open());
    assert!(m2.calls().last().unwrap().starts_with("conn-save None lab"));
}

/// F-SDK-2900 (test first): the Git and SSH keys page as chat tools. A read lists what the page lists (never a private key or a token) and starts nothing; a change
/// asks and goes through the port's own call with the page's words; the names the page asks the person to type are the approval card's job here; a token,
/// a passphrase, an import and a whole connection form are typed on the page only, so those tools say where to type them and change nothing.
#[test]
fn the_tools_list_the_keys_and_connections_and_change_them_through_the_port() {
    let (m, mut h) = git(true);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let names: Vec<(String, bool)> = p.tool_specs().iter().map(|t| (t.name.clone(), t.ask)).collect();
    let want: Vec<(String, bool)> = [
        ("git_connections_status", false),
        ("git_key_public", false),
        ("git_connection_test", false),
        ("git_key_generate", true),
        ("git_key_delete", true),
        ("git_host_key_set", true),
        ("git_host_rule_remove", true),
        ("git_known_forget", true),
        ("git_connection_default", true),
        ("git_connection_remove", true),
        ("git_token_set", false),
        ("git_key_import", false),
        ("git_key_passphrase", false),
        ("git_cluster_gitea_status", false),
        ("git_cluster_gitea_connect", true),
        ("git_connection_save", false),
    ]
    .iter()
    .map(|(n, a)| (n.to_string(), *a))
    .collect();
    assert_eq!(names, want, "every action of the page is a tool; the ones that change something ask");
    let said = p.run_tool("git_connections_status", "{}").unwrap();
    assert!(said.contains("work") && said.contains("https://git.example.org") && said.contains("deploy") && said.contains("SHA256:Zm9vYmFy"), "{said}");
    assert!(said.contains("github.com") && said.contains("SHA256:abc"), "the host rules and the trusted hosts: {said}");
    assert!(!said.contains("PRIVATE") && !said.contains("token="), "no private half, no token");
    assert!(p.run_tool("git_key_public", "{}").unwrap().contains("ssh-ed25519 AAAAC3 deploy@iyakki"));
    assert!(m.calls().is_empty() && m.audit_lines().is_empty(), "a read changes nothing");
}

/// F-SDK-2900 (test first): the changes of the page through the port's calls and words, and the audit line of a connection test as the button writes it.
#[test]
fn the_changes_go_through_the_port_with_the_pages_words_and_a_refusal_says_why() {
    let (m, mut h) = git(true);
    let p = &mut h.app.p;
    let said = p.run_tool("git_connection_test", r#"{"name":"work"}"#).unwrap();
    assert!(said.contains("Testing work"), "{said}");
    assert_eq!(m.audit_lines().last(), Some(&("git.connect.test.start".to_string(), "work https://git.example.org".to_string())));
    assert!(p.run_tool("git_connection_test", r#"{"name":"nobody"}"#).unwrap_err().contains("work"), "the refusal names the connections there are");
    p.run_tool("git_key_generate", r#"{"name":"laptop"}"#).unwrap();
    assert!(m.calls().contains(&"generate laptop me@iyakki".to_string()));
    assert!(p.run_tool("git_key_generate", r#"{"name":"deploy"}"#).unwrap_err().contains("exists already"), "the port's refusal comes back as the words");
    p.run_tool("git_host_key_set", r#"{"host":"github.com","key":"deploy"}"#).unwrap();
    assert!(m.calls().contains(&"hostkey github.com deploy".to_string()));
    assert!(p.run_tool("git_host_key_set", r#"{"host":"github.com","key":"nope"}"#).unwrap_err().contains("deploy"), "the keys there are");
    assert!(p.run_tool("git_key_delete", r#"{"name":"nobody"}"#).unwrap_err().contains("The keys are deploy"), "the refusal lists the keys there are");
    p.run_tool("git_key_delete", r#"{"name":"deploy"}"#).unwrap();
    p.run_tool("git_host_rule_remove", r#"{"host":"github.com"}"#).unwrap();
    p.run_tool("git_known_forget", r#"{"host":"github.com"}"#).unwrap();
    p.run_tool("git_connection_default", r#"{"name":"work"}"#).unwrap();
    p.run_tool("git_connection_remove", r#"{"name":"work"}"#).unwrap();
    for c in ["delete deploy", "rule-remove github.com", "forget github.com:22", "default work", "conn-remove work"] {
        assert!(m.calls().contains(&c.to_string()), "{c} in {:?}", m.calls());
    }
    assert!(p.run_tool("git_key_delete", r#"{"name":"nobody"}"#).unwrap_err().contains("There is no key called nobody"));
    for t in ["git_token_set", "git_key_import", "git_key_passphrase", "git_connection_save"] {
        let said = p.run_tool(t, "{}").unwrap_err();
        assert!(said.contains("on the page"), "{t}: {said}");
    }
    assert!(p.run_tool("git_nothing", "{}").unwrap_err().contains("no tool"));
}

/// F-SDK-7804, the Platform services shortcut (red first: the kind list had no such row): the first step offers "Gitea on this computer's cluster"; going
/// on with it ends the wizard, stores and tests nothing, keeps no token, says what to do and asks the host to show the Platform services page. A plain kind
/// still walks the steps.
#[test]
fn the_wizard_offers_the_gitea_of_this_computers_cluster_and_it_leads_to_the_platform_services_page_storing_nothing() {
    let (m, mut h) = git(false);
    key(&mut h, 'a');
    for _ in 0..4 {
        press(&mut h, UiKey::Right);
    }
    assert!(has_text(&h.record(), "Gitea on this computer's cluster"), "{:?}", h.record().texts());
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open(), "the wizard is over");
    assert_eq!(h.app.p.take_open(), Some(iyakki_settings_panel::Open::Tab("platform".into())), "the Platform services page is asked for");
    assert!(h.app.p.take_open().is_none(), "asked once");
    assert!(h.app.p.status().unwrap().1.contains("Platform services"), "{:?}", h.app.p.status());
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save") && !c.starts_with("test-spec")), "nothing was stored or tested: {:?}", m.calls());
    // a plain kind still goes on to the second step
    key(&mut h, 'a');
    enter(&mut h);
    typ(&mut h, "x");
    enter(&mut h);
    assert!(has_text(&h.record(), "step 2 of 5"));
    assert!(h.app.p.take_open().is_none());
}

// ---- rows and cards (owner request 2026-12-06): a card per connection, key, host rule and trusted host; the adding is a group of rows -------------------------

#[test]
fn the_git_page_is_a_group_of_add_rows_and_a_card_per_thing_with_its_own_buttons() {
    let (_m, mut h) = git(true);
    let l = h.record();
    for n in ["Add connection", "Generate key", "Import key", "Host to key", "Test (work)", "More (work)", "Copy public key (deploy)", "More (deploy)", "More (github.com)", "More (trusted github.com)"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    assert!(action_of(&l, "Remove connection (work)").is_none() && action_of(&l, "Delete key (deploy)").is_none(), "the dangerous ones are in the menu");
}

#[test]
fn the_git_page_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let (_m, mut h) = git(true);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            iyakki_settings_panel::cardcheck::assert_laid_out(&h.record(), size, "git", 100);
        }
    }
}

// ---- F-SDK-7804, the list of the cluster's Gitea instances inside the wizard (lane L5 2026-12-06, test first) -------------------------------------------------

fn cluster() -> Vec<ClusterInstance> {
    vec![
        ClusterInstance { instance: "gitea-a".into(), title: "Home Gitea".into(), url: "http://192.0.2.10:30300".into(), problem: String::new() },
        ClusterInstance { instance: "gitea-b".into(), title: "Lab Gitea".into(), url: String::new(), problem: "IYAKKI has no token for it".into() },
    ]
}

/// The "step N of M" words of the open wizard form ("" when none).
fn step_words(h: &mut H) -> String {
    h.record().texts().iter().find_map(|t| t.find("step ").map(|i| t[i..].chars().take(11).collect::<String>())).unwrap_or_default()
}

/// Esc once or twice (the first may only leave a text field) until the step changes; returns the new step words.
fn back_one_step(h: &mut H) -> String {
    let before = step_words(h);
    for _ in 0..2 {
        press(h, UiKey::Esc);
        if step_words(h) != before {
            break;
        }
    }
    step_words(h)
}

/// Open the wizard, pick "Gitea on this computer's cluster", name it and go on to the instance step.
fn to_the_instances(h: &mut H, name: &str) {
    key(h, 'a');
    for _ in 0..4 {
        press(h, UiKey::Right);
    }
    enter(h);
    typ(h, name);
    enter(h);
}

#[test]
fn the_wizard_lists_the_instances_of_the_cluster_and_the_one_chosen_is_saved_with_its_vault_token_and_no_token_is_typed() {
    let (m, mut h) = git(false);
    m.set_cluster(cluster());
    to_the_instances(&mut h, "Home");
    let l = h.record();
    assert!(has_text(&l, "step 2 of 3") && has_text(&l, "Home Gitea"), "the first instance is shown: {:?}", l.texts());
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "Lab Gitea"), "Right shows the next instance: {:?}", h.record().texts());
    press(&mut h, UiKey::Left);
    assert!(!has_text(&l, "token") || has_text(&l, "already in your vault"), "no token is asked: {:?}", l.texts());
    assert!(h.app.p.take_open().is_none(), "the Platform services page is not asked for when there are instances to list");
    enter(&mut h);
    assert!(has_text(&h.record(), "step 3 of 3") && has_text(&h.record(), "email of commits"), "{:?}", h.record().texts());
    assert!(m.calls().iter().all(|c| !c.starts_with("cluster-save") && !c.starts_with("conn-save")), "nothing is stored before the last step: {:?}", m.calls());
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open(), "the wizard is over: {:?}", h.record().texts());
    assert!(m.calls().contains(&"cluster-save gitea-a Home".to_string()), "{:?}", m.calls());
    assert!(m.calls().iter().all(|c| !c.starts_with("conn-save") && !c.starts_with("test-spec")), "{:?}", m.calls());
}

#[test]
fn an_instance_that_cannot_be_used_is_refused_on_its_step_in_words_and_nothing_is_saved() {
    let (m, mut h) = git(false);
    m.set_cluster(cluster());
    to_the_instances(&mut h, "Lab");
    press(&mut h, UiKey::Right);
    enter(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Lab Gitea cannot be used yet: IYAKKI has no token for it."), "{:?}", l.texts());
    assert!(has_text(&l, "step 2 of 3"), "the wizard stays on its step");
    assert!(m.calls().iter().all(|c| !c.starts_with("cluster-save")), "{:?}", m.calls());
}

#[test]
fn esc_goes_back_over_the_instance_step_keeping_what_was_typed_and_a_port_that_refuses_the_save_says_so() {
    let (m, mut h) = git(false);
    m.set_cluster(cluster());
    to_the_instances(&mut h, "Home");
    enter(&mut h);
    assert_eq!(back_one_step(&mut h), "step 2 of 3", "from the commits step back to the instances: {:?}", h.record().texts());
    assert_eq!(back_one_step(&mut h), "step 1 of 5");
    assert!(has_text(&h.record(), "Home"), "back on the first step with the name kept: {:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open());
    // a port that cannot connect a cluster Gitea says so and stores nothing
    let (m2, mut h2) = git(false);
    m2.set_cluster(cluster());
    m2.refuse_cluster_save();
    to_the_instances(&mut h2, "Home");
    enter(&mut h2);
    enter(&mut h2);
    enter(&mut h2);
    assert!(h2.app.p.modal_open(), "the wizard stays open");
    assert!(h2.record().texts().join(" ").contains("cannot connect"), "{:?}", h2.record().texts());
    let _ = m;
}

#[test]
fn the_instance_step_draws_inside_the_pane_and_finger_sized_at_five_sizes_and_text_1x_and_3x() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let (m, mut h) = git(false);
            m.set_cluster(cluster());
            h.resize(size.0 as f32, size.1 as f32);
            h.text_scale = scale;
            to_the_instances(&mut h, "Home");
            let l = h.record();
            assert!(has_text(&l, "Home Gitea") && big_enough(&l), "{size:?} x{scale}: {:?}", l.texts());
            let nodes = l.a11y();
            for want in ["Next", "Cancel"] {
                let n = nodes.iter().find(|n| n.name == want).unwrap_or_else(|| panic!("no {want} at {size:?} x{scale}: {:?}", names(&l)));
                assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= size.0 as f32 + 0.5 && n.rect.y + n.rect.h <= size.1 as f32 + 0.5, "{want} leaves the pane at {size:?} x{scale}: {:?}", n.rect);
            }
        }
    }
}

#[test]
fn the_two_cluster_tools_list_the_instances_and_connect_one_by_its_id_with_a_card_and_refuse_in_words() {
    let (m, mut h) = git(false);
    m.set_cluster(cluster());
    let p = &mut h.app.p;
    let said = p.run_tool("git_cluster_gitea_status", "{}").unwrap();
    assert!(said.contains("gitea-a") && said.contains("Home Gitea") && said.contains("http://192.0.2.10:30300"), "{said}");
    assert!(said.contains("gitea-b") && said.contains("IYAKKI has no token for it"), "an instance with a problem says why: {said}");
    assert!(!said.to_lowercase().contains("token=") && m.calls().is_empty(), "a read changes nothing");
    assert!(p.run_tool("git_cluster_gitea_connect", r#"{"instance":"nope","name":"x"}"#).unwrap_err().contains("gitea-a"), "the refusal names the instances there are");
    assert!(p.run_tool("git_cluster_gitea_connect", r#"{"instance":"gitea-b","name":"Lab"}"#).unwrap_err().contains("cannot be used yet"));
    assert!(p.run_tool("git_cluster_gitea_connect", r#"{"instance":"gitea-a","name":""}"#).unwrap_err().contains("name"));
    p.run_tool("git_cluster_gitea_connect", r#"{"instance":"gitea-a","name":"Home"}"#).unwrap();
    assert!(m.calls().contains(&"cluster-save gitea-a Home".to_string()), "{:?}", m.calls());
    // a port with no cluster Gitea says so in words
    let (_e, mut h2) = git(false);
    assert!(h2.app.p.run_tool("git_cluster_gitea_status", "{}").unwrap().contains("No Gitea"));
}

// ---- KI-4000: Delete with no row chosen must not ask about the first key; test first 2026-12-10 ----

#[test]
fn delete_with_no_row_chosen_does_not_ask_about_the_first_key_but_a_chosen_key_is_asked_about() {
    let m = MemGitKeys::new();
    m.set_rows(vec![GitRow::Key { id: "deploy".into(), fingerprint: "SHA256:Zm9vYmFy".into(), public: "ssh-ed25519 AAAAC3 deploy@iyakki".into(), short: "ed25519 Zm9vYmFy...".into(), passphrase: false, remembered: false, used_by: vec![] }]);
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    h.record();
    key(&mut h, 'd');
    assert!(!h.app.p.modal_open(), "no key was chosen: no question about the first one");
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("Choose a key first"), "{:?}", h.app.p.status());
    press(&mut h, UiKey::Down);
    key(&mut h, 'd');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::DeleteKey("deploy".into())), "a chosen key is asked about");
}

// ---- D-FABLE-10 (F-SDK-7804): one fingerprint for one host and port, trusted on a hard-ask card in the wizard's test step ----

fn cert(host: &str, port: u16, fp: &str) -> CertView {
    CertView { host: host.into(), port, fingerprint: fp.into() }
}

/// The wizard up to the test step with an https address, the test refused (the certificate is not one this computer trusts) and the server showing `c`.
fn wizard_with_untrusted_cert(url: &str, c: CertView) -> (MemGitKeys, H) {
    let m = MemGitKeys::new();
    m.set_certificate(Some(c));
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "lab", url, "tok-1");
    m.finish_test("", Err("The certificate is not trusted by this computer.".into()));
    h.tick(100);
    (m, h)
}

#[test]
fn a_certificate_is_trusted_for_one_host_and_port_only_after_a_yes_and_the_yes_is_audited() {
    let (m, mut h) = wizard_with_untrusted_cert("https://git.lab.example:3443", cert("git.lab.example", 3443, "SHA256:aaaa"));
    let note = h.app.p.form_note().unwrap();
    assert!(note.contains("SHA256:aaaa") && note.contains("git.lab.example:3443") && note.contains("the t key"), "{note}");
    // nothing is pinned by looking
    key(&mut h, 't');
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Trust this certificate?"), "a card asks; {:?}", h.record().texts());
    assert!(has_text(&h.record(), "Nobody"));
    assert!(m.audit_lines().iter().all(|(a, _)| a != "git.pin"), "no yes yet");
    confirm(&mut h);
    assert_eq!(m.audit_lines().iter().filter(|(a, d)| a == "git.pin" && d == "git.lab.example:3443 SHA256:aaaa").count(), 1);
    assert!(h.app.p.form_note().unwrap().contains("only; a different certificate there is refused"), "{:?}", h.app.p.form_note());
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert!(m.calls().iter().any(|c| c == "pin git.lab.example:3443 SHA256:aaaa"), "{:?}", m.calls());
}

#[test]
fn cancel_on_the_certificate_card_pins_nothing_and_the_connection_still_saves_with_the_system_trust() {
    let (m, mut h) = wizard_with_untrusted_cert("https://git.lab.example:3443", cert("git.lab.example", 3443, "SHA256:aaaa"));
    key(&mut h, 't');
    press(&mut h, UiKey::Esc);
    assert!(m.audit_lines().iter().all(|(a, _)| a != "git.pin"));
    assert!(!h.app.p.form_note().unwrap().contains("trusted the certificate"), "{:?}", h.app.p.form_note());
    enter(&mut h);
    enter(&mut h);
    enter(&mut h);
    assert!(m.calls().iter().all(|c| !c.starts_with("pin ")), "{:?}", m.calls());
    assert!(m.calls().iter().any(|c| c.starts_with("conn-save None lab https://git.lab.example:3443")));
}

#[test]
fn no_certificate_card_without_a_certificate_to_look_at_or_for_a_passing_test() {
    let m = MemGitKeys::new(); // the port cannot show a certificate
    let mut h = host(GitPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'a');
    wizard_to_the_test(&mut h, "lab", "https://git.lab.example", "tok-1");
    m.finish_test("", Err("refused".into()));
    h.tick(100);
    key(&mut h, 't');
    assert!(!has_text(&h.record(), "Trust this certificate?"), "nothing to trust: {:?}", h.record().texts());
}

#[test]
fn a_pin_is_for_its_host_and_port_a_wrong_host_a_wrong_port_and_a_changed_certificate_are_refused_with_both_fingerprints() {
    let pin = Pin { host: "git.lab.example".into(), port: 3443, fingerprint: "SHA256:aaaa".into() };
    let shown = cert("git.lab.example", 3443, "SHA256:aaaa");
    assert_eq!(check_pin("https://git.lab.example:3443/api", &pin, &shown), Ok(()));
    let e = check_pin("https://other.example:3443", &pin, &cert("other.example", 3443, "SHA256:aaaa")).unwrap_err();
    assert!(e.contains("git.lab.example:3443") && e.contains("other.example:3443"), "{e}");
    let e = check_pin("https://git.lab.example:8443", &pin, &cert("git.lab.example", 8443, "SHA256:aaaa")).unwrap_err();
    assert!(e.contains(":3443") && e.contains(":8443"), "{e}");
    let e = check_pin("https://git.lab.example:3443", &pin, &cert("git.lab.example", 3443, "SHA256:bbbb")).unwrap_err();
    assert!(e.contains("SHA256:aaaa") && e.contains("SHA256:bbbb") && e.contains("Nothing was replaced"), "{e}");
    assert_eq!(host_and_port("https://Git.Example/x"), Some(("git.example".into(), 443)));
    assert_eq!(host_and_port("http://u:p@h:81/"), Some(("h".into(), 81)));
    assert_eq!(host_and_port("ssh://h"), None);
}

#[test]
fn the_port_refuses_to_save_a_pin_when_the_certificate_changed_and_replaces_nothing() {
    let m = MemGitKeys::new();
    m.set_certificate(Some(cert("git.lab.example", 3443, "SHA256:bbbb")));
    let spec = ConnSpec { name: "lab".into(), url: "https://git.lab.example:3443".into(), pin: Some(Pin { host: "git.lab.example".into(), port: 3443, fingerprint: "SHA256:aaaa".into() }), ..Default::default() };
    let e = m.save_connection(&spec).unwrap_err();
    assert!(e.contains("changed") && e.contains("SHA256:aaaa") && e.contains("SHA256:bbbb"), "{e}");
    assert!(m.rows().is_empty(), "nothing was saved");
    assert!(m.start_test_spec(&spec).is_err());
}
