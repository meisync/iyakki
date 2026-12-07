//! The action sheet of a tile (F-MOB-90): a long press on a tile that has a menu opens a small sheet over Home; a short tap still opens the
//! tile; a finger that moves, or a tile without a menu, opens nothing; a step that destroys something (Forget) asks first and is handed back
//! once; Cancel and Esc close the sheet and do nothing else. Driven through the SDK host with the SDK's own input lines (a finger's down,
//! move and up, and the heartbeat that makes the hold), at 360 x 740 and 740 x 360 and 412 x 915, text 1x and 3x.
use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile, LauncherApp, SheetItem, TileMenu, ID, MENU_KEY};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::wire::apply_batch;

const SIZES: [(u32, u32); 3] = [(360, 740), (740, 360), (412, 915)];
const TEXTS: [f32; 2] = [1.0, 3.0];

fn tile(key: &str, label: &str) -> HomeTile {
    HomeTile { key: key.into(), label: label.into(), icon: "system".into(), accent: [0; 4], badge: 0, line: String::new() }
}

fn menu() -> TileMenu {
    TileMenu {
        title: "Study".into(),
        lines: vec!["Address: 192.168.1.20:8443".into(), "Fingerprint: 3f9a07c2".into(), "Reached: directly".into()],
        items: vec![
            SheetItem::new("view:mobile", "Open as Mobile view"),
            SheetItem::new("view:screen", "Open as Remote screen"),
            SheetItem::new("forget", "Forget this computer").danger().confirm("Forget Study? The phone stops trusting it and deletes what its page stored. To cut the phone off on the computer too: Settings, Remote access, Devices.", "Forget"),
        ],
    }
}

fn home() -> HomeData {
    HomeData {
        machine: "Phone".into(),
        groups: vec![
            HomeGroup { id: "computers".into(), label: "My computers".into(), tiles: vec![tile("computer:a1", "Study"), tile("computer:b2", "Mac mini")] },
            HomeGroup { id: "connect".into(), label: "Connect".into(), tiles: vec![tile("local:scan", "Scan a code")] },
        ],
    }
}

fn made(w: u32, h: u32, text: f32) -> Host<LauncherApp> {
    let mut app = LauncherApp::new(home());
    app.set_tile_menu("computer:a1", menu());
    let mut host = Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.touch = true;
    host.text_scale = text;
    host.resize(w as f32, h as f32);
    host
}

fn frame(host: &mut Host<LauncherApp>) -> DisplayList {
    DisplayList::parse(&host.record().to_text()).expect("a display list")
}

fn buttons(l: &DisplayList) -> Vec<(String, Rect, u32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::Button).then(|| (h.name.clone(), *r, h.action)) } else { None }).collect()
}

fn centre(host: &mut Host<LauncherApp>, name: &str) -> (f32, f32) {
    let l = frame(host);
    let r = buttons(&l).into_iter().rev().find(|b| b.0 == name).unwrap_or_else(|| panic!("no control {name} among {:?}", buttons(&l).iter().map(|b| b.0.clone()).collect::<Vec<_>>())).1;
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn send(host: &mut Host<LauncherApp>, lines: &str) {
    apply_batch(host, lines).unwrap_or_else(|e| panic!("{e}"));
}

fn tap(host: &mut Host<LauncherApp>, name: &str, t: u64) {
    let (x, y) = centre(host, name);
    send(host, &format!("tick {t}\nptr 0 down {x} {y} {t}\nptr 0 up {x} {y} {}", t + 40));
}

/// A finger that stays down on `name` and the heartbeat that follows `hold` ms later; it is still down.
fn hold(host: &mut Host<LauncherApp>, name: &str, t: u64, hold: u64) -> (f32, f32) {
    let (x, y) = centre(host, name);
    send(host, &format!("tick {t}\nptr 0 down {x} {y} {t}"));
    send(host, &format!("tick {}", t + hold));
    (x, y)
}

fn said(host: &mut Host<LauncherApp>, word: &str) -> bool {
    frame(host).texts().iter().any(|t| t.contains(word))
}

#[test]
fn a_long_press_on_a_tile_with_a_menu_opens_its_sheet_and_lifting_taps_nothing() {
    for (w, h) in SIZES {
        for text in TEXTS {
            let mut host = made(w, h, text);
            let (x, y) = hold(&mut host, "Study", 1000, 520);
            assert_eq!(host.app.sheet_of().as_deref(), Some("computer:a1"), "{w}x{h} text {text}");
            assert!(host.app.take_sheet_opened(), "the page is told, for the vibration tick");
            assert!(!host.app.take_sheet_opened(), "told once");
            let l = frame(&mut host);
            // the controls are named in full for a screen reader whatever the text size; the drawn words are checked at the usual size
            let names: Vec<String> = buttons(&l).into_iter().map(|b| b.0).collect();
            for want in ["Open as Mobile view", "Open as Remote screen", "Forget this computer", "Cancel"] {
                assert!(names.contains(&want.to_string()), "{w}x{h} text {text}: {want} is not a control of the sheet: {names:?}");
            }
            if text == 1.0 {
                let words = l.texts().join("\n");
                for want in ["Study", "Open as Mobile view", "Open as Remote screen", "Forget this computer"] {
                    assert!(words.contains(want), "{w}x{h}: {want} is not drawn on the sheet: {words}");
                }
            }
            send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
            assert_eq!(host.app.take_open(), None, "lifting after the hold opens nothing");
            assert!(host.app.sheet_of().is_some(), "the sheet stays until a choice is made");
        }
    }
}

#[test]
fn the_sheets_buttons_fit_the_pane_and_a_finger_wide_and_do_not_overlap() {
    for (w, h) in SIZES {
        for text in TEXTS {
            let mut host = made(w, h, text);
            hold(&mut host, "Study", 1000, 520);
            let l = frame(&mut host);
            let min = iyakki_ui_sdk::size::Metrics::new(w as f32, h as f32, 1.0, text, true).min_target();
            let mine: Vec<_> = buttons(&l).into_iter().filter(|b| b.0 != "Behind the dialog").filter(|b| ["Open as Mobile view", "Open as Remote screen", "Forget this computer", "Cancel"].contains(&b.0.as_str())).collect();
            assert_eq!(mine.len(), 4, "{w}x{h} text {text}: {:?}", mine.iter().map(|b| &b.0).collect::<Vec<_>>());
            for (i, (name, r, _)) in mine.iter().enumerate() {
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h} text {text}: {name} is outside {r:?}");
                assert!(r.h + 0.5 >= min && r.w + 0.5 >= min, "{name} is smaller than a finger: {r:?}");
                for (_, o, _) in mine.iter().skip(i + 1) {
                    assert!(r.x + r.w <= o.x + 0.5 || o.x + o.w <= r.x + 0.5 || r.y + r.h <= o.y + 0.5 || o.y + o.h <= r.y + 0.5, "{w}x{h} text {text}: two buttons overlap {r:?} {o:?}");
                }
            }
        }
    }
}

#[test]
fn a_short_tap_opens_the_tile_and_no_sheet() {
    let mut host = made(360, 740, 1.0);
    tap(&mut host, "Study", 1000);
    assert_eq!(host.app.take_open().as_deref(), Some("computer:a1"));
    assert_eq!(host.app.sheet_of(), None);
    assert!(!host.app.take_sheet_opened());
}

#[test]
fn a_finger_that_moves_before_the_hold_is_up_opens_no_sheet() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = centre(&mut host, "Study");
    send(&mut host, &format!("tick 1000\nptr 0 down {x} {y} 1000\nptr 0 move {} {y} 1100", x + 40.0));
    send(&mut host, "tick 1700");
    assert_eq!(host.app.sheet_of(), None);
    send(&mut host, &format!("ptr 0 up {} {y} 1800", x + 40.0));
    assert_eq!(host.app.take_open(), None, "a drag is not a tap");
}

#[test]
fn a_long_press_on_a_tile_without_a_menu_opens_nothing_and_a_short_hold_neither() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Mac mini", 1000, 600);
    assert_eq!(host.app.sheet_of(), None);
    send(&mut host, &format!("ptr 0 up {x} {y} 1700"));
    let mut host = made(360, 740, 1.0);
    hold(&mut host, "Study", 1000, 300);
    assert_eq!(host.app.sheet_of(), None, "300 ms is a press, not a hold");
}

#[test]
fn a_choice_is_handed_back_once_and_the_sheet_closes() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Study", 1000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
    tap(&mut host, "Open as Remote screen", 2000);
    assert_eq!(host.app.take_picked(), Some(("computer:a1".to_string(), "view:screen".to_string())));
    assert_eq!(host.app.take_picked(), None, "once");
    assert_eq!(host.app.sheet_of(), None);
}

#[test]
fn forget_asks_first_and_is_handed_back_once_only_after_the_yes() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Study", 1000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
    tap(&mut host, "Forget this computer", 2000);
    assert_eq!(host.app.take_picked(), None, "the first press only asks");
    assert!(said(&mut host, "Forget Study?"), "{:?}", frame(&mut host).texts());
    assert!(said(&mut host, "Settings, Remote access, Devices"));
    let names: Vec<String> = buttons(&frame(&mut host)).into_iter().map(|b| b.0).collect();
    assert!(names.contains(&"Forget".to_string()) && names.contains(&"Cancel".to_string()), "{names:?}");
    tap(&mut host, "Forget", 3000);
    assert_eq!(host.app.take_picked(), Some(("computer:a1".to_string(), "forget".to_string())));
    assert_eq!(host.app.take_picked(), None);
    assert_eq!(host.app.sheet_of(), None);
}

#[test]
fn cancel_on_the_question_and_on_the_sheet_do_nothing() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Study", 1000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
    tap(&mut host, "Forget this computer", 2000);
    tap(&mut host, "Cancel", 3000);
    assert_eq!((host.app.take_picked(), host.app.sheet_of()), (None, None));
    // from the sheet itself, and a tap on the dim part behind it
    let (x, y) = hold(&mut host, "Study", 4000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 4600"));
    tap(&mut host, "Cancel", 5000);
    assert_eq!((host.app.take_picked(), host.app.sheet_of()), (None, None));
    let (x, y) = hold(&mut host, "Study", 6000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 6600"));
    tap(&mut host, "Behind the dialog", 7000);
    assert_eq!((host.app.take_picked(), host.app.sheet_of(), host.app.take_open()), (None, None, None));
}

#[test]
fn esc_closes_the_sheet_first_and_leaves_only_the_second_time() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Study", 1000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
    let (_, left) = apply_batch(&mut host, "key esc").unwrap();
    assert!(!left, "Esc closes the sheet");
    assert_eq!(host.app.sheet_of(), None);
    let (_, left) = apply_batch(&mut host, "key esc").unwrap();
    assert!(left, "then it leaves, as before");
}

#[test]
fn the_context_menu_key_opens_the_sheet_of_the_tile_the_keyboard_is_on() {
    let mut host = made(360, 740, 1.0);
    send(&mut host, &format!("key char {MENU_KEY}"));
    assert_eq!(host.app.sheet_of(), None, "no tile is focused yet");
    for _ in 0..8 {
        send(&mut host, "key tab");
        let _ = frame(&mut host); // the page draws after every input: the app learns where the walk is
        if host.walk_name().as_deref() == Some("Study") {
            break;
        }
    }
    assert_eq!(host.walk_name().as_deref(), Some("Study"));
    send(&mut host, &format!("key char {MENU_KEY}"));
    assert_eq!(host.app.sheet_of().as_deref(), Some("computer:a1"));
    // a tile with no menu: nothing
    // the first Esc takes the host's focus ring away, the next closes the sheet
    send(&mut host, "key esc");
    send(&mut host, "key esc");
    assert_eq!(host.app.sheet_of(), None, "Esc, Esc closes it for a keyboard walker");
    for _ in 0..8 {
        send(&mut host, "key tab");
        let _ = frame(&mut host); // the page draws after every input: the app learns where the walk is
        if host.walk_name().as_deref() == Some("Mac mini") {
            break;
        }
    }
    let _ = frame(&mut host);
    assert_eq!(host.walk_name().as_deref(), Some("Mac mini"));
    send(&mut host, &format!("key char {MENU_KEY}"));
    assert_eq!(host.app.sheet_of(), None);
}

#[test]
fn removing_the_menu_or_the_tile_closes_a_sheet_that_is_open() {
    let mut host = made(360, 740, 1.0);
    let (x, y) = hold(&mut host, "Study", 1000, 520);
    send(&mut host, &format!("ptr 0 up {x} {y} 1600"));
    host.app.set_data(HomeData { machine: "Phone".into(), groups: vec![HomeGroup { id: "computers".into(), label: "My computers".into(), tiles: vec![tile("computer:b2", "Mac mini")] }] });
    let _ = frame(&mut host);
    assert_eq!(host.app.sheet_of(), None, "the computer was forgotten under the sheet");
}
