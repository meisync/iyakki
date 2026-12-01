//! Parity of the SDK app with the older tile (`iyakki-tile-firewall`): both are given the same facts and the same keys; the words, the audit lines,
//! the asks for the settings page, the hint and the names of the controls are compared. The pictures are compared by eye (`tests/pictures.rs`); the
//! list of differences is in docs/development/SDK-MIGRATION-FIREWALL-NOTES.md. This file goes away with the older tile.

use std::cell::RefCell;

use iyakki_app_firewall::{FirewallApp, HINT, ID};
use iyakki_tile_firewall as old;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::firewall::{self as sdk, MemFirewall};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, Key, R};

/// The SDK's facts as the older tile's own type.
fn old_facts(f: &sdk::FwFacts) -> old::FwFacts {
    old::FwFacts {
        status: match &f.status {
            sdk::FwStatus::On => old::FwStatus::On,
            sdk::FwStatus::Pending { secs_left } => old::FwStatus::Pending { secs_left: *secs_left },
            sdk::FwStatus::Off => old::FwStatus::Off,
            sdk::FwStatus::OffThisBoot => old::FwStatus::OffThisBoot,
            sdk::FwStatus::NotProtected(w) => old::FwStatus::NotProtected(w.clone()),
            sdk::FwStatus::Unavailable(w) => old::FwStatus::Unavailable(w.clone()),
        },
        open_rules: f.open_rules,
        outgoing: f.outgoing.as_ref().map(|o| old::FwOutgoing { block_by_default: o.block_by_default, rules: o.rules, forwards: o.forwards, port_forwards: o.port_forwards }),
        last_error: f.last_error.clone(),
        warnings: f.warnings.clone(),
        blocked_recent: f.blocked_recent,
    }
}

/// The older tile's port over the same facts, recording its audit lines.
struct OldPort {
    facts: RefCell<sdk::FwFacts>,
    log: RefCell<Vec<(String, String)>>,
}

impl old::FirewallPort for OldPort {
    fn facts(&self) -> old::FwFacts {
        old_facts(&self.facts.borrow())
    }
    fn audit(&self, action: &str, subject: &str) {
        self.log.borrow_mut().push((action.into(), subject.into()));
    }
}

fn some_facts() -> Vec<sdk::FwFacts> {
    let plain = sdk::FwFacts::plain_on();
    let mut v = vec![plain.clone()];
    for status in [sdk::FwStatus::Off, sdk::FwStatus::OffThisBoot, sdk::FwStatus::Pending { secs_left: 42 }, sdk::FwStatus::NotProtected("no kernel table".into()), sdk::FwStatus::Unavailable("old kernel".into())] {
        v.push(sdk::FwFacts { status, ..plain.clone() });
    }
    v.push(sdk::FwFacts { outgoing: Some(sdk::FwOutgoing { block_by_default: true, rules: 0, forwards: 0, port_forwards: 0 }), blocked_recent: 1, ..plain.clone() });
    v.push(sdk::FwFacts { outgoing: Some(sdk::FwOutgoing { block_by_default: false, rules: 1, forwards: 2, port_forwards: 1 }), blocked_recent: 3, open_rules: 1, ..plain.clone() });
    v.push(sdk::FwFacts { last_error: Some("table busy".into()), warnings: (1..=5).map(|i| format!("warn {i}")).collect(), open_rules: 4, ..plain });
    v
}

fn new_host(mem: &MemFirewall) -> Host<FirewallApp> {
    Host::new(FirewallApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1200, 654), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

#[test]
fn the_words_are_the_same_for_every_kind_of_facts() {
    for f in some_facts() {
        let port = OldPort { facts: RefCell::new(f.clone()), log: RefCell::new(Vec::new()) };
        let tile = old::FirewallTile::new(&port, "amy");
        let mem = MemFirewall::new(f.clone());
        let new = new_host(&mem);
        let a: Vec<(String, u8)> = tile.lines().iter().map(|l| (l.text.clone(), l.tone as u8)).collect();
        let b: Vec<(String, u8)> = new.app.lines().iter().map(|l| (l.text.clone(), l.tone as u8)).collect();
        assert_eq!(a.len(), b.len(), "{f:?}");
        // the tones are the same words in the same order (the enums have the same variants in the same order)
        assert_eq!(a, b, "{f:?}");
        assert_eq!(port.log.borrow().clone(), mem.audit(), "the same audit line for the first read: {f:?}");
    }
}

#[test]
fn the_same_keys_leave_the_same_audit_lines_and_ask_for_the_settings_page_the_same_way() {
    let f = some_facts().remove(2);
    let port = OldPort { facts: RefCell::new(f.clone()), log: RefCell::new(Vec::new()) };
    let mut tile = old::FirewallTile::new(&port, "amy");
    let mem = MemFirewall::new(f);
    let mut new = new_host(&mem);
    let mut asked_old = 0;
    for (step, k) in ["s", "r", "x", "enter", "r", "9", "s"].iter().enumerate() {
        let (ok, uk) = match *k {
            "enter" => (Key::Enter, UiKey::Enter),
            c => {
                let ch = c.chars().next().unwrap();
                (Key::Char(ch), UiKey::Char(ch))
            }
        };
        assert_eq!(tile.handle(&Event::Key(ok), &port, "amy"), old::Answer::Stay);
        assert_eq!(new.event(&UiEvent::Key(uk)), Flow::Stay);
        if let Some(r) = tile.take_request() {
            assert_eq!(r, ("settings".to_string(), "tab:firewall".to_string()));
            asked_old += 1;
        }
        assert_eq!(asked_old, mem.opened(), "step {step} ({k}): the settings page was asked for as often");
        assert_eq!(port.log.borrow().clone(), mem.audit(), "step {step} ({k}): the audit lines");
    }
    assert_eq!(asked_old, 3);
    assert_eq!(tile.handle(&Event::Key(Key::Esc), &port, "amy"), old::Answer::Back);
    assert_eq!(new.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
}

#[test]
fn the_buttons_are_named_alike_and_a_tap_does_what_the_older_buttons_do() {
    let f = some_facts().remove(1);
    let port = OldPort { facts: RefCell::new(f.clone()), log: RefCell::new(Vec::new()) };
    let mut tile = old::FirewallTile::new(&port, "amy");
    let mut g = Gfx::new(1200, 700);
    g.clear_hits();
    tile.render(&mut g, R::new(0.0, 46.0, 1200.0, 654.0), 1.0);
    let old_names: Vec<String> = g.hits.iter().map(|h| h.label.clone()).filter(|l| !l.is_empty()).collect();
    assert_eq!(old_names, vec!["Open the rules", "Read again"]);
    let mem = MemFirewall::new(f);
    let mut new = new_host(&mem);
    let names: Vec<String> = new.record().a11y().iter().map(|n| n.name.clone()).collect();
    for n in &old_names {
        assert!(names.contains(n), "the older tile draws `{n}`, the SDK app draws {names:?}");
    }
    // the older buttons are the events the tile maps: open the rules and read again
    tile.handle(&Event::Tab(old::T_SETTINGS), &port, "amy");
    assert_eq!(tile.take_request(), Some(("settings".to_string(), "tab:firewall".to_string())));
    new.event(&UiEvent::Action(1));
    new.event(&UiEvent::Action(2));
    assert_eq!((mem.opened(), mem.reads()), (1, 2), "action 1 opens the rules, action 2 reads again");
}

#[test]
fn the_header_hint_title_and_accent_are_the_older_tiles() {
    let port = OldPort { facts: RefCell::new(sdk::FwFacts::plain_on()), log: RefCell::new(Vec::new()) };
    let tile = old::FirewallTile::new(&port, "amy");
    assert_eq!(tile.hint(), HINT);
    assert_eq!(tile.title(), "Firewall");
    assert_eq!(tile.page(), "status");
    assert_eq!(tile.accent(), iyakki_app_firewall::ACCENT);
}
