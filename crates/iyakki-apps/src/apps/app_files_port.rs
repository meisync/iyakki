//! F-SDK-9904 / F-SDK-9102: the files port the shell hands an SDK app. WHAT: [`CoreScopedFiles`] is a THIN CLIENT of the core's `Files` facet that NAMES the app in every call (`app_list`, `app_read_text`,
//! `app_change`, `app_decide`, `app_files_state`, `app_home_ask`). The core keeps the app's own folder (`<home>/.data/<app>/`), the permission for the person's home (an approval Settings, Apps access
//! lists and takes back), the questions waiting and the audit; this file holds none of that and links no agent code. WHY: owner decision 2026-12-03, an SDK app keeps its files in its own folder and reaches
//! the home only with a named permission; the UI program reaches files only through the core. DECISION (EDIT and FILES): the core knows them as the built-in file apps (`BUILT_IN_FILE_APPS`); they ask
//! ONCE at their first use, on the same card, for ALL the files, and the home is then their root so home-relative paths stay valid. Any other SDK app starts with its own folder and a button that asks
//! for `Documents`. HOW to remove: delete this file and its `mod` line and put `CoreFilesPort` back in `make_edit` and `make_files`.

use std::sync::Arc;

use iyakki_core_api::files::{FileChange, NO_FILES};
use iyakki_core_api::Core;
use iyakki_ui_sdk::files::{Ask, Change, DirListing, EntryInfo, FilesError, FilesPort};

use super::AppCx;

fn err(e: String) -> FilesError {
    if e == NO_FILES { FilesError::Unavailable } else { FilesError::Refused(e) }
}

/// The files of one SDK app of one person, through the core.
pub struct CoreScopedFiles {
    core: Arc<dyn Core>,
    user: String,
    app: String,
    /// The first-use question was put (once per opening of the app).
    asked_first: bool,
}

impl CoreScopedFiles {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreScopedFiles {
        CoreScopedFiles { core, user: user.to_string(), app: app.to_string(), asked_first: false }
    }

    fn state(&self) -> Option<iyakki_core_api::files::AppFilesState> {
        self.core.files().app_files_state(&self.user, &self.app).ok()
    }
}

impl FilesPort for CoreScopedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let l = self.core.files().app_list(&self.user, &self.app, dir.trim_start_matches('/')).map_err(err)?;
        Ok(DirListing { dir: l.dir, entries: l.entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: l.truncated })
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.core.files().app_read_text(&self.user, &self.app, path.trim_start_matches('/'), max).map_err(err)
    }
    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        let fc = match c.clone() {
            Change::MakeDir { dir, name } => FileChange::MakeDir { dir, name },
            Change::Rename { path, new_name } => FileChange::Rename { path, new_name },
            Change::Trash { path } => FileChange::Trash { path },
            Change::Save { path, text } => FileChange::Save { path, text },
        };
        self.core.files().app_change(&self.user, &self.app, &fc).map(|a| Ask { call: a.call, summary: a.summary }).map_err(err)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.core.files().app_decide(&self.user, &self.app, call, approve).map_err(err)
    }
    fn root_label(&self) -> String {
        match self.state() {
            Some(s) if !s.folders.is_empty() => "Home".into(),
            _ => "Its own folder".into(),
        }
    }
    fn home_first_use(&mut self) -> Option<Ask> {
        if self.asked_first {
            return None;
        }
        self.asked_first = true;
        let s = self.state()?;
        if !s.built_in || !s.folders.is_empty() {
            return None;
        }
        self.core.files().app_home_ask(&self.user, &self.app, "").ok().map(|a| Ask { call: a.call, summary: a.summary })
    }
    fn home_offer(&mut self) -> Option<String> {
        let s = self.state()?;
        (!s.built_in && s.folders.is_empty()).then(|| "Documents".to_string())
    }
    fn request_home(&mut self, folder: &str) -> Result<Ask, FilesError> {
        self.core.files().app_home_ask(&self.user, &self.app, folder).map(|a| Ask { call: a.call, summary: a.summary }).map_err(err)
    }
}

/// The files port of `app` (a plain id such as `files`) for `user`. The core decides which apps are the built-in file apps; an app that is not one gets no first-use question.
pub(crate) fn scoped_files(cx: &AppCx, user: &str, app: &str) -> Box<dyn FilesPort> {
    Box::new(CoreScopedFiles::new(cx.core.clone(), user, app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_ui_sdk::files::DirListing;

    fn names(l: &DirListing) -> Vec<String> {
        l.entries.iter().map(|e| e.name.clone()).collect()
    }

    /// F-SDK-9904 (test first): EDIT and FILES start in their own folder, see nothing of the home, ask once, and after the yes see the home; the next opening does not ask again; a take-away closes the
    /// home at the next call. (The core here is the made-up one; the real scope and approvals are tested in the agent.)
    #[test]
    fn edit_and_files_start_in_their_own_folder_ask_once_and_a_revoke_closes_the_home() {
        let (cx, core) = rig("appfiles-builtin");
        let user = cx.session.user.clone();
        let tree = core.file_tree_fake();
        tree.put_file(&user, "todo.txt", "buy bread");
        for app in ["edit", "files"] {
            let mut p = scoped_files(&cx, &user, app);
            assert!(!names(&p.list("").unwrap()).contains(&"todo.txt".to_string()), "{app}: no home before the yes");
            assert!(p.read_text("todo.txt", 100).is_err(), "{app}");
            assert_eq!(p.root_label(), "Its own folder");
            let ask = p.home_first_use().unwrap_or_else(|| panic!("{app} asks at its first use"));
            assert!(ask.summary.contains(app) && ask.summary.contains("ALL your files"), "{}", ask.summary);
            assert!(p.home_first_use().is_none(), "{app}: asked once while it is open");
            p.decide(&ask.call, true).unwrap();
            assert!(names(&p.list("").unwrap()).contains(&"todo.txt".to_string()), "{app}: the home is its root after the yes");
            assert_eq!(p.read_text("todo.txt", 100).unwrap(), "buy bread");
            assert_eq!(p.root_label(), "Home");
            // the next opening of the app: held already, no card
            let mut again = scoped_files(&cx, &user, app);
            assert!(again.home_first_use().is_none(), "{app}: asked once");
            assert_eq!(again.read_text("todo.txt", 100).unwrap(), "buy bread");
            tree.app_revoke(&user, app);
            assert!(again.read_text("todo.txt", 100).is_err(), "{app}: the take-away works at once");
        }
    }

    /// F-SDK-9904: any other SDK app is not a file app: it asks nothing by itself, is offered Documents, and reaches only that folder through `Home` after a yes.
    #[test]
    fn another_sdk_app_holds_nothing_until_it_asks_and_then_only_the_folder() {
        let (cx, core) = rig("appfiles-other");
        let user = cx.session.user.clone();
        let tree = core.file_tree_fake();
        tree.put_file(&user, "Documents/a.txt", "doc");
        tree.put_file(&user, "todo.txt", "secret-ish");
        let mut p = scoped_files(&cx, &user, "notes");
        assert!(p.home_first_use().is_none());
        assert_eq!(p.home_offer().as_deref(), Some("Documents"));
        let ask = p.request_home("Documents").unwrap();
        assert!(ask.summary.contains("notes") && ask.summary.contains("Documents"));
        p.decide(&ask.call, true).unwrap();
        assert_eq!(p.read_text("Home/Documents/a.txt", 100).unwrap(), "doc");
        assert!(p.read_text("Home/todo.txt", 100).is_err() && p.read_text("todo.txt", 100).is_err());
        assert_eq!(p.home_offer(), None);
    }

    /// F-SDK-9904: a core with no file browser says so in the port's own words (never a raw error).
    #[test]
    fn a_core_with_no_files_makes_the_port_unavailable() {
        let mut p = CoreScopedFiles::new(Arc::new(NoFilesCore), "amy", "notes");
        assert_eq!(p.list(""), Err(FilesError::Unavailable));
        assert!(p.home_first_use().is_none() && p.home_offer().is_none());
    }

    /// A core whose files facet is the quiet default (a remote core without one).
    struct NoFilesCore;
    impl Core for NoFilesCore {
        fn mixer(&self) -> &dyn iyakki_core_api::Mixer {
            unreachable!("not used")
        }
        fn app_status(&self) -> &dyn iyakki_core_api::AppStatuses {
            unreachable!("not used")
        }
    }

    /// A context whose core is the made-up one, with the made-up files in reach.
    fn rig(tag: &str) -> (AppCx, Arc<iyakki_core_fake::FakeCore>) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        (cx, core)
    }

    /// F-SDK-9904: the FILES tile of the shell is made with that port: its first card is the question for ALL the files, and Deny leaves it in its own folder.
    #[test]
    fn the_files_tile_shows_the_first_use_card_and_deny_keeps_it_in_its_own_folder() {
        use crate::apps::sdk_apps::FilesTile;
        use crate::apps::tile_harness::TileHarness;
        let (cx, _core) = rig("appfiles-tile");
        let mut t = TileHarness::new(FilesTile::new(), cx.clone());
        t.send(crate::ui::Event::Tick);
        assert!(t.shows("ALL your files"), "the card is on screen: {:?}", t.texts());
        let user = cx.session.user.clone();
        t.click_label("Deny");
        assert!(!t.shows("ALL your files"));
        let s = cx.core.files().app_files_state(&user, "files").unwrap();
        assert!(s.folders.is_empty() && s.built_in, "a no allows nothing: {s:?}");
    }
}
