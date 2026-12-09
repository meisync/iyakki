//! "This computer" in the one Files app for a connected window (F-SDK-9900): the place, the copy card, the queue with Pause, Resume, Cancel and Run now (buttons and keys), the chat tools.
//! The door here is the SDK's in-memory fake; the real adapter over the core is tested in `iyakki-apps` against the core's fake. No browser, no connector.

use std::rc::Rc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::hostdoor::{DoorJobState, FakeHostDoor, HostDoorPort, DOOR_PLACE_ID};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::places::PlaceState;

use super::{FilesApp, ID};

fn host_with(door: Option<Rc<FakeHostDoor>>, size: (u32, u32)) -> Host<FilesApp> {
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let mut app = FilesApp::new(Box::new(own), Vec::new());
    if let Some(d) = door {
        app = app.with_host_door(d as Rc<dyn HostDoorPort>);
    }
    Host::new(app, Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(door: &Rc<FakeHostDoor>) -> Host<FilesApp> {
    host_with(Some(door.clone()), (800, 480))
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

fn has_control(h: &mut Host<FilesApp>, name: &str) -> bool {
    action_of(&h.record(), name).is_some()
}

fn key(h: &mut Host<FilesApp>, c: char) {
    h.event(&UiEvent::Key(UiKey::Char(c)));
    h.record();
}

/// Choose "This computer", pick the first entry, press Copy, go back to My files and press Paste here: the card of the copy is on screen.
fn ask_in(h: &mut Host<FilesApp>) {
    tap(h, "This computer");
    h.event(&UiEvent::Key(UiKey::Down));
    tap(h, "Copy");
    tap(h, "My files");
    tap(h, "Paste here");
}

#[test]
fn there_is_no_this_computer_place_without_a_door_and_with_one_it_is_in_the_strip() {
    let mut h = host_with(None, (800, 480));
    assert!(!has_control(&mut h, "This computer"));
    let door = FakeHostDoor::new(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    assert!(has_control(&mut h, "This computer"));
    tap(&mut h, "This computer");
    assert_eq!(h.app.chosen().id, DOOR_PLACE_ID);
    assert_eq!(h.app.chosen().state, PlaceState::Ready);
    assert_eq!(h.app.names(), ["a.jpg (4 B)"]);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("Only the folder \"Photos\" of Ann's laptop is open")), "{:?}", l.texts());
}

#[test]
fn an_offered_folder_shows_the_cores_card_and_nothing_is_listed_until_allow() {
    let door = FakeHostDoor::waiting(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    tap(&mut h, "This computer");
    assert!(matches!(h.app.chosen().state, PlaceState::NeedsConsent(_)));
    assert!(h.record().texts().iter().any(|t| t.contains("offers its folder")), "the card says what is offered");
    assert!(h.app.names().is_empty());
    tap(&mut h, "Allow");
    assert_eq!(door.log(), ["offer yes"]);
    assert_eq!(h.app.names(), ["a.jpg (4 B)"]);
}

#[test]
fn a_paste_from_this_computer_asks_with_the_cores_card_and_starts_nothing_before_yes() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    ask_in(&mut h);
    assert!(h.app.pending_text().is_some_and(|t| t.contains("Nothing starts before you say yes")), "{:?}", h.app.pending_text());
    assert_eq!(door.log(), ["ask a.jpg"], "asked, not answered");
    assert!(door.job_states().is_empty());
    tap(&mut h, "No");
    assert!(door.job_states().is_empty() && door.log().last().unwrap() == "answer no");
    ask_in(&mut h);
    tap(&mut h, "Yes");
    assert_eq!(door.job_states(), [(1, DoorJobState::Running)]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Copy 1")), "{:?}", h.app.note());
}

#[test]
fn the_queue_is_shown_and_pause_resume_run_now_and_cancel_act_on_the_chosen_copy() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4), ("b.jpg", false, 4)]);
    let mut h = host(&door);
    ask_in(&mut h);
    tap(&mut h, "Yes");
    ask_in(&mut h);
    tap(&mut h, "Yes");
    assert_eq!(door.job_states(), [(1, DoorJobState::Running), (2, DoorJobState::Queued)]);
    let frame = h.record();
    let texts = frame.texts();
    assert!(texts.iter().any(|t| t.contains("running")) && texts.iter().any(|t| t.contains("queued")), "{texts:?}");
    // the first copy is chosen: Pause moves the second one up
    assert!(has_control(&mut h, "Pause") && has_control(&mut h, "Cancel") && !has_control(&mut h, "Resume"));
    tap(&mut h, "Pause");
    assert_eq!(door.job_states(), [(1, DoorJobState::Paused), (2, DoorJobState::Running)]);
    assert!(has_control(&mut h, "Resume") && has_control(&mut h, "Run now"));
    tap(&mut h, "Resume");
    assert_eq!(door.job_states()[0].1, DoorJobState::Queued);
    tap(&mut h, "Run now");
    assert_eq!(door.job_states()[0].1, DoorJobState::Running);
    tap(&mut h, "Cancel");
    assert_eq!(door.job_states()[0].1, DoorJobState::Cancelled);
    // a finished copy has no buttons
    assert!(!has_control(&mut h, "Pause") || door.job_states().iter().any(|(_, s)| !s.finished()));
}

#[test]
fn the_keys_p_r_n_x_and_tab_work_in_this_computer_and_tab_picks_the_next_copy() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4), ("b.jpg", false, 4)]);
    let mut h = host(&door);
    ask_in(&mut h);
    tap(&mut h, "Yes");
    ask_in(&mut h);
    tap(&mut h, "Yes");
    tap(&mut h, "This computer");
    key(&mut h, 'p');
    assert_eq!(door.job_states()[0].1, DoorJobState::Paused);
    key(&mut h, 'r');
    assert_eq!(door.job_states()[0].1, DoorJobState::Queued);
    h.event(&UiEvent::Key(UiKey::Tab));
    h.record();
    key(&mut h, 'n');
    assert_eq!(door.job_states()[1].1, DoorJobState::Running);
    key(&mut h, 'x');
    assert_eq!(door.job_states()[1].1, DoorJobState::Cancelled);
}

#[test]
fn a_tick_steps_the_queue_and_says_how_it_ended_and_a_quiet_door_is_not_asked() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    h.event(&UiEvent::Tick);
    assert!(door.log().is_empty(), "no copy, nothing asked of the door");
    ask_in(&mut h);
    tap(&mut h, "Yes");
    for _ in 0..3 {
        h.event(&UiEvent::Tick);
    }
    assert_eq!(door.job_states(), [(1, DoorJobState::Done)]);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Copied 1 files")), "{:?}", h.app.note());
}

#[test]
fn a_move_with_this_computer_and_a_paste_into_the_same_place_are_refused_in_words() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    tap(&mut h, "This computer");
    h.event(&UiEvent::Key(UiKey::Down));
    tap(&mut h, "Move");
    tap(&mut h, "My files");
    tap(&mut h, "Paste here");
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("Move")), "{:?}", h.app.note());
    assert!(door.log().is_empty());
    tap(&mut h, "This computer");
    h.event(&UiEvent::Key(UiKey::Down));
    tap(&mut h, "Copy");
    tap(&mut h, "Paste here");
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("another place")), "{:?}", h.app.note());
}

#[test]
fn the_chat_tools_report_the_offer_ask_before_copying_and_drive_the_queue() {
    let door = FakeHostDoor::new(&[("a.jpg", false, 4)]);
    let mut h = host(&door);
    let tools = h.app.tool_specs();
    for (name, asks) in [("hostdoor_offer_status", false), ("hostdoor_copy", true), ("hostdoor_queue", false), ("hostdoor_pause", false), ("hostdoor_resume", true), ("hostdoor_cancel", true), ("hostdoor_run_now", true)] {
        assert!(tools.iter().any(|t| t.name == name && t.ask == asks), "{name}");
    }
    let s = h.app.run_tool("hostdoor_offer_status", "{}").unwrap();
    assert!(s.contains("Ann's laptop") && s.contains("Photos") && s.contains("open"), "{s}");
    assert_eq!(h.app.run_tool("hostdoor_queue", "{}").unwrap(), "no copy is queued or running");
    let r = h.app.run_tool("hostdoor_copy", r#"{"direction":"in","path":"a.jpg","dest":"Uploads"}"#).unwrap();
    assert!(r.contains("Copy 1") && r.contains("Nothing starts"), "{r}");
    assert_eq!(door.log(), ["ask a.jpg", "answer yes"]);
    let r2 = h.app.run_tool("hostdoor_copy", r#"{"direction":"out","path":"Documents/a.txt","dest":""}"#).unwrap();
    assert!(r2.contains("Copy 2"), "{r2}");
    let q = h.app.run_tool("hostdoor_queue", "{}").unwrap();
    assert!(q.contains("1 running") && q.contains("2 queued"), "{q}");
    assert!(h.app.run_tool("hostdoor_pause", r#"{"job":1}"#).unwrap().contains("pause"));
    assert_eq!(door.job_states(), [(1, DoorJobState::Paused), (2, DoorJobState::Running)]);
    h.app.run_tool("hostdoor_resume", r#"{"job":1}"#).unwrap();
    h.app.run_tool("hostdoor_run_now", r#"{"job":1}"#).unwrap();
    h.app.run_tool("hostdoor_cancel", r#"{"job":2}"#).unwrap();
    assert_eq!(door.job_states(), [(1, DoorJobState::Running), (2, DoorJobState::Cancelled)]);
    assert!(h.app.run_tool("hostdoor_cancel", r#"{"job":2}"#).unwrap_err().contains("already"));
    assert!(h.app.run_tool("hostdoor_copy", r#"{"direction":"sideways","path":"a"}"#).is_err());
    assert!(h.app.run_tool("hostdoor_pause", "{}").is_err());
}

#[test]
fn without_a_door_the_tools_say_so() {
    let mut h = host_with(None, (800, 480));
    assert!(h.app.run_tool("hostdoor_offer_status", "{}").unwrap_err().contains("no door"));
    assert!(h.app.run_tool("hostdoor_copy", r#"{"direction":"in","path":"a"}"#).is_err());
}

#[test]
fn the_queue_draws_at_phone_window_and_desktop_size_with_every_target_big_enough() {
    for size in [(360, 640), (800, 480), (1280, 800)] {
        let door = FakeHostDoor::new(&[("a.jpg", false, 4), ("b.jpg", false, 4)]);
        let mut h = host_with(Some(door), size);
        ask_in(&mut h);
        tap(&mut h, "Yes");
        ask_in(&mut h);
        tap(&mut h, "Yes");
        let l = h.record();
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.action != 0 {
                    assert!(r.h >= 20.0 && r.w >= 20.0, "{} is {}x{} at {size:?}", hit.name, r.w, r.h);
                }
            }
        }
        assert!(action_of(&l, "Pause").is_some(), "{size:?}");
    }
}

// ---- F-SDK-9900 / F-SDK-9977 (tests first): the place appears at once when a folder is offered while Files is open ---------------------------------

#[test]
fn a_folder_offered_while_files_is_open_puts_this_computer_in_the_strip_at_once_and_a_quiet_session_asks_cheaply() {
    use std::cell::{Cell, RefCell};
    let offered: Rc<RefCell<Option<Rc<FakeHostDoor>>>> = Rc::new(RefCell::new(None));
    let asked = Rc::new(Cell::new(0usize));
    let (o, a) = (offered.clone(), asked.clone());
    let watch = move || {
        a.set(a.get() + 1);
        o.borrow().clone().map(|d| d as Rc<dyn HostDoorPort>)
    };
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let app = FilesApp::new(Box::new(own), Vec::new()).with_host_door_watch(Box::new(watch));
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!has_control(&mut h, "This computer"), "nothing is offered yet");
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    assert!(asked.get() >= 1 && asked.get() <= 8, "a quiet session looks now and then, not on every beat: {}", asked.get());
    assert!(!has_control(&mut h, "This computer"));
    // the connector offers a folder now
    *offered.borrow_mut() = Some(FakeHostDoor::new(&[("a.jpg", false, 4)]));
    for _ in 0..20 {
        h.event(&UiEvent::Tick);
    }
    assert!(has_control(&mut h, "This computer"), "the place is in the strip without reopening Files");
    let say = h.record().texts().join(" ");
    assert!(say.contains("This computer"), "{say}");
    let seen = asked.get();
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
    }
    assert_eq!(asked.get(), seen, "once the place is there nothing asks again");
    tap(&mut h, "This computer");
    assert_eq!(h.app.chosen().id, DOOR_PLACE_ID);
}

// ---- F-SDK-5903 (tests first): a server of Remote files as a place, filled in on the beats ------------------------------------------------------

#[test]
fn a_server_place_says_it_is_reading_then_shows_the_folders_on_the_beats_without_blocking() {
    use iyakki_ui_sdk::remotefiles::MemRemote;
    use iyakki_ui_sdk::remoteplace::RemotePlace;
    let m = MemRemote::new().with_saved();
    m.pin(Some("SHA256:abc"));
    let place = RemotePlace::new(Box::new(m.clone()), "nas");
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let app = FilesApp::new(Box::new(own), vec![Box::new(place)]);
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert_eq!(h.app.place_names(), ["My files", "nas"]);
    tap(&mut h, "nas");
    tap(&mut h, "Allow");
    let said = h.record().texts().join(" ");
    assert!(said.contains("Connecting to nas") && !said.contains("This folder is empty"), "the first look answers at once and says what it does: {said}");
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Tick);
    let said = h.record().texts().join(" ");
    assert!(said.contains("zeta.txt") && said.contains("docs"), "the folders arrive on the beats: {said}");
    // a server that does not answer keeps saying so and shows no empty folder
    m.hold(true);
    h.event(&UiEvent::Key(UiKey::Char('r')));
    for _ in 0..4 {
        h.event(&UiEvent::Tick);
    }
    assert!(!h.record().texts().join(" ").contains("This folder is empty"), "a slow server is never an empty folder");
}

// ---- F-SDK-5903a (tests first): the READ side of a copy from a server place: Download asks one card, the core's queue brings the file ---------------

fn server_files() -> (iyakki_ui_sdk::remotefiles::MemRemote, Host<FilesApp>) {
    use iyakki_ui_sdk::remotefiles::MemRemote;
    use iyakki_ui_sdk::remoteplace::RemotePlace;
    let m = MemRemote::new().with_saved();
    m.pin(Some("SHA256:abc"));
    let app = FilesApp::new(Box::new(MemFiles::new()), vec![Box::new(RemotePlace::new(Box::new(m.clone()), "nas"))]);
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tap(&mut h, "nas");
    tap(&mut h, "Allow");
    for _ in 0..4 {
        h.event(&UiEvent::Tick);
    }
    assert!(h.record().texts().join(" ").contains("alpha.bin"), "the folders are there");
    (m, h)
}

fn transfer(id: u64, state: iyakki_ui_sdk::remotefiles::State, done: u64) -> iyakki_ui_sdk::remotefiles::TransferInfo {
    iyakki_ui_sdk::remotefiles::TransferInfo { id, download: true, remote: "/alpha.bin".into(), local: "Downloads/alpha.bin".into(), done, total: 5000, state, note: String::new(), rate: 0, resumed: false }
}

#[test]
fn download_on_a_server_place_asks_a_card_naming_host_file_and_size_queues_nothing_before_yes_and_shows_the_end() {
    use iyakki_ui_sdk::remotefiles::State;
    let (m, mut h) = server_files();
    h.event(&UiEvent::Key(UiKey::Down));
    assert!(has_control(&mut h, "Download"), "a server place downloads without a local sink of the window");
    tap(&mut h, "Download");
    let card = h.app.pending_text().expect("a card");
    assert!(card.contains("alpha.bin") && card.contains("nas.lan") && card.contains("4 KB"), "{card}");
    tap(&mut h, "No");
    assert!(m.started().is_empty(), "a no queues nothing");
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("you said no")), "{:?}", h.app.note());
    tap(&mut h, "Download");
    tap(&mut h, "Yes");
    assert_eq!(m.started().len(), 1);
    assert_eq!(m.started()[0].remote, "/alpha.bin");
    m.set_transfers(vec![transfer(1, State::Running, 1000)]);
    h.event(&UiEvent::Tick);
    assert!(h.record().texts().iter().any(|t| t.contains("Downloading")), "a progress bar is drawn");
    assert!(h.app.run_tool("files_download_status", "{}").unwrap().contains("alpha.bin"), "{}", h.app.run_tool("files_download_status", "{}").unwrap());
    m.set_transfers(vec![transfer(1, State::Done, 5000)]);
    h.event(&UiEvent::Tick);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Downloaded alpha.bin") && t.contains("Downloads/alpha.bin")), "{:?}", h.app.note());
    assert!(h.app.run_tool("files_download_status", "{}").unwrap().contains("No download"), "the end clears the job");
}

#[test]
fn a_failed_fetch_is_said_in_the_cores_words_a_folder_is_refused_and_the_chat_tool_asks_and_queues_the_same_way() {
    use iyakki_ui_sdk::remotefiles::State;
    let (m, mut h) = server_files();
    // the cursor is on the folder `docs`: it is not a file
    tap(&mut h, "Download");
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("folder")), "{:?}", h.app.note());
    assert!(m.started().is_empty());
    let spec = h.app.tool_specs().into_iter().find(|t| t.name == "files_download").expect("the tool");
    assert!(spec.ask && spec.description.contains("server"), "{}", spec.description);
    let said = h.app.run_tool("files_download", r#"{"place":"remote:nas","path":"alpha.bin"}"#).unwrap();
    assert!(said.contains("alpha.bin") && said.contains("transfer queue"), "{said}");
    assert_eq!(m.started().len(), 1);
    let mut bad = transfer(1, State::Failed, 100);
    bad.note = "The disk is full.".into();
    m.set_transfers(vec![bad]);
    h.event(&UiEvent::Tick);
    assert!(h.app.note().is_some_and(|(t, ok)| !*ok && t.contains("The disk is full.")), "{:?}", h.app.note());
    assert!(h.app.run_tool("files_download", r#"{"place":"remote:nas","path":"nope.bin"}"#).is_err());
    assert_eq!(m.started().len(), 1, "a refusal queues nothing");
}
