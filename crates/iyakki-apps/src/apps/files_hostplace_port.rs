//! F-SDK-5903: the host computer's folders as a read-only place of the one Files app. WHAT: [`HostFolders`] shows a [`HostFilesPort`] (the core's host-files facet for the signed-in
//! person) as a [`FilesPort`], and [`host_place`] makes the `PortPlace` the strip shows ("This computer's folders"), only when host files work here and the person has accepted what
//! host files allows. The port is the core's: it roots the browser at the host home, never lists hidden folders or links that lead out, and writes the audit. Folders and file NAMES only;
//! a file's bytes do not cross here (a copy of a file goes through the Host files app or the host door, which ask first), so a read says so in words. WHY: the app must not care which
//! place it shows. HOW to remove: delete this file, its `mod` line in `apps/mod.rs` and the `host_place` line in `sdk_apps::make_files`.

use iyakki_ui_sdk::files::{DirListing, EntryInfo, FilesError, FilesPort};
use iyakki_ui_sdk::hostfiles::HostFilesPort;
use iyakki_ui_sdk::placeport::PortPlace;
use iyakki_ui_sdk::places::{PlaceConnector, PlaceKind};

/// The id of the place in the strip.
pub const HOST_FOLDERS_ID: &str = "host-folders";

/// The folders of the host computer, below its home, by plain relative names.
pub struct HostFolders {
    port: Box<dyn HostFilesPort>,
}

impl HostFolders {
    pub fn new(port: Box<dyn HostFilesPort>) -> HostFolders {
        HostFolders { port }
    }
}

impl HostFolders {
    /// The host folder for the place path `dir`: the home, or the home and the plain names below it. Anything else is refused before the core is asked.
    fn host_path(&mut self, dir: &str) -> Result<String, FilesError> {
        if !iyakki_ui_sdk::places::plain_path(dir) {
            return Err(FilesError::Refused("That path is not allowed.".into()));
        }
        self.port.availability().map_err(FilesError::Refused)?;
        if !self.port.consented() {
            return Err(FilesError::Refused("Read what Host files allows in the Host files app first; then this place opens.".into()));
        }
        let home = self.port.home().ok_or(FilesError::Unavailable)?;
        Ok(if dir.is_empty() { home } else { format!("{}/{dir}", home.trim_end_matches('/')) })
    }
}

impl FilesPort for HostFolders {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let path = self.host_path(dir)?;
        let l = self.port.listing(&path).map_err(FilesError::Refused)?;
        // the core gives the home for a path that is not a real folder inside it; a listing for another folder than asked is not shown
        if !dir.is_empty() && l.shown != format!("~/{dir}") {
            return Err(FilesError::Refused("That folder is not in the host home.".into()));
        }
        let mut entries: Vec<EntryInfo> = l.dirs.iter().map(|e| EntryInfo { name: e.name.clone(), is_dir: true, size: 0 }).collect();
        entries.extend(l.files.iter().map(|e| EntryInfo { name: e.name.clone(), is_dir: false, size: 0 }));
        Ok(DirListing { dir: dir.into(), entries, truncated: false })
    }

    fn read_text(&mut self, _path: &str, _max: usize) -> Result<String, FilesError> {
        Err(FilesError::Refused("The bytes of a file of this computer do not cross here: copy it with the Host files app or the folder offered by the connector, which ask first.".into()))
    }
}

/// The place for the strip, or `None` when host files cannot work here (the OS image has no host computer) or the person has not accepted what they allow in the Host files app yet.
pub fn host_place(mut port: Box<dyn HostFilesPort>) -> Option<Box<dyn PlaceConnector>> {
    port.availability().ok()?;
    if !port.consented() {
        return None;
    }
    Some(Box::new(PortPlace::new(HOST_FOLDERS_ID, "This computer's folders", PlaceKind::Host, Box::new(HostFolders::new(port)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::hostfiles::MemHostFiles;
    use iyakki_ui_sdk::places::{PlaceError, PlaceState};

    fn mem() -> MemHostFiles {
        MemHostFiles::example()
    }

    fn names(l: &DirListing) -> Vec<(String, bool)> {
        l.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect()
    }

    /// F-SDK-5903 (test first): the host home lists as folders then files, below it by plain names; hidden folders and links out never show; a file's bytes do not cross.
    #[test]
    fn the_host_home_and_a_folder_below_it_list_with_folders_first_and_hidden_ones_never_show() {
        let mut p = HostFolders::new(Box::new(mem()));
        let top = p.list("").unwrap();
        let n = names(&top);
        assert!(n.contains(&("Documents".into(), true)) && n.contains(&("Music".into(), true)), "{n:?}");
        assert!(!n.iter().any(|(x, _)| x == ".ssh" || x == "etc"), "hidden and outside links stay out: {n:?}");
        assert!(top.entries.iter().take_while(|e| e.is_dir).count() >= 3, "folders first");
        let docs = names(&p.list("Documents").unwrap());
        assert_eq!(docs, vec![("a.csv".to_string(), false), ("b.txt".to_string(), false)]);
        let deep = names(&p.list("Music/Album").unwrap());
        assert_eq!(deep.len(), 8);
        let e = p.read_text("Documents/b.txt", 100).unwrap_err();
        assert!(matches!(e, FilesError::Refused(ref s) if s.contains("copy")), "{e:?}");
        assert!(matches!(p.change(&iyakki_ui_sdk::files::Change::Trash { path: "Documents/b.txt".into() }), Err(FilesError::Unavailable)));
    }

    #[test]
    fn a_dotted_path_never_reaches_the_host_and_a_computer_without_host_files_says_why() {
        let m = mem();
        let mut p = HostFolders::new(Box::new(m));
        assert!(p.list("../etc").is_err());
        assert!(p.list("Documents/../../etc").is_err());
        assert!(p.list("/etc").is_err());
        let mut off = HostFolders::new(Box::new(MemHostFiles::unavailable()));
        assert!(matches!(off.list(""), Err(FilesError::Refused(_)) | Err(FilesError::Unavailable)));
        let mut no_consent = HostFolders::new(Box::new(MemHostFiles::without_consent()));
        let FilesError::Refused(why) = no_consent.list("").unwrap_err() else { panic!("not refused in words") };
        assert!(why.contains("Host files"), "{why}");
    }

    /// The strip shows the place only when host files work here and the explanation was accepted; the consent card comes first; it is read only.
    #[test]
    fn the_place_is_offered_only_when_host_files_work_here_and_lists_nothing_before_the_yes() {
        assert!(host_place(Box::new(MemHostFiles::unavailable())).is_none(), "the OS image has no host computer");
        assert!(host_place(Box::new(MemHostFiles::without_consent())).is_none(), "accept the explanation in Host files first");
        let mut pl = host_place(Box::new(mem())).expect("the place");
        assert_eq!(pl.place().id, HOST_FOLDERS_ID);
        assert_eq!(pl.place().kind, PlaceKind::Host);
        assert!(matches!(pl.place().state, PlaceState::NeedsConsent(_)));
        assert_eq!(pl.list("").unwrap_err(), PlaceError::NotAllowed);
        pl.grant().unwrap();
        assert!(pl.list("").unwrap().entries.iter().any(|e| e.name == "Documents"));
        assert!(matches!(pl.write("x.txt", b"x", false), Err(PlaceError::Refused(_))));
        assert!(matches!(pl.delete("Documents/b.txt"), Err(PlaceError::Refused(_))));
        pl.sign_out();
        assert_eq!(pl.list("").unwrap_err(), PlaceError::NotAllowed);
    }
}
