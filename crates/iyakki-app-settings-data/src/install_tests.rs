//! The Install panel on the in-memory port: administrators only, the disks and why one is refused, the plan, the partition table choice, the erase that needs the
//! drive name and its size typed exactly, the polled progress, and the end result or failure on the page.

use super::kit_tests::*;
use crate::install::InstallPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

fn ins(admin: bool) -> (MemInstall, H<InstallPanel>) {
    let m = MemInstall::new(admin);
    let h = host(InstallPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_panel_is_for_administrators_not_in_the_cloud_and_keeps_the_install_tools() {
    let p = InstallPanel::new(Box::new(MemInstall::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("install", "InstallPort", "Install to disk"));
    assert!(p.gate().admin_only && p.gate().hidden_in_cloud);
    let t = p.tool_specs();
    for n in ["install_disk_plan", "install_to_disk"] {
        assert!(t.iter().any(|x| x.name == n), "{n}");
    }
    assert!(!t.iter().find(|x| x.name == "install_to_disk").unwrap().ask && !t.iter().find(|x| x.name == "install_disk_plan").unwrap().ask, "the erase is confirmed on the screen, so the chat tool asks for nothing");
    assert!(p.summary().unwrap().contains("/dev/sda"));
}

#[test]
fn the_source_the_table_and_the_disks_with_their_refusals_are_drawn() {
    let (_m, mut h) = ins(true);
    let l = h.record();
    assert!(has_text(&l, "erases the whole disk") && has_text(&l, "Copying from /dev/sda"));
    assert!(has_text(&l, "Partition table: Auto"));
    assert!(has_text(&l, "/dev/nvme0n1") && has_text(&l, "Can be used") && has_text(&l, "Refused: it is too small"));
}

#[test]
fn nothing_to_copy_from_is_said_and_install_refuses() {
    let (m, mut h) = ins(true);
    m.set_source(Err("This system was not started from an IYAKKI stick.".into()));
    assert!(has_text(&h.record(), "not started from an IYAKKI stick"));
    key(&mut h, 'i');
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("Nothing to copy from"));
    assert!(m.started().is_empty());
}

#[test]
fn the_plan_is_shown_and_writes_nothing_and_a_refused_disk_says_why() {
    let (m, mut h) = ins(true);
    key(&mut h, 'p');
    let l = h.record();
    assert!(has_text(&l, "Erase /dev/nvme0n1") && has_text(&l, "Nothing has been written"));
    assert!(m.started().is_empty() && m.audited().is_empty());
    press(&mut h, UiKey::Down);
    key(&mut h, 'p');
    assert!(h.app.p.status().unwrap().1.contains("cannot be used: it is too small"));
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn the_partition_table_choice_goes_round_and_clears_the_plan() {
    let (_m, mut h) = ins(true);
    key(&mut h, 'p');
    key(&mut h, 't');
    assert!(h.app.p.status().unwrap().1.contains("Partition table: GPT."));
    assert!(!has_text(&h.record(), "Make an EFI partition"), "the old plan is gone");
    key(&mut h, 't');
    key(&mut h, 't');
    assert!(has_text(&h.record(), "Partition table: Auto"));
}

#[test]
fn the_disk_is_erased_only_after_its_name_and_size_are_typed_exactly() {
    let (m, mut h) = ins(true);
    key(&mut h, 'i');
    assert!(has_text(&h.record(), "ERASE it") && has_text(&h.record(), "Type the drive name (nvme0n1) to erase it"));
    fill(&mut h, &[Some("auto"), Some("off"), Some("my-pc"), Some("nvme0n1"), Some("64 GB")]);
    assert!(m.started().is_empty(), "a wrong size starts nothing");
    assert!(has_text(&h.record(), "exactly as shown"));
    fill_again(&mut h, &[None, None, None, None, Some("64.0 GB")]);
    let s = m.started();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].0, "nvme0n1");
    assert_eq!(s[0].1, InstallChoices { zram: "auto".into(), swapfile: "off".into(), hostname: "my-pc".into() });
    assert_eq!(m.audited(), vec![("install.disk".to_string(), "nvme0n1 zram=auto swapfile=off".to_string())]);
    assert!(h.app.p.status().unwrap().1.contains("Do not switch the computer off"));
}

#[test]
fn escape_on_the_erase_form_starts_nothing() {
    let (m, mut h) = ins(true);
    key(&mut h, 'i');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open() && m.started().is_empty() && m.audited().is_empty());
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_plan_install_or_restart() {
    let (m, mut h) = ins(false);
    for c in ['i', 'p', 'b'] {
        key(&mut h, c);
        assert!(!h.app.p.modal_open(), "{c}");
        assert!(h.app.p.status().unwrap().1.contains("Only administrators can install"), "{c}");
    }
    assert!(m.started().is_empty() && m.audited().is_empty() && m.restarts() == 0);
    assert!(!has_text(&h.record(), "Install..."), "the button is not drawn for them");
}

#[test]
fn progress_comes_from_the_port_on_every_beat_and_the_end_is_shown() {
    let (m, mut h) = ins(true);
    key(&mut h, 'i');
    fill(&mut h, &[None, None, None, Some("nvme0n1"), Some("64.0 GB")]);
    m.set_running("Copying the system", 25, 100);
    h.tick(5);
    assert!(has_text(&h.record(), "Copying the system 25%") && has_text(&h.record(), "do not switch the computer off"));
    m.finish(Ok("IYAKKI is installed on /dev/nvme0n1. Remove the USB stick and restart.".into()));
    h.tick(10);
    let l = h.record();
    assert!(has_text(&l, "IYAKKI is installed") && !has_text(&l, "Copying the system 25%"));
    assert!(h.app.p.status().unwrap().0);
}

#[test]
fn an_installation_that_fails_says_why() {
    let (m, mut h) = ins(true);
    m.set_running("Copying", 1, 10);
    h.tick(5);
    m.finish(Err("The disk stopped answering.".into()));
    h.tick(10);
    assert!(has_text(&h.record(), "The disk stopped answering."));
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn restart_asks_first_and_the_power_right_is_checked() {
    let (m, mut h) = ins(true);
    key(&mut h, 'b');
    assert_eq!(m.restarts(), 0);
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.restarts(), 1);
    m.set_power(false);
    key(&mut h, 'b');
    assert!(h.app.p.status().unwrap().1.contains("may not restart"));
}

#[test]
fn the_page_draws_at_five_sizes_with_the_erase_form_open() {
    for size in SIZES {
        let (_m, mut h) = ins(true);
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'i');
        let l = h.record();
        assert!(has_text(&l, "ERASE it") && big_enough(&l), "{size:?}");
    }
}

/// F-SDK-2900 (test first): the Install page's readings and its switch and restart as chat tools. Erasing a disk is confirmed on the screen (the drive name and
/// its size are typed there), so the erase tool says where and starts nothing; the plan is a reading for administrators; a disk that cannot be used says why.
#[test]
fn the_install_tools_read_the_disks_and_plans_and_erase_nothing_from_chat() {
    let m = MemInstall::new(true);
    let mut p = InstallPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let names: Vec<(String, bool)> = p.tool_specs().iter().map(|t| (t.name.clone(), t.ask)).collect();
    let want: Vec<(String, bool)> = [("install_status", false), ("install_look", false), ("install_disk_plan", false), ("install_table_next", true), ("install_to_disk", false), ("install_restart", true)]
        .iter()
        .map(|(n, a)| (n.to_string(), *a))
        .collect();
    assert_eq!(names, want, "the page's own actions only; the erase tool refuses in words");
    let said = p.run_tool("install_status", "{}").unwrap();
    assert!(said.contains("Copying from /dev/sda") && said.contains("nvme0n1") && said.contains("Partition table: Auto"), "{said}");
    assert!(said.contains("cannot be used: it is too small"), "{said}");
    assert!(p.run_tool("install_look", "{}").unwrap().contains("looked at again"));
    assert!(p.run_tool("install_disk_plan", r#"{"disk":"sdb"}"#).unwrap_err().contains("too small"), "a disk that cannot be used says why");
    assert!(p.run_tool("install_disk_plan", r#"{"disk":"nope"}"#).unwrap_err().contains("nvme0n1"), "the refusal names the disks there are");
    assert!(p.run_tool("install_disk_plan", r#"{"disk":"nvme0n1"}"#).is_ok());
    let said = p.run_tool("install_table_next", "{}").unwrap();
    assert!(said.contains("GPT"), "{said}");
    let said = p.run_tool("install_to_disk", r#"{"disk":"nvme0n1"}"#).unwrap_err();
    assert!(said.contains("on the screen"), "{said}");
    assert!(m.started().is_empty(), "nothing is erased from chat");
    assert_eq!(m.restarts(), 0);
    m.set_power(false);
    assert!(p.run_tool("install_restart", "{}").unwrap_err().contains("may not restart"));
    m.set_power(true);
    p.run_tool("install_restart", "{}").unwrap();
    assert_eq!(m.restarts(), 1);
}

/// F-SDK-2900 (test first): a person who is not an administrator gets the page's refusal in words for the plan and the restart.
#[test]
fn a_plan_or_a_restart_by_a_person_who_is_not_an_administrator_is_refused_in_words() {
    let m = MemInstall::new(false);
    let mut p = InstallPanel::new(Box::new(m.clone()));
    assert!(p.run_tool("install_disk_plan", r#"{"disk":"nvme0n1"}"#).unwrap_err().contains("Only administrators"));
    m.set_power(true);
    assert!(p.run_tool("install_restart", "{}").unwrap_err().contains("Only administrators"));
    assert_eq!(m.restarts(), 0);
    assert!(p.run_tool("install_nothing", "{}").unwrap_err().contains("no tool"));
}

// F-SDK-9976 (test first): the erase form is not opened with empty words to type when the core did not give the disk's name and size.
#[test]
fn a_disk_whose_confirmation_words_the_core_did_not_give_is_said_and_no_erase_form_opens() {
    let (m, mut h) = ins(true);
    m.refuse_confirm_words(true);
    key(&mut h, 'i');
    assert!(!h.app.p.modal_open(), "no form with empty words");
    let (ok, text) = h.app.p.status().expect("a sentence");
    assert!(!ok && text.contains("The core did not answer") && text.contains("nothing was changed"), "{text}");
    assert!(m.started().is_empty());
    m.refuse_confirm_words(false);
    key(&mut h, 'i');
    assert!(h.app.p.modal_open(), "with the words readable the form opens as before");
}
