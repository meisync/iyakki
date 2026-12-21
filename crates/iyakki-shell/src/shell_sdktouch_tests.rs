//! A finger on a touch screen over an SDK app (F-SDK-741): the shell hands the finger to the open tile that asked for fingers, so the host's
//! recogniser makes the drag, the swipe and the long press, while the click of a tap stays the shell's own. Fake shell events only: these are
//! the events `touchscreen.rs` makes, sent by hand, never a real touch screen.

use super::tests::*;
use super::*;
use crate::ui::TouchPhase::{Cancel, Down, Move, Up};

fn choose(sh: &Shell, user: &str, text: &str) {
    sh.cx_for_test().unwrap().core.app_data().set(user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, text).unwrap();
}

fn drawn_text(sh: &mut Shell, g: &mut Gfx) -> String {
    sh.render(g);
    let cx = sh.cx_for_test().unwrap();
    let (w, h) = sh.size;
    match &mut sh.screen {
        Screen::App(a, _) => a.list_frame(w as f32, h as f32, &cx).unwrap_or_default(),
        _ => panic!("no app is open"),
    }
}

fn open(tag: &str, app: PApp, choice: &str, w: u32, h: u32) -> (Shell, Gfx) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    choose(&sh, "root", choice);
    sh.resize_for_test(w, h);
    sh.open_for_test(app);
    let mut g = Gfx::new(w, h);
    drawn_text(&mut sh, &mut g);
    (sh, g)
}

/// What `touchscreen.rs` sends for a finger that lands, moves at once and lifts: the finger itself, the pointer put where it landed, and
/// (with `wheel`) the pixel steps the scroll engine makes of the same movement.
fn drag(sh: &mut Shell, g: &mut Gfx, x: i32, y0: i32, y1: i32, steps: i32, wheel: bool) {
    sh.handle(&Event::Touch(Down, x, y0));
    sh.handle(&Event::MouseMove(x, y0));
    let mut last = y0;
    for i in 1..=steps {
        let y = y0 + (y1 - y0) * i / steps;
        sh.handle(&Event::Touch(Move, x, y));
        if wheel {
            sh.handle(&Event::ScrollPx(y - last));
        }
        last = y;
        sh.render(g);
    }
    sh.handle(&Event::Touch(Up, x, y1));
}

fn advance(sh: &mut Shell, ms: u64) {
    if let Screen::App(a, _) = &mut sh.screen {
        a.advance_clock(ms);
    }
}

#[test]
fn a_finger_drag_over_the_sdk_settings_areas_tree_scrolls_it_once_through_the_shell() {
    for (w, h) in [(1280u32, 800u32), (1920, 1080)] {
        let (mut sh, mut g) = open("sdktouch-tree", PApp::Settings, "settings", w, h);
        let first = drawn_text(&mut sh, &mut g);
        assert!(first.contains("Account"), "{w}x{h}: the top rows first: {first}");
        // the finger moves up over the rows: the list follows it
        drag(&mut sh, &mut g, 150, h as i32 * 3 / 4, h as i32 / 5, 12, false);
        let after = drawn_text(&mut sh, &mut g);
        assert_ne!(after, first, "{w}x{h}: the finger drag moved the tree");
        // the same drag with the scroll engine's pixel steps beside it (what the real input makes) lands in the same place: no second scroll
        let (mut sh2, mut g2) = open("sdktouch-tree2", PApp::Settings, "settings", w, h);
        drag(&mut sh2, &mut g2, 150, h as i32 * 3 / 4, h as i32 / 5, 12, true);
        assert_eq!(drawn_text(&mut sh2, &mut g2), after, "{w}x{h}: the wheel steps of a dragging finger are the drag's own");
    }
}

#[test]
fn a_finger_drag_over_the_sdk_radio_language_list_scrolls_it() {
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-radio", PApp::Radio, "radio", w, h);
    let first = drawn_text(&mut sh, &mut g);
    drag(&mut sh, &mut g, 140, h as i32 * 3 / 4, h as i32 / 4, 12, true);
    assert_ne!(drawn_text(&mut sh, &mut g), first, "the list of languages and stations followed the finger");
}

#[test]
fn a_tap_still_makes_exactly_one_click_with_the_finger_beside_it() {
    let (w, h) = (1280u32, 800u32);
    // the same tap with and without the finger events: the same page, so the host made no second click of its own
    let mut results = Vec::new();
    for with_finger in [false, true] {
        let (mut sh, mut g) = open(if with_finger { "sdktouch-tap-a" } else { "sdktouch-tap-b" }, PApp::Settings, "settings", w, h);
        sh.render(&mut g);
        let row = sh.hits().iter().rev().find(|h| matches!(h.ev, Event::Row(_)) && h.rect.x < 400.0 && h.rect.y > 150.0).expect("a row of the tree").clone();
        let (x, y) = ((row.rect.x + row.rect.w / 2.0) as i32, (row.rect.y + row.rect.h / 2.0) as i32);
        if with_finger {
            sh.handle(&Event::Touch(Down, x, y));
            sh.handle(&Event::Touch(Up, x, y));
        }
        sh.handle(&Event::MouseMove(x, y));
        sh.handle(&Event::MouseDown(x, y));
        sh.handle(&Event::MouseUp(x, y));
        results.push(drawn_text(&mut sh, &mut g));
    }
    // the Settings page also shows live figures of the machine (memory in GiB, the stall percentages, and on the Displays page the
    // "Layouts: available (N GB, X.Y GB free)" line, whose free memory moves between two runs on a machine that can read /proc/meminfo; the drawn text writes the colon as %3A, which the 2026-12-09 gate run 8b8279c4 showed):
    // they say nothing about the click
    let steady = |s: &String| s.lines().filter(|l| !l.contains("GiB") && !l.contains("stall") && !l.contains("Layouts:") && !l.contains("Layouts%3A")).collect::<Vec<_>>().join("\n");
    let (a, b) = (steady(&results[0]), steady(&results[1]));
    let differing: Vec<String> = a.lines().zip(b.lines()).filter(|(x, y)| x != y).take(6).map(|(x, y)| format!("without: {x}\n   with: {y}")).collect();
    assert!(a == b, "a tap with the finger events is the same single click; {} vs {} lines; first differing lines:\n{}", a.lines().count(), b.lines().count(), differing.join("\n"));
}

#[test]
fn a_tile_that_did_not_ask_for_fingers_is_given_none() {
    // the classic Settings screen is a native tile: the finger events change nothing there. (SETTINGS has been the SDK tile by default since cd2da72b3, so the empty choice no longer gives the native one: the person goes back with "classic-settings".)
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-native", PApp::Settings, "classic-settings", w, h);
    let first = drawn_text(&mut sh, &mut g);
    drag(&mut sh, &mut g, 150, 600, 200, 8, false);
    assert_eq!(drawn_text(&mut sh, &mut g), first, "the finger alone is not given to a tile that did not ask");
    assert!(!sh.touch_route.to_app);
}

#[test]
fn a_drag_that_leaves_the_pane_or_is_covered_ends_cleanly_and_the_next_finger_works() {
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-edge", PApp::Settings, "settings", w, h);
    let first = drawn_text(&mut sh, &mut g);
    // a drag beyond the pane (above the top) still ends with its lift
    drag(&mut sh, &mut g, 150, h as i32 - 80, -50, 10, false);
    let moved = drawn_text(&mut sh, &mut g);
    assert_ne!(moved, first);
    // a menu opens over the pane in the middle of a touch: the finger is cancelled, and the next touch works
    sh.handle(&Event::Touch(Down, 150, 500));
    sh.handle(&Event::Touch(Move, 150, 400));
    sh.handle(&Event::MouseRight(150, 400));
    assert!(sh.ctx.is_some(), "the shell's own menu is open");
    sh.handle(&Event::Touch(Move, 150, 300));
    assert!(!sh.touch_route.to_app, "the covered finger was let go");
    sh.handle(&Event::Touch(Up, 150, 300));
    sh.handle(&Event::Key(Key::Esc));
    assert!(sh.ctx.is_none());
    let before = drawn_text(&mut sh, &mut g);
    drag(&mut sh, &mut g, 150, 700, 300, 8, false);
    assert_ne!(drawn_text(&mut sh, &mut g), before, "a new finger drags again");
    // a finger the touch layer cancelled (a second finger, a held drag): nothing follows from it
    let held = drawn_text(&mut sh, &mut g);
    sh.handle(&Event::Touch(Down, 150, 600));
    sh.handle(&Event::Touch(Cancel, 150, 600));
    sh.handle(&Event::Touch(Move, 150, 300));
    sh.handle(&Event::Touch(Up, 150, 300));
    assert_eq!(drawn_text(&mut sh, &mut g), held, "a cancelled finger makes no drag");
}

#[test]
fn a_finger_that_began_on_the_top_bar_is_not_given_to_the_app() {
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-bar", PApp::Settings, "settings", w, h);
    let first = drawn_text(&mut sh, &mut g);
    // lands above the pane (the bar), then moves over the list
    drag(&mut sh, &mut g, 150, 5, 700, 10, false);
    assert_eq!(drawn_text(&mut sh, &mut g), first);
}

#[test]
fn signing_out_in_the_middle_of_a_touch_leaves_nothing_stuck() {
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-signout", PApp::Settings, "settings", w, h);
    sh.handle(&Event::Touch(Down, 150, 600));
    sh.handle(&Event::Touch(Move, 150, 400));
    assert!(sh.touch_route.to_app);
    sh.sign_out();
    sh.handle(&Event::Touch(Move, 150, 300));
    sh.handle(&Event::Touch(Up, 150, 300));
    sh.render(&mut g);
    assert!(!matches!(sh.screen, Screen::App(..)), "the person is signed out");
    assert!(!sh.touch_route.to_app, "no finger is kept for the next person");
}

#[test]
fn a_long_press_over_a_row_reaches_the_app_and_the_shell_adds_no_second_menu_or_click() {
    let (w, h) = (1280u32, 800u32);
    let (mut sh, mut g) = open("sdktouch-long", PApp::Sample, "widgets", w, h);
    // the Tooltip page asks for a long press on a button
    sh.handle(&Event::Paste("Tooltip".into()));
    sh.handle(&Event::Key(Key::Down));
    sh.handle(&Event::Key(Key::Enter));
    let page = drawn_text(&mut sh, &mut g);
    assert!(page.contains("Save"), "the tooltip page is open: {page}");
    sh.render(&mut g);
    let save = sh.hits().iter().rev().find(|h| h.label.contains("Save") && !matches!(h.ev, Event::Tab(_))).expect("the Save button").clone();
    let (x, y) = ((save.rect.x + save.rect.w / 2.0) as i32, (save.rect.y + save.rect.h / 2.0) as i32);
    sh.handle(&Event::Touch(Down, x, y));
    advance(&mut sh, 700);
    sh.handle(&Event::Tick);
    // what the touch layer sends when the held finger lifts: the finger, the pointer, and the right click of a long hold
    sh.handle(&Event::Touch(Up, x, y));
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseRight(x, y));
    let text = drawn_text(&mut sh, &mut g);
    assert!(text.contains("tip%20asked%20by%20a%20long%20press"), "the app's own tip opened for the long press: {text}");
    assert!(!text.contains("Pressed%20button"), "the long press did not click the button");
    assert!(sh.ctx.is_none(), "the shell did not open its own menu over the app's");
}

/// KI-36000 (written first): the real path. "Runs (new screens)" is the choice `runs`, which opens the small RUNS app (`iyakki-app-runs`), not the full screen; a right
/// click over the lines of an open run goes to the shell's menu, which asks the tile for its entries: Select all (and Copy once words are selected) must be there,
/// and the jobs-free list screen adds nothing (only the shell's history entry).
#[test]
fn a_right_click_over_the_lines_of_an_open_run_in_the_small_runs_app_offers_select_all_and_copy_ki_36000() {
    use crate::ctxmenu::{COPY, HISTORY, SELECT_ALL};
    let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD);
    let (mut sh, _) = shell_with_users("rc36000");
    login(&mut sh, "root", "rootpass12");
    choose(&sh, "root", "runs");
    {
        use iyakki_shared::agent::RunEvent;
        let cx = sh.cx_for_test().unwrap();
        let log = iyakki_shared::runs::RunLog { id: "aaaaaaaaaaaa".into(), session: None, task_id: None, row: None, agent: None, origin: None, user: "root".into(), started: 100, prompt: "tidy my notes".into(), status: "completed".into(), events: vec![RunEvent::Final { text: "I left the file alone.".into() }] };
        cx.services.runs().save(&log).unwrap();
    }
    sh.resize_for_test(1280, 800);
    sh.open_for_test(PApp::Runs);
    let mut g = Gfx::new(1280, 800);
    let ids = |sh: &Shell| -> Vec<String> { sh.context_menu().expect("the menu is open").items.iter().map(|i| i.id.clone()).collect() };
    // the list screen: nothing to select, only the shell's own entry
    drawn_text(&mut sh, &mut g);
    sh.handle(&Event::MouseRight(300, 300));
    assert_eq!(ids(&sh), vec![HISTORY], "the list has no text to select");
    sh.handle(&Event::Key(Key::Esc));
    // open the run, find where a line is drawn
    sh.handle(&Event::Key(Key::Enter));
    let frame = drawn_text(&mut sh, &mut g);
    let line = frame.lines().find(|l| l.starts_with("text") && l.contains("left%20the%20file")).unwrap_or_else(|| panic!("the run's lines are drawn: {frame}"));
    let n: Vec<&str> = line.split(' ').collect();
    let (x, y, size): (f32, f32, f32) = (n[1].parse().unwrap(), n[2].parse().unwrap(), n[3].parse().unwrap());
    sh.handle(&Event::MouseMove((x + 4.0) as i32, (y + size / 2.0) as i32));
    sh.handle(&Event::MouseRight((x + 4.0) as i32, (y + size / 2.0) as i32));
    assert_eq!(ids(&sh), vec![COPY, SELECT_ALL, "", HISTORY], "the open run offers Copy and Select all before the shell's history");
    let pick = |sh: &mut Shell, g: &mut Gfx, id: &str| {
        sh.render(g);
        let m = sh.context_menu().expect("the menu is open");
        let r = m.item_rect(m.index_of(id).unwrap()).unwrap();
        let (px, py) = (r.x as i32 + 10, (r.y + r.h / 2.0) as i32);
        sh.handle(&Event::MouseMove(px, py));
        sh.handle(&Event::MouseDown(px, py));
    };
    crate::ui::clipboard::clear();
    pick(&mut sh, &mut g, SELECT_ALL);
    drawn_text(&mut sh, &mut g);
    sh.handle(&Event::MouseRight((x + 4.0) as i32, (y + size / 2.0) as i32));
    assert!(sh.context_menu().unwrap().is_enabled(sh.context_menu().unwrap().index_of(COPY).unwrap()), "words are selected: Copy is usable");
    pick(&mut sh, &mut g, COPY);
    let copied = crate::ui::clipboard::latest().expect("Copy put the words in the copy slot");
    assert!(copied.contains("left the file alone"), "{copied:?}");
}
