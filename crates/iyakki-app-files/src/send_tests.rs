//! F-SDK-5903a write side (D-BULKCOPY-1), tests first: "Copy to server" and the chat tool `files_copy_to_place` ask ONE warning card (server, host:port, folder, files and bytes,
//! files on the target WILL BE REPLACED), queue nothing before Yes, queue every file as an upload that replaces, and the core logs the approval and the one result.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::remotefiles::{MemRemote, State, TransferInfo};
use iyakki_ui_sdk::remoteplace::RemotePlace;

use super::{FilesApp, ID};

fn action_of(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && h.action != 0).then_some(h.action) } else { None })
}

fn tap(h: &mut Host<FilesApp>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name).unwrap_or_else(|| panic!("no control {name:?}; the frame has {:?}", l.texts()));
    h.event(&UiEvent::Action(a));
    h.record();
}

fn has_control(h: &mut Host<FilesApp>, name: &str) -> bool {
    action_of(&h.record(), name).is_some()
}

/// Own files hold the folder `Pics` (a.png, sub/b.png) and the server `nas` is open on its top folder (which lists alpha.bin).
fn world() -> (MemRemote, Host<FilesApp>) {
    let mut own = MemFiles::new();
    own.put("Pics/a.png", "12345");
    own.put("Pics/sub/b.png", "1234567");
    let m = MemRemote::new().with_saved();
    m.pin(Some("SHA256:abc"));
    let app = FilesApp::new(Box::new(own), vec![Box::new(RemotePlace::new(Box::new(m.clone()), "nas"))]);
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    for _ in 0..3 {
        h.event(&UiEvent::Tick);
    }
    let own = h.record().texts().iter().map(|t| t.to_string()).collect::<Vec<_>>();
    tap(&mut h, own.iter().find(|t| t.trim_end_matches('/') == "Pics").unwrap_or_else(|| panic!("{own:?}")));
    h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Down)); // KI-9983: a row is chosen by the person, never by default
    h.record();
    tap(&mut h, "Copy");
    assert!(h.app.note().is_some_and(|(t, _)| t.starts_with("sub marked")), "{:?} {own:?}", h.app.note());
    tap(&mut h, "nas");
    tap(&mut h, "Allow");
    for _ in 0..4 {
        h.event(&UiEvent::Tick);
    }
    (m, h)
}

fn up(id: u64, state: State, done: u64, total: u64) -> TransferInfo {
    TransferInfo { id, download: false, remote: "/x".into(), local: "Pics/a.png".into(), done, total, state, note: String::new(), rate: 0, resumed: false }
}

#[test]
fn copy_to_server_walks_the_folder_asks_one_warning_card_queues_nothing_before_yes_then_replaces_and_logs() {
    let (m, mut h) = world();
    let texts = h.record().texts().iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert!(has_control(&mut h, "Copy to server"), "a server place with files marked in My files offers it; note {:?} {:?}", h.app.note(), texts);
    tap(&mut h, "Copy to server");
    let card = h.app.pending_text().expect("a card");
    assert!(card.contains("1 file (7 B)") && card.contains("nas.lan:22") && card.contains("WILL BE REPLACED") && card.contains("folder /"), "{card}");
    tap(&mut h, "No");
    assert!(m.started().is_empty(), "a no queues nothing");
    assert!(m.audit().is_empty(), "nothing approved, nothing logged as approved");
    tap(&mut h, "Copy to server");
    tap(&mut h, "Yes");
    let s = m.started();
    assert_eq!(s.len(), 1, "{s:?}");
    assert!(s.iter().all(|r| !r.download && r.overwrite), "uploads that replace");
    assert_eq!(s[0].remote, "/sub/b.png", "{s:?}");
    assert!(m.audit().iter().any(|l| l.contains("approved 1 file,")), "{:?}", m.audit());
    m.set_transfers(vec![up(1, State::Done, 7, 7)]);
    h.event(&UiEvent::Tick);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Copied 1 file")), "{:?}", h.app.note());
    assert_eq!(m.audit().iter().filter(|l| l.contains("done")).count(), 1, "one result line: {:?}", m.audit());
}

#[test]
fn the_button_is_absent_with_nothing_marked_and_the_tool_asks_and_queues_the_same_way() {
    let (m, mut h) = world();
    let spec = h.app.tool_specs().into_iter().find(|t| t.name == "files_copy_to_place").expect("the tool");
    assert!(spec.ask && spec.description.contains("REPLACED"), "{}", spec.description);
    let said = h.app.run_tool("files_copy_to_place", r#"{"place":"remote:nas","path":"Pics","dir":""}"#).unwrap();
    assert!(said.contains("2 files") && said.contains("nas") && said.contains("replace"), "{said}");
    assert_eq!(m.started().len(), 2);
    assert!(m.audit().iter().any(|l| l.contains("approved 2 files")), "{:?}", m.audit());
    // a refusal is a sentence and queues nothing more
    assert!(h.app.run_tool("files_copy_to_place", r#"{"place":"remote:nas","path":"Nope"}"#).is_err());
    assert!(h.app.run_tool("files_copy_to_place", r#"{"place":"own","path":"Pics"}"#).is_err(), "own files are not a server");
    assert!(h.app.run_tool("files_copy_to_place", r#"{"place":"remote:nas"}"#).is_err());
    assert_eq!(m.started().len(), 2, "refusals queue nothing");
}

#[test]
fn the_free_card_tool_says_the_warning_card_for_a_copy_and_queues_and_logs_nothing() {
    let (m, mut h) = world();
    let spec = h.app.tool_specs().into_iter().find(|t| t.name == "files_copy_to_place_card").expect("the free tool that shows the card");
    assert!(!spec.ask, "it only reads: the copy tool asks");
    let card = h.app.run_tool("files_copy_to_place_card", r#"{"place":"remote:nas","path":"Pics","dir":""}"#).unwrap();
    assert!(card.contains("2 files (12 B)") && card.contains("nas.lan:22") && card.contains("WILL BE REPLACED"), "{card}");
    assert!(m.started().is_empty() && m.audit().is_empty(), "nothing queued, nothing logged: {:?} {:?}", m.started(), m.audit());
    assert!(h.app.run_tool("files_copy_to_place_card", r#"{"place":"own","path":"Pics"}"#).is_err());
    assert!(h.app.run_tool("files_copy_to_place_card", r#"{"place":"remote:nas","path":"Nope"}"#).is_err());
    assert!(h.app.pending_text().is_none(), "no card is left waiting on the screen");
}
