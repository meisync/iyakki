//! The Browse button of the key-file path field of the system Vault (F-SDK-503): the field names a file that does not exist yet, so the chooser picks the
//! folder and the file keeps the name the field had; nothing that exists is chosen to be overwritten.

use super::kit_tests::*;
use crate::ports::*;
use crate::vault::VaultPanel;
use iyakki_settings_panel::pick::{set_files_source, FilesSource};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use std::rc::Rc;

const BROWSE: &str = "Browse for Path for the new key file";

fn action_starting(l: &iyakki_ui_sdk::list::DisplayList, prefix: &str) -> Option<u32> {
    use iyakki_ui_sdk::list::Op;
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name.starts_with(prefix) && h.action != 0).then_some(h.action) } else { None })
}

fn give_files() {
    set_files_source(Some(Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("keys/old.key", "x");
        Some(FilesSource { port: Box::new(f), home: "/home/test".to_string() })
    })));
}

#[test]
fn browse_picks_the_folder_and_the_new_key_file_keeps_its_name() {
    give_files();
    let m = MemVault::new(true);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'f');
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(has_text(&l, "Select"), "the chooser is open: {:?}", names(&l));
    assert!(!has_text(&l, "old.key") || has_text(&l, "keys"), "folders are listed first");
    let a = action_starting(&l, "keys").unwrap_or_else(|| panic!("no keys row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    h.event(&UiEvent::Action(a));
    tap(&mut h, "Select");
    assert!(!has_text(&h.record(), "Select"), "the chooser closed");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.keyfiles(), vec!["/home/test/keys/vault.key".to_string()], "the folder chosen, the name kept");
    set_files_source(None);
}

#[test]
fn choosing_an_existing_file_never_makes_it_the_new_key_file() {
    give_files();
    let m = MemVault::new(true);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'f');
    tap(&mut h, BROWSE);
    let l = h.record();
    let a = action_starting(&l, "keys").unwrap_or_else(|| panic!("no keys row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    assert!(action_starting(&l, "old.key").is_none(), "the folder chooser lists no file, so an existing key file cannot be picked: {:?}", names(&l));
    tap(&mut h, "Select");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.keyfiles(), vec!["/home/test/keys/vault.key".to_string()], "the file is never an existing one");
    set_files_source(None);
}

#[test]
fn without_the_persons_files_the_path_is_typed_as_before() {
    set_files_source(None);
    let m = MemVault::new(true);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'f');
    tap(&mut h, BROWSE);
    assert!(!has_text(&h.record(), "Select"));
    assert!(m.keyfiles().is_empty());
}
