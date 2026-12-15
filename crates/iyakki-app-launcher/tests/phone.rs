//! The phone look of Home (F-MOB-40, F-MOB-41): the OS top bar over the launcher, the page that slides in like the computer's own Home,
//! a group's note, and the keyboard walk; at 360 x 740 and 740 x 360, text 1x and 3x. Driven through the SDK host and the bar's own
//! input router, read back from the display list. Pictures are written only when `IYAKKI_MOBILE_SHOTS` names an existing folder.
use iyakki_app_launcher::chrome::{BarData, BarTap, Chrome, BAR_BASE};
use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile, LauncherApp, ID, SLIDE_MS};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Dir, Gesture, Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

const SIZES: [(u32, u32); 2] = [(360, 740), (740, 360)];
const TEXTS: [f32; 2] = [1.0, 3.0];

fn tile(key: &str, label: &str, icon: &str, badge: u32) -> HomeTile {
    HomeTile { key: key.into(), label: label.into(), icon: icon.into(), accent: [0; 4], badge, line: String::new() }
}

fn data() -> HomeData {
    HomeData {
        machine: "Study box".into(),
        groups: vec![
            HomeGroup { id: "home".into(), label: "Ask & Create".into(), tiles: vec![tile("sys:chat", "CHAT", "chat", 0), tile("sys:ai-ide", "AI IDE", "ide", 2), tile("sys:tales", "TALES", "tales", 0), tile("sys:voice", "VOICE", "mic", 0)] },
            HomeGroup { id: "work".into(), label: "Build".into(), tiles: vec![tile("sys:cli", "CLI", "cli", 0), tile("sys:files", "FILES", "data", 0)] },
        ],
    }
}

/// The launcher under a bar: the bar over the whole pane, the launcher in the pane the bar leaves.
fn framed(w: u32, h: u32, text: f32) -> (Chrome, Host<LauncherApp>) {
    let chrome = Chrome::new(BarData { clock: "14:05".into(), back: true, ..BarData::os("Study box") }, Look::default(), text, w as f32, h as f32);
    let (iw, ih) = chrome.inner_size();
    let mut host = Host::new(LauncherApp::new(data()).under_bar(), Look::default(), Arrangement::single(iw as u32, ih as u32), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.touch = true;
    host.text_scale = text;
    host.resize(iw, ih);
    (chrome, host)
}

fn frame(chrome: &mut Chrome, host: &mut Host<LauncherApp>) -> DisplayList {
    let text = chrome.compose(&host.record().to_text()).expect("the bar goes over the app's frame");
    DisplayList::parse(&text).expect("the composed frame is a display list")
}

fn hits(l: &DisplayList) -> Vec<(String, Rect, u32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::Button).then(|| (h.name.clone(), *r, h.action)) } else { None }).collect()
}

fn words(l: &DisplayList) -> String {
    l.texts().join("\n")
}

fn text_x(l: &DisplayList, word: &str) -> f32 {
    l.ops.iter().find_map(|o| match o {
        Op::Text { x, text, .. } | Op::TextEx { x, text, .. } | Op::TextC { x, text, .. } if text == word => Some(*x),
        _ => None,
    }).unwrap_or_else(|| panic!("{word} is not drawn: {}", words(l)))
}

fn apart(a: Rect, b: Rect) -> bool {
    a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5 || a.y + a.h <= b.y + 0.5 || b.y + b.h <= a.y + 0.5
}

#[test]
fn the_bar_and_home_fit_a_phone_both_ways_up_at_two_text_sizes_with_no_control_over_another() {
    for (w, h) in SIZES {
        for text in TEXTS {
            let (mut chrome, mut host) = framed(w, h, text);
            let l = frame(&mut chrome, &mut host);
            assert_eq!((l.width, l.height), (w as f32, h as f32), "the frame is the whole pane");
            let all = hits(&l);
            let at = |name: &str| all.iter().find(|x| x.0 == name).unwrap_or_else(|| panic!("{w}x{h} x{text}: no control named {name} among {:?}", all.iter().map(|x| &x.0).collect::<Vec<_>>())).1;
            // the bar: Back at the left, then gear, speaker, Home in the computer's order at the right
            let (back, gear, spk, home) = (at("Back"), at("Settings"), at("Sound"), at("Home"));
            assert!(back.x < gear.x && gear.x < spk.x && spk.x < home.x, "{w}x{h} x{text}: Back, gear, speaker, Home: {back:?} {gear:?} {spk:?} {home:?}");
            let top = chrome.bar_height();
            for (name, r, _) in &all {
                assert!(r.w >= 44.0 && r.h >= 44.0, "{w}x{h} x{text}: {name} is too small for a finger: {r:?}");
                assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= w as f32 + 0.01 && r.y + r.h <= h as f32 + 0.01, "{w}x{h} x{text}: {name} leaves the pane: {r:?}");
                let on_bar = ["Back", "Settings", "Sound", "Home"].contains(&name.as_str());
                assert_eq!(r.y + r.h <= top + 0.01, on_bar, "{w}x{h} x{text}: {name} is on the wrong side of the bar's edge ({top}): {r:?}");
            }
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    assert!(apart(a.1, b.1), "{w}x{h} x{text}: {} and {} overlap: {:?} {:?}", a.0, b.0, a.1, b.1);
                }
            }
            // the first group's tiles are there by name, and the bar says the computer and (at 1x) the time
            assert!(all.iter().any(|x| x.0 == "AI IDE") && all.iter().any(|x| x.0 == "CHAT"), "{w}x{h} x{text}: {:?}", all.iter().map(|x| &x.0).collect::<Vec<_>>());
            // (at 3x the names are cut to their room with an ellipsis; the controls keep their full names for a reader)
            let shown = words(&l);
            if text == 1.0 {
                assert!(shown.contains("Ask & Create"), "{w}x{h}: {shown}");
                assert!(shown.contains("Study box") && shown.contains("14:05") && shown.contains("2 waiting for you"), "{w}x{h}: {shown}");
                assert_eq!(shown.matches("Study box").count(), 1, "the computer is named once, on the bar: {shown}");
            }
        }
    }
}

#[test]
fn a_tap_on_the_bar_is_handed_back_and_a_finger_under_it_reaches_the_app_in_its_own_units() {
    let (mut chrome, mut host) = framed(360, 740, 1.0);
    let l = frame(&mut chrome, &mut host);
    let top = chrome.bar_height();
    let centre = |name: &str| {
        let r = hits(&l).into_iter().find(|x| x.0 == name).unwrap().1;
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    // the bar's own controls, each by a finger that goes down and up on it
    for (name, want) in [("Back", BarTap::Back), ("Home", BarTap::Home), ("Settings", BarTap::Settings), ("Sound", BarTap::Sound)] {
        let (x, y) = centre(name);
        let (down, taps) = chrome.route(&format!("ptr 0 down {x} {y} 10"));
        assert!(down.is_empty() && taps.is_empty(), "{name}: the press is the bar's and is not a tap yet: {down:?} {taps:?}");
        let (up, taps) = chrome.route(&format!("ptr 0 up {x} {y} 60"));
        assert!(up.is_empty(), "{name}: nothing of it reaches the app: {up}");
        assert_eq!(taps, [want], "{name}");
    }
    assert_eq!(BarTap::Settings.key(), "bar:settings");
    // a reader's or a keyboard's use of a bar control arrives as its raised action
    let settings = hits(&l).into_iter().find(|x| x.0 == "Settings").unwrap().2;
    assert!(settings >= BAR_BASE);
    assert_eq!(chrome.route(&format!("action {settings}")), (String::new(), vec![BarTap::Settings]));
    // a tile: the finger is the app's, moved up by the bar; the app opens it
    let (x, y) = centre("AI IDE");
    let (lines, taps) = chrome.route(&format!("ptr 0 down {x} {y} 100\nptr 0 up {x} {y} 150"));
    assert!(taps.is_empty());
    assert_eq!(lines, format!("ptr 0 down {x} {} 100\nptr 0 up {x} {} 150", y - top, y - top));
    iyakki_ui_sdk::wire::apply_batch(&mut host, &lines).unwrap();
    assert_eq!(host.app.take_open().as_deref(), Some("sys:ai-ide"));
    // the app's own actions, keys and the heartbeat pass unchanged; the pane's new size is the app's pane, not the whole
    assert_eq!(chrome.route("action 11\nkey right\ntick 500").0, "action 11\nkey right\ntick 500");
    let (lines, _) = chrome.route("resize 740 360");
    assert_eq!(chrome.size(), (740.0, 360.0));
    assert_eq!(lines, format!("resize 740 {}", 360.0 - chrome.bar_height()));
    // a line nobody can read is passed on, so the app's reader refuses the batch in its own words
    assert_eq!(chrome.route("this is not a line").0, "this is not a line");
    // a bar without Back has no such control, and its number does nothing
    chrome.set(BarData::os("IYAKKI"));
    let l = frame(&mut chrome, &mut host);
    assert!(!hits(&l).iter().any(|x| x.0 == "Back") && words(&l).contains("IYAKKI"));
    assert_eq!(chrome.route(&format!("action {}", BAR_BASE + 1)).1, []);
}

#[test]
fn the_page_slides_in_like_the_computers_home_and_its_controls_are_at_rest_from_the_start() {
    let (_, mut host) = framed(360, 740, 1.0);
    host.tick(1000);
    let rest_first = text_x(&host.record(), "CHAT");
    assert!(!host.app.sliding(1000));
    host.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Left)));
    assert_eq!(host.app.page(), 1);
    assert!(host.app.sliding(1000) && host.app.wants_frames_now(), "the turn starts a slide");
    // at the turn the page is 12% of the pane's width off to the side it comes from; the control is already where it will rest
    let l = host.record();
    let cli = hits(&l).into_iter().find(|x| x.0 == "CLI").unwrap().1;
    assert!((cli.x - 16.0).abs() < 8.0, "the control is at rest: {cli:?}");
    let start = text_x(&l, "CLI");
    host.tick(1000 + SLIDE_MS / 2);
    let mid = text_x(&host.record(), "CLI");
    host.tick(1000 + SLIDE_MS);
    let end = text_x(&host.record(), "CLI");
    assert!((start - end - 0.12 * 360.0).abs() < 0.5, "it starts 0.12 of the width to the right: {start} {end}");
    assert!(mid < start && mid > end && (mid - end) < (start - end) / 2.0, "ease-out: more than half the way at half the time: {start} {mid} {end}");
    assert!(!host.app.sliding(1000 + SLIDE_MS) && !host.app.wants_frames_now(), "the slide is over after {SLIDE_MS} ms");
    // back: from the left; Home of the bar goes to the first page
    host.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert!(text_x(&host.record(), "CHAT") < rest_first, "the earlier page comes from the left");
    host.tick(5000);
    host.event(&UiEvent::Key(UiKey::Right));
    host.tick(9000);
    host.app.go_first(9000);
    assert_eq!(host.app.page(), 0);
    // at an end nothing turns and nothing slides
    host.tick(20000);
    host.record();
    host.event(&UiEvent::Gesture(Gesture::Swipe(Dir::Right)));
    assert!(!host.app.sliding(20000));
}

#[test]
fn a_groups_note_is_drawn_under_its_name_on_its_own_page_only() {
    let (_, mut host) = framed(360, 740, 1.0);
    host.app.set_group_note("work", "On the computer open Settings, Remote access, Connect a client.");
    assert!(!words(&host.record()).contains("Remote access"));
    host.event(&UiEvent::Key(UiKey::Right));
    let l = host.record();
    assert!(words(&l).replace('\n', " ").contains("Remote access"), "{}", words(&l));
    for (name, r, _) in hits(&l) {
        assert!(r.y >= 0.0 && r.y + r.h <= host.pane.h + 0.01, "{name} leaves the pane with the note: {r:?}");
    }
    host.app.set_group_note("work", "");
    assert!(!words(&host.record()).contains("Remote access"));
}

#[test]
fn tab_walks_every_control_of_home() {
    for (w, h) in SIZES {
        let (_, mut host) = framed(w, h, 1.0);
        host.record();
        let names = host.walk_names();
        assert!(names.iter().any(|n| n == "AI IDE") && names.iter().any(|n| n == "Next"), "{names:?}");
        let mut seen = Vec::new();
        for _ in 0..names.len() + 1 {
            host.key(UiKey::Tab, Mods::NONE);
            host.record();
            seen.extend(host.walk_name());
        }
        for n in &names {
            assert!(seen.contains(n), "{w}x{h}: Tab never reached {n}: {seen:?}");
        }
        // Enter uses the control the ring is on, as a tap does
        host.event(&UiEvent::Key(UiKey::Esc));
        while host.walk_name().as_deref() != Some("AI IDE") {
            host.key(UiKey::Tab, Mods::NONE);
            host.record();
        }
        host.key(UiKey::Enter, Mods::NONE);
        assert_eq!(host.app.take_open().as_deref(), Some("sys:ai-ide"), "{w}x{h}");
    }
}

#[test]
fn pictures_of_home_under_the_bar() {
    let Some(dir) = std::env::var_os("IYAKKI_MOBILE_SHOTS").map(std::path::PathBuf::from).filter(|d| d.is_dir()) else { return };
    for (w, h) in SIZES {
        for text in TEXTS {
            let (mut chrome, mut host) = framed(w, h, text);
            let l = frame(&mut chrome, &mut host);
            let mut g = iyakki_uikit::gfx::Gfx::new(w, h);
            g.clear(Look::default().theme.bg_top);
            {
                let mut c = iyakki_ui_sdk::raster::RasterCanvas::new(&mut g, iyakki_uikit::ui::R { x: 0.0, y: 0.0, w: w as f32, h: h as f32 }, 1.0);
                l.replay(&mut c);
            }
            g.save_png(&dir.join(format!("served-home-{w}x{h}-text{text}.png"))).expect("a picture is written");
        }
    }
}
