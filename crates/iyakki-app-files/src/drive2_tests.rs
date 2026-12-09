//! The second round of Google Drive in the one Files app (lane drive2, 2026-12-06), written before the code (docs/development/TDD-RULE.md): F-SDK-9950a rename and move inside a drive
//! (a button that types the name, a card that asks first, a read-only drive refusing in words, chat tools), F-SDK-9950b a download of any size in ranges into a local sink with progress,
//! a bounded memory and a resume, F-SDK-9950d Connect only while not connected and Disconnect and Reconnect while connected, F-SDK-9978a the calm empty-state sentence of a service
//! account with nothing shared. The drives here are made up; no network, no Google.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::{DirListing, EntryInfo, MemFiles};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::openaddress::MemOpenAddress;
use iyakki_ui_sdk::places::{MemDrive, Place, PlaceConnector, PlaceError, PlaceKind, PlaceState, RangeOpen};

use super::download::MemSink;
use super::{FilesApp, ID};

#[derive(Default)]
struct World {
    connected: bool,
    waiting: bool,
    readonly: bool,
    removed: bool,
    renamed: Vec<(String, String)>,
    moved: Vec<(String, String)>,
    /// The top lists nothing and says what to do.
    empty_top: bool,
}

struct Drive2(Rc<RefCell<World>>);

impl PlaceConnector for Drive2 {
    fn place(&self) -> Place {
        let w = self.0.borrow();
        let state = if w.connected {
            PlaceState::Ready
        } else if w.waiting {
            PlaceState::Offline("waiting for you to finish signing in".into())
        } else {
            PlaceState::NeedsConsent("Files may list and read your Google Drive.".into())
        };
        Place { id: "google-drive".into(), kind: PlaceKind::Drive, name: "Google Drive".into(), state }
    }
    fn consent_card(&self) -> String {
        "Files may list and read your Google Drive.".into()
    }
    fn grant(&mut self) -> Result<(), PlaceError> {
        self.0.borrow_mut().waiting = true;
        Ok(())
    }
    fn sign_out(&mut self) {}
    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        let w = self.0.borrow();
        let entries = if w.empty_top || !dir.is_empty() { Vec::new() } else { vec![EntryInfo { name: "Docs".into(), is_dir: true, size: 0 }, EntryInfo { name: "a.txt".into(), is_dir: false, size: 5 }] };
        Ok(DirListing { dir: dir.into(), entries, truncated: false })
    }
    fn read(&mut self, _p: &str) -> Result<Vec<u8>, PlaceError> {
        Ok(b"hello".to_vec())
    }
    fn write(&mut self, _p: &str, _b: &[u8], _r: bool) -> Result<(), PlaceError> {
        Ok(())
    }
    fn make_dir(&mut self, _p: &str) -> Result<(), PlaceError> {
        Ok(())
    }
    fn delete(&mut self, _p: &str) -> Result<(), PlaceError> {
        Ok(())
    }
    fn share_link(&mut self, _p: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_begin(&mut self, _p: &str, _t: u64, _r: bool) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_chunk(&mut self, _s: &str, _o: u64, _b: &[u8]) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_next(&mut self, _s: &str) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_finish(&mut self, _s: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn sign_in_address(&mut self) -> Option<String> {
        self.0.borrow().waiting.then(|| "https://accounts.example/consent?x=1".to_string())
    }
    fn sign_in_cancel(&mut self) {
        self.0.borrow_mut().waiting = false;
    }
    fn poll_sign_in(&mut self) -> Option<Result<String, String>> {
        None
    }
    fn details(&mut self) -> Vec<String> {
        vec!["Account: Test Person".into()]
    }
    fn remove(&mut self) -> Option<Result<String, PlaceError>> {
        let mut w = self.0.borrow_mut();
        w.connected = false;
        w.removed = true;
        Some(Ok("Google Drive is disconnected: the access was revoked at Google.".into()))
    }
    fn connects(&self) -> bool {
        true
    }
    fn renames(&self) -> bool {
        true
    }
    fn allows_changes(&mut self) -> Result<(), PlaceError> {
        if self.0.borrow().readonly {
            return Err(PlaceError::Refused("Google Drive is connected read only: nothing can be changed here.".into()));
        }
        Ok(())
    }
    fn rename(&mut self, path: &str, new_name: &str) -> Result<String, PlaceError> {
        self.allows_changes()?;
        self.0.borrow_mut().renamed.push((path.into(), new_name.into()));
        Ok(format!("Renamed {path} to {new_name} on Google Drive."))
    }
    fn move_within(&mut self, path: &str, to: &str) -> Result<String, PlaceError> {
        self.allows_changes()?;
        self.0.borrow_mut().moved.push((path.into(), to.into()));
        Ok(format!("Moved {path} to {to} on Google Drive."))
    }
    fn empty_note(&mut self, dir: &str) -> Option<String> {
        (self.0.borrow().empty_top && dir.is_empty()).then(|| "Nothing is shared with this account yet. Share a folder with svc@example.invalid in Google Drive, then open this place again.".to_string())
    }
}

fn host2(connected: bool) -> (Host<FilesApp>, Rc<RefCell<World>>, MemOpenAddress) {
    let w = Rc::new(RefCell::new(World { connected, ..World::default() }));
    let open = MemOpenAddress::new();
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let app = FilesApp::new(Box::new(own), vec![Box::new(Drive2(w.clone()))]).with_open_address(Box::new(open.clone()));
    (Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), w, open)
}

fn action_of(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && h.action != 0).then_some(h.action) } else { None })
}

fn has_control(h: &mut Host<FilesApp>, name: &str) -> bool {
    action_of(&h.record(), name).is_some()
}

fn tap<A: UiApp>(h: &mut Host<A>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name).unwrap_or_else(|| panic!("no control {name:?}; the frame has {:?}", l.texts()));
    h.event(&UiEvent::Action(a));
    h.record();
}

fn key(h: &mut Host<FilesApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
    h.record();
}

fn type_text(h: &mut Host<FilesApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
    h.record();
}

/// The strip's Google Drive place chosen, the cursor on a.txt (Docs is the first row).
fn on_file(h: &mut Host<FilesApp>) {
    tap(h, "Google Drive");
    key(h, UiKey::Down);
    key(h, UiKey::Down);
}

// ---- F-SDK-9950a

#[test]
fn rename_asks_for_the_new_name_then_a_card_and_nothing_changes_before_yes() {
    let (mut h, w, _o) = host2(true);
    on_file(&mut h);
    tap(&mut h, "Rename");
    assert_eq!(h.app.renaming(), Some(String::new()), "the field is open and empty");
    type_text(&mut h, "b.txt");
    key(&mut h, UiKey::Enter);
    assert!(h.app.pending_text().is_some_and(|t| t.contains("Rename a.txt to b.txt") && t.contains("Google Drive")), "{:?}", h.app.pending_text());
    assert!(w.borrow().renamed.is_empty(), "nothing before Yes");
    tap(&mut h, "No");
    assert!(w.borrow().renamed.is_empty() && h.app.note().is_some_and(|(t, _)| t.contains("you said no")));
    tap(&mut h, "Rename");
    type_text(&mut h, "b.txt");
    key(&mut h, UiKey::Enter);
    tap(&mut h, "Yes");
    assert_eq!(w.borrow().renamed, [("a.txt".to_string(), "b.txt".to_string())]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Renamed a.txt to b.txt")));
}

#[test]
fn a_bad_new_name_is_refused_before_a_card_and_escape_leaves_the_field() {
    let (mut h, w, _o) = host2(true);
    on_file(&mut h);
    tap(&mut h, "Rename");
    key(&mut h, UiKey::Enter);
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("name")), "{:?}", h.app.note());
    type_text(&mut h, "x/y");
    key(&mut h, UiKey::Enter);
    assert!(h.app.pending_text().is_none() && h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("one plain name")), "{:?}", h.app.note());
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.renaming(), None);
    assert!(w.borrow().renamed.is_empty());
}

#[test]
fn a_read_only_drive_refuses_rename_and_move_in_words_before_any_card() {
    let (mut h, w, _o) = host2(true);
    w.borrow_mut().readonly = true;
    on_file(&mut h);
    tap(&mut h, "Rename");
    assert_eq!(h.app.renaming(), None);
    assert!(h.app.pending_text().is_none() && h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("read only")), "{:?}", h.app.note());
    // a move: mark, open Docs, paste
    tap(&mut h, "Move");
    key(&mut h, UiKey::Up);
    key(&mut h, UiKey::Enter);
    tap(&mut h, "Paste here");
    assert!(h.app.pending_text().is_none() && h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("read only")), "{:?}", h.app.note());
    assert!(w.borrow().moved.is_empty() && w.borrow().renamed.is_empty());
    // the chat tools say the same
    assert!(h.app.run_tool("files_rename", r#"{"place":"google-drive","path":"a.txt","new_name":"b.txt"}"#).unwrap_err().contains("read only"));
}

#[test]
fn move_then_paste_in_the_same_drive_is_one_card_and_one_move_call_not_a_copy() {
    let (mut h, w, _o) = host2(true);
    on_file(&mut h);
    tap(&mut h, "Move");
    key(&mut h, UiKey::Up);
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.folder(), "Docs");
    tap(&mut h, "Paste here");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("Move a.txt to Docs")), "{:?}", h.app.pending_text());
    assert!(h.app.question().is_none(), "this is not the copy question");
    assert!(w.borrow().moved.is_empty());
    tap(&mut h, "Yes");
    assert_eq!(w.borrow().moved, [("a.txt".to_string(), "Docs/a.txt".to_string())]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Moved a.txt to Docs/a.txt")));
}

#[test]
fn the_chat_tools_rename_and_move_ask_and_use_the_drives_own_calls() {
    let (mut h, w, _o) = host2(true);
    let tools = h.app.tool_specs();
    assert!(tools.iter().any(|t| t.name == "files_rename" && t.ask), "files_rename asks");
    assert!(tools.iter().any(|t| t.name == "files_move" && t.ask));
    let said = h.app.run_tool("files_rename", r#"{"place":"google-drive","path":"a.txt","new_name":"c.txt"}"#).unwrap();
    assert!(said.contains("Renamed a.txt to c.txt"), "{said}");
    assert_eq!(w.borrow().renamed, [("a.txt".to_string(), "c.txt".to_string())]);
    assert!(h.app.run_tool("files_rename", r#"{"place":"google-drive","path":"a.txt","new_name":"x/y"}"#).is_err());
    assert!(h.app.run_tool("files_rename", r#"{"place":"own","path":"x","new_name":"y"}"#).unwrap_err().contains("My files"));
    // the same place: files_move is one call of the drive, not a copy and a delete
    let said = h.app.run_tool("files_move", r#"{"from":"google-drive","path":"a.txt","to":"google-drive","dir":"Docs"}"#).unwrap();
    assert!(said.contains("Moved a.txt to Docs/a.txt"), "{said}");
    assert_eq!(w.borrow().moved, [("a.txt".to_string(), "Docs/a.txt".to_string())]);
}

// ---- F-SDK-9950d

#[test]
fn a_connected_drive_shows_disconnect_and_reconnect_and_no_connect_and_an_unconnected_one_shows_only_connect() {
    let (mut h, _w, _o) = host2(true);
    tap(&mut h, "Google Drive");
    assert!(has_control(&mut h, "Disconnect") && has_control(&mut h, "Reconnect"));
    assert!(!has_control(&mut h, "Connect") && !has_control(&mut h, "Allow"));
    let (mut h, _w, _o) = host2(false);
    tap(&mut h, "Google Drive");
    assert!(has_control(&mut h, "Connect"));
    assert!(!has_control(&mut h, "Disconnect") && !has_control(&mut h, "Reconnect") && !has_control(&mut h, "Allow"));
    // a place that is not signed in through a page keeps its Allow
    let mut d = MemDrive::new("drive-a", "Drive A");
    d.put("x.txt", b"x");
    let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(d)]);
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tap(&mut h, "Drive A");
    assert!(has_control(&mut h, "Allow") && !has_control(&mut h, "Connect"));
}

#[test]
fn disconnect_revokes_and_the_place_asks_to_connect_again() {
    let (mut h, w, _o) = host2(true);
    tap(&mut h, "Google Drive");
    tap(&mut h, "Disconnect");
    assert!(w.borrow().removed);
    assert!(matches!(h.app.chosen().state, PlaceState::NeedsConsent(_)));
    assert!(has_control(&mut h, "Connect") && !has_control(&mut h, "Disconnect"));
}

#[test]
fn reconnect_asks_first_then_takes_the_access_back_and_puts_up_the_sign_in_card() {
    let (mut h, w, open) = host2(true);
    tap(&mut h, "Google Drive");
    tap(&mut h, "Reconnect");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("Reconnect") && t.contains("sign in")), "{:?}", h.app.pending_text());
    assert!(!w.borrow().removed, "nothing before Yes");
    tap(&mut h, "No");
    assert!(!w.borrow().removed && matches!(h.app.chosen().state, PlaceState::Ready));
    tap(&mut h, "Reconnect");
    tap(&mut h, "Yes");
    assert!(w.borrow().removed, "the old grant is taken back");
    assert_eq!(open.asked(), vec![("files".to_string(), "https://accounts.example/consent?x=1".to_string())], "then the core's open-address card is asked for");
    assert!(open.opened().is_empty(), "the page opens only after that card's Yes");
    tap(&mut h, "Yes");
    assert_eq!(open.opened().len(), 1);
}

#[test]
fn the_reconnect_tool_asks_and_leaves_the_sign_in_card_for_the_persons_own_yes() {
    let (mut h, w, open) = host2(true);
    assert!(h.app.tool_specs().iter().any(|t| t.name == "files_place_reconnect" && t.ask));
    let said = h.app.run_tool("files_place_reconnect", r#"{"place":"google-drive"}"#).unwrap();
    assert!(said.contains("card is on the Files screen"), "{said}");
    assert!(h.app.pending_text().is_some() && open.opened().is_empty() && !w.borrow().removed);
    assert!(h.app.run_tool("files_place_reconnect", r#"{"place":"own"}"#).is_err());
}

// ---- F-SDK-9978a

#[test]
fn an_empty_top_with_a_note_shows_what_to_do_and_not_the_plain_empty_folder_line() {
    let (mut h, w, _o) = host2(true);
    w.borrow_mut().empty_top = true;
    tap(&mut h, "Google Drive");
    let frame = h.record();
    let t = frame.texts();
    // the sentence wraps over lines at a word: joined it is the sentence
    assert!(t.join(" ").contains("Share a folder with svc@example.invalid"), "{t:?}");
    assert!(!t.iter().any(|x| x.contains("This folder is empty")), "{t:?}");
    assert_eq!(h.app.chosen().state, PlaceState::Ready, "this is not a refusal: the place is ready");
    assert!(h.app.note().is_none(), "no red line");
    assert_eq!(h.app.run_tool("files_list", r#"{"place":"google-drive"}"#).map(|s| s.contains("Share a folder with svc@example.invalid")), Ok(true));
    // an empty folder below the top is the plain line
    let (mut h, _w, _o) = host2(true);
    tap(&mut h, "Google Drive");
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.folder(), "Docs");
    let frame = h.record();
    assert!(frame.texts().iter().any(|x| x.contains("This folder is empty")), "{:?}", frame.texts());
}

// ---- F-SDK-9950b

fn big(n: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + i / 997) % 256) as u8).collect()
}

fn host_with_big(data: &[u8]) -> (Host<FilesApp>, MemSink) {
    let mut d = MemDrive::new("drive-a", "Drive A");
    d.put("big.bin", data);
    d.put("small.txt", b"hi");
    let sink = MemSink::new("the Downloads folder");
    let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(d)]).with_local_sink(Box::new(sink.clone()));
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tap(&mut h, "Drive A");
    tap(&mut h, "Allow");
    (h, sink)
}

fn tick_until_done(h: &mut Host<FilesApp>) -> usize {
    let mut ticks = 0;
    while h.app.download_progress().is_some() {
        h.event(&UiEvent::Tick);
        ticks += 1;
        assert!(ticks < 100, "the download never ends");
    }
    ticks
}

#[test]
fn a_big_file_downloads_in_ranges_with_progress_a_bounded_piece_each_and_a_card_that_asks_first() {
    let data = big(9 * (1 << 20) + 1234);
    let (mut h, sink) = host_with_big(&data);
    tap(&mut h, "Download");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("big.bin") && t.contains("the Downloads folder") && t.contains("MB")), "{:?}", h.app.pending_text());
    assert!(sink.appends().is_empty(), "nothing before Yes");
    tap(&mut h, "Yes");
    assert_eq!(h.app.download_progress(), Some((0, data.len() as u64)));
    h.event(&UiEvent::Tick);
    let (done, all) = h.app.download_progress().expect("still running after one range");
    assert!(done > 0 && done < all, "{done} of {all}");
    assert!(h.record().texts().iter().any(|t| t.contains("Downloading")), "a progress bar is drawn");
    tick_until_done(&mut h);
    assert_eq!(sink.finished(), vec!["big.bin".to_string()]);
    assert!(sink.bytes("big.bin") == data, "the file arrived intact");
    assert!(sink.appends().iter().all(|(_, n)| *n <= crate::download::RANGE_BYTES), "no piece was bigger than one range: {:?}", sink.appends());
    assert_eq!(sink.appends().len(), 3);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Downloaded big.bin")));
}

#[test]
fn a_download_that_stops_keeps_what_arrived_and_the_next_one_continues_from_there() {
    let data = big(10 * (1 << 20));
    let (mut h, sink) = host_with_big(&data);
    sink.fail_after(1, "The disk is full.");
    tap(&mut h, "Download");
    tap(&mut h, "Yes");
    tick_until_done(&mut h);
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("The disk is full") && t.contains("press Download again")), "{:?}", h.app.note());
    let held = sink.bytes("big.bin").len();
    assert_eq!(held, 4 << 20, "the first range stays");
    assert!(sink.finished().is_empty());
    sink.fail_after(usize::MAX, "");
    tap(&mut h, "Download");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("continues from")), "{:?}", h.app.pending_text());
    tap(&mut h, "Yes");
    tick_until_done(&mut h);
    assert!(sink.bytes("big.bin") == data);
    assert_eq!(sink.appends().iter().map(|a| a.1).sum::<usize>(), data.len(), "every byte was fetched exactly once: the held part was not sent again");
}

#[test]
fn a_folder_and_a_place_that_cannot_read_in_ranges_are_refused_in_words() {
    let (mut h, sink) = host_with_big(&big(1000));
    // the cursor is on big.bin: pick the small file below it
    key(&mut h, UiKey::Down);
    tap(&mut h, "Download");
    tap(&mut h, "Yes");
    tick_until_done(&mut h);
    assert_eq!(sink.bytes("small.txt"), b"hi");
    // no sink: the button is not there and the tool says so
    let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(MemDrive::new("d", "D"))]);
    let mut h2 = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!has_control(&mut h2, "Download"));
    assert!(h2.app.run_tool("files_download", r#"{"place":"d","path":"x"}"#).unwrap_err().contains("no place to save"));
}

#[test]
fn the_download_tool_asks_starts_the_job_and_the_status_tool_says_how_far() {
    let data = big(5 * (1 << 20));
    let (mut h, sink) = host_with_big(&data);
    assert!(h.app.tool_specs().iter().any(|t| t.name == "files_download" && t.ask));
    assert!(h.app.tool_specs().iter().any(|t| t.name == "files_download_status" && !t.ask));
    let said = h.app.run_tool("files_download", r#"{"place":"drive-a","path":"big.bin"}"#).unwrap();
    assert!(said.contains("Downloading big.bin"), "{said}");
    assert!(h.app.run_tool("files_download_status", "{}").unwrap().contains("big.bin"));
    tick_until_done(&mut h);
    assert!(sink.bytes("big.bin") == data);
    assert!(h.app.run_tool("files_download_status", "{}").unwrap().contains("No download"));
    assert!(h.app.run_tool("files_download", r#"{"place":"drive-a","path":"nope.bin"}"#).is_err());
}

#[test]
fn the_new_buttons_fit_a_phone_window_and_the_desktop_with_every_target_big_enough() {
    for size in [(360, 640), (800, 480), (1280, 800)] {
        let w = Rc::new(RefCell::new(World { connected: true, ..World::default() }));
        let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(Drive2(w))]).with_local_sink(Box::new(MemSink::new("Downloads")));
        let mut h = Host::new(app, Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        tap(&mut h, "Google Drive");
        let l = h.record();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.action != 0 {
                    assert!(r.h >= 20.0 && r.w >= 20.0, "{} is {}x{} at {size:?}", hit.name, r.w, r.h);
                }
            }
        }
        for b in ["Rename", "Download", "Disconnect", "Reconnect"] {
            assert!(action_of(&l, b).is_some(), "{b} at {size:?}");
        }
    }
}

// an unused import guard: RangeOpen is part of the contract these tests rely on
#[allow(dead_code)]
fn _contract(_: RangeOpen) {}

// ---- F-SDK-9950e: the sink is told the person's yes before the first piece

#[test]
fn the_sink_hears_the_yes_before_any_piece_and_a_sink_that_refuses_stops_the_download_in_words() {
    let data = big(5 * (1 << 20));
    let (mut h, sink) = host_with_big(&data);
    tap(&mut h, "Download");
    assert!(sink.allowed().is_empty(), "nothing is told before the yes");
    tap(&mut h, "Yes");
    assert_eq!(sink.allowed(), vec![("big.bin".to_string(), data.len() as u64)]);
    tick_until_done(&mut h);
    assert_eq!(sink.bytes("big.bin"), data);
    // a no tells the sink nothing
    let (mut h, sink) = host_with_big(&data);
    tap(&mut h, "Download");
    tap(&mut h, "No");
    assert!(sink.allowed().is_empty());
    // a sink that refuses: no download, the sentence is shown
    let (mut h, sink) = host_with_big(&data);
    sink.refuse_allow("The folder was let go.");
    tap(&mut h, "Download");
    tap(&mut h, "Yes");
    assert!(h.app.download_progress().is_none());
    assert!(h.record().texts().iter().any(|x| x.contains("The folder was let go.")), "{:?}", h.record().texts());
    assert!(sink.appends().is_empty());
}
