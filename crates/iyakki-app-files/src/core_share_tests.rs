//! F-SDK-9966 (written first): the Files app's Share switch over a server that asks its OWN card (the core's). The card the person says yes to is the core's words (protocol, folder, address, who
//! can change files); the app starts nothing and opens no port; Stop stops that one share only; a share the core ended on its own (its folder or drive is gone) turns the switch off and says why;
//! the chat tools go the same way. The server here is a made-up one that records every call. To remove: delete this file and its `mod` line.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::share::{Protocol, ShareServer};
use super::{FilesApp, ID};

#[derive(Default)]
struct Calls {
    log: Vec<String>,
    ended: Vec<(String, String)>,
    next: u32,
}

/// A server that behaves like the core's: its own card, a start only on the answer, one share stopped at a time.
struct CoreLike(Rc<RefCell<Calls>>);

impl ShareServer for CoreLike {
    fn address(&self, _p: Protocol) -> String {
        "the-address-comes-with-the-core-card".into()
    }
    fn start(&mut self, _p: Protocol, path: &str, _ro: bool) -> Result<(), String> {
        self.0.borrow_mut().log.push(format!("OLD start {path}"));
        Ok(())
    }
    fn stop(&mut self) {
        self.0.borrow_mut().log.push("OLD stop-all".into());
    }
    fn clients(&self) -> Vec<String> {
        vec!["amy from 192.168.1.20".into()]
    }
    fn ask(&mut self, p: Protocol, path: &str, read_only: bool) -> Result<Option<(String, String)>, String> {
        let mut c = self.0.borrow_mut();
        c.next += 1;
        c.log.push(format!("ask {path} ro={read_only}"));
        let who = if read_only { "The share is read only: nobody can change files." } else { "Everyone who logs in with your key can CHANGE the files in this folder." };
        Ok(Some((format!("c{}", c.next), format!("CORE CARD: share the folder \"{path}\" over {} at core.local:22{:02}? {who}", p.name(), c.next))))
    }
    fn answer(&mut self, call: &str, yes: bool) -> Result<Option<String>, String> {
        let mut c = self.0.borrow_mut();
        c.log.push(format!("answer {call} {}", if yes { "yes" } else { "no" }));
        Ok(yes.then(|| format!("core.local:22{}", call.trim_start_matches('c'))))
    }
    fn stop_one(&mut self, path: &str) -> bool {
        self.0.borrow_mut().log.push(format!("stop {path}"));
        true
    }
    fn ended(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.0.borrow_mut().ended)
    }
}

fn rig() -> (Host<FilesApp>, Rc<RefCell<Calls>>) {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "hello");
    f.put("Music/s.mp3", "la");
    let calls = Rc::new(RefCell::new(Calls::default()));
    let app = FilesApp::new(Box::new(f), Vec::new()).with_shares(Box::new(CoreLike(calls.clone())));
    let mut h = Host::new(app, Look::default(), Arrangement::single(900, 600), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    (h, calls)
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

#[test]
fn the_card_is_the_cores_and_nothing_starts_before_yes() {
    let (mut h, c) = rig();
    h.app.share_network("Music", Protocol::Sftp, true).unwrap();
    let q = h.app.pending_text().expect("the card");
    assert!(q.starts_with("CORE CARD") && q.contains("read only"), "the person reads the core's words: {q}");
    assert_eq!(c.borrow().log, ["ask Music ro=true"], "asking only asks");
    h.record();
    tap(&mut h, "Yes");
    assert_eq!(c.borrow().log, ["ask Music ro=true", "answer c1 yes"], "the yes goes to the core; the app starts no server itself");
    assert!(h.app.shares()[0].on && h.app.shares()[0].address.as_deref().is_some_and(|a| a.starts_with("core.local:")), "{:?}", h.app.shares());
    assert!(note(&h).contains("core.local:"), "the address is said: {}", note(&h));
    assert_eq!(h.app.connected("Music"), vec!["amy from 192.168.1.20".to_string()]);
}

#[test]
fn a_no_goes_to_the_core_too_and_starts_nothing() {
    let (mut h, c) = rig();
    h.app.share_network("Music", Protocol::Sftp, false).unwrap();
    assert!(h.app.pending_text().unwrap().contains("CHANGE"), "changes are said in words");
    h.record();
    tap(&mut h, "No");
    assert_eq!(c.borrow().log, ["ask Music ro=false", "answer c1 no"]);
    assert!(h.app.shares().iter().all(|s| !s.on) && note(&h).contains("Not shared"));
}

#[test]
fn stop_ends_that_one_share_and_the_others_run_on_untouched() {
    let (mut h, c) = rig();
    for folder in ["Music", "Documents"] {
        h.app.share_network(folder, Protocol::Sftp, true).unwrap();
        h.record();
        tap(&mut h, "Yes");
    }
    h.app.stop_share("Music").unwrap();
    let log = c.borrow().log.clone();
    assert!(log.contains(&"stop Music".to_string()) && !log.iter().any(|l| l.starts_with("OLD")), "only that share is stopped; nothing is restarted: {log:?}");
    assert_eq!(h.app.shares().iter().filter(|s| s.on).map(|s| s.path.as_str()).collect::<Vec<_>>(), ["Documents"]);
    assert!(note(&h).contains("stopped"));
}

#[test]
fn a_share_the_core_ended_turns_the_switch_off_and_says_why_once() {
    let (mut h, c) = rig();
    h.app.share_network("Documents", Protocol::Sftp, true).unwrap();
    h.record();
    tap(&mut h, "Yes");
    c.borrow_mut().ended.push(("Documents".into(), "The share of Documents stopped because its folder is gone (a drive may have been unplugged).".into()));
    h.event(&UiEvent::Tick);
    assert!(h.app.shares().iter().all(|s| !s.on), "the switch is off");
    assert!(note(&h).contains("folder is gone"), "{}", note(&h));
    h.event(&UiEvent::Tick);
    assert!(h.app.stop_share("Documents").is_err(), "nothing left to stop");
}

#[test]
fn the_chat_tools_go_through_the_cores_card_and_stop_one_share() {
    let (mut h, c) = rig();
    let said = h.app.run_tool("files_share_network", r#"{"path":"Documents","protocol":"sftp","read_only":true}"#).unwrap();
    assert!(said.contains("core.local:"), "{said}");
    assert_eq!(c.borrow().log, ["ask Documents ro=true", "answer c1 yes"]);
    assert!(h.app.run_tool("files_share_stop", r#"{"path":"Documents"}"#).unwrap().contains("stopped"));
    assert!(c.borrow().log.contains(&"stop Documents".to_string()));
}
