//! The Encrypted home panel on the in-memory port: the state in plain words and the buttons that follow it, each flow as masked forms (make it with the recovery
//! key shown once and typed back, open, open with the recovery key, a new key, the administrator slot, export), a move with its plan, its yes and its cancel,
//! the polled work, the assistant's one-word request, and the rule that no password and no recovery key is ever in the audit, the status, the debug text or the page.

use super::kit_tests::*;
use crate::enchome::EncHomePanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const PW: &str = "my sign-in pass 77";
const KEY: &str = "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ-2345";

fn enc() -> (MemEncHome, H<EncHomePanel>) {
    let m = MemEncHome::new();
    let h = host(EncHomePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn ask(purpose: EncPurpose) -> EncStep {
    EncStep::Ask { purpose, stage: 0, note: None, error: None }
}

fn done(text: &str) -> EncStep {
    EncStep::Done { ok: true, text: text.into() }
}

/// The main button of a question that starts on Cancel (the dangerous ones): Tab to it, Enter.
fn yes(h: &mut H<EncHomePanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

/// The main button of a question that starts on it: Enter.
fn go(h: &mut H<EncHomePanel>) {
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_keeps_its_aliases_and_the_encrypted_home_tools() {
    let p = EncHomePanel::new(Box::new(MemEncHome::new()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("enchome", "EncHomePort", "Encrypted home"));
    for a in ["encryptedhome", "encrypted", "encryption"] {
        assert!(p.aliases().contains(&a), "{a}");
    }
    let t = p.tool_specs();
    let names: Vec<&str> = t.iter().map(|x| x.name.as_str()).collect();
    for n in ["encrypted_home_status", "encrypted_home_create", "encrypted_home_unlock", "encrypted_home_new_recovery_key", "encrypted_home_set_admin_slot", "encrypted_home_move_files", "encrypted_home_export_luks2", "encrypted_home_plan_move", "encrypted_home_lock"] {
        assert!(names.contains(&n), "{n}");
    }
    assert!(!t.iter().find(|x| x.name == "encrypted_home_status").unwrap().ask && t.iter().find(|x| x.name == "encrypted_home_create").unwrap().ask);
    assert!(p.summary().unwrap().contains("not encrypted"));
}

#[test]
fn each_state_draws_its_words_and_its_own_buttons() {
    let (m, mut h) = enc();
    let l = h.record();
    assert!(has_text(&l, "Not encrypted") && has_text(&l, "Make my home encrypted") && has_text(&l, "Move my existing files") && has_text(&l, "Protected:") && has_text(&l, "Not protected:"));
    assert!(!has_text(&l, "Lock now"));
    m.set_status(|s| {
        s.state = EncState::Locked;
        s.describe = "Locked since your last sign-out.".into();
        s.container = Some("/data/enc/owner.img".into());
    });
    tap(&mut h, "More (Encrypted home)");
    tap(&mut h, "Encrypted home");
    let l = h.record();
    assert!(has_text(&l, "Encrypted and locked") && has_text(&l, "Open with recovery key") && has_text(&l, "Export as LUKS2 file") && has_text(&l, "Allow administrator slot") && has_text(&l, "/data/enc/owner.img"));
    m.set_status(|s| {
        s.state = EncState::Open;
        s.has_admin_slot = true;
        s.plain_copy = true;
        s.banner = Some("The folder was closed after a lost screen lock.".into());
    });
    let l = h.record();
    assert!(has_text(&l, "Encrypted and open") && has_text(&l, "Lock now") && has_text(&l, "Remove administrator slot") && has_text(&l, "Remove old plain copy") && has_text(&l, "closed after a lost screen lock"));
    m.set_status(|s| s.state = EncState::Damaged);
    let l = h.record();
    assert!(has_text(&l, "Damaged: cannot be opened") && !has_text(&l, "Lock now") && !has_text(&l, "Open with recovery key"));
}

#[test]
fn making_the_home_shows_the_recovery_key_once_and_it_is_checked_when_typed_back_and_never_kept() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Create), EncStep::ShowRecovery { key: Secret::new(KEY), note: None, error: None }, done("Your home is encrypted. Keep the recovery key safe.")]);
    key(&mut h, 'c');
    assert_eq!(m.begun(), vec![EncPurpose::Create]);
    assert_eq!(m.audited()[0], ("enchome.form".to_string(), "Create".to_string()));
    let l = h.record();
    assert!(has_text(&l, "Make my home encrypted") && has_text(&l, "Your sign-in password"));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text(PW.into()));
    assert!(!everything(&h.record()).contains(PW), "the password field is masked");
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    assert_eq!(m.submitted(), vec![vec![PW.to_string()]]);
    let l = h.record();
    assert!(has_text(&l, "Your recovery key") && has_text(&l, KEY) && has_text(&l, "shown only this once"), "the key is shown, once, in the form that asks for it back");
    assert!(!everything(&l).contains(PW));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text(KEY.into()));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    assert_eq!(m.submitted()[1], vec![KEY.to_string()]);
    let l = h.record();
    assert!(has_text(&l, "Your home is encrypted."));
    assert!(!everything(&l).contains(KEY) && !everything(&l).contains(PW), "after the step neither is anywhere");
    assert!(!h.app.p.status().unwrap().1.contains(KEY));
    let audit = m.audited();
    assert_eq!(audit.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["enchome.form", "enchome.step", "enchome.step", "enchome.step"]);
    for (a, d) in &audit {
        assert!(!a.contains(PW) && !d.contains(PW) && !a.contains(KEY) && !d.contains(KEY));
    }
    assert!(!format!("{:?}", EncStep::ShowRecovery { key: Secret::new(KEY), note: None, error: None }).contains(KEY));
}

#[test]
fn a_wrong_password_comes_back_on_the_same_form_with_the_reason_and_is_audited_as_failed_without_it() {
    let (m, mut h) = enc();
    m.set_status(|s| s.state = EncState::Locked);
    m.script(vec![ask(EncPurpose::Unlock), EncStep::Ask { purpose: EncPurpose::Unlock, stage: 0, note: None, error: Some("That password does not open the folder.".into()) }]);
    key(&mut h, 'u');
    fill(&mut h, &[Some("not the password")]);
    let l = h.record();
    assert!(has_text(&l, "That password does not open the folder.") && has_text(&l, "Open my encrypted home"));
    assert!(m.audited().iter().any(|a| a.0 == "enchome.step.failed" && a.1 == "That password does not open the folder."));
    assert!(!everything(&l).contains("not the password"));
}

#[test]
fn opening_with_the_recovery_key_asks_for_the_key_then_for_todays_password() {
    let (m, mut h) = enc();
    m.set_status(|s| s.state = EncState::Locked);
    m.script(vec![ask(EncPurpose::UnlockWithRecovery), EncStep::Ask { purpose: EncPurpose::UnlockWithRecovery, stage: 1, note: None, error: None }, done("The folder is open and now uses your current password.")]);
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "Type the recovery key you wrote down"));
    fill(&mut h, &[Some(KEY)]);
    assert!(has_text(&h.record(), "Now type the password you sign in with today"));
    fill(&mut h, &[Some(PW)]);
    assert_eq!(m.submitted(), vec![vec![KEY.to_string()], vec![PW.to_string()]]);
    assert!(has_text(&h.record(), "The folder is open and now uses"));
    for (a, d) in m.audited() {
        assert!(!a.contains(KEY) && !d.contains(KEY) && !a.contains(PW) && !d.contains(PW));
    }
}

#[test]
fn the_administrator_slot_asks_for_the_password_twice_and_refuses_two_that_differ() {
    let (m, mut h) = enc();
    m.set_status(|s| s.state = EncState::Open);
    m.script(vec![ask(EncPurpose::AdminSlot { enable: true }), EncStep::Ask { purpose: EncPurpose::AdminSlot { enable: true }, stage: 1, note: None, error: None }, done("The administrator slot is on.")]);
    key(&mut h, 'a');
    assert_eq!(m.begun(), vec![EncPurpose::AdminSlot { enable: true }]);
    fill(&mut h, &[Some(PW)]);
    assert!(has_text(&h.record(), "Choose the password the administrator will use"));
    fill(&mut h, &[Some("admin-pass-one"), Some("admin-pass-two")]);
    assert!(has_text(&h.record(), "The two passwords are not the same (or empty)."));
    assert_eq!(m.submitted().len(), 1, "nothing was sent for the mismatch");
    fill_again(&mut h, &[Some("admin-pass-one"), Some("admin-pass-one")]);
    assert_eq!(m.submitted()[1], vec!["admin-pass-one".to_string()]);
    assert!(has_text(&h.record(), "The administrator slot is on."));
    m.set_status(|s| s.has_admin_slot = true);
    m.script(vec![ask(EncPurpose::AdminSlot { enable: false })]);
    key(&mut h, 'a');
    assert_eq!(m.begun()[1], EncPurpose::AdminSlot { enable: false }, "with a slot the same key removes it");
}

#[test]
fn lock_now_and_the_screen_lock_choice_are_audited() {
    let (m, mut h) = enc();
    m.set_status(|s| s.state = EncState::Open);
    key(&mut h, 'l');
    assert_eq!(m.status().state, EncState::Locked);
    assert!(m.audited().iter().any(|a| a.0 == "enchome.lock"));
    key(&mut h, 's');
    assert!(m.status().lock_with_screen);
    assert!(m.audited().iter().any(|a| a == &("enchome.lock_with_screen".to_string(), "on".to_string())));
    key(&mut h, 's');
    assert!(m.audited().iter().any(|a| a == &("enchome.lock_with_screen".to_string(), "off".to_string())));
    m.refuse(Some("The folder is in use."));
    key(&mut h, 's');
    assert!(h.app.p.status().unwrap().1.contains("The folder is in use.") && !h.app.p.status().unwrap().0);
}

#[test]
fn keys_that_do_not_fit_the_state_do_nothing() {
    let (m, mut h) = enc();
    for c in ['u', 'r', 'l', 'k', 'x'] {
        key(&mut h, c);
    }
    assert!(m.begun().is_empty() && !h.app.p.modal_open());
}

#[test]
fn moving_files_shows_the_plan_waits_for_a_yes_works_by_polling_and_can_be_cancelled() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Migrate), EncStep::MigratePlan { text: "Copy 12 files (3 MB) into the encrypted home.".into(), error: None }, EncStep::Working { words: "Moving your files into the encrypted home".into(), is_move: true }]);
    key(&mut h, 'm');
    fill(&mut h, &[Some(PW)]);
    let l = h.record();
    assert!(has_text(&l, "Copy 12 files (3 MB)"), "the plan is on the screen before anything moves");
    assert!(!m.calls().contains(&"confirm_move".to_string()));
    go(&mut h);
    assert!(m.calls().contains(&"confirm_move".to_string()));
    m.set_progress("Copying file 5 of 12");
    let l = h.record();
    assert!(has_text(&l, "Moving your files into the encrypted home...") && has_text(&l, "Copying file 5 of 12") && has_text(&l, "Cancel the move"));
    assert!(action_of(&l, "Make my home encrypted").is_none() && action_of(&l, "Move my existing files").is_none(), "only the cancel button while the move runs");
    key(&mut h, 'c');
    assert_eq!(m.cancels(), 1);
    assert!(m.audited().iter().any(|a| a.0 == "enchome.move.cancel"));
    assert!(h.app.p.working());
    m.end_working(EncStep::Done { ok: true, text: "Your files are in the encrypted home. The old copy was kept.".into() });
    h.tick(10);
    assert!(!h.app.p.working());
    assert!(has_text(&h.record(), "Your files are in the encrypted home."));
    assert!(m.audited().iter().any(|a| a == &("enchome.move".to_string(), "done".to_string())));
}

#[test]
fn a_failed_move_comes_back_to_the_plan_with_the_reason_first() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Migrate), EncStep::MigratePlan { text: "Copy 12 files.".into(), error: None }, EncStep::Working { words: "Moving".into(), is_move: true }]);
    key(&mut h, 'm');
    fill(&mut h, &[Some(PW)]);
    go(&mut h);
    m.end_working(EncStep::MigratePlan { text: "Copy 12 files.".into(), error: Some("The disk is full.".into()) });
    h.tick(5);
    let l = h.record();
    assert!(has_text(&l, "The move did not work: The disk is full.") && has_text(&l, "Copy 12 files."));
    assert!(m.audited().iter().any(|a| a.0 == "enchome.step.failed" || a.0 == "enchome.move"), "{:?}", m.audited());
}

#[test]
fn nothing_else_starts_while_a_step_works() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Create), EncStep::Working { words: "Making the folder".into(), is_move: false }]);
    key(&mut h, 'c');
    fill(&mut h, &[Some(PW)]);
    assert!(h.app.p.working());
    key(&mut h, 'c');
    key(&mut h, 'm');
    assert_eq!(m.begun().len(), 1);
    assert!(h.app.p.status().is_none() || h.app.p.status().unwrap().1.contains("still running"));
    let l = h.record();
    assert!(has_text(&l, "Making the folder...") && !has_text(&l, "Cancel the move"), "only a move can be cancelled");
    m.end_working(ShowRecoveryFor::step());
    h.tick(5);
    assert!(has_text(&h.record(), "Your recovery key"), "a working step that ends with the key brings the person back to the form");
}

struct ShowRecoveryFor;
impl ShowRecoveryFor {
    fn step() -> EncStep {
        EncStep::ShowRecovery { key: Secret::new(KEY), note: None, error: None }
    }
}

#[test]
fn removing_the_old_plain_copy_asks_first_and_is_audited() {
    let (m, mut h) = enc();
    m.set_status(|s| {
        s.state = EncState::Open;
        s.plain_copy = true;
    });
    key(&mut h, 'x');
    assert!(has_text(&h.record(), "Remove the old plain copy of your folder?"));
    press(&mut h, UiKey::Esc);
    assert!(!m.calls().contains(&"remove_plain".to_string()));
    key(&mut h, 'x');
    yes(&mut h);
    assert!(m.calls().contains(&"remove_plain".to_string()));
    assert!(m.audited().iter().any(|a| a.0 == "enchome.plain.removed"));
    assert!(!m.status().plain_copy);
}

#[test]
fn the_assistants_one_word_request_opens_the_matching_form_on_the_next_beat() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Create)]);
    m.request(EncPurpose::Create);
    h.tick(1);
    assert_eq!(m.begun(), vec![EncPurpose::Create]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Make my home encrypted"));
    // the request carries no secret: the form is the person's
    assert!(m.submitted().is_empty());
}

#[test]
fn escape_on_a_form_closes_it_and_a_second_escape_leaves() {
    let (m, mut h) = enc();
    m.script(vec![ask(EncPurpose::Create)]);
    key(&mut h, 'c');
    type_text(&mut h, PW);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open() && m.submitted().is_empty());
    assert!(!everything(&h.record()).contains(PW));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_and_its_forms_draw_at_five_sizes_with_the_recovery_key_form_open() {
    for size in SIZES {
        let (m, mut h) = enc();
        m.script(vec![ask(EncPurpose::Create), EncStep::ShowRecovery { key: Secret::new(KEY), note: None, error: None }]);
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'c');
        let l = h.record();
        assert!(has_text(&l, "Make my home encrypted") && big_enough(&l), "{size:?}");
        fill(&mut h, &[Some(PW)]);
        let l = h.record();
        assert!(has_text(&l, "Your recovery key") && big_enough(&l), "{size:?}");
    }
}
