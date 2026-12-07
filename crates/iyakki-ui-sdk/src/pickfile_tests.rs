//! F-SDK-9965 (written first): the picker view. An app that needs one file holds a `PickerView`, never a home port: the view lists only for its own chooser, hands the app the name and size of
//! the file the person chose, and gives the text or bytes ONCE. Nothing here takes a path from the app.

use crate::event::UiKey;
use crate::files::{DirListing, EntryInfo, FilesError, MemFiles};
use crate::pickfile::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 900;

/// A made-up core door over made-up files: it keeps the one ticket the way the core does, and records every path that was read and every folder that was listed.
struct Door {
    files: MemFiles,
    ticket: Option<String>,
    read: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    refuse_grants: bool,
}

fn door() -> (Door, std::rc::Rc<std::cell::RefCell<Vec<String>>>) {
    let mut files = MemFiles::new();
    files.put("docs/notes.txt", "hello notes");
    files.put("docs/other.txt", "not chosen");
    files.put("readme.txt", "read me");
    let read = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    (Door { files, ticket: None, read: read.clone(), refuse_grants: false }, read)
}

impl PickerPort for Door {
    fn browse(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        use crate::files::FilesPort;
        let l = self.files.list(dir)?;
        Ok(DirListing { dir: l.dir, entries: l.entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: l.truncated })
    }
    fn grant(&mut self, path: &str) -> Result<PickedInfo, FilesError> {
        if self.refuse_grants {
            return Err(FilesError::Refused("that file cannot be handed over".into()));
        }
        self.ticket = Some(path.to_string());
        Ok(PickedInfo { name: path.rsplit('/').next().unwrap().to_string(), size: 1 })
    }
    fn waiting(&mut self) -> Option<PickedInfo> {
        self.ticket.as_ref().map(|p| PickedInfo { name: p.rsplit('/').next().unwrap().to_string(), size: 1 })
    }
    fn take_text(&mut self, max: usize) -> Result<PickedText, FilesError> {
        use crate::files::FilesPort;
        let p = self.ticket.take().ok_or_else(|| FilesError::Refused("no file was chosen".into()))?;
        self.read.borrow_mut().push(p.clone());
        let text = self.files.read_text(&p, max)?;
        Ok(PickedText { name: p.rsplit('/').next().unwrap().to_string(), text })
    }
    fn take_bytes(&mut self, max: usize) -> Result<PickedBytes, FilesError> {
        self.take_text(max).map(|t| PickedBytes { name: t.name, bytes: t.text.into_bytes() })
    }
}

fn view(d: Door) -> PickerView {
    PickerView::new(Box::new(d), BASE, "a text file")
}

fn draw(p: &mut PickerView) -> crate::list::DisplayList {
    record(1280.0, 720.0, false, 1.0, &mut |c, th, m, r| p.draw_overlay(c, th, m, r))
}

fn tap(p: &mut PickerView, name: &str) -> PickOut {
    let d = draw(p);
    p.action(action_named(&d, name))
}

#[test]
fn the_chooser_picks_one_file_and_the_app_gets_its_name_and_size_never_a_path() {
    let (d, read) = door();
    let mut p = view(d);
    assert!(!p.is_open() && p.picked().is_none());
    p.open();
    assert!(p.is_open());
    assert!(draw(&mut p).texts().iter().any(|t| t.contains("docs")), "the chooser lists the home for the person");
    assert!(!hits(&draw(&mut p)).iter().any(|(_, h)| h.name == "New folder"), "a chooser that only picks makes no folder");
    assert_eq!(tap(&mut p, "docs/"), PickOut::None);
    let out = tap(&mut p, "notes.txt");
    assert_eq!(out, PickOut::Picked(PickedInfo { name: "notes.txt".into(), size: 1 }), "a tap on a file chooses it (2026-12-04)");
    assert!(!p.is_open());
    assert!(read.borrow().is_empty(), "choosing reads nothing: the app has to take the file");
    let got = p.take_text(100).unwrap();
    assert_eq!((got.name.as_str(), got.text.as_str()), ("notes.txt", "hello notes"));
    assert_eq!(*read.borrow(), ["docs/notes.txt"], "only the chosen file was ever read");
}

#[test]
fn a_picked_file_reads_once_and_a_file_nobody_chose_cannot_be_taken() {
    let (d, read) = door();
    let mut p = view(d);
    assert!(p.take_text(100).is_err(), "nothing chosen: nothing to take");
    assert!(p.take_bytes(100).is_err());
    p.open();
    tap(&mut p, "readme.txt");
    assert_eq!(p.take_text(100).unwrap().text, "read me");
    assert!(p.take_text(100).is_err(), "the second read is refused");
    assert!(p.picked().is_none(), "the view forgets the file once it is taken");
    assert_eq!(read.borrow().len(), 1);
}

#[test]
fn cancel_and_escape_choose_nothing_and_a_refused_choice_says_why() {
    let (d, _) = door();
    let mut p = view(d);
    p.open();
    assert_eq!(tap(&mut p, "Cancel"), PickOut::None);
    assert!(!p.is_open() && p.take_text(100).is_err());
    p.open();
    assert!(p.wants_keys());
    assert_eq!(p.key(UiKey::Esc), PickOut::None);
    assert!(!p.is_open());
    let (mut d, _) = door();
    d.refuse_grants = true;
    let mut q = view(d);
    q.open();
    match tap(&mut q, "readme.txt") {
        PickOut::Failed(why) => assert!(why.contains("cannot be handed over"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(!q.is_open() && q.picked().is_none());
}

#[test]
fn the_chooser_door_lists_and_nothing_else() {
    // the view reaches the door only through its own chooser: a read or a change through the chooser's files port is refused
    let (d, _) = door();
    let mut browse = BrowseOnly::new(Box::new(d));
    use crate::files::{Change, FilesPort};
    assert!(browse.list("").is_ok());
    assert!(browse.read_text("readme.txt", 10).is_err(), "a chooser never reads a file");
    assert!(browse.change(&Change::Trash { path: "readme.txt".into() }).is_err());
    assert!(browse.decide("f1", true).is_err());
}
