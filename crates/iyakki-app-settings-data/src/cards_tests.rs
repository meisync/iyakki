//! The Data pages as cards and grouped rows (owner 2026-12-06): a card for the thing the page is about (the backup, the storage, the disk, the update) with one
//! main button that follows the state and the rest in the "More" menu; a card per disk, app folder or update found; plain settings as rows in one rounded group;
//! at three sizes and text 1x and 3x with nothing overlapping.

use super::kit_tests::*;
use crate::backup::BackupPanel;
use crate::cards::{menu_name, switch_name};
use crate::install::InstallPanel;
use crate::kept::*;
use crate::ports::*;
use crate::storage::StoragePanel;
use crate::updates::UpdatesPanel;
use crate::wizard::WizardPanel;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::Op;

const SIZES3: [(u32, u32); 3] = [(1280, 720), (800, 480), (360, 740)];

fn role_of<P: iyakki_settings_panel::SettingsPanel>(h: &mut H<P>, name: &str) -> Option<Role> {
    h.record().ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name).then_some(x.role) } else { None })
}

fn has_name<P: iyakki_settings_panel::SettingsPanel>(h: &mut H<P>, name: &str) -> bool {
    action_of(&h.record(), name).is_some()
}

// ---- Backup -------------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_backup_is_one_card_with_a_main_button_and_a_menu_and_what_goes_in_is_a_group_of_switches() {
    let m = MemBackup::new(true);
    let mut h = host(BackupPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_name(&mut h, "Back up... (Backup)") && has_name(&mut h, &menu_name("Backup")), "{:?}", names(&l));
    assert!(!names(&l).iter().any(|n| n == "Restore from a chain..." || n == "Machine data..."), "the rare ones are in the menu, not in a row of ten buttons");
    assert_eq!(role_of(&mut h, "Your notes"), Some(Role::Switch));
    tap(&mut h, "Your notes");
    assert!(has_text(&h.record(), "Left out"), "{:?}", h.record().texts());
    tap(&mut h, &menu_name("Backup"));
    for n in ["Open backup... (Backup)", "Schedule... (Backup)", "To a network share... (Backup)", "Machine data... (Backup)", "Restore from a chain... (Backup)"] {
        assert!(has_name(&mut h, n), "{n}");
    }
}

// ---- Storage ------------------------------------------------------------------------------------------------------------------------------------

#[test]
fn storage_is_a_card_with_its_state_in_words_a_card_per_disk_and_a_switch_for_compatible_usb_mode() {
    let m = MemStorage::new(true);
    let mut h = host(StoragePanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Saved to disk (sda)") && has_text(&l, "10.0 GB free of 64.0 GB"), "{:?}", l.texts());
    assert!(has_name(&mut h, "Rescan (Storage)"));
    for d in ["Drive sdb", "Drive sdb1", "Drive sdc"] {
        assert!(has_name(&mut h, &menu_name(d)), "{d}: {:?}", names(&l));
    }
    assert_eq!(role_of(&mut h, "Compatible USB mode"), Some(Role::Switch));
    assert!(!has_text(&l, "Tap or press u"), "no key letters in the words");
    tap(&mut h, "Compatible USB mode");
    assert!(m.calls().iter().any(|c| c.contains("compat") || c.contains("usb")), "{:?}", m.calls());
    tap(&mut h, &menu_name("Drive sdb"));
    assert!(has_name(&mut h, "Make data disk (Drive sdb)"));
}

// ---- Install ------------------------------------------------------------------------------------------------------------------------------------

#[test]
fn install_is_a_card_a_card_per_disk_with_the_refusal_in_words_and_the_erase_warning_is_one_line() {
    let m = MemInstall::new(true);
    let mut h = host(InstallPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_name(&mut h, "Install... (Install to disk)") && has_name(&mut h, &menu_name("Install to disk")), "{:?}", names(&l));
    assert!(has_name(&mut h, &menu_name("/dev/nvme0n1")) || has_text(&l, "/dev/nvme0n1"));
    assert!(has_text(&l, "/dev/nvme0n1") && has_text(&l, "/dev/sdb") && has_text(&l, "Refused: it is too small"), "{:?}", l.texts());
    assert!(has_text(&l, "erases the whole disk"));
    tap(&mut h, &menu_name("Install to disk"));
    for n in ["Show the plan (Install to disk)", "Look again (Install to disk)", "Restart (Install to disk)"] {
        assert!(has_name(&mut h, n), "{n}");
    }
}

// ---- Kept app data ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn each_kept_app_is_a_card_with_its_size_and_delete_for_good_is_in_its_menu() {
    let m = MemKept::new(vec![KeptRoot { app: "notes".into(), folders: vec![("document".into(), 2048)] }, KeptRoot { app: "mail".into(), folders: vec![("document".into(), 5 << 20)] }], false);
    let mut h = host(KeptPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "2.0 KB") && has_text(&l, "5.0 MB"), "{:?}", l.texts());
    assert!(has_name(&mut h, &menu_name("notes")) && has_name(&mut h, &menu_name("mail")));
    tap(&mut h, &menu_name("mail"));
    tap(&mut h, "Delete for good (mail)");
    assert!(has_text(&h.record(), "Type mail to confirm"), "it asks for the name first");
}

// ---- System update and Setup steps --------------------------------------------------------------------------------------------------------------

#[test]
fn the_update_page_is_one_card_with_a_main_button_a_card_per_update_found_and_the_rest_in_the_menu() {
    let m = MemUpdates::new(true);
    let mut h = host(UpdatesPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Installed: IYAKKI 0.1.0"), "{:?}", l.texts());
    assert!(has_name(&mut h, "Install (System update)") && has_name(&mut h, &menu_name("System update")), "{:?}", names(&l));
    assert!(!names(&l).iter().any(|n| n == "How often" || n == "Review components"), "the rare ones are in the menu");
    assert!(has_name(&mut h, &menu_name("IYAKKI 0.2.0")) || has_text(&l, "IYAKKI 0.2.0"));
    assert!(has_text(&l, "Signed"));
    tap(&mut h, &menu_name("System update"));
    for n in ["Roll back (System update)", "Check for updates (System update)", "How often (System update)", "Review components (System update)", "Look again (System update)"] {
        assert!(has_name(&mut h, n), "{n}");
    }
}

#[test]
fn an_update_found_has_a_menu_of_its_own_that_installs_it_after_the_question_and_no_sentence_names_a_key() {
    let m = MemUpdates::new(true);
    let mut h = host(UpdatesPanel::new(Box::new(m.clone())), TALL);
    assert!(has_name(&mut h, &menu_name("IYAKKI 0.2.0")), "the card of the update found has its own menu: {:?}", names(&h.record()));
    tap(&mut h, &menu_name("IYAKKI 0.2.0"));
    assert!(has_name(&mut h, "Install this update (IYAKKI 0.2.0)"), "{:?}", names(&h.record()));
    tap(&mut h, "Install this update (IYAKKI 0.2.0)");
    assert!(has_text(&h.record(), "Install IYAKKI 0.2.0 over 0.1.0"), "a question stands before anything is installed");
    assert!(m.jobs().is_empty(), "nothing started before the yes");
    // no pack and Install: the sentence says what to do on the screen, not which key
    let m = MemUpdates::new(true);
    m.without_packs();
    let mut h = host(UpdatesPanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, "Install (System update)");
    let l = h.record();
    assert!(has_text(&l, "Choose an update first"), "{:?}", l.texts());
    assert!(!l.texts().iter().any(|t| t.contains("f to pick") || t.contains("s to look again")), "no sentence tells the person to press a letter");
}

#[test]
fn the_setup_steps_page_is_one_card_with_the_main_button_following_the_state() {
    let m = MemWizard::new();
    let mut h = host(WizardPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "No setup is waiting"), "{:?}", l.texts());
    assert!(has_name(&mut h, &menu_name("Setup steps")));
    tap(&mut h, &menu_name("Setup steps"));
    assert!(has_name(&mut h, "Back to System update (Setup steps)"));
}

#[test]
fn every_data_page_fits_at_three_sizes_and_text_3x_also_with_the_menu_open() {
    for size in SIZES3 {
        for scale in [1.0f32, 3.0] {
            let mut h = scaled(BackupPanel::new(Box::new(MemBackup::new(true))), size, scale);
            assert_laid_out(&mut h, size, "backup");
            tap(&mut h, &menu_name("Backup"));
            assert_laid_out(&mut h, size, "backup menu");
            let mut h = scaled(StoragePanel::new(Box::new(MemStorage::new(true))), size, scale);
            assert_laid_out(&mut h, size, "storage");
            tap(&mut h, &menu_name("Drive sdb"));
            assert_laid_out(&mut h, size, "storage menu");
            let mut h = scaled(InstallPanel::new(Box::new(MemInstall::new(true))), size, scale);
            assert_laid_out(&mut h, size, "install");
            tap(&mut h, &menu_name("Install to disk"));
            assert_laid_out(&mut h, size, "install menu");
            let mut h = scaled(UpdatesPanel::new(Box::new(MemUpdates::new(true))), size, scale);
            assert_laid_out(&mut h, size, "updates");
            tap(&mut h, &menu_name("System update"));
            assert_laid_out(&mut h, size, "updates menu");
            let mut h = scaled(WizardPanel::new(Box::new(MemWizard::new())), size, scale);
            assert_laid_out(&mut h, size, "wizard");
        }
    }
}
