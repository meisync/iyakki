//! The client's Home: the computer's tiles as pages at phone size, taps handed back as keys, sweeping between pages, the badge of what
//! waits for the person. Driven through the SDK host, read back from the display list.
use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile, LauncherApp, ID};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Dir, Gesture, Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

fn host_at(data: HomeData, w: u32, h: u32, text: f32) -> Host<LauncherApp> {
    let mut hst = Host::new(LauncherApp::new(data), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    hst.touch = true;
    hst.text_scale = text;
    hst.resize(w as f32, h as f32);
    hst
}

fn phone(data: HomeData) -> Host<LauncherApp> {
    host_at(data, 360, 740, 1.0)
}

fn buttons(l: &DisplayList) -> Vec<(String, Rect, u32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.role == Role::Button).then(|| (hit.name.clone(), *r, hit.action)) } else { None }).collect()
}

/// The names of the tiles on the page, in drawing order (the page's own buttons left out).
fn tiles(l: &DisplayList) -> Vec<String> {
    buttons(l).into_iter().map(|b| b.0).filter(|n| n != "Previous" && n != "Next" && !n.contains("waiting for you")).collect()
}

fn texts(l: &DisplayList) -> String {
    l.ops.iter().filter_map(|o| match o {
        Op::Text { text, .. } | Op::TextEx { text, .. } | Op::TextC { text, .. } => Some(text.clone()),
        _ => None,
    }).collect::<Vec<_>>().join("\n")
}

fn tap(h: &mut Host<LauncherApp>, name: &str) {
    let l = h.record();
    let (_, r, _) = buttons(&l).into_iter().find(|b| b.0 == name).unwrap_or_else(|| panic!("no control named {name} among {:?}", tiles(&l)));
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Down, 0);
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Up, 0);
}

fn tile(key: &str, label: &str, badge: u32) -> HomeTile {
    HomeTile { key: key.into(), label: label.into(), icon: "chat".into(), accent: [0; 4], badge, line: String::new() }
}

fn two_groups() -> HomeData {
    HomeData {
        machine: "Study box".into(),
        groups: vec![
            HomeGroup { id: "home".into(), label: "Ask & Create".into(), tiles: vec![tile("sys:chat", "CHAT", 0), tile("sys:ai-ide", "AI IDE", 0), tile("sys:tales", "TALES", 0)] },
            HomeGroup { id: "work".into(), label: "Build".into(), tiles: vec![tile("sys:cli", "CLI", 0), tile("sys:files", "FILES", 0)] },
            HomeGroup { id: "empty".into(), label: "Nothing".into(), tiles: vec![] },
        ],
    }
}

#[test]
fn the_first_page_is_the_first_group_with_its_tiles_in_the_computers_order_as_big_named_buttons() {
    let mut h = phone(two_groups());
    let l = h.record();
    assert_eq!(tiles(&l), ["CHAT", "AI IDE", "TALES"]);
    let shown = texts(&l);
    assert!(shown.contains("Study box") && shown.contains("Ask & Create") && shown.contains("1 of 2"), "{shown}");
    assert!(!shown.contains("Nothing"), "a group with no tile has no page");
    for (name, r, _) in buttons(&l) {
        assert!(r.w >= 44.0 && r.h >= 44.0, "{name} is too small for a finger: {r:?}");
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= 360.01 && r.y + r.h <= 740.01, "{name} leaves the pane: {r:?}");
    }
    // three tiles side by side at phone width, top to bottom then
    let b = buttons(&l);
    let (chat, ide) = (b.iter().find(|x| x.0 == "CHAT").unwrap().1, b.iter().find(|x| x.0 == "AI IDE").unwrap().1);
    assert!((chat.y - ide.y).abs() < 0.01 && ide.x > chat.x, "CHAT and AI IDE share a row: {chat:?} {ide:?}");
    assert_eq!(h.app.pages(), 2);
}

#[test]
fn a_tap_on_a_tile_is_handed_back_as_its_key_once() {
    let mut h = phone(two_groups());
    assert_eq!(h.app.take_open(), None);
    tap(&mut h, "AI IDE");
    assert_eq!(h.app.take_open().as_deref(), Some("sys:ai-ide"));
    assert_eq!(h.app.take_open(), None, "taken once");
    // the app opened nothing itself and is still on its page
    assert_eq!(tiles(&h.record()), ["CHAT", "AI IDE", "TALES"]);
}

#[test]
fn a_sweep_a_key_or_the_buttons_move_between_the_pages_and_stop_at_the_ends() {
    let mut h = phone(two_groups());
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    assert_eq!(tiles(&h.record()), ["CLI", "FILES"]);
    assert!(texts(&h.record()).contains("Build") && texts(&h.record()).contains("2 of 2"));
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    assert_eq!(h.app.page(), 1, "the last page stays");
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert_eq!(h.app.page(), 0);
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert_eq!(h.app.page(), 0, "the first page stays");
    h.key(UiKey::Right, Mods::NONE);
    assert_eq!(h.app.page(), 1);
    h.key(UiKey::Left, Mods::NONE);
    assert_eq!(h.app.page(), 0);
    tap(&mut h, "Next");
    assert_eq!(h.app.page(), 1);
    tap(&mut h, "Previous");
    assert_eq!(h.app.page(), 0);
    // an up or down sweep is not a page turn
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Up)));
    assert_eq!(h.app.page(), 0);
    assert!(matches!(h.key(UiKey::Esc, Mods::NONE), Flow::Back), "Esc leaves Home");
}

#[test]
fn a_group_with_more_tiles_than_fit_goes_on_on_the_next_page_and_no_tile_is_lost() {
    let many: Vec<HomeTile> = (0..43).map(|i| tile(&format!("sys:t{i}"), &format!("APP {i}"), 0)).collect();
    let data = HomeData { machine: "Box".into(), groups: vec![HomeGroup { id: "all".into(), label: "All".into(), tiles: many }, HomeGroup { id: "b".into(), label: "Second".into(), tiles: vec![tile("sys:last", "LAST", 0)] }] };
    for (w, hgt, text) in [(360, 740, 1.0), (360, 740, 3.0), (800, 480, 1.0), (1280, 720, 1.0)] {
        let mut h = host_at(data.clone(), w, hgt, text);
        let mut seen: Vec<String> = Vec::new();
        let pages = { h.record(); h.app.pages() };
        assert!(pages >= 2, "{w}x{hgt} x{text}");
        for p in 0..pages {
            let l = h.record();
            assert_eq!(h.app.page(), p);
            for (name, r, _) in buttons(&l) {
                assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= w as f32 + 0.01 && r.y + r.h <= hgt as f32 + 0.01, "{name} leaves the pane at {w}x{hgt} x{text}: {r:?}");
            }
            seen.extend(tiles(&l));
            h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
        }
        let want: Vec<String> = (0..43).map(|i| format!("APP {i}")).chain(["LAST".to_string()]).collect();
        assert_eq!(seen, want, "every tile once, in order, at {w}x{hgt} x{text}");
    }
}

#[test]
fn what_waits_for_the_person_is_a_badge_on_the_tile_and_a_button_that_goes_to_it() {
    let mut data = two_groups();
    data.groups[1].tiles[1].badge = 3;
    data.groups[1].tiles[1].line = "3 agents wait for you".into();
    data.groups[0].tiles[0].badge = 1;
    assert_eq!(data.needs_me(), 4);
    let mut h = phone(data);
    let l = h.record();
    assert!(buttons(&l).iter().any(|b| b.0 == "4 waiting for you"), "{:?}", buttons(&l));
    assert!(texts(&l).lines().any(|t| t == "1"), "the count is drawn on the CHAT tile: {}", texts(&l));
    // from the second page the button goes to the first tile that waits (CHAT, on page one); pressed there it goes on to the next one
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    assert!(texts(&h.record()).lines().any(|t| t == "3"));
    tap(&mut h, "4 waiting for you");
    assert_eq!(h.app.page(), 0);
    tap(&mut h, "4 waiting for you");
    assert_eq!(h.app.page(), 1);
    // nothing waits: no button, no count
    let mut quiet = phone(two_groups());
    assert_eq!(two_groups().needs_me(), 0);
    assert!(!buttons(&quiet.record()).iter().any(|b| b.0.contains("waiting")));
    // a big count is cut for the eye, not for the sum
    let mut big = two_groups();
    big.groups[0].tiles[0].badge = 250;
    assert!(texts(&phone(big).record()).lines().any(|t| t == "99+"));
}

#[test]
fn a_new_list_keeps_the_page_when_it_can_and_a_refusal_is_shown_as_a_sentence() {
    let mut h = phone(two_groups());
    h.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    let mut newer = two_groups();
    newer.groups[1].tiles.push(tile("sys:git", "GIT", 0));
    h.app.set_data(newer);
    assert_eq!(tiles(&h.record()), ["CLI", "FILES", "GIT"], "still on the second page, with the new tile");
    h.app.set_data(HomeData { machine: "Box".into(), groups: vec![HomeGroup { id: "a".into(), label: "Only".into(), tiles: vec![tile("sys:chat", "CHAT", 0)] }] });
    assert_eq!(tiles(&h.record()), ["CHAT"], "fewer pages: the last one that exists");
    h.app.say("Your role (viewer) cannot open CLI.");
    assert!(texts(&h.record()).contains("Your role (viewer) cannot open CLI."));
    // the sentence goes away with the next thing the person does
    tap(&mut h, "CHAT");
    assert!(!texts(&h.record()).contains("cannot open"));
    // no tiles at all: said, not an empty screen
    h.app.set_data(HomeData { machine: "Box".into(), groups: vec![] });
    assert!(texts(&h.record()).contains("No apps to show"));
    assert_eq!(h.app.pages(), 1);
}

#[test]
fn long_names_are_cut_to_their_cell_and_odd_data_never_panics() {
    let long = HomeData { machine: "M".repeat(200), groups: vec![HomeGroup { id: "g".into(), label: "L".repeat(200), tiles: vec![tile("k", &"W".repeat(200), u32::MAX), tile("", "", 0), HomeTile { icon: "no-such-icon".into(), ..tile("k2", "ODD", 0) }] }] };
    assert_eq!(long.needs_me(), u32::MAX, "the sum does not overflow");
    for (w, hgt, text) in [(360, 740, 1.0), (360, 740, 3.0), (320, 480, 3.0), (100, 100, 1.0), (4096, 4096, 1.0)] {
        let mut h = host_at(long.clone(), w, hgt, text);
        let l = h.record();
        for (name, r, _) in buttons(&l) {
            assert!(r.x >= -0.01 && r.x + r.w <= w as f32 + 0.01, "{} leaves the pane sideways at {w}x{hgt} x{text}: {r:?}", &name[..name.len().min(12)]);
        }
        h.event(&UiEvent::Action(u32::MAX));
        h.event(&UiEvent::Action(100 + 500));
        assert_eq!(h.app.take_open(), None);
    }
}
