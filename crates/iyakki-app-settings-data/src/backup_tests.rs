//! The Backup panel on the in-memory port: what is included, the nine forms and their checks, passphrases that never show, the polled progress and result, an
//! opened file and its restore, the administrator-only machine data, and a refusal or a busy engine shown on the page.

use super::kit_tests::*;
use crate::backup::BackupPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const PASS: &str = "s3cret-passphrase-xyz";

fn bk(admin: bool) -> (MemBackup, H<BackupPanel>) {
    let m = MemBackup::new(admin);
    let h = host(BackupPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn contents(same: bool) -> BackupContents {
    BackupContents { file: "my.iybak".into(), account: "owner".into(), same_account: same, summary: "9 files".into(), areas: vec![BackupArea { id: "notes".into(), label: "Your notes".into(), files: 4, bytes: 2000, skipped: None }, BackupArea { id: "flows".into(), label: "Your flows".into(), files: 1, bytes: 10, skipped: None }] }
}

fn open_file(m: &MemBackup, h: &mut H<BackupPanel>, same: bool) {
    key(h, 'o');
    fill(h, &[Some("/media/stick/my.iybak"), Some("")]);
    m.finish(Ok(("Verified my.iybak.".into(), Some(contents(same)))));
    h.tick(10);
    h.record();
}

#[test]
fn the_panel_is_for_everyone_with_the_backup_tools_of_the_old_page() {
    let p = BackupPanel::new(Box::new(MemBackup::new(false)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("backup", "BackupPort", "Backup and restore"));
    assert!(!p.gate().admin_only && p.aliases().contains(&"restore"));
    let names: Vec<String> = p.tool_specs().iter().map(|t| t.name.clone()).collect();
    for n in ["backup_status", "backup_inspect", "backup_create", "backup_restore", "backup_schedule", "backup_share_create", "backup_system_create", "backup_system_restore", "backup_incremental_create", "backup_chain_restore"] {
        assert!(names.iter().any(|x| x == n), "{n}");
    }
    assert!(!p.tool_specs().iter().find(|t| t.name == "backup_status").unwrap().ask);
    assert!(p.tool_specs().iter().find(|t| t.name == "backup_create").unwrap().ask);
}

#[test]
fn the_areas_are_listed_with_sizes_and_what_is_left_out() {
    let (_m, mut h) = bk(true);
    let l = h.record();
    assert!(has_text(&l, "Your notes") && has_text(&l, "Included"), "{:?}", names(&l));
    assert!(has_text(&l, "big file left out"));
    tap(&mut h, "Backup");
    assert!(has_text(&h.record(), "NOT encrypted"));
    let l = h.record();
    assert!(has_text(&l, "There is no scheduled backup."));
}

#[test]
fn a_backup_saves_with_its_folder_and_passphrase_audits_without_the_secret_and_the_secret_is_nowhere_on_screen() {
    let (m, mut h) = bk(true);
    key(&mut h, 'b');
    type_text(&mut h, "x");
    assert!(has_text(&h.record(), "Back up your data"));
    fill(&mut h, &[Some("/media/stick/bk"), Some(PASS), Some(PASS)]);
    let jobs = m.jobs();
    assert_eq!(jobs.len(), 1, "one job started");
    match &jobs[0] {
        BackupJob::Make { dest, areas, passphrase } => {
            assert_eq!(dest, "/media/stick/bk");
            assert_eq!(areas.len(), 4);
            assert_eq!(passphrase.as_ref().unwrap().expose(), PASS);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(m.audited(), vec![("backup.create".to_string(), "4 area(s) to /media/stick/bk, encrypted".to_string())]);
    for (a, d) in m.audited() {
        assert!(!a.contains(PASS) && !d.contains(PASS));
    }
    let l = h.record();
    assert!(!everything(&l).contains(PASS), "the passphrase is not in the frame");
    assert!(!format!("{:?}", m.jobs()).contains(PASS), "nor in the Debug text of the job");
    assert!(h.app.p.status().unwrap().1.contains("Backing up"));
}

#[test]
fn typing_a_passphrase_shows_dots_not_letters_while_the_form_is_open() {
    let (_m, mut h) = bk(true);
    key(&mut h, 'b');
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    type_text(&mut h, PASS);
    let l = h.record();
    assert!(!everything(&l).contains(PASS), "the form masks the field");
}

#[test]
fn two_different_passphrases_or_a_short_one_are_refused_on_the_form_and_nothing_starts() {
    let (m, mut h) = bk(true);
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some(PASS), Some("other-one-entirely")]);
    assert!(m.jobs().is_empty());
    assert!(h.app.p.modal_open(), "the form stays open with the reason");
    assert!(has_text(&h.record(), "The two passphrases differ."));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some("short"), Some("short")]);
    assert!(m.jobs().is_empty());
    assert!(has_text(&h.record(), "at least 8 characters"));
    assert!(!everything(&h.record()).contains("short\u{0}"));
}

#[test]
fn an_empty_passphrase_makes_a_plain_backup_and_says_so_in_the_audit() {
    let (m, mut h) = bk(true);
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    assert!(matches!(&m.jobs()[0], BackupJob::Make { passphrase: None, .. }));
    assert!(m.audited()[0].1.ends_with("not encrypted"));
}

#[test]
fn leaving_an_area_out_removes_it_from_the_backup_and_leaving_everything_out_is_refused() {
    let (m, mut h) = bk(true);
    let l = h.record();
    let notes = action_starting(&l, "Your notes").unwrap();
    h.event(&iyakki_ui_sdk::event::UiEvent::Action(notes));
    assert!(has_text(&h.record(), "left out"));
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    match &m.jobs()[0] {
        BackupJob::Make { areas, .. } => assert!(!areas.contains(&"notes".to_string()) && areas.len() == 3),
        other => panic!("{other:?}"),
    }
    let (m2, mut h2) = bk(true);
    for _ in 0..4 {
        key(&mut h2, ' ');
        press(&mut h2, UiKey::Down);
    }
    key(&mut h2, 'b');
    assert!(!h2.app.p.modal_open());
    assert!(h2.app.p.status().unwrap().1.contains("Everything is switched off"));
    assert!(m2.jobs().is_empty());
}

#[test]
fn progress_is_polled_on_each_beat_and_the_result_or_the_error_is_shown() {
    let (m, mut h) = bk(true);
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    m.set_running("Backing up", 30, 60);
    h.tick(10);
    assert!(has_text(&h.record(), "50% Backing up"), "{:?}", h.record().texts());
    key(&mut h, 's');
    assert!(m.stopped());
    m.finish(Err("The stick is full.".into()));
    h.tick(20);
    let l = h.record();
    assert!(has_text(&l, "The stick is full."));
    assert!(!has_text(&l, "50% Backing up"), "the bar is gone");
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn a_busy_engine_or_a_refusal_is_shown_and_the_form_is_kept_so_nothing_typed_is_lost() {
    let (m, mut h) = bk(true);
    m.refuse(Some("A backup job is already running."));
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    assert!(h.app.p.modal_open());
    assert!(has_text(&h.record(), "already running"));
}

#[test]
fn stop_with_nothing_running_says_so() {
    let (m, mut h) = bk(true);
    key(&mut h, 's');
    assert!(!m.stopped());
    assert!(h.app.p.status().unwrap().1.contains("No backup is running"));
}

#[test]
fn an_opened_file_lists_its_areas_and_a_restore_needs_the_word_and_the_choice() {
    let (m, mut h) = bk(true);
    open_file(&m, &mut h, true);
    let l = h.record();
    assert!(has_text(&l, "Your notes") && has_text(&l, "Restore chosen") && has_text(&l, "Skipped"));
    assert!(matches!(&m.jobs()[0], BackupJob::Open { passphrase: None, .. }));
    key(&mut h, 'r');
    assert!(h.app.p.status().unwrap().1.contains("Choose what to restore first"));
    key(&mut h, ' ');
    key(&mut h, 'r');
    fill(&mut h, &[Some("restore")]);
    assert!(has_text(&h.record(), "Type RESTORE exactly"), "the lower case word is refused");
    fill_again(&mut h, &[Some("RESTORE")]);
    assert_eq!(m.jobs().len(), 2);
    assert_eq!(m.jobs()[1], BackupJob::Restore { areas: vec!["notes".into()], other_account: false });
    assert!(m.audited().iter().any(|(a, _)| a == "backup.restore"));
}

#[test]
fn a_backup_of_another_account_asks_for_its_name_before_it_restores() {
    let (m, mut h) = bk(true);
    open_file(&m, &mut h, false);
    key(&mut h, ' ');
    key(&mut h, 'r');
    fill(&mut h, &[Some("RESTORE"), Some("somebody")]);
    assert_eq!(m.jobs().len(), 1, "wrong name: no restore job");
    assert!(has_text(&h.record(), "Type the account name"));
    fill_again(&mut h, &[Some("RESTORE"), Some("owner")]);
    assert!(matches!(m.jobs()[1], BackupJob::Restore { other_account: true, .. }));
}

#[test]
fn closing_the_file_lets_it_go_and_returns_to_the_areas() {
    let (m, mut h) = bk(true);
    open_file(&m, &mut h, true);
    key(&mut h, 'c');
    assert_eq!(m.closed(), 1);
    assert!(has_text(&h.record(), "Back up..."));
}

#[test]
fn the_machine_own_data_is_for_administrators_and_always_needs_a_passphrase() {
    let (m, mut h) = bk(false);
    key(&mut h, 'y');
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("Only an administrator"));
    key(&mut h, 'z');
    assert!(h.app.p.status().unwrap().1.contains("Only an administrator"));
    assert!(m.jobs().is_empty() && m.audited().is_empty());
    let (m, mut h) = bk(true);
    key(&mut h, 'y');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    assert!(m.jobs().is_empty(), "no passphrase, no system backup");
    fill_again(&mut h, &[None, Some(PASS), Some(PASS)]);
    assert!(matches!(&m.jobs()[0], BackupJob::System { .. }));
    assert_eq!(m.audited()[0].0, "backup.system.create");
    assert!(!everything(&h.record()).contains(PASS));
}

#[test]
fn a_system_restore_needs_the_file_the_passphrase_twice_and_the_word() {
    let (m, mut h) = bk(true);
    key(&mut h, 'z');
    fill(&mut h, &[Some("/media/s.iybak"), Some(PASS), Some(PASS), Some("nope")]);
    assert!(m.jobs().is_empty());
    fill_again(&mut h, &[None, None, None, Some("RESTORE")]);
    assert!(matches!(&m.jobs()[0], BackupJob::SystemRestore { .. }));
    assert_eq!(m.audited()[0], ("backup.system.restore".to_string(), "/media/s.iybak".to_string()));
}

#[test]
fn a_chain_restore_checks_the_area_names_and_a_link_needs_the_chain() {
    let (m, mut h) = bk(true);
    key(&mut h, 't');
    fill(&mut h, &[Some("a.iybak; b.iybak"), Some("nonsense"), Some(""), Some("RESTORE")]);
    assert!(has_text(&h.record(), "is not a backup area"));
    assert!(m.jobs().is_empty());
    fill_again(&mut h, &[None, Some("notes, flows"), None, Some("RESTORE")]);
    assert_eq!(m.jobs()[0], BackupJob::ChainRestore { chain: vec!["a.iybak".into(), "b.iybak".into()], areas: vec!["notes".into(), "flows".into()], passphrase: None });
    let (m, mut h) = bk(true);
    key(&mut h, 'l');
    fill(&mut h, &[Some("/media/x"), Some(""), Some("")]);
    assert!(m.jobs().is_empty(), "a link needs the backups so far");
    fill_again(&mut h, &[None, Some("full.iybak"), Some("")]);
    assert!(matches!(&m.jobs()[0], BackupJob::Link { chain, .. } if chain == &vec!["full.iybak".to_string()]));
}

#[test]
fn the_schedule_form_saves_checks_its_numbers_and_can_be_switched_off() {
    let (m, mut h) = bk(true);
    key(&mut h, 'h');
    fill(&mut h, &[Some("99"), None, Some("/media/x"), None, None, None, None, None]);
    assert!(has_text(&h.record(), "Days: a whole number from 1 to 31"));
    fill_again(&mut h, &[Some("7"), Some("3"), Some("/media/x"), Some("10"), Some(""), Some(""), Some(""), Some("0")]);
    assert!(m.schedule_text_enabled());
    assert_eq!(m.audited()[0].0, "backup.schedule");
    key(&mut h, 'u');
    assert!(!m.schedule_text_enabled());
    assert_eq!(m.audited()[1], ("backup.schedule".to_string(), "off".to_string()));
    key(&mut h, 'u');
    assert!(h.app.p.status().unwrap().1.contains("There is no scheduled backup"));
}

#[test]
fn a_share_backup_audits_the_address_and_never_the_passphrase() {
    let (m, mut h) = bk(true);
    key(&mut h, 'n');
    fill(&mut h, &[Some("smb://nas/backups"), Some(""), Some(PASS), Some(PASS)]);
    assert!(matches!(&m.jobs()[0], BackupJob::Share { address, .. } if address == "smb://nas/backups"));
    assert_eq!(m.audited()[0].1, "smb://nas/backups, encrypted");
    assert!(!everything(&h.record()).contains(PASS));
}

#[test]
fn escape_leaves_the_page_but_first_closes_a_form() {
    let (_m, mut h) = bk(true);
    key(&mut h, 'b');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_with_a_form_open_and_stays_usable() {
    for size in SIZES {
        let (_m, mut h) = bk(true);
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "Back up..."), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        key(&mut h, 'b');
        let l = h.record();
        assert!(has_text(&l, "Back up your data") && big_enough(&l), "{size:?}");
    }
}

// ---- the list in two short lines for a small window (F-SDK-3703)

#[test]
fn a_small_window_keeps_each_area_as_a_row_with_its_name_its_size_and_its_switch_inside_the_screen() {
    let m = MemBackup::new(true);
    let mut small = host(BackupPanel::new(Box::new(m)), (360, 740));
    let l = small.record();
    assert!(names(&l).iter().any(|n| n == "Your notes") && has_text(&l, "4 file(s), 2000 bytes"), "{:?}", names(&l));
    assert_laid_out(&mut small, (360, 740), "backup");
}

/// F-SDK-7498 (test first): a core that does not answer the list of what a backup takes is said so, and is not shown as "nothing of yours to back up"; an
/// empty answer from the core is "nothing".
#[test]
fn a_core_that_did_not_answer_the_areas_is_said_so_and_not_shown_as_nothing_to_back_up() {
    let (m, mut h) = bk(false);
    m.refuse_areas("the core socket is closed");
    let l = h.record();
    assert!(has_text(&l, "The core did not answer, so what to back up cannot be listed now. Open this page again to try again."), "{l:?}");
    assert!(!has_text(&l, "Nothing of yours to back up yet."), "a failed read is not an empty answer");
    let (m2, mut h2) = bk(false);
    m2.set_areas(vec![]);
    let l2 = h2.record();
    assert!(has_text(&l2, "Nothing of yours to back up yet."), "an empty answer is nothing");
    assert!(!has_text(&l2, "The core did not answer"));
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). The data area's form
/// frame (`page::Modals`) did not route `Gesture` to an open form, so the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let (_m, mut h) = bk(true);
    h.resize(360.0, 220.0);
    let closed = h.record();
    key(&mut h, 'b');
    let before = h.record();
    assert_ne!(closed.to_text(), before.to_text(), "b opens the back-up form");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}

// ---- F-SDK-2900 (lane LA, 2026-12-03, test first): the Backup page runs its tools through run_tool ----

#[test]
fn backup_tools_read_the_areas_and_an_unencrypted_backup_runs_with_the_pages_audit_line() {
    let m = MemBackup::new(true);
    let mut p = BackupPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let s = p.run_tool("backup_status", "{}").unwrap();
    assert!(s.contains("settings") && s.contains("recordings") && s.contains("files"), "{s}");
    assert!(m.jobs().is_empty() && m.audited().is_empty(), "a read starts nothing and audits nothing");
    let e = p.run_tool("backup_create", r#"{"folder":"/media/stick"}"#).unwrap_err();
    assert!(e.contains("passphrase") && e.contains("typed on the Backup page"), "{e}");
    assert!(m.jobs().is_empty(), "an encrypted backup needs its passphrase typed on the page");
    let said = p.run_tool("backup_create", r#"{"folder":"/media/stick","unencrypted":true}"#).unwrap();
    assert!(said.contains("Backing up"), "{said}");
    assert!(matches!(m.jobs()[0], BackupJob::Make { ref dest, passphrase: None, .. } if dest == "/media/stick"));
    assert_eq!(m.audited().last().unwrap(), &("backup.create".to_string(), "4 area(s) to /media/stick, not encrypted".to_string()));
    assert!(p.run_tool("backup_create", r#"{"unencrypted":true}"#).is_err(), "a folder is needed");
}

#[test]
fn backup_tools_switch_the_schedule_off_and_refuse_the_rest_in_words_on_the_page() {
    let m = MemBackup::new(true);
    let mut p = BackupPanel::new(Box::new(m.clone()));
    let mut sch = m.schedule();
    sch.enabled = true;
    m.save_schedule(&sch).unwrap();
    let off = p.run_tool("backup_schedule", r#"{"off":true}"#).unwrap();
    assert!(off.contains("off"), "{off}");
    assert_eq!(m.audited().last().unwrap(), &("backup.schedule".to_string(), "off".to_string()));
    let n = m.audited().len();
    assert!(p.run_tool("backup_schedule", r#"{"every_days":1}"#).unwrap_err().contains("Backup page"), "a schedule that is on needs a passphrase file on the page");
    for t in ["backup_inspect", "backup_restore", "backup_share_create", "backup_incremental_create", "backup_chain_restore", "backup_system_create", "backup_system_restore"] {
        let e = p.run_tool(t, r#"{"file":"/media/stick/x.iybak","address":"smb://h/s","folder":"/media/stick"}"#).unwrap_err();
        assert!(e.contains("Backup page"), "{t} is done on the page: {e}");
    }
    assert!(m.jobs().is_empty(), "every refusal starts nothing");
    assert_eq!(m.audited().len(), n, "every refusal audits nothing");
    assert!(p.run_tool("backup_nope", "{}").unwrap_err().contains("no tool"));
}

#[test]
fn backup_machine_tools_are_for_administrators_and_say_so() {
    let mut p = BackupPanel::new(Box::new(MemBackup::new(false)));
    assert!(p.run_tool("backup_system_create", "{}").unwrap_err().contains("administrator"));
    assert!(p.run_tool("backup_system_restore", "{}").unwrap_err().contains("administrator"));
}
