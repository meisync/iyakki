//! Tests of the one Files app, first two slices (F-SDK-5900): the person's own files through the SDK files view, the list of places, the consent card of a place, listing a made-up
//! cloud drive, going up, the chat tools and the sizes. To remove: delete this file with the crate.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::places::{MemDrive, PlaceState};

use super::{FilesApp, ID};

fn drive() -> MemDrive {
    let mut d = MemDrive::new("drive-a", "Example Drive");
    d.put("Trips/rome.txt", b"pasta");
    d.put("Trips/2025/notes.txt", b"x");
    d.put("readme.txt", b"hello");
    d
}

fn own() -> Box<MemFiles> {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "hello");
    Box::new(f)
}

fn host(size: (u32, u32)) -> Host<FilesApp> {
    Host::new(FilesApp::new(own(), vec![Box::new(drive())]), Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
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

fn says(h: &mut Host<FilesApp>, part: &str) -> bool {
    let l = h.record();
    l.texts().iter().any(|t| t.contains(part)) || l.texts().join(" ").contains(part) || l.ops.iter().any(|o| matches!(o, Op::Hit(_, hit) if hit.name.contains(part)))
}

#[test]
fn the_strip_has_the_own_files_first_and_the_own_files_show_the_files_view() {
    let mut h = host((800, 480));
    assert_eq!(h.app.place_names(), ["My files", "Example Drive"]);
    assert_eq!(h.app.chosen().id, "own");
    h.event(&UiEvent::Tick);
    assert!(says(&mut h, "Documents"), "the files view lists the home folder: {:?}", h.record().ops.iter().filter_map(|o| if let Op::Hit(_, hit) = o { Some(hit.name.clone()) } else { None }).collect::<Vec<_>>());
    assert_eq!(h.app.id(), "files");
    assert!(h.app.tool_specs().iter().any(|t| t.name == "files_place_allow" && t.ask) && h.app.tool_specs().iter().any(|t| t.name == "files_places" && !t.ask));
}

#[test]
fn a_place_that_is_not_allowed_shows_its_card_and_lists_nothing_until_the_person_says_yes() {
    let mut h = host((800, 480));
    tap(&mut h, "Example Drive");
    assert!(matches!(h.app.chosen().state, PlaceState::NeedsConsent(_)));
    assert!(says(&mut h, "Allow Example Drive?") && says(&mut h, "share links"), "{:?}", h.record().texts());
    assert!(h.app.names().is_empty(), "nothing is listed before the answer");
    tap(&mut h, "Not now");
    assert_eq!(h.app.chosen().id, "own", "Not now goes back to the own files");
    tap(&mut h, "Example Drive");
    tap(&mut h, "Allow");
    assert_eq!(h.app.chosen().state, PlaceState::Ready);
    assert_eq!(h.app.names(), ["Trips/", "readme.txt (5 B)"], "folders first, then files with their size");
}

#[test]
fn a_folder_opens_on_a_tap_up_and_escape_go_back_and_a_file_says_what_comes_next() {
    let mut h = host((800, 480));
    tap(&mut h, "Example Drive");
    tap(&mut h, "Allow");
    tap(&mut h, "Trips/");
    assert_eq!((h.app.folder(), h.app.names()), ("Trips", vec!["2025/".to_string(), "rome.txt (5 B)".to_string()]));
    tap(&mut h, "2025/");
    assert_eq!(h.app.folder(), "Trips/2025");
    tap(&mut h, "Up");
    assert_eq!(h.app.folder(), "Trips");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.folder(), "", "Esc goes up a folder");
    tap(&mut h, "readme.txt (5 B)");
    assert!(h.app.note().is_some_and(|(t, _)| t.contains("readme.txt") && t.contains("Copy")), "{:?}", h.app.note());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "at the top, Esc leaves the app");
}

#[test]
fn a_digit_chooses_a_place_and_a_number_with_no_place_does_nothing() {
    let mut h = host((800, 480));
    h.event(&UiEvent::Key(UiKey::Char('2')));
    assert_eq!(h.app.chosen().id, "drive-a");
    h.event(&UiEvent::Key(UiKey::Char('1')));
    assert_eq!(h.app.chosen().id, "own");
    h.event(&UiEvent::Key(UiKey::Char('9')));
    assert_eq!(h.app.chosen().id, "own", "a number with no place does nothing");
}

#[test]
fn the_chat_tools_list_the_places_and_allow_one_through_the_same_consent() {
    let mut h = host((800, 480));
    let l = h.app.run_tool("files_places", "{}").unwrap();
    assert!(l.contains("own (My files)") && l.contains("drive-a (Example Drive): not allowed yet"), "{l}");
    assert!(h.app.run_tool("files_place_allow", r#"{"place":"nope"}"#).is_err());
    assert!(h.app.run_tool("files_place_allow", r#"{"place":"own"}"#).is_err(), "the own files need no allowing");
    assert!(h.app.run_tool("files_place_allow", r#"{"place":"drive-a"}"#).unwrap().contains("Allowed"));
    assert_eq!(h.app.chosen().state, PlaceState::Ready);
    assert!(!h.app.run_tool("files_places", "{}").unwrap().contains("not allowed yet"), "the place is allowed now");
    assert!(h.app.run_tool("files_nothing", "{}").is_err());
}

#[test]
fn a_second_place_with_the_same_id_is_left_out_and_said() {
    let a = FilesApp::new(own(), vec![Box::new(drive()), Box::new(drive())]);
    assert_eq!(a.place_names().len(), 2);
    assert!(a.note().is_some_and(|(t, ok)| t.contains("same name") && !ok));
}

#[test]
fn the_app_draws_at_phone_window_and_desktop_size_with_every_target_big_enough() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        let mut h = host(size);
        let l = h.record();
        assert!(l.ops.len() > 5, "nothing drawn at {size:?}");
        tap(&mut h, "Example Drive");
        let l = h.record();
        assert!(l.ops.iter().all(|o| match o {
            Op::Hit(r, hit) if hit.action != 0 => r.w >= 20.0 && r.h >= 20.0,
            _ => true,
        }), "a control is too small at {size:?}");
    }
}

/// F-SDK-740 (lane LD): a finger drags the Files folder list, and the last file can be reached (at both sizes).
#[test]
fn a_finger_drag_scrolls_the_folder_list_and_the_last_file_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    for size in [(360u32, 480u32), (800, 480)] {
        let mut f = MemFiles::new();
        for i in 0..60 {
            f.put(&format!("file-{i:02}.txt"), "x");
        }
        let mut h = Host::new(FilesApp::new(Box::new(f), vec![]), Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.event(&UiEvent::Tick);
        let l = h.record();
        let area = iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.3, l.width, l.height * 0.65);
        let s = check(&mut h, &Probe::new("the list of files", area)).unwrap_or_else(|e| panic!("{}x{}: {e}", size.0, size.1));
        assert_eq!(s.touch, Touch::Dragged, "{}x{}: the list takes the finger's drags", size.0, size.1);
        let n = finger_to_end(&mut h, &Probe::new("the list of files", area), "file-59.txt").unwrap_or_else(|e| panic!("{}x{}: {e}", size.0, size.1));
        assert!(n > 1, "{}x{}: {n}", size.0, size.1);
    }
}

/// F-SDK-870 (lane S3): the Files app's own list of files scrolls by wheel, trackpad steps and finger, through the shared harness (`scrolltest::check`): the one region the
/// app has is the folder list under the place strip. A home folder of 60 files is longer than the window at both sizes. To remove: delete this test.
#[test]
fn the_list_of_files_scrolls_by_wheel_trackpad_and_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    for size in [(360u32, 480u32), (800, 480)] {
        let mut f = MemFiles::new();
        for i in 0..60 {
            f.put(&format!("file-{i:02}.txt"), "x");
        }
        let mut h = Host::new(FilesApp::new(Box::new(f), vec![]), Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.event(&UiEvent::Tick);
        let l = h.record();
        let area = iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.3, l.width, l.height * 0.65);
        let s = check(&mut h, &Probe::new("the list of files", area)).unwrap_or_else(|e| panic!("{}x{}: {e}", size.0, size.1));
        assert!(s.steps_to_end > 1, "{s:?}");
    }
}

fn tick_until_idle(h: &mut Host<FilesApp>) {
    for _ in 0..50 {
        h.event(&UiEvent::Tick);
        if !h.app.busy() {
            return;
        }
    }
    panic!("the job did not end");
}

#[test]
fn copy_on_a_drive_file_then_paste_in_my_files_asks_with_the_plan_and_runs_on_yes() {
    let mut h = host((800, 480));
    h.app.run_tool("files_place_allow", r#"{"place":"drive-a"}"#).unwrap();
    tap(&mut h, "readme.txt (5 B)");
    tap(&mut h, "Copy");
    assert!(h.app.note().is_some_and(|(t, _)| t.contains("readme.txt") && t.contains("Paste")), "{:?}", h.app.note());
    h.event(&UiEvent::Key(UiKey::Char('1')));
    tap(&mut h, "Paste here");
    assert!(says(&mut h, "Copy readme.txt (1 file, 5 B) from Example Drive to My files?"), "{:?}", h.record().texts());
    assert!(h.app.question().is_some());
    tap(&mut h, "Yes");
    tick_until_idle(&mut h);
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Copied readme.txt")), "{:?}", h.app.note());
    assert!(h.app.own_view().names().iter().any(|n| n == "readme.txt"), "{:?}", h.app.own_view().names());
}

#[test]
fn no_on_the_question_starts_nothing() {
    let mut h = host((800, 480));
    h.app.run_tool("files_place_allow", r#"{"place":"drive-a"}"#).unwrap();
    tap(&mut h, "readme.txt (5 B)");
    tap(&mut h, "Move");
    h.event(&UiEvent::Key(UiKey::Char('1')));
    tap(&mut h, "Paste here");
    tap(&mut h, "No");
    assert!(h.app.question().is_none() && !h.app.busy());
    h.event(&UiEvent::Key(UiKey::Char('2')));
    assert!(h.app.names().iter().any(|n| n.starts_with("readme.txt")), "the original is still there");
}

#[test]
fn share_shows_the_link_of_a_drive_file_and_search_lists_names_below_the_folder() {
    let mut h = host((800, 480));
    h.app.run_tool("files_place_allow", r#"{"place":"drive-a"}"#).unwrap();
    tap(&mut h, "readme.txt (5 B)");
    tap(&mut h, "Share");
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("https://drive.example/drive-a/share/readme.txt")), "{:?}", h.app.note());
    tap(&mut h, "Search");
    assert!(h.app.wants_keyboard());
    h.event(&UiEvent::Text("notes".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.names(), ["Trips/2025/notes.txt"]);
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(h.app.names().iter().any(|n| n.starts_with("readme.txt")), "Esc leaves the search and shows the folder again");
}

#[test]
fn the_chat_tools_copy_move_search_and_share_and_the_copy_and_the_share_ask() {
    let mut h = host((800, 480));
    let specs = h.app.tool_specs();
    for (n, ask) in [("files_copy", true), ("files_move", true), ("files_share", true), ("files_search", false)] {
        assert!(specs.iter().any(|t| t.name == n && t.ask == ask), "{n}");
    }
    assert!(h.app.run_tool("files_copy", r#"{"from":"drive-a","path":"readme.txt","to":"own"}"#).is_err(), "a place that is not allowed is never reached");
    h.app.run_tool("files_place_allow", r#"{"place":"drive-a"}"#).unwrap();
    let r = h.app.run_tool("files_copy", r#"{"from":"drive-a","path":"readme.txt","to":"own","dir":"Documents"}"#).unwrap();
    assert!(r.contains("Copied readme.txt"), "{r}");
    assert!(h.app.run_tool("files_copy", r#"{"from":"drive-a","path":"readme.txt","to":"own","dir":"Documents"}"#).unwrap_err().contains("already"));
    assert!(h.app.run_tool("files_search", r#"{"place":"drive-a","query":"rome"}"#).unwrap().contains("Trips/rome.txt"));
    assert!(h.app.run_tool("files_share", r#"{"place":"drive-a","path":"Trips"}"#).unwrap().starts_with("https://"));
    let m = h.app.run_tool("files_move", r#"{"from":"drive-a","path":"Trips","to":"own"}"#).unwrap();
    assert!(m.contains("Moved Trips"), "{m}");
}

#[test]
fn the_slash_key_searches_my_files_too_and_a_hit_says_where_the_file_is() {
    let mut h = host((1280, 720));
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Key(UiKey::Char('/')));
    assert!(h.app.wants_keyboard(), "the keys are in the search");
    h.event(&UiEvent::Text("a.txt".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.names(), ["Documents/a.txt"]);
    assert!(says(&mut h, "Documents/a.txt"), "{:?}", h.record().texts());
    // Enter on the hit tells where it is (it does not leave the search silently)
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(h.app.note().is_some_and(|(t, ok)| *ok && t.contains("Documents")), "{:?}", h.app.note());
    assert!(h.app.names().is_empty(), "the hits are gone and My files show the files view again");
}

// ---- F-SDK-9581: the shell opens Files at a folder of the person's own files (the Disks attach card asks). Written test first.

fn files_with_drive_folder() -> Host<FilesApp> {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "hello");
    f.put("Drives/Backup/pics/a.jpg", "jpg");
    Host::new(FilesApp::new(Box::new(f), Vec::new()), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

#[test]
fn a_folder_request_shows_that_folder_of_my_files_and_says_so() {
    let mut h = files_with_drive_folder();
    h.event(&UiEvent::Tick);
    UiApp::open_item(&mut h.app, "folder:Drives/Backup");
    h.event(&UiEvent::Tick);
    assert!(says(&mut h, "pics"), "the folder's content is shown: {:?}", h.record().texts());
    assert!(!says(&mut h, "Documents"), "the top folder is no longer shown");
}

#[test]
fn a_folder_request_that_climbs_out_or_is_absolute_or_missing_changes_nothing() {
    for bad in ["folder:../etc", "folder:/etc", "folder:Drives/../../x", "folder:C:\\x", "folder:", "folder:Nope/there"] {
        let mut h = files_with_drive_folder();
        h.event(&UiEvent::Tick);
        UiApp::open_item(&mut h.app, bad);
        h.event(&UiEvent::Tick);
        assert!(says(&mut h, "Documents"), "{bad:?} must leave the top folder shown: {:?}", h.record().texts());
    }
}

#[test]
fn at_three_times_the_text_every_button_is_as_high_as_its_text_needs_in_every_pane_size() {
    for (w, h) in [(1280u32, 720u32), (800, 480), (360, 740)] {
        let mut hh = host((w, h));
        hh.text_scale = 3.0;
        hh.resize(w as f32, h as f32);
        hh.tick(1);
        let l = hh.record();
        let buttons: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (format!("{:?}", hit.role) == "Button").then(|| (r.h, hit.name.clone())) } else { None }).collect();
        assert!(buttons.len() >= 4, "{w}x{h}: the buttons are drawn");
        for (bh, name) in buttons {
            // a button of the row of controls is as high as a control at this text size (53 at 3x), not the 24 of the smallest target
            assert!(bh >= 50.0, "{w}x{h} at 3x: {name:?} is {bh} high, the text does not fit");
        }
    }
}

// F-SDK-5900 (test first): files_delete works on My files too (one set of chat tools over every place): the core's trash through the files port, the tool's own
// approval is the yes, a path outside the home or an empty one is refused.
#[test]
fn files_delete_moves_a_file_of_my_files_to_the_trash_and_refuses_a_bad_path() {
    let mut h = host((800, 480));
    let w = h.app.run_tool("files_delete", r#"{"place":"own","path":"Documents/a.txt"}"#).unwrap();
    assert!(w.contains("trash"), "{w}");
    let l = h.app.run_tool("files_list", r#"{"place":"own","dir":"Documents"}"#).unwrap_or_default();
    assert!(!l.contains("a.txt"), "{l}");
    assert!(h.app.run_tool("files_delete", r#"{"place":"own","path":"../outside"}"#).is_err());
    assert!(h.app.run_tool("files_delete", r#"{"place":"own","path":""}"#).is_err());
    assert!(h.app.run_tool("files_delete", r#"{"place":"own","path":"Documents/gone.txt"}"#).is_err());
}
