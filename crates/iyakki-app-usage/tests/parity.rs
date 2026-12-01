//! Parity of the SDK app with the older tile (`iyakki-tile-usage`): both are driven with the same data and the same keys, and what they ask the core
//! for, which range they are on and which controls they draw are compared. What a test cannot compare (the pictures) is compared by eye from
//! `tests/pictures.rs`; the list of differences is in docs/development/SDK-MIGRATION-TEMPLATE.md.
//! This file goes away with the older tile.

use std::cell::RefCell;

use iyakki_app_usage::{UsageApp, HELP, HINT, ID};
use iyakki_tile_api::usage::{Range, Series, UsageSource};
use iyakki_tile_api::{App as OldApp, Flow as OldFlow, TileCx};
use iyakki_tile_usage::UsageApp as OldUsage;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::usage::{Call, MemUsage, Scope};

use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::{Event, Key, R};

fn calls() -> Vec<Call> {
    vec![
        Call::new(1, "root", "qwen3:8b", 1200, 800),
        Call::new(3, "root", "qwen3:8b", 5000, 2500),
        Call::new(30, "root", "llama3.2", 900, 400),
        Call::new(24 * 5, "root", "big-model", 40_000, 20_000),
        Call::new(24 * 40, "root", "big-model", 90_000, 30_000),
        Call::new(2, "alice", "qwen3:8b", 100_000, 50_000),
    ]
}

/// The usage log as the older tile reads it, and a record of what it asked.
struct Spy {
    mem: MemUsage,
    asked: RefCell<Vec<(Range, Option<String>)>>,
}

impl UsageSource for Spy {
    fn now_unix(&self) -> i64 {
        UsageSource::now_unix(&self.mem)
    }
    fn series(&self, range: Range, now: i64, user: Option<&str>) -> Series {
        self.asked.borrow_mut().push((range, user.map(str::to_string)));
        UsageSource::series(&self.mem, range, now, user)
    }
}

fn old_cx<'a>(src: &'a Spy, admin: bool) -> TileCx<'a> {
    TileCx { user: "root", manage_settings: admin, usage: src, calendar: &iyakki_tile_api::calendar::NoCalendar, audit: &iyakki_tile_api::NoAudit, remote: &iyakki_tile_api::remote::NoRemote, cameras: &iyakki_tile_api::cameras::NoCameras, radio: &iyakki_tile_api::radio::NoRadio }
}

fn old_draw(a: &mut OldUsage, cx: &TileCx, g: &mut Gfx) {
    g.clear(rgb(9, 11, 20));
    g.clear_hits();
    a.render(g, R::new(0.0, 46.0, 1200.0, 654.0), 1.0, cx, 0);
}

fn new_host(mem: &MemUsage) -> Host<UsageApp> {
    Host::new(UsageApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1200, 654), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

/// The same key, as each of them is given it.
fn press(old: &mut OldUsage, cx: &TileCx, new: &mut Host<UsageApp>, k: &str) {
    let (ok, uk) = match k {
        "left" => (Key::Left, UiKey::Left),
        "right" => (Key::Right, UiKey::Right),
        c => {
            let ch = c.chars().next().unwrap();
            (Key::Char(ch), UiKey::Char(ch))
        }
    };
    old.handle(&Event::Key(ok), cx);
    new.event(&UiEvent::Key(uk));
}

#[test]
fn the_header_hint_and_the_help_lines_are_the_older_tiles_but_for_the_pointer_line() {
    let old = OldUsage::new();
    assert_eq!(old.title(), "Usage");
    assert_eq!(OldApp::hint(&old), HINT);
    let (o, n) = (OldApp::help(&old), HELP);
    assert_eq!(o.len(), n.len());
    for (i, (a, b)) in o.iter().zip(n.iter()).enumerate() {
        if i == 2 {
            assert_eq!(a, "Move the pointer over a bar to see its figures.");
            assert_eq!(*b, "Click or tap a bar to see its figures; again to clear them.", "the one line that differs: the shell sends no pointer moves to an SDK app yet");
        } else {
            assert_eq!(a, b, "help line {i}");
        }
    }
}

#[test]
fn the_same_keys_choose_the_same_range_and_ask_the_core_for_the_same_numbers() {
    for admin in [true, false] {
        let spy = Spy { mem: MemUsage::new("root", admin, calls()), asked: RefCell::new(Vec::new()) };
        let cx = old_cx(&spy, admin);
        let mut old = OldUsage::new();
        let mut g = Gfx::new(1200, 700);
        old_draw(&mut old, &cx, &mut g);
        let mem = MemUsage::new("root", admin, calls());
        let mut new = new_host(&mem);
        new.record();
        for (step, k) in ["3", "e", "1", "e", "4", "left", "left", "right", "5", "right", "e", "2", "e", "e", "9", "x"].iter().enumerate() {
            press(&mut old, &cx, &mut new, k);
            old_draw(&mut old, &cx, &mut g);
            new.record();
            let ranges = (format!("{:?}", old.range()), format!("{:?}", new.app.range()));
            assert_eq!(ranges.0, ranges.1, "admin {admin}, step {step} ({k})");
            let old_last = spy.asked.borrow().last().cloned().unwrap();
            let new_last = mem.asked().last().copied().map(|(r, s)| (r, if s == Scope::Mine { Some("root".to_string()) } else { None })).unwrap();
            assert_eq!(old_last, new_last, "admin {admin}, step {step} ({k}): what was last asked of the core");
        }
        // the same number of asks: neither asks again for a key that changes nothing
        assert_eq!(spy.asked.borrow().len(), mem.asked().len(), "admin {admin}: the same number of asks");
        assert!(matches!(old.handle(&Event::Key(Key::Esc), &cx), OldFlow::Back));
        assert_eq!(new.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
    }
}

#[test]
fn the_same_controls_are_drawn_with_the_same_names_for_an_administrator_and_for_anyone_else() {
    for admin in [true, false] {
        let spy = Spy { mem: MemUsage::new("root", admin, calls()), asked: RefCell::new(Vec::new()) };
        let cx = old_cx(&spy, admin);
        let mut old = OldUsage::new();
        let mut g = Gfx::new(1200, 700);
        let mem = MemUsage::new("root", admin, calls());
        let mut new = new_host(&mem);
        for k in [None, Some("e")] {
            if let Some(k) = k {
                press(&mut old, &cx, &mut new, k);
            }
            old_draw(&mut old, &cx, &mut g);
            let names: Vec<String> = new.record().a11y().iter().map(|n| n.name.clone()).collect();
            let old_names: Vec<String> = g.hits.iter().map(|h| h.label.clone()).filter(|l| !l.is_empty()).collect();
            assert!(!old_names.is_empty());
            for n in &old_names {
                assert!(names.contains(n), "admin {admin} after {k:?}: the older tile draws `{n}`, the SDK app draws {names:?}");
            }
        }
    }
}
