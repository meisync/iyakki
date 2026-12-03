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
    assert!(p.tool_specs().is_empty(), "the old page had no chat tool of its own");
    let m = MemGitKeys::new();
    m.set_rows(rows());
    assert_eq!(GitPanel::new(Box::new(m)).summary().unwrap(), "1 connection(s), 1 SSH key(s)");
}

#[test]
fn a_key_is_made_in_a_form_that_stays_open_with_the_reason_when_the_port_refuses() {
    let (m, mut h) = git(false);
    assert!(has_text(&h.record(), "No connections or keys yet"));
    key(&mut h, 'n');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::NewKey));
    typ(&mut h, "work");
    enter(&mut h);
    enter(&mut h);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls(), vec!["generate work me@iyakki".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Made the key work"));
    assert!(has_text(&h.record(), "key  work"), "the page lists it");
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
    tap(&mut h, "key  deploy");
    let l = h.record();
    assert!(has_text(&l, "Public key of deploy") && has_text(&l, "ssh-ed25519 AAAAC3 deploy@iyakki") && has_text(&l, "short form: ed25519 Zm9vYmFy..."));
    key(&mut h, 'c');
    assert_eq!(m.copied(), vec!["ssh-ed25519 AAAAC3 deploy@iyakki".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Copied the public key"));
    tap(&mut h, "Copy public key");
    assert_eq!(m.copied().len(), 2, "the button does the same");
}

#[test]
fn a_passphrase_is_asked_for_a_key_that_has_one_and_a_wrong_one_is_refused_in_the_form() {
    let (m, mut h) = git(true);
    tap(&mut h, "key  deploy");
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
    tap(&mut h, "key  deploy");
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
    assert!(!has_text(&h.record(), "key  deploy"));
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
    tap(&mut h, "host github.com");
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
    tap(&mut h, "host github.com");
    key(&mut h, 'x');
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(!m.calls().iter().any(|c| c.starts_with("rule-remove")));
    key(&mut h, 'x');
    confirm(&mut h);
    assert_eq!(m.calls().last().unwrap(), "rule-remove github.com");
    assert!(!has_text(&h.record(), "host github.com"));
    tap(&mut h, "trusted  github.com");
    key(&mut h, 'f');
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.audit_lines().is_empty());
    tap(&mut h, "Forget host");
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
    assert!(has_text(&h.record(), "connection  work") && has_text(&h.record(), "not tested yet (T)"));
    key(&mut h, 'e');
    assert_eq!(h.app.p.form_open(), Some(&GitForm::Conn(Some("work".into()))));
    assert!(has_text(&h.record(), "Edit the connection"));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Make default");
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
    tap(&mut h, "key  deploy");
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
    for n in ["connection  work", "key  deploy", "host github.com", "trusted  github.com"] {
        assert!(action_of(&l, n).is_some(), "{n}");
    }
    assert!(has_text(&l, "not tested yet (T)") && has_text(&l, "used for github.com") && has_text(&l, "ssh: key deploy") && has_text(&l, "ssh-ed25519 SHA256:abc"));
    assert!(has_text(&l, "Your code and sign-in go to git.example.org"), "the first row is chosen and its notes are shown");
    press(&mut h, UiKey::Down);
    assert!(has_text(&h.record(), "Public key of deploy"));
    press(&mut h, UiKey::Up);
    assert!(!has_text(&h.record(), "Public key of deploy"));
}

#[test]
fn the_page_draws_at_five_sizes_scrolls_and_every_pressed_part_is_big_enough() {
    for size in SIZES {
        let (_m, mut h) = git(true);
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "Add connection") && has_text(&l, "connection  work"), "{size:?}");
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
