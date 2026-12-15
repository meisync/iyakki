//! The phone's own Home (F-MOB-42): the saved computers, the ways to connect and the phone's own tiles as the launcher's pages under the
//! OS top bar, at 360 x 740 and 740 x 360, text 1x and 3x; a real finger's lines (down, move, up) sweep between the groups; what is
//! tapped is handed back as a key. Pictures are written only when `IYAKKI_MOBILE_SHOTS` names an existing folder.
use iyakki_mobile_wasm::home::{local_home, PhoneHome, Spec, G_CONNECT, G_PHONE};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::list::{DisplayList, Op};

const NONE: &str = "clock 14:05\nvpn none";
const TWO: &str = "clock 09:30\nvpn up\ncomputer a1\tStudy\t2\ncomputer b2\tMac mini\t0\nsomething new\n";
const SIZES: [(f32, f32); 2] = [(360.0, 740.0), (740.0, 360.0)];

fn list(frame: &str) -> DisplayList {
    DisplayList::parse(frame).unwrap_or_else(|e| panic!("not a display list ({e}): {}", &frame[..frame.len().min(80)]))
}

fn buttons(l: &DisplayList) -> Vec<(String, Rect, u32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::Button).then(|| (h.name.clone(), *r, h.action)) } else { None }).collect()
}

fn names(l: &DisplayList) -> Vec<String> {
    buttons(l).into_iter().map(|b| b.0).collect()
}

fn tap(home: &mut PhoneHome, name: &str) -> DisplayList {
    let l = list(&home.frame());
    let r = buttons(&l).into_iter().find(|b| b.0 == name).unwrap_or_else(|| panic!("no control named {name} among {:?}", names(&l))).1;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    home.input(&format!("ptr 0 down {x} {y} 10")).unwrap();
    list(&home.input(&format!("ptr 0 up {x} {y} 60")).unwrap())
}

/// A finger that goes down at the right, moves and lifts at the left: what the page sends for a sweep.
fn sweep(home: &mut PhoneHome, w: f32, h: f32, left: bool, t: u64) -> DisplayList {
    let (from, to) = if left { (w * 0.8, w * 0.2) } else { (w * 0.2, w * 0.8) };
    let y = h * 0.6;
    home.input(&format!("tick {t}\nptr 0 down {from} {y} {t}")).unwrap();
    list(&home.input(&format!("ptr 0 move {to} {y} {}\nptr 0 up {to} {y} {}", t + 80, t + 100)).unwrap())
}

fn apart(a: Rect, b: Rect) -> bool {
    a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5 || a.y + a.h <= b.y + 0.5 || b.y + b.h <= a.y + 0.5
}

#[test]
fn what_the_page_knows_is_read_from_lines_and_odd_lines_are_skipped() {
    let s = Spec::parse(TWO);
    assert_eq!((s.clock.as_str(), s.vpn_up, s.computers.len()), ("09:30", true, 2));
    assert_eq!((s.computers[0].id.as_str(), s.computers[0].name.as_str(), s.computers[0].waiting), ("a1", "Study", 2));
    // a computer without a name still has a tile; one without an id has none; a clock is digits and a colon only
    let odd = Spec::parse("computer x9\ncomputer \tNo id\nclock <b>1:2\u{7}");
    assert_eq!(odd.computers.len(), 1);
    assert_eq!((odd.computers[0].name.as_str(), odd.clock.as_str()), ("Computer", "1:2"));
    assert_eq!(Spec::parse(""), Spec::default());
}

#[test]
fn with_no_computer_home_offers_the_ways_to_connect_then_the_phones_own_tiles() {
    let data = local_home(&Spec::parse(NONE));
    assert_eq!(data.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), [G_CONNECT, G_PHONE]);
    let mut home = PhoneHome::new(NONE, 360.0, 740.0, 1.0);
    let l = list(&home.frame());
    let shown = l.texts().join(" ");
    assert!(shown.contains("IYAKKI") && shown.contains("14:05") && shown.contains("Connect to a computer") && shown.contains("1 of 2"), "{shown}");
    assert!(shown.contains("Remote access") && !shown.contains("A VPN is on"), "the note says where the code is: {shown}");
    for want in ["Scan a code", "By address", "Find computers", "VPN profile", "Paste a link", "Sound", "Home", "Next"] {
        assert!(names(&l).iter().any(|n| n == want), "{want} is missing: {:?}", names(&l));
    }
    assert!(!names(&l).iter().any(|n| n == "Back"), "the first page has nothing to go back to");
    assert!(!names(&l).iter().any(|n| n == "Settings"), "no gear: every control has a place without it (D-MOB-MENU-1): {:?}", names(&l));
    // each way is handed back as its key, once
    for (name, key) in [("Scan a code", "local:scan"), ("By address", "local:address"), ("Find computers", "local:find"), ("VPN profile", "local:vpn"), ("Paste a link", "local:paste")] {
        tap(&mut home, name);
        assert_eq!(home.take(), key, "{name}");
        assert_eq!(home.take(), "");
    }
    // the second group: the phone's own tiles; Back is there now and goes one page back
    let l = sweep(&mut home, 360.0, 740.0, true, 1000);
    assert_eq!(home.page(), (1, 2), "a finger's sweep to the left turns to the next group: {:?}", names(&l));
    assert!(home.moving(), "the page slides in");
    let l = list(&home.input("tick 2000").unwrap());
    assert!(!home.moving());
    assert!(l.texts().join(" ").contains("On this phone"));
    for (name, key) in [("QR", "local:qr"), ("Clipboard", "local:clipboard"), ("Files", "local:files"), ("Radio", "local:radio")] {
        tap(&mut home, name);
        assert_eq!(home.take(), key, "{name}");
    }
    let l = tap(&mut home, "Back");
    assert_eq!(home.page().0, 0, "{:?}", names(&l));
    assert_eq!(home.take(), "", "Back inside Home is not a request to the page");
    // the speaker is the page's to answer (there is no gear); Home goes to the first page; Esc on the first page leaves the app
    tap(&mut home, "Sound");
    assert_eq!(home.take(), "bar:sound");
    sweep(&mut home, 360.0, 740.0, true, 3000);
    tap(&mut home, "Home");
    assert_eq!(home.page().0, 0);
    home.input("key esc").unwrap();
    assert_eq!(home.take(), "app:leave");
    // a batch that cannot be read applies nothing and says why
    assert!(home.input("ptr nonsense").is_err());
}

#[test]
fn saved_computers_are_the_first_group_with_what_waits_on_them_and_a_new_list_keeps_the_page() {
    let mut home = PhoneHome::new(TWO, 360.0, 740.0, 1.0);
    let l = list(&home.frame());
    let shown = l.texts().join(" ");
    assert!(shown.contains("My computers") && shown.contains("1 of 3") && shown.contains("2 waiting for you"), "{shown}");
    tap(&mut home, "Mac mini");
    assert_eq!(home.take(), "computer:b2");
    let l = sweep(&mut home, 360.0, 740.0, true, 500);
    assert!(l.texts().join(" ").contains("A VPN is on on this phone"), "the VPN's state is on the Connect page");
    // the minute turned and a computer was forgotten: the page on show stays, the list is the new one
    home.set("clock 09:31\nvpn up\ncomputer b2\tMac mini\t0");
    let l = list(&home.frame());
    assert!(l.texts().join(" ").contains("09:31"));
    assert_eq!(home.page(), (1, 3));
    sweep(&mut home, 360.0, 740.0, false, 5000);
    let l = list(&home.input("tick 9000").unwrap());
    assert!(names(&l).iter().any(|n| n == "Mac mini") && !names(&l).iter().any(|n| n == "Study"), "{:?}", names(&l));
}

#[test]
fn every_page_fits_a_phone_both_ways_up_at_two_text_sizes_with_no_control_over_another() {
    for (w, h) in SIZES {
        for text in [1.0, 3.0] {
            let mut home = PhoneHome::new(TWO, w, h, text);
            let pages = { home.frame(); home.page().1 };
            let mut seen: Vec<String> = Vec::new();
            for p in 0..pages {
                let l = list(&home.input(&format!("tick {}", 10_000 * (p + 1))).unwrap());
                assert_eq!((l.width, l.height), (w, h));
                let all = buttons(&l);
                for (name, r, _) in &all {
                    assert!(r.w >= 44.0 && r.h >= 44.0, "{w}x{h} x{text} page {p}: {name} is too small for a finger: {r:?}");
                    assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= w + 0.01 && r.y + r.h <= h + 0.01, "{w}x{h} x{text} page {p}: {name} leaves the pane: {r:?}");
                }
                for (i, a) in all.iter().enumerate() {
                    for b in &all[i + 1..] {
                        assert!(apart(a.1, b.1), "{w}x{h} x{text} page {p}: {} and {} overlap: {:?} {:?}", a.0, b.0, a.1, b.1);
                    }
                }
                seen.extend(names(&l));
                home.input("key right").unwrap();
            }
            for want in ["Study", "Mac mini", "Scan a code", "By address", "Find computers", "VPN profile", "Paste a link", "QR", "Clipboard", "Radio"] {
                assert!(seen.iter().any(|n| n == want), "{w}x{h} x{text}: {want} is on no page: {seen:?}");
            }
        }
    }
    // a phone that is turned: the same Home at the new size
    let mut home = PhoneHome::new(NONE, 360.0, 740.0, 1.0);
    let l = list(&home.input("resize 740 360").unwrap());
    assert_eq!((l.width, l.height), (740.0, 360.0));
    assert!(names(&l).iter().any(|n| n == "Scan a code"));
    // odd sizes and text sizes are brought into bounds instead of failing
    let l = list(&PhoneHome::new(NONE, f32::NAN, 9.0, 99.0).frame());
    assert_eq!((l.width, l.height), (100.0, 100.0));
}

#[test]
fn pictures_of_the_phones_own_home() {
    let Some(dir) = std::env::var_os("IYAKKI_MOBILE_SHOTS").map(std::path::PathBuf::from).filter(|d| d.is_dir()) else { return };
    let th = iyakki_ui_sdk::look::Look::default().theme;
    for (w, h) in SIZES {
        for text in [1.0, 3.0] {
            for (tag, spec) in [("none", NONE), ("two", TWO)] {
                let mut home = PhoneHome::new(spec, w, h, text);
                let pages = { home.frame(); home.page().1 };
                for p in 0..pages {
                    let l = list(&home.input(&format!("tick {}", 10_000 * (p + 1))).unwrap());
                    let mut g = iyakki_uikit::gfx::Gfx::new(w as u32, h as u32);
                    g.clear(th.bg_top);
                    {
                        let mut c = iyakki_ui_sdk::raster::RasterCanvas::new(&mut g, iyakki_uikit::ui::R { x: 0.0, y: 0.0, w, h }, 1.0);
                        l.replay(&mut c);
                    }
                    g.save_png(&dir.join(format!("phone-home-{tag}-{w}x{h}-text{text}-page{}.png", p + 1))).expect("a picture is written");
                    home.input("key right").unwrap();
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------------------ the long press on a saved computer (F-MOB-90)
const FULL: &str = "clock 09:30\nvpn none\ncomputer a1\tStudy\t0\tmobile\t192.168.1.20:8443\t3f9a07c2d1\tdirectly\ncomputer b2\tMac mini\t0\tscreen\t10.8.0.2:8443\t99aa00bb11\tvia the VPN\n";

/// A finger held on a tile for `ms`: the heartbeats the page sends while it is down. It is still down afterwards.
fn hold_on(home: &mut PhoneHome, name: &str, t: u64, ms: u64) -> (f32, f32) {
    let l = list(&home.frame());
    let r = buttons(&l).into_iter().find(|b| b.0 == name).unwrap_or_else(|| panic!("no control {name} among {:?}", names(&l))).1;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    home.input(&format!("tick {t}\nptr 0 down {x} {y} {t}")).unwrap();
    home.input(&format!("tick {}", t + ms)).unwrap();
    (x, y)
}

fn texts(home: &mut PhoneHome) -> String {
    list(&home.frame()).texts().join("\n")
}

#[test]
fn the_details_of_a_computer_are_read_from_its_line_and_an_old_line_still_reads() {
    let s = Spec::parse(FULL);
    assert_eq!((s.computers[0].view.as_str(), s.computers[0].address.as_str(), s.computers[0].fingerprint.as_str(), s.computers[0].via.as_str()), ("mobile", "192.168.1.20:8443", "3f9a07c2d1", "directly"));
    assert_eq!(s.computers[1].view, "screen");
    // the three-field line of before: the Mobile view, nothing known of the rest
    let old = Spec::parse("computer a1\tStudy\t2");
    assert_eq!((old.computers[0].view.as_str(), old.computers[0].address.as_str(), old.computers[0].via.as_str()), ("mobile", "", ""));
    // a view word nobody knows is the Mobile view; control characters are dropped
    let odd = Spec::parse("computer a1\tStudy\t0\tweird\t10.0.0.1\u{7}\tab\u{1}cd\tx");
    assert_eq!((odd.computers[0].view.as_str(), odd.computers[0].address.as_str(), odd.computers[0].fingerprint.as_str()), ("mobile", "10.0.0.1", "abcd"));
}

#[test]
fn a_long_press_on_a_saved_computer_opens_its_sheet_with_the_details_and_a_short_tap_still_opens_it() {
    for (w, h) in SIZES {
        let mut home = PhoneHome::new(FULL, w, h, 1.0);
        tap(&mut home, "Study");
        assert_eq!(home.take(), "computer:a1", "{w}x{h}: a short tap opens the computer");
        let (x, y) = hold_on(&mut home, "Study", 1000, 520);
        assert_eq!(home.take(), "haptic", "{w}x{h}: the page is told to give its tick, and nothing is opened");
        let words = texts(&mut home);
        for want in ["Study", "Fingerprint: 3f9a07c2d1", "Reached: directly", "Address: 192.168.1.20:8443"] {
            assert!(words.contains(want), "{w}x{h}: {want} is not on the sheet: {words}");
        }
        // two columns cut the long words of a button short: the control is still named in full
        assert!(names(&list(&home.frame())).contains(&"Forget this computer".to_string()), "{w}x{h}");
        home.input(&format!("ptr 0 up {x} {y} 1600")).unwrap();
        assert_eq!(home.take(), "", "{w}x{h}: lifting after the hold opens nothing");
    }
}

#[test]
fn forget_asks_first_and_the_page_hears_of_it_once_after_the_yes() {
    let mut home = PhoneHome::new(FULL, 360.0, 740.0, 1.0);
    let (x, y) = hold_on(&mut home, "Study", 1000, 520);
    home.input(&format!("ptr 0 up {x} {y} 1600")).unwrap();
    home.take();
    tap(&mut home, "Forget this computer");
    assert_eq!(home.take(), "", "the first press only asks");
    let words = texts(&mut home);
    assert!(words.contains("Forget Study?"), "{words}");
    tap(&mut home, "Forget");
    assert_eq!(home.take(), "forget:a1");
    assert_eq!(home.take(), "", "once");
    // Cancel on the question does nothing at all
    let (x, y) = hold_on(&mut home, "Study", 3000, 520);
    home.input(&format!("ptr 0 up {x} {y} 3600")).unwrap();
    home.take();
    tap(&mut home, "Forget this computer");
    tap(&mut home, "Cancel");
    assert_eq!(home.take(), "");
    assert!(!texts(&mut home).contains("Forget Study?"), "the sheet is closed");
}

#[test]
fn the_long_press_sheet_has_more_options_that_hand_the_computer_to_the_page_menu() {
    // D-MOB-MENU-1: the page's menu holds Connection, Watching and the addresses; the sheet reaches it with one item
    let mut home = PhoneHome::new(FULL, 740.0, 360.0, 1.0);
    let (x, y) = hold_on(&mut home, "Study", 1000, 520);
    home.input(&format!("ptr 0 up {x} {y} 1600")).unwrap();
    home.take();
    tap(&mut home, "More options");
    assert_eq!(home.take(), "more:a1");
}

#[test]
fn the_way_a_computer_opens_is_chosen_on_the_sheet() {
    let mut home = PhoneHome::new(FULL, 740.0, 360.0, 1.0);
    let (x, y) = hold_on(&mut home, "Study", 1000, 520);
    home.input(&format!("ptr 0 up {x} {y} 1600")).unwrap();
    home.take();
    assert!(texts(&mut home).contains("Opens as: Mobile view"));
    tap(&mut home, "Open as Remote screen");
    assert_eq!(home.take(), "view:a1:screen");
    let (x, y) = hold_on(&mut home, "Mac mini", 3000, 520);
    home.input(&format!("ptr 0 up {x} {y} 3600")).unwrap();
    home.take();
    assert!(texts(&mut home).contains("Reached: via the VPN"));
    tap(&mut home, "Open as Mobile view");
    assert_eq!(home.take(), "view:b2:mobile");
}

#[test]
fn a_move_before_the_hold_and_a_long_press_on_another_tile_open_no_sheet() {
    let mut home = PhoneHome::new(FULL, 360.0, 740.0, 1.0);
    let l = list(&home.frame());
    let r = buttons(&l).into_iter().find(|b| b.0 == "Study").unwrap().1;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    home.input(&format!("tick 1000\nptr 0 down {x} {y} 1000\nptr 0 move {} {y} 1100\ntick 1700", x + 40.0)).unwrap();
    assert!(!texts(&mut home).contains("Forget this computer"));
    home.input(&format!("ptr 0 up {} {y} 1800", x + 40.0)).unwrap();
    assert_eq!(home.take(), "");
    // a tile of the phone's own: no sheet, no tick
    home.input("key right").unwrap();
    let (x, y) = hold_on(&mut home, "Scan a code", 3000, 600);
    home.input(&format!("ptr 0 up {x} {y} 3700")).unwrap();
    assert_eq!(home.take(), "");
}

#[test]
fn a_computer_forgotten_while_its_sheet_is_open_closes_the_sheet() {
    let mut home = PhoneHome::new(FULL, 360.0, 740.0, 1.0);
    let (x, y) = hold_on(&mut home, "Study", 1000, 520);
    home.input(&format!("ptr 0 up {x} {y} 1600")).unwrap();
    home.set("clock 09:31\nvpn none\ncomputer b2\tMac mini\t0\tscreen\t10.8.0.2:8443\t99aa00bb11\tvia the VPN\n");
    assert!(!texts(&mut home).contains("Forget this computer"));
}
