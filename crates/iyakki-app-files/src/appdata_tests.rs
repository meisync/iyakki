//! "Apps' files" in the one Files app (F-SDK-9571): the place in the strip, the four views, the rows by the app's own path. The port here is the SDK's in-memory one; the real adapter over the core is
//! tested in `iyakki-apps` against the core's fake.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::appdata::{GatheredRow, MemAppData, ViewKind, APP_DATA_PLACE_ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::places::PlaceState;

use super::{FilesApp, ID};

fn host_with(data: Option<MemAppData>) -> Host<FilesApp> {
    let mut own = MemFiles::new();
    own.put("Documents/a.txt", "hello");
    let mut app = FilesApp::new(Box::new(own), Vec::new());
    if let Some(d) = data {
        app = app.with_app_data(Box::new(d));
    }
    Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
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

fn data() -> MemAppData {
    let mut d = MemAppData::default();
    d.gathered.push((ViewKind::Pictures, GatheredRow { app: "photos".into(), path: "/photo/a.jpg".into(), size: 10 }));
    d.gathered.push((ViewKind::Documents, GatheredRow { app: "notes".into(), path: "/document/n.txt".into(), size: 5 }));
    d
}

#[test]
fn without_the_core_rows_there_is_no_apps_files_place_and_with_them_it_is_in_the_strip() {
    let mut h = host_with(None);
    assert!(action_of(&h.record(), "Apps' files").is_none());
    let mut h = host_with(Some(data()));
    assert!(action_of(&h.record(), "Apps' files").is_some());
    assert_eq!(h.app.place_names(), ["My files", "Apps' files"]);
}

#[test]
fn the_four_views_are_listed_and_a_view_shows_the_files_of_that_kind_by_the_apps_own_path() {
    let mut h = host_with(Some(data()));
    tap(&mut h, "Apps' files");
    assert_eq!(h.app.chosen().id, APP_DATA_PLACE_ID);
    assert_eq!(h.app.chosen().state, PlaceState::Ready);
    let top = h.app.names().join("|");
    for t in ["Documents", "Pictures", "Videos", "Audio"] {
        assert!(top.contains(t), "{top}");
    }
    // the second row is Pictures: open it
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Enter));
    h.record();
    let names = h.app.names();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].contains("photos: photo") && names[0].contains("a.jpg") && !names[0].contains("notes"), "{names:?}");
}
