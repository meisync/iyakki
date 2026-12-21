//! The behaviour tests of FIREWALL as an SDK app. The words of the screen (`summary`) and their four pure tests live with the port in
//! `iyakki-ui-sdk::firewall` (ported one by one from the older tile); here are the three tests of the older tile that drive the screen
//! (`the_tile_reads_only_and_asks_for_the_settings_page_on_s`, `read_again_picks_up_a_new_state...`, `it_draws_its_two_buttons...`) ported onto
//! `Host` and `MemFirewall`, and what the SDK adds (the port's refusal in words, scrolling at a large text size, every control named and big enough
//! at three sizes, the source rules, golden frames). The older tile was compared line by line before it was deleted (`tests/parity.rs`, now gone).

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::firewall::{FwFacts, FwOutgoing, FwStatus, MemFirewall, Tone};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{FirewallApp, HELP, HINT, ID};

mod more;

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

fn facts_with(f: impl FnOnce(&mut FwFacts)) -> FwFacts {
    let mut v = FwFacts::plain_on();
    f(&mut v);
    v
}

/// A firewall with a bit of everything to say (the golden frames and the size tests use it).
fn busy() -> FwFacts {
    FwFacts {
        status: FwStatus::Off,
        open_rules: 2,
        outgoing: Some(FwOutgoing { block_by_default: true, rules: 3, forwards: 1, port_forwards: 2 }),
        last_error: Some("table busy".into()),
        warnings: vec!["Port 22 is open to every network.".into(), "A rule names a host that does not resolve.".into()],
        blocked_recent: 7,
    }
}

fn host(mem: &MemFirewall, w: u32, h: u32) -> Host<FirewallApp> {
    Host::new(FirewallApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

fn tap(h: &mut Host<FirewallApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<FirewallApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

// ---- the three screen tests of the older tile, ported ----

#[test]
fn the_app_reads_only_and_asks_for_the_settings_page_on_s() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 1280, 720);
    assert!(!h.app.lines().is_empty());
    assert_eq!(mem.opened(), 0, "nothing asked for the settings page yet");
    assert_eq!(key(&mut h, 's'), Flow::Stay);
    assert_eq!(mem.opened(), 1, "s asks the shell for Settings -> Firewall, once");
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
    let log = mem.audit();
    assert_eq!(log[0], ("firewall.tile.read".to_string(), "ON".to_string()));
    assert_eq!(log[1], ("firewall.tile.open_settings".to_string(), String::new()));
    // Enter and the button ask too, each time once
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(mem.opened(), 2);
    tap(&mut h, "Open the rules");
    assert_eq!(mem.opened(), 3);
}

#[test]
fn read_again_picks_up_a_new_state_and_records_the_read() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 1280, 720);
    mem.set_facts(facts_with(|v| v.status = FwStatus::Off));
    key(&mut h, 'r');
    assert!(h.app.lines()[0].text.contains("OFF"));
    assert_eq!(mem.audit().last().unwrap().1, "OFF");
    assert!(has_text(&h.record(), "The firewall is OFF"), "the new words are on the screen");
    tap(&mut h, "Read again");
    assert_eq!(mem.audit().iter().filter(|(a, _)| a == "firewall.tile.read").count(), 3, "one read at the start, one for r, one for the button");
}

#[test]
fn it_draws_its_two_buttons_and_the_words_at_every_standard_size() {
    let mem = MemFirewall::new(facts_with(|v| v.status = FwStatus::Off));
    for (w, h) in [(1280u32, 720u32), (1024, 600), (800, 480), (480, 600)] {
        let mut host = host(&mem, w, h);
        let l = host.record();
        let seen = l.texts().join("|");
        assert!(seen.contains("Open the rules") && seen.contains("Read again"), "{w}x{h}: {seen}");
        assert!(seen.contains("The firewall is OFF"), "{w}x{h}: {seen}");
    }
}

// ---- what the SDK adds ----

#[test]
fn every_line_the_older_tile_says_is_a_named_line_with_its_tone_and_nothing_changes_without_a_read() {
    let mem = MemFirewall::new(busy());
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
    for line in h.app.lines().to_vec() {
        assert!(names.contains(&line.text), "`{}` is a named line: {names:?}", line.text);
    }
    assert_eq!(h.app.lines().iter().filter(|x| x.tone == Tone::Bad).count(), 4, "off, the last problem and the two warnings are bad news: {:?}", h.app.lines());
    assert_eq!(mem.reads(), 1, "one read to draw it and no more while it is drawn again");
    h.record();
    h.record();
    assert_eq!(mem.reads(), 1);
}

#[test]
fn the_screen_is_not_read_at_every_heartbeat_only_at_the_start_when_asked_and_every_three_seconds() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 800, 480);
    // the first heartbeat sets the clock, the next ones are read when the three seconds are over (F-SDK-263: the older tile never read by itself)
    for ms in [100, 1_000, 2_900] {
        h.tick(ms);
    }
    assert_eq!(mem.reads(), 1, "no read before the three seconds are over");
    for ms in [7_000, 7_100, 7_200] {
        h.tick(ms);
    }
    assert_eq!(mem.reads(), 2, "one read when it is due, none at the heartbeats after it");
}

#[test]
fn a_port_that_does_not_answer_is_said_in_words_and_the_next_read_recovers() {
    let mem = MemFirewall::down();
    let mut h = host(&mem, 800, 480);
    assert_eq!(h.app.refusal(), Some("The firewall state is not available now."));
    let l = h.record();
    assert!(has_text(&l, "The firewall state is not available now."));
    assert!(h.app.lines().is_empty(), "no made-up facts");
    // asking for the rules page is refused in words too, and nothing is recorded
    key(&mut h, 's');
    assert_eq!((mem.opened(), mem.audit().len()), (0, 0));
    assert_eq!(h.app.refusal(), Some("The firewall state is not available now."));
    mem.set_facts(FwFacts::plain_on());
    mem.set_down(false);
    key(&mut h, 'r');
    assert_eq!(h.app.refusal(), None);
    assert!(has_text(&h.record(), "The firewall is ON"));
}

#[test]
fn a_long_screen_scrolls_with_the_wheel_and_the_arrows_and_never_leaves_the_pane() {
    let mem = MemFirewall::new(busy());
    let mut h = host(&mem, 360, 740);
    h.text_scale = 3.0;
    // a paragraph is one named control however many rows it is wrapped over
    let named = |l: &DisplayList, part: &str| l.a11y().iter().any(|n| n.name.contains(part));
    let l = h.record();
    assert!(named(&l, "The firewall is OFF") && !named(&l, "connections blocked lately"), "the last line does not fit at text 3x on a phone: {:?}", l.texts());
    assert!(has_text(&l, "Scroll for more"), "and the screen says it scrolls");
    for _ in 0..40 {
        h.event(&UiEvent::Key(UiKey::Down));
    }
    let l = h.record();
    assert!(named(&l, "7 connections blocked lately."), "scrolled to the end: {:?}", l.texts());
    assert!(!named(&l, "The firewall is OFF"), "the top has scrolled away");
    for n in l.a11y() {
        assert!(n.rect.y >= 0.0 && n.rect.y + n.rect.h <= 740.5, "`{}` leaves the pane: {:?}", n.name, n.rect);
    }
    // the wheel goes back (positive = towards older content), and Up too
    h.event(&UiEvent::Wheel(100));
    assert!(named(&h.record(), "The firewall is OFF"));
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Up));
    assert!(named(&h.record(), "The firewall is OFF"));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemFirewall::new(busy());
                let mut hst = host(&mem, w, h);
                hst.touch = touch;
                hst.text_scale = scale;
                let l = hst.record();
                let nodes = l.a11y();
                for want in ["Open the rules", "Read again"] {
                    assert!(nodes.iter().any(|n| n.name == want), "{w}x{h} text x{scale}: `{want}` in {:?}", nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>());
                }
                for n in nodes {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                    assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                    if touch && (n.name == "Open the rules" || n.name == "Read again") {
                        assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}, text x{scale}", n.name, n.rect.h);
                    }
                }
            }
        }
    }
}

#[test]
fn a_text_that_is_longer_than_the_pane_is_wrapped_not_cut_off() {
    let long = "x".repeat(10) + " " + &"word ".repeat(30);
    let mem = MemFirewall::new(facts_with(|v| v.last_error = Some(long.clone())));
    let mut h = host(&mem, 360, 740);
    let l = h.record();
    let seen: Vec<&str> = l.texts().into_iter().filter(|t| t.contains("word")).collect();
    assert!(seen.len() >= 2, "wrapped over several lines: {seen:?}");
    assert!(seen.iter().all(|t| !t.contains('…')), "no line is cut with an ellipsis: {seen:?}");
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = FirewallApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("firewall", "Firewall", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(!a.wants_keyboard() && a.dock_status().is_none());
    assert!(FirewallApp::empty().refusal().is_some(), "before the core is bound the screen says it has no state");
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_fw", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"firewall\"]"));
}

#[test]
fn the_first_frame_matches_its_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, h) in SIZES {
        let mem = MemFirewall::new(busy());
        let got = host(&mem, w, h).record().to_text();
        let file = dir.join(format!("{name}.txt"));
        if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &got).unwrap();
            continue;
        }
        let Ok(want) = std::fs::read_to_string(&file) else {
            // the first run makes the golden file; read it and commit it (a later run compares against it)
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &got).unwrap();
            eprintln!("wrote {}: read it and commit it", file.display());
            continue;
        };
        assert_eq!(got, want, "the {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
    }
}

// ---- F-SDK-870: the shared scroll harness over the long screen

#[test]
fn the_long_screen_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemFirewall::new(busy());
    let mut h = host(&mem, 360, 740);
    h.text_scale = 3.0;
    let l = h.record();
    let s = check(&mut h, &Probe::new("the firewall lines", iyakki_ui_sdk::geom::Rect::new(0.0, 0.0, l.width, l.height)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

/// F-SDK-7487 (F-SDK-284): the keyboard walk reaches both buttons of FIREWALL and Enter presses the focused one as a tap does. FIREWALL uses no Tab; its
/// Enter (and `s`) opens the rules when no control is focused, and the walk only takes Enter after Tab put the ring on a button. Added with the
/// `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_enter_presses_the_focused_one() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 1280, 720);
    let names: Vec<String> = h.record().a11y().into_iter().filter(|n| matches!(n.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab)).map(|n| n.name).collect();
    assert!(names.len() >= 2, "the two buttons: {names:?}");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
    let mut h = host(&mem, 1280, 720);
    h.record();
    for _ in 0..names.len() * 2 {
        if h.walk_name().as_deref() == Some("Read again") {
            break;
        }
        h.event(&UiEvent::Key(UiKey::Tab));
    }
    assert_eq!(h.walk_name().as_deref(), Some("Read again"));
    let reads = mem.audit().iter().filter(|(a, _)| a == "firewall.tile.read").count();
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(mem.audit().iter().filter(|(a, _)| a == "firewall.tile.read").count(), reads + 1, "Enter on the focused button reads again, as a tap does");
}

// F-SDK-7487, test-phase 2026-12-04 (lane test-sdk3): the walk back with Shift+Tab (wraps to the last control), Esc and a pointer press take the
// ring away, and a screen with the ring on still answers its own keys. To remove: delete this test with the `wants_walk` line.
#[test]
fn shift_tab_walks_back_and_wraps_and_escape_and_a_press_take_the_ring_away() {
    let mut h = host(&MemFirewall::new(FwFacts::plain_on()), 1280, 720);
    h.record();
    h.event(&UiEvent::Key(UiKey::Tab));
    let first = h.walk_name().expect("Tab puts the ring on the first control");
    h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    let last = h.walk_name().expect("Shift+Tab from the first control wraps to the last");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.walk_name().as_deref(), Some(first.as_str()), "Tab from the last control wraps to the first again");
    h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    assert_eq!(h.walk_name().as_deref(), Some(last.as_str()), "and Shift+Tab undoes it");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.walk_name(), None, "Esc takes the ring away");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert!(h.walk_name().is_some());
    h.mouse(1.0, 1.0, Phase::Down, 0);
    h.mouse(1.0, 1.0, Phase::Up, 40);
    assert_eq!(h.walk_name(), None, "a press with the pointer ends the keyboard walk");
}
