//! F-SDK-9963a / F-SDK-9999a: Files hands the place and the top folder it shows to the core with the list of background apps (`UiApp::resume_item`) and takes them back
//! through `open_item`. D-TRIAGE-3: only a place id and ONE folder name, never a path. Over the in-memory port; no device. To remove: delete this file and its `mod` line.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::places::MemDrive;

use super::{FilesApp, ID};

fn host() -> Host<FilesApp> {
    let mut d = MemDrive::new("drive-a", "Example Drive");
    d.put("Trips/2025/notes.txt", b"x");
    d.put("readme.txt", b"hello");
    let mut f = MemFiles::new();
    f.put("Documents/Deep/a.txt", "hello");
    f.put("Pictures/b.png", "x");
    let mut h = Host::new(FilesApp::new(Box::new(f), vec![Box::new(d)]), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    h
}

#[test]
fn files_hands_over_its_place_and_only_the_top_folder_name_and_takes_them_back() {
    let mut h = host();
    assert_eq!(h.app.resume_item().as_deref(), Some("state:place=own"), "the top of My files");
    h.app.own.go_to("Documents/Deep");
    assert_eq!(h.app.resume_item().as_deref(), Some("state:place=own;dir=Documents"), "one name, never the path");
    let (mut h2, _) = (host(), ());
    h2.app.open_item("state:place=own;dir=Documents");
    assert_eq!(h2.app.own.dir, "Documents");
    assert_eq!(h2.app.chosen().id, "own");
    // a connector place
    let mut h3 = host();
    h3.app.open_item("state:place=drive-a;dir=Trips");
    assert_eq!(h3.app.chosen().id, "drive-a");
    assert_eq!(h3.app.folder(), "Trips");
    assert_eq!(h3.app.resume_item().as_deref(), Some("state:place=drive-a;dir=Trips"));
    h3.app.dir = "Trips/2025".into();
    assert_eq!(h3.app.resume_item().as_deref(), Some("state:place=drive-a;dir=Trips"));
}

#[test]
fn a_wrong_item_a_path_a_missing_place_or_another_apps_request_changes_nothing() {
    for bad in ["state:place=nowhere;dir=Trips", "state:dir=Trips", "state:place=own;bogus", "Documents", "state:", "state:place=own;dir=../etc", "state:place=own;dir=Documents/Deep", "state:place=own;dir=/etc"] {
        let mut h = host();
        h.app.open_item(bad);
        assert_eq!(h.app.chosen().id, "own", "{bad}");
        assert_eq!(h.app.own.dir, "", "{bad}");
    }
    let mut h = host();
    h.app.open_item("state:place=drive-a;dir=../x");
    assert_eq!((h.app.chosen().id.as_str(), h.app.folder()), ("drive-a", ""), "a bad folder leaves the place chosen and the top shown");
}

#[test]
fn a_folder_name_the_text_cannot_carry_is_left_out() {
    let mut f = MemFiles::new();
    f.put("A;B/x.txt", "x");
    let mut h = Host::new(FilesApp::new(Box::new(f), Vec::new()), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    h.app.own.go_to("A;B");
    assert_eq!(h.app.resume_item().as_deref(), Some("state:place=own"));
}
