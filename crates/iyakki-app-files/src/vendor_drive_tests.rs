//! A vendor drive in the one Files app (F-SDK-9910): the sign-in on the provider's own page (the core's open-address card first, the page only after Yes, a tick that notices the end),
//! the share-link card of its own, Remove this drive, the details lines, the trash words and the new chat tools. The drive here is a made-up one (`SignInDrive`) that follows the contract a
//! real one does; the real adapter over the core is tested in `iyakki-apps` against the core's fake. No network, no Google.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::{DirListing, EntryInfo, MemFiles};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::openaddress::MemOpenAddress;
use iyakki_ui_sdk::places::{Place, PlaceConnector, PlaceError, PlaceKind, PlaceState};

use super::{FilesApp, ID};

#[derive(Default)]
struct World {
    connected: bool,
    waiting: bool,
    ended: Option<Result<String, String>>,
    share_on: bool,
    shared: Vec<String>,
    removed: bool,
    trashed: Vec<String>,
}

struct SignInDrive(Rc<RefCell<World>>);

impl PlaceConnector for SignInDrive {
    fn place(&self) -> Place {
        let w = self.0.borrow();
        let state = if w.connected {
            PlaceState::Ready
        } else if w.waiting {
            PlaceState::Offline("waiting for you to finish signing in".into())
        } else {
            PlaceState::NeedsConsent(self.consent_card())
        };
        Place { id: "google-drive".into(), kind: PlaceKind::Drive, name: "Google Drive".into(), state }
    }
    fn consent_card(&self) -> String {
        "Files may list and read your Google Drive. Google's own page opens next.".into()
    }
    fn grant(&mut self) -> Result<(), PlaceError> {
        self.0.borrow_mut().waiting = true;
        Ok(())
    }
    fn sign_out(&mut self) {}
    fn list(&mut self, _dir: &str) -> Result<DirListing, PlaceError> {
        Ok(DirListing { dir: String::new(), entries: vec![EntryInfo { name: "a.txt".into(), is_dir: false, size: 5 }], truncated: false })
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
    fn delete(&mut self, p: &str) -> Result<(), PlaceError> {
        self.0.borrow_mut().trashed.push(p.into());
        Ok(())
    }
    fn delete_words(&mut self, p: &str) -> Result<String, PlaceError> {
        self.delete(p)?;
        Ok(format!("Moved {p} to the Google Drive trash. It stays there for 30 days."))
    }
    fn share_link(&mut self, _p: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Refused("Use the card.".into()))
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
        let mut w = self.0.borrow_mut();
        let r = w.ended.take()?;
        w.waiting = false;
        w.connected = r.is_ok();
        Some(r)
    }
    fn share_ask(&mut self, p: &str) -> Result<Option<(String, String)>, PlaceError> {
        if !self.0.borrow().share_on {
            return Err(PlaceError::Refused("The share-link switch for Google Drive is off.".into()));
        }
        Ok(Some(("c1".into(), format!("Make a link to {p} that anyone who has the link can read?"))))
    }
    fn share_answer(&mut self, _c: &str, yes: bool) -> Result<Option<String>, PlaceError> {
        if yes {
            self.0.borrow_mut().shared.push("a.txt".into());
        }
        Ok(yes.then(|| "https://drive.example/file/1".to_string()))
    }
    fn details(&mut self) -> Vec<String> {
        vec!["Account: Test Person".into(), format!("Share links are {}", if self.0.borrow().share_on { "on" } else { "off" })]
    }
    fn switch(&mut self, which: &str, on: bool) -> Result<String, PlaceError> {
        if which == "share" {
            self.0.borrow_mut().share_on = on;
            return Ok(format!("Share links are {}.", if on { "on" } else { "off" }));
        }
        Err(PlaceError::Refused("no such switch".into()))
    }
    fn connects(&self) -> bool {
        true
    }
    fn remove(&mut self) -> Option<Result<String, PlaceError>> {
        let mut w = self.0.borrow_mut();
        w.connected = false;
        w.removed = true;
        Some(Ok("Google Drive is disconnected: the access was revoked at Google.".into()))
    }
}

fn host(connected: bool) -> (Host<FilesApp>, Rc<RefCell<World>>, MemOpenAddress) {
    let w = Rc::new(RefCell::new(World { connected, ..World::default() }));
    let open = MemOpenAddress::new();
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let app = FilesApp::new(Box::new(own), vec![Box::new(SignInDrive(w.clone()))]).with_open_address(Box::new(open.clone()));
    (Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), w, open)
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

fn choose_drive(h: &mut Host<FilesApp>) {
    tap(h, "Google Drive");
}

#[test]
fn allow_asks_the_core_for_the_sign_in_card_and_the_page_opens_only_after_yes() {
    let (mut h, w, open) = host(false);
    choose_drive(&mut h);
    tap(&mut h, "Connect");
    assert!(open.opened().is_empty(), "nothing opens before the card is answered");
    assert_eq!(open.asked(), vec![("files".to_string(), "https://accounts.example/consent?x=1".to_string())]);
    assert!(h.app.pending_text().is_some_and(|t| t.contains("accounts.example") || !t.is_empty()));
    tap(&mut h, "Yes");
    assert_eq!(open.opened(), vec!["https://accounts.example/consent?x=1".to_string()]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("open in the Browser")));
    assert!(!w.borrow().connected);
    // the person finishes on Google's page; a tick notices it and the place opens
    w.borrow_mut().ended = Some(Ok("Test Person".into()));
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.chosen().state, PlaceState::Ready);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Connected as Test Person")));
    assert_eq!(h.app.names(), ["a.txt (5 B)"]);
}

#[test]
fn no_on_the_card_opens_nothing_and_cancels_the_waiting_sign_in() {
    let (mut h, w, open) = host(false);
    choose_drive(&mut h);
    tap(&mut h, "Connect");
    tap(&mut h, "No");
    assert!(open.opened().is_empty());
    assert_eq!(open.answers().last().map(|a| a.1), Some(false));
    assert!(!w.borrow().waiting, "the waiting sign-in was cancelled");
    assert!(h.app.note().is_some_and(|(t, _)| t.contains("you said no")));
}

#[test]
fn a_sign_in_that_fails_says_why_and_the_card_can_be_refused_by_the_core() {
    let (mut h, w, open) = host(false);
    choose_drive(&mut h);
    open.fail_next("The address is not allowed.");
    tap(&mut h, "Connect");
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("not allowed")));
    assert!(!w.borrow().waiting);
    tap(&mut h, "Connect");
    tap(&mut h, "Yes");
    w.borrow_mut().ended = Some(Err("IYAKKI was not allowed on Google's page.".into()));
    h.event(&UiEvent::Tick);
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("not allowed on Google's page")));
    assert_ne!(h.app.chosen().state, PlaceState::Ready);
}

#[test]
fn the_chat_tool_allow_never_opens_the_page_the_card_waits_for_the_persons_own_yes() {
    let (mut h, _w, open) = host(false);
    let r = h.app.run_tool("files_place_allow", r#"{"place":"google-drive"}"#).unwrap();
    assert!(r.contains("card is on the Files screen"), "{r}");
    assert!(open.opened().is_empty());
    assert!(h.app.pending_text().is_some());
}

#[test]
fn a_connected_drive_shows_its_details_and_share_links_ask_a_card_of_their_own() {
    let (mut h, w, _open) = host(true);
    choose_drive(&mut h);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("Account: Test Person")) && l.texts().iter().any(|t| t.contains("Share links are off")));
    // pick the file, press Share: the switch is off so the refusal is said in words, nothing is shared
    h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Down));
    tap(&mut h, "Share");
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("share-link switch")), "{:?}", h.app.note());
    assert!(w.borrow().shared.is_empty());
    tap(&mut h, "Share links");
    assert!(w.borrow().share_on);
    h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Down));
    tap(&mut h, "Share");
    assert!(h.app.pending_text().is_some_and(|t| t.contains("anyone who has the link can read")));
    tap(&mut h, "No");
    assert!(w.borrow().shared.is_empty(), "a no shares nothing");
    tap(&mut h, "Share");
    tap(&mut h, "Yes");
    assert_eq!(w.borrow().shared, ["a.txt"]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("https://drive.example/file/1")));
}

#[test]
fn remove_this_drive_revokes_and_the_place_asks_for_consent_again() {
    let (mut h, w, _o) = host(true);
    choose_drive(&mut h);
    tap(&mut h, "Disconnect");
    assert!(w.borrow().removed);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("revoked")));
    assert!(matches!(h.app.chosen().state, PlaceState::NeedsConsent(_)));
}

#[test]
fn the_new_chat_tools_list_read_delete_switch_and_remove_with_the_drives_own_words() {
    let (mut h, w, _o) = host(true);
    let tools = h.app.tool_specs();
    for (name, asks) in [("files_list", false), ("files_read", false), ("files_delete", true), ("files_place_switch", true), ("files_place_remove", true)] {
        assert!(tools.iter().any(|t| t.name == name && t.ask == asks), "{name}");
    }
    assert_eq!(h.app.run_tool("files_list", r#"{"place":"google-drive"}"#).unwrap(), "a.txt (5 bytes)");
    assert_eq!(h.app.run_tool("files_read", r#"{"place":"google-drive","path":"a.txt"}"#).unwrap(), "hello");
    let w1 = h.app.run_tool("files_delete", r#"{"place":"google-drive","path":"a.txt"}"#).unwrap();
    assert!(w1.contains("trash") && w1.contains("30 days"), "{w1}");
    assert_eq!(w.borrow().trashed, ["a.txt"]);
    assert!(h.app.run_tool("files_delete", r#"{"place":"own","path":"x"}"#).is_err());
    // share through the tool: off by default, then on, and the card's words are the tool's approval
    assert!(h.app.run_tool("files_share", r#"{"place":"google-drive","path":"a.txt"}"#).unwrap_err().contains("switch"));
    assert!(h.app.run_tool("files_place_switch", r#"{"place":"google-drive","which":"share","on":true}"#).unwrap().contains("on"));
    assert_eq!(h.app.run_tool("files_share", r#"{"place":"google-drive","path":"a.txt"}"#).unwrap(), "https://drive.example/file/1");
    assert!(h.app.run_tool("files_place_remove", r#"{"place":"google-drive"}"#).unwrap().contains("revoked"));
    assert!(h.app.run_tool("files_place_remove", r#"{"place":"nope"}"#).is_err());
}

#[test]
fn the_vendor_drive_draws_at_phone_window_and_desktop_size_with_every_target_big_enough() {
    for size in [(360, 640), (800, 480), (1280, 800)] {
        let w = Rc::new(RefCell::new(World { connected: true, ..World::default() }));
        let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(SignInDrive(w))]).with_open_address(Box::new(MemOpenAddress::new()));
        let mut h = Host::new(app, Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        choose_drive(&mut h);
        let l = h.record();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.action != 0 {
                    assert!(r.h >= 20.0 && r.w >= 20.0, "{} is {}x{} at {size:?}", hit.name, r.w, r.h);
                }
            }
        }
        assert!(action_of(&l, "Disconnect").is_some(), "{size:?}");
    }
}
