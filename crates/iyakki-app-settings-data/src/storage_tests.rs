//! The Storage panel on the in-memory port: where the data is kept, the boot drive link and the compatible USB mode, the drives open in the home, the disks and
//! what the administrator may do with them (virtual disks, the data disk, restart), refusals and a person who is not an administrator.

use super::kit_tests::*;
use crate::ports::*;
use crate::storage::StoragePanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

fn st(admin: bool) -> (MemStorage, H<StoragePanel>) {
    let m = MemStorage::new(admin);
    let h = host(StoragePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_panel_is_a_hardware_page_with_a_read_tool_and_a_tool_that_asks() {
    let p = StoragePanel::new(Box::new(MemStorage::new(true)));
    assert_eq!((p.id(), p.port()), ("storage", "StoragePort"));
    assert!(p.gate().hidden_in_cloud && !p.gate().admin_only);
    let t = p.tool_specs();
    assert!(!t.iter().find(|x| x.name == "storage_status").unwrap().ask);
    assert!(t.iter().find(|x| x.name == "storage_usb_compat_set").unwrap().ask);
    assert!(p.summary().unwrap().contains("Saved to disk"));
}

#[test]
fn where_the_data_is_kept_the_space_the_usb_link_and_the_disks_are_drawn() {
    let (_m, mut h) = st(true);
    let l = h.record();
    assert!(has_text(&l, "Saved to disk (sda)") && has_text(&l, "10.0 GB free of 64.0 GB"), "{:?}", l.texts());
    assert!(has_text(&l, "USB port 2") && has_text(&l, "Compatible USB mode"));
    assert!(has_text(&l, "Drive sdb") && has_text(&l, "Holds Windows") && has_text(&l, "it is a partition"));
}

#[test]
fn a_partition_row_sits_in_from_the_row_of_its_disk() {
    use iyakki_ui_sdk::list::Op;
    let (_m, mut h) = st(true);
    let l = h.record();
    let x_of = |prefix: &str| {
        l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(prefix).then_some(r.x) } else { None })
    };
    let (disk, part) = (x_of("Drive sdb").expect("disk row"), x_of("Drive sdb1").expect("partition row"));
    assert!(part > disk + 4.0, "partition at {part}, disk at {disk}");
}

#[test]
fn data_kept_in_memory_is_a_warning_and_a_lost_boot_drive_says_so() {
    let (m, mut h) = st(true);
    m.edit(|v| {
        v.saved = false;
        v.location = "Kept in RAM. Everything is forgotten at power-off.".into();
        v.loss = Some("The drive IYAKKI runs from is not answering.".into());
        v.devices.clear();
    });
    let l = h.record();
    assert!(has_text(&l, "Kept in RAM") && has_text(&l, "not answering") && has_text(&l, "No disks found"));
}

#[test]
fn the_compatible_usb_mode_switches_audits_and_is_for_administrators() {
    let (m, mut h) = st(true);
    key(&mut h, 'u');
    assert_eq!(m.calls(), vec!["compat true".to_string()]);
    assert_eq!(m.audited(), vec![("storage.usbcompat".to_string(), "on".to_string())]);
    assert!(has_text(&h.record(), "Compatible USB mode") && h.record().ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, x) if x.name == "Compatible USB mode" && x.value == "on")));
    let (m, mut h) = st(false);
    key(&mut h, 'u');
    assert!(m.calls().is_empty() && m.audited().is_empty());
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("Only an administrator"));
}

#[test]
fn a_refused_usb_change_shows_the_reason() {
    let (m, mut h) = st(true);
    m.refuse(Some("the boot file is read-only"));
    key(&mut h, 'u');
    assert!(h.app.p.status().unwrap().1.contains("the boot file is read-only"));
    assert!(m.audited().is_empty(), "a refused change is not audited as done");
}

#[test]
fn the_sign_out_choice_for_open_drives_flips_and_a_failure_is_shown() {
    let (m, mut h) = st(false);
    key(&mut h, 'o');
    assert_eq!(m.calls(), vec!["signout false".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("leave your drives open"));
    m.refuse(Some("disk full"));
    key(&mut h, 'o');
    assert!(h.app.p.status().unwrap().1.contains("Could not save the choice: disk full"));
}

#[test]
fn rescan_and_the_disks_app_are_for_everyone() {
    let (m, mut h) = st(false);
    key(&mut h, 'r');
    key(&mut h, 'd');
    assert_eq!(m.calls(), vec!["rescan".to_string(), "disks".to_string()]);
    assert_eq!(h.app.p.take_open(), Some(iyakki_settings_panel::Open::App("disks".into(), String::new())), "the host is asked to open the DISKS app");
    assert_eq!(h.app.p.take_open(), None, "asked once");
}

#[test]
fn a_data_disk_needs_its_name_typed_and_erase_when_it_holds_something() {
    let (m, mut h) = st(true);
    key(&mut h, 'm');
    assert!(has_text(&h.record(), "Erase /dev/sdb and use it for IYAKKI data?"));
    fill(&mut h, &[Some("sdx")]);
    assert!(m.calls().is_empty(), "the wrong name does nothing");
    assert!(has_text(&h.record(), "Type sdb exactly"));
    fill_again(&mut h, &[Some("sdb")]);
    assert_eq!(m.calls(), vec!["use sdb".to_string()]);
    assert_eq!(m.audited(), vec![("storage.persist".to_string(), "sdb".to_string())]);
    // the third entry holds Windows: ERASE is asked too
    let (m, mut h) = st(true);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    key(&mut h, 'm');
    assert!(has_text(&h.record(), "It holds Windows. Type ERASE"));
    fill(&mut h, &[Some("sdc"), Some("erase")]);
    assert!(m.calls().is_empty());
    fill_again(&mut h, &[None, Some("ERASE")]);
    assert_eq!(m.calls(), vec!["use sdc".to_string()]);
}

#[test]
fn a_partition_cannot_be_the_data_disk_and_the_reason_is_shown() {
    let (m, mut h) = st(true);
    press(&mut h, UiKey::Down);
    key(&mut h, 'm');
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("Cannot use it: it is a partition."));
    assert!(m.calls().is_empty());
}

#[test]
fn virtual_disks_are_made_and_removed_only_where_the_page_shows_them() {
    let (m, mut h) = st(true);
    key(&mut h, 'n');
    assert!(!h.app.p.modal_open(), "real disks: no virtual disks");
    m.edit(|v| v.virtual_disks = true);
    key(&mut h, 'n');
    fill(&mut h, &[Some("2G")]);
    assert_eq!(m.calls(), vec!["new 2G".to_string()]);
    press(&mut h, UiKey::Down);
    key(&mut h, 'x');
    assert!(!h.app.p.modal_open(), "a partition is not a disk");
    press(&mut h, UiKey::Up);
    key(&mut h, 'x');
    fill(&mut h, &[Some("sdb")]);
    assert_eq!(m.calls().last().unwrap(), "remove sdb");
}

#[test]
fn restart_asks_first_and_respects_the_power_right() {
    let (m, mut h) = st(true);
    key(&mut h, 'b');
    assert!(has_text(&h.record(), "Restart this machine now?"));
    assert!(m.calls().is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty());
    key(&mut h, 'b');
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["restart".to_string()]);
    assert_eq!(m.audited()[0].0, "power.reboot");
    m.set_power(false);
    key(&mut h, 'b');
    assert!(h.app.p.status().unwrap().1.contains("may not restart"));
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_use_the_admin_keys() {
    let (m, mut h) = st(false);
    for c in ['m', 'n', 'x', 'b'] {
        key(&mut h, c);
        assert!(!h.app.p.modal_open(), "{c}");
    }
    assert!(m.calls().is_empty());
    assert!(!has_text(&h.record(), "Make data disk"), "the button is not drawn for them");
}

#[test]
fn tapping_a_disk_row_chooses_it_and_escape_leaves() {
    let (_m, mut h) = st(true);
    let l = h.record();
    let a = action_starting(&l, "Drive sdc").unwrap();
    h.event(&UiEvent::Action(a));
    assert!(has_text(&h.record(), "Drive sdc"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_with_the_data_disk_form_open() {
    for size in SIZES {
        let (_m, mut h) = st(true);
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'm');
        let l = h.record();
        assert!(has_text(&l, "Erase /dev/sdb") && big_enough(&l), "{size:?}");
    }
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its own tools ----

#[test]
fn the_storage_tools_say_where_the_data_is_and_switch_the_usb_mode_for_administrators_with_the_pages_audit_line() {
    let m = MemStorage::new(true);
    let mut p = StoragePanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("storage_status", "{}").unwrap();
    assert!(said.contains("Saved to disk (sda)") && said.contains("10.0 GB free of 64.0 GB") && said.contains("USB port 2") && said.contains("Drive sdb") && said.contains("holds Windows"), "{said}");
    let said = p.run_tool("storage_usb_compat_set", r#"{"on":true}"#).unwrap();
    assert!(!said.is_empty());
    assert!(m.calls().iter().any(|c| c.contains("compat")), "{:?}", m.calls());
    assert_eq!(m.audit.lock().unwrap().last().unwrap(), &("storage.usbcompat".to_string(), "on".to_string()));
    // it is on now: asking for on again changes and audits nothing
    let n = m.audit.lock().unwrap().len();
    p.run_tool("storage_usb_compat_set", r#"{"on":true}"#).unwrap();
    assert_eq!(m.audit.lock().unwrap().len(), n);
    assert!(p.run_tool("storage_usb_compat_set", "{}").is_err());
    let m = MemStorage::new(false);
    let mut p = StoragePanel::new(Box::new(m.clone()));
    assert!(p.run_tool("storage_usb_compat_set", r#"{"on":true}"#).unwrap_err().contains("administrators"));
    assert!(m.calls().iter().all(|c| !c.contains("compat")));
}
