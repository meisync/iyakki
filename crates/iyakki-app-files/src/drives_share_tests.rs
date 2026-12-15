//! F-SDK-2465 and F-SDK-2466 in the one Files app: the drives (listing, mount state, an eject that asks) and the Share switch of a folder (a card in words, the address, stop,
//! an unplug that ends the share), and the chat tools for all of it. The ports are made-up ones (the real ones answer over the core). To remove: delete this file and its `mod` line.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::{Ask, FilesError, MemFiles};
use iyakki_ui_sdk::filesdrives::{DriveRow, DrivesPort, MemDrives};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::share::{MemShareServer, Protocol, ShareServer};
use super::{FilesApp, ID};

/// The drives port the app owns, and a handle the test keeps to look at it.
struct SharedDrives(Rc<RefCell<MemDrives>>);
impl DrivesPort for SharedDrives {
    fn drives(&mut self) -> Result<Vec<DriveRow>, FilesError> {
        self.0.borrow_mut().drives()
    }
    fn eject(&mut self, name: &str) -> Result<Ask, FilesError> {
        self.0.borrow_mut().eject(name)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.0.borrow_mut().decide(call, approve)
    }
}

struct SharedServer(Rc<RefCell<MemShareServer>>);
impl ShareServer for SharedServer {
    fn address(&self, p: Protocol) -> String {
        self.0.borrow().address(p)
    }
    fn start(&mut self, p: Protocol, path: &str, ro: bool) -> Result<(), String> {
        self.0.borrow_mut().start(p, path, ro)
    }
    fn stop(&mut self) {
        self.0.borrow_mut().stop()
    }
    fn clients(&self) -> Vec<String> {
        self.0.borrow().clients()
    }
}

type Rig = (Host<FilesApp>, Rc<RefCell<MemDrives>>, Rc<RefCell<MemShareServer>>);

fn rig() -> Rig {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "hello");
    f.put("Drives/Backup/pics/a.jpg", "jpg");
    let drives = Rc::new(RefCell::new(MemDrives::new()));
    let server = Rc::new(RefCell::new(MemShareServer::new("iyakki.local")));
    let app = FilesApp::new(Box::new(f), Vec::new()).with_drives(Box::new(SharedDrives(drives.clone()))).with_shares(Box::new(SharedServer(server.clone())));
    let mut h = Host::new(app, Look::default(), Arrangement::single(900, 600), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    (h, drives, server)
}

fn action_of(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && h.action != 0).then_some(h.action) } else { None })
}

fn tap(h: &mut Host<FilesApp>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name).unwrap_or_else(|| panic!("no control {name:?}; the frame has {:?}", l.texts()));
    h.event(&UiEvent::Action(a));
    h.record();
}

fn note(h: &Host<FilesApp>) -> String {
    h.app.note().map(|(t, _)| t.clone()).unwrap_or_default()
}

/// F-SDK-2465 (test first): the Drives list shows each removable drive with its size and whether it is open; Enter on an open drive goes into its folder in the Files view; a drive that is not open says so and opens nothing.
#[test]
fn the_drives_list_shows_state_and_an_open_drive_opens_in_the_files_view() {
    let (mut h, _d, _s) = rig();
    tap(&mut h, "Drives");
    let names = h.app.names();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].contains("Backup stick") && names[0].contains("MB") && names[0].ends_with("open") && !names[0].contains("not open"), "{}", names[0]);
    assert!(names[1].contains("Camera card") && names[1].contains("not open"), "{}", names[1]);
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(note(&h).contains("not open"), "a drive that is not open opens nothing: {}", note(&h));
    assert_eq!(h.app.own_view().dir, "");
    h.event(&UiEvent::Key(UiKey::Up));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.own_view().dir, "Drives/Backup", "the open drive is a folder of the person's files");
    assert!(h.app.drive_names().is_empty(), "the drives list is left");
}

/// F-SDK-2465: an eject asks a card in words and ejects nothing until Yes; No keeps the drive; Yes ejects and the list follows.
#[test]
fn an_eject_asks_a_card_in_words_and_nothing_is_ejected_until_yes() {
    let (mut h, d, _s) = rig();
    tap(&mut h, "Drives");
    h.app.begin_eject("sdb").unwrap();
    let q = h.app.pending_text().expect("the card");
    assert!(q.contains("Eject") && q.contains("Backup stick"), "{q}");
    assert_eq!(d.borrow_mut().drives().unwrap().len(), 2, "asking ejects nothing");
    h.record();
    tap(&mut h, "No");
    assert!(note(&h).contains("Not ejected") && h.app.pending_text().is_none());
    assert_eq!(d.borrow_mut().drives().unwrap().len(), 2);
    h.app.begin_eject("sdb").unwrap();
    tap(&mut h, "Yes");
    assert_eq!(d.borrow_mut().drives().unwrap().len(), 1);
    assert!(note(&h).contains("Backup stick"), "{}", note(&h));
    assert_eq!(h.app.drive_names().len(), 1, "the list follows");
    assert!(h.app.begin_eject("nope").is_err());
}

/// F-SDK-2466 (test first): a share switch asks in words naming the protocol, the folder, the address and read only, starts nothing before Yes, refuses plain FTP and a path that climbs out; the button asks for the picked folder.
#[test]
fn a_share_switch_asks_in_words_names_the_address_and_starts_only_after_yes() {
    let (mut h, _d, s) = rig();
    h.app.share_network("Drives/Backup/pics", Protocol::Sftp, false).unwrap();
    let q = h.app.pending_text().expect("the card");
    assert!(q.contains("SFTP") && q.contains("Drives/Backup/pics") && q.contains("iyakki.local:22") && q.contains("Others can read and change"), "{q}");
    assert_eq!(s.borrow().started(), 0, "asking starts nothing");
    h.record();
    tap(&mut h, "Yes");
    assert_eq!(s.borrow().started(), 1);
    assert!(h.app.shares()[0].on && h.app.shares()[0].address.as_deref() == Some("iyakki.local:22"));
    assert!(note(&h).contains("iyakki.local:22"), "the address is said: {}", note(&h));
    assert!(h.app.share_network("../etc", Protocol::Sftp, false).unwrap_err().contains("not a folder inside"));
    assert!(h.app.share_network("Documents", Protocol::FtpPlain, false).unwrap_err().contains("Plain FTP"));
    h.app.share_network("Documents", Protocol::Dlna, false).unwrap();
    assert!(h.app.pending_text().unwrap().contains("read only"), "DLNA is always read only");
    tap(&mut h, "No");
    assert_eq!(s.borrow().started(), 1, "a no starts nothing");
    // the button: the picked folder is the first of the top (Documents), chosen by an arrow press (KI-9983: never by default)
    h.event(&UiEvent::Key(UiKey::Down));
    h.record();
    tap(&mut h, "Share on network");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("Documents") && t.contains("SFTP")), "{:?}", h.app.pending_text());
}

/// F-SDK-2466: Stop ends the share and says so; an unplug (also noticed on the next tick) stops the shares inside that drive and says why; people connected are listed.
#[test]
fn a_share_stops_on_stop_and_when_its_drive_is_unplugged() {
    let (mut h, d, s) = rig();
    h.app.share_network("Documents", Protocol::Sftp, false).unwrap();
    tap(&mut h, "Yes");
    s.borrow_mut().connect("laptop");
    assert_eq!(h.app.connected("Documents"), vec!["laptop".to_string()]);
    h.app.stop_share("Documents").unwrap();
    assert_eq!(s.borrow().started(), 0);
    assert!(note(&h).contains("stopped") && h.app.shares().iter().all(|x| !x.on));
    assert!(h.app.stop_share("Documents").is_err() || !h.app.shares().iter().any(|x| x.on));
    // a share inside a drive
    h.app.share_network("Drives/Backup/pics", Protocol::Sftp, true).unwrap();
    tap(&mut h, "Yes");
    assert_eq!(s.borrow().started(), 1);
    d.borrow_mut().unplug("sdb");
    h.event(&UiEvent::Tick);
    assert_eq!(s.borrow().started(), 0, "the unplug stopped the server");
    assert!(note(&h).contains("stopped because its drive was unplugged"), "{}", note(&h));
    assert!(h.app.shares().iter().all(|x| !x.on));
}

/// F-SDK-2465 and F-SDK-2466: everything is reachable by chat: drives (free), eject (asks), share on the network (asks), stop (free); a refusal says why; with no port the tools say so.
#[test]
fn the_chat_tools_list_drives_eject_share_and_stop() {
    let (mut h, d, s) = rig();
    let specs = h.app.tool_specs();
    for (n, ask) in [("files_drives", false), ("files_drive_eject", true), ("files_share_network", true), ("files_share_stop", false)] {
        assert!(specs.iter().any(|t| t.name == n && t.ask == ask), "{n}");
    }
    let list = h.app.run_tool("files_drives", "{}").unwrap();
    assert!(list.contains("sdb") && list.contains("Backup stick") && list.contains("not open"), "{list}");
    let said = h.app.run_tool("files_share_network", r#"{"path":"Documents","protocol":"sftp","read_only":true}"#).unwrap();
    assert!(said.contains("iyakki.local:22") && s.borrow().started() == 1, "{said}");
    assert!(h.app.run_tool("files_share_network", r#"{"path":"Documents","protocol":"ftp"}"#).unwrap_err().contains("Plain FTP"));
    assert!(h.app.run_tool("files_share_network", r#"{"path":"Documents","protocol":"gopher"}"#).is_err());
    assert!(h.app.run_tool("files_share_stop", r#"{"path":"Documents"}"#).unwrap().contains("stopped"));
    assert!(h.app.run_tool("files_drive_eject", r#"{"drive":"sdb"}"#).unwrap().contains("Backup stick"));
    assert_eq!(d.borrow_mut().drives().unwrap().len(), 1);
    assert!(h.app.run_tool("files_drive_eject", r#"{"drive":"nope"}"#).is_err());
    let bare = FilesApp::new(Box::new(MemFiles::new()), Vec::new());
    let mut bare = bare;
    assert!(bare.run_tool("files_drives", "{}").unwrap_err().contains("no drives"));
    assert!(bare.run_tool("files_share_network", r#"{"path":"Documents","protocol":"sftp"}"#).unwrap_err().contains("cannot share"));
}

/// KI-9961 (test first): after Drives, a press on My files leaves the drives list and brings the Files view and its toolbar back (it stayed on "Nothing here yet." with the toolbar gone).
#[test]
fn my_files_after_drives_leaves_the_drives_list_and_brings_the_toolbar_back() {
    let (mut h, _d, _s) = rig();
    let l = h.record();
    assert!(action_of(&l, "New folder").is_some(), "the toolbar is there at the start: {:?}", l.texts());
    tap(&mut h, "Drives");
    assert!(!h.app.drive_names().is_empty(), "the drives list is on screen");
    tap(&mut h, "My files");
    assert!(h.app.drive_names().is_empty(), "My files leaves the drives list");
    let l = h.record();
    assert!(action_of(&l, "New folder").is_some(), "the toolbar came back: {:?}", l.texts());
    assert!(!l.texts().iter().any(|t| t.contains("Nothing here yet")), "{:?}", l.texts());
}
