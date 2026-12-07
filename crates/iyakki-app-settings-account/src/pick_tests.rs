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
    assert!(has_text(&l, "New folder"), "the chooser is open: {:?}", names(&l));
    assert!(!has_text(&l, "old.key") || has_text(&l, "keys"), "folders are listed first");
    let a = action_starting(&l, "keys").unwrap_or_else(|| panic!("no keys row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    tap(&mut h, "Choose");
    assert!(!has_text(&h.record(), "New folder"), "the chooser closed");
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
    tap(&mut h, "Choose");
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
    assert!(!has_text(&h.record(), "New folder"), "no chooser without files");
    assert!(m.keyfiles().is_empty());
}

/// KI-4025: the chooser a form opens is the TOP layer. The form is drawn as a dialog on the whole surface at the end of the frame; the chooser must come
/// after it in the frame (later controls win a tap and are drawn over), not under it.
#[test]
fn the_chooser_is_drawn_after_the_form_that_opened_it_so_it_is_on_top() {
    use iyakki_ui_sdk::list::Op;
    give_files();
    let m = MemVault::new(true);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'f');
    tap(&mut h, BROWSE);
    let l = h.record();
    let pos = |name: &str| l.ops.iter().rposition(|o| matches!(o, Op::Hit(_, h) if h.name == name)).unwrap_or_else(|| panic!("no {name:?}: {:?}", names(&l)));
    let form = pos(BROWSE);
    for part in ["Choose", "New folder", "Up"] {
        assert!(pos(part) > form, "{part} (chooser) must come after the form's Browse button in the frame: form at {form}, {part} at {}", pos(part));
    }
    // the chooser's backdrop swallows taps over the form: it is after the form too
    assert!(l.ops.iter().rposition(|o| matches!(o, Op::Hit(_, h) if h.name == "Behind the dialog")).unwrap() > form);
    set_files_source(None);
}
