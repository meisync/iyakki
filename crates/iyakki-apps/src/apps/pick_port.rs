//! F-SDK-9965: the shell's side of the file chooser an SDK app uses to get ONE file of the person's. WHAT: [`CorePicker`] is the thin client of the core's `Files` picked-file door (`pick_grant`,
//! `pick_info`, `pick_take_text`, `pick_take_bytes`). It names the app in every call. `browse` lists a folder of the home for the chooser the person drives (it is what the chooser shows,
//! nothing more: the SDK's `PickerView` owns this door, so the app never lists); `grant` tells the core the person's choice; the app then takes the file once. The core keeps the path and the
//! ticket, refuses a path outside the home, a hidden name, a link and a folder, and writes the audit lines; this file holds none of that and links no agent code. HOW to remove: delete this file,
//! its `mod` line and give the app a files port again.

use std::sync::Arc;

use iyakki_core_api::files::NO_FILES;
use iyakki_core_api::Core;
use iyakki_ui_sdk::files::{DirListing, EntryInfo, FilesError};
use iyakki_ui_sdk::pickfile::{PickedBytes, PickedInfo, PickedText, PickerPort};

fn err(e: String) -> FilesError {
    if e == NO_FILES { FilesError::Unavailable } else { FilesError::Refused(e) }
}

/// The picked-file door of one SDK app of one person, through the core.
pub struct CorePicker {
    core: Arc<dyn Core>,
    user: String,
    app: String,
}

impl CorePicker {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CorePicker {
        CorePicker { core, user: user.to_string(), app: app.to_string() }
    }
}

impl PickerPort for CorePicker {
    fn browse(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let l = self.core.files().list(&self.user, dir.trim_start_matches('/')).map_err(err)?;
        Ok(DirListing { dir: l.dir, entries: l.entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: l.truncated })
    }
    fn grant(&mut self, path: &str) -> Result<PickedInfo, FilesError> {
        self.core.files().pick_grant(&self.user, &self.app, path.trim_start_matches('/')).map(|i| PickedInfo { name: i.name, size: i.size }).map_err(err)
    }
    fn waiting(&mut self) -> Option<PickedInfo> {
        self.core.files().pick_info(&self.user, &self.app).ok().flatten().map(|i| PickedInfo { name: i.name, size: i.size })
    }
    fn take_text(&mut self, max: usize) -> Result<PickedText, FilesError> {
        self.core.files().pick_take_text(&self.user, &self.app, max).map(|t| PickedText { name: t.name, text: t.text }).map_err(err)
    }
    fn take_bytes(&mut self, max: usize) -> Result<PickedBytes, FilesError> {
        self.core.files().pick_take_bytes(&self.user, &self.app, max).map(|b| PickedBytes { name: b.name, bytes: b.bytes }).map_err(err)
    }
}

/// F-SDK-9965: the files port of the Settings file chooser. WHAT: it lists the home for the chooser the person drives and can ask for ONE kind of change, a new folder (the chooser's
/// `New folder`, which still asks the person on a card); it can never read a file, save, rename or delete. WHY: the Settings panels used to hold the whole home port (`CoreFilesPort`) only to
/// show a chooser; what a panel gets back is a path the person chose. HOW to remove: put `CoreFilesPort` back in `offer_file_chooser`.
pub struct ChooserFiles {
    core: Arc<dyn Core>,
    user: String,
}

impl ChooserFiles {
    pub fn new(core: Arc<dyn Core>, user: &str) -> ChooserFiles {
        ChooserFiles { core, user: user.to_string() }
    }
}

impl iyakki_ui_sdk::files::FilesPort for ChooserFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let l = self.core.files().list(&self.user, dir).map_err(err)?;
        Ok(DirListing { dir: l.dir, entries: l.entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: l.truncated })
    }
    fn read_text(&mut self, _path: &str, _max: usize) -> Result<String, FilesError> {
        Err(FilesError::Refused("the file chooser only shows names; it reads no file".into()))
    }
    fn change(&mut self, c: &iyakki_ui_sdk::files::Change) -> Result<iyakki_ui_sdk::files::Ask, FilesError> {
        use iyakki_ui_sdk::files::Change;
        let Change::MakeDir { dir, name } = c.clone() else { return Err(FilesError::Refused("the file chooser can make a folder and nothing else".into())) };
        self.core.files().change(&self.user, &iyakki_core_api::files::FileChange::MakeDir { dir, name }).map(|a| iyakki_ui_sdk::files::Ask { call: a.call, summary: a.summary }).map_err(err)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.core.files().decide(&self.user, call, approve).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_ui_sdk::files::{Change, FilesPort};

    fn rig(tag: &str) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        (cx, core, user)
    }

    /// F-SDK-9965 (test first): the Settings chooser's port lists, makes a folder on a card, and can do nothing else: no read, no save, no rename, no delete.
    #[test]
    fn the_settings_chooser_lists_and_makes_a_folder_and_reads_or_changes_nothing_else() {
        let (cx, core, user) = rig("pick-settings");
        core.file_tree_fake().put_file(&user, "Documents/key.pem", "secret");
        let mut p = ChooserFiles::new(cx.core.clone(), &user);
        assert!(p.list("Documents").unwrap().entries.iter().any(|e| e.name == "key.pem"));
        assert!(p.read_text("Documents/key.pem", 100).is_err(), "a chooser reads no file");
        for c in [Change::Trash { path: "Documents/key.pem".into() }, Change::Rename { path: "Documents/key.pem".into(), new_name: "x".into() }, Change::Save { path: "Documents/key.pem".into(), text: "x".into() }] {
            assert!(p.change(&c).is_err(), "{c:?}");
        }
        assert_eq!(core.file_tree_fake().text_of(&user, "Documents/key.pem").as_deref(), Some("secret"));
        let ask = p.change(&Change::MakeDir { dir: "Documents".into(), name: "keys".into() }).unwrap();
        assert!(p.list("Documents").unwrap().entries.iter().all(|e| e.name != "keys"), "asking changes nothing");
        p.decide(&ask.call, true).unwrap();
        assert!(p.list("Documents").unwrap().entries.iter().any(|e| e.name == "keys" && e.is_dir));
    }

    /// F-SDK-9965: an SDK app reaches the picker only as a door that lists for the chooser, grants the person's choice and gives that one file once; another app's choice is not its own.
    #[test]
    fn the_picker_door_gives_the_chosen_file_once_to_the_app_it_was_chosen_for_only() {
        let (cx, core, user) = rig("pick-door");
        core.file_tree_fake().put_file(&user, "Documents/a.txt", "alpha");
        core.file_tree_fake().put_file(&user, "Documents/b.txt", "beta");
        let mut p = CorePicker::new(cx.core.clone(), &user, "sample");
        let mut other = CorePicker::new(cx.core.clone(), &user, "voice");
        assert!(p.take_text(100).is_err() && p.waiting().is_none());
        assert_eq!(p.grant("Documents/a.txt").unwrap().name, "a.txt");
        assert_eq!(p.waiting().unwrap().name, "a.txt");
        assert!(other.take_text(100).is_err(), "another app's door has no such file");
        assert_eq!(p.take_text(100).unwrap().text, "alpha");
        assert!(p.take_text(100).is_err(), "once");
        assert!(p.grant("../x").is_err() && p.grant("Documents").is_err() && p.grant("Documents/none.txt").is_err());
        assert!(p.take_text(100).is_err(), "a refused choice left no ticket (b.txt was never chosen)");
    }
}
