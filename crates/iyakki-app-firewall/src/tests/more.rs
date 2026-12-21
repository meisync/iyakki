//! The tests of the chat tool (F-SDK-261) and of the screen keeping itself fresh (F-SDK-263).

use super::*;
use crate::FirewallApp;

// ---- F-SDK-261: the chat tool

#[test]
fn the_status_tool_is_free_and_there_is_no_asking_tool_because_the_screen_has_no_switch() {
    let specs = crate::tool_specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "firewall_status");
    assert!(!specs[0].ask, "a read changes nothing, so it does not ask");
}

#[test]
fn the_status_tool_says_the_headline_and_the_lines_of_the_screen_and_records_the_read_like_read_again() {
    let mem = MemFirewall::new(busy());
    let mut app = FirewallApp::new(Box::new(mem.clone()));
    let reads = mem.reads();
    let said = app.run_tool("firewall_status", "{}").unwrap();
    assert!(said.starts_with("The firewall is off."), "{said}");
    for l in app.lines() {
        assert!(said.contains(&l.text), "the screen's line {:?} is in the answer: {said}", l.text);
    }
    assert_eq!(mem.reads(), reads + 1, "one read through the port, as the screen's own Read again");
    assert!(mem.audit().iter().filter(|(a, _)| a == "firewall.tile.read").count() >= 2);
    // the headline follows the state
    for (status, want) in [
        (FwStatus::On, "The firewall is on."),
        (FwStatus::Pending { secs_left: 40 }, "waiting for Keep or Undo"),
        (FwStatus::OffThisBoot, "The firewall is off."),
        (FwStatus::NotProtected("no kernel support".into()), "not protected"),
    ] {
        mem.set_facts(facts_with(|f| f.status = status.clone()));
        let said = app.run_tool("firewall_status", "{}").unwrap();
        assert!(said.contains(want), "{status:?}: {said}");
    }
}

#[test]
fn the_status_tool_says_so_in_words_when_the_core_does_not_answer_and_refuses_a_tool_it_does_not_have() {
    let mem = MemFirewall::down();
    let mut app = FirewallApp::new(Box::new(mem.clone()));
    assert_eq!(app.run_tool("firewall_status", "{}").unwrap_err(), "The firewall state is not available now.");
    assert!(app.run_tool("firewall_set", "{}").unwrap_err().contains("no tool"));
}

// ---- F-SDK-263: the screen keeps itself fresh

fn heartbeats(h: &mut Host<FirewallApp>, from_ms: u64, to_ms: u64, step: u64) {
    let mut t = from_ms;
    while t <= to_ms {
        h.tick(t);
        t += step;
    }
}

#[test]
fn a_deferred_app_asks_nothing_until_its_first_heartbeat() {
    let mem = MemFirewall::new(facts_with(|_| {}));
    let mut h = Host::new(FirewallApp::deferred(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert_eq!(mem.reads(), 0, "nothing is asked while the app is made");
    h.tick(100);
    assert_eq!(mem.reads(), 1);
    assert!(has_text(&h.record(), "The firewall is ON"));
}

#[test]
fn while_a_change_waits_for_keep_or_undo_the_countdown_is_read_again_every_two_seconds_without_any_key() {
    let mem = MemFirewall::new(facts_with(|f| f.status = FwStatus::Pending { secs_left: 58 }));
    let mut h = host(&mem, 800, 480);
    assert!(h.app.waiting());
    let start = mem.reads();
    h.tick(100);
    assert_eq!(mem.reads(), start, "the first heartbeat only sets the clock of an app that read at once");
    mem.set_facts(facts_with(|f| f.status = FwStatus::Pending { secs_left: 50 }));
    heartbeats(&mut h, 200, 1_900, 100);
    assert_eq!(mem.reads(), start, "not due yet at 1.9 s");
    h.tick(2_100);
    assert_eq!(mem.reads(), start + 1);
    assert!(has_text(&h.record(), "keep it within 50 seconds"), "{:?}", h.record().texts());
    // the change is kept: the app slows down to the three-second rhythm
    mem.set_facts(facts_with(|_| {}));
    h.tick(4_200);
    assert_eq!(mem.reads(), start + 2);
    assert!(!h.app.waiting());
    heartbeats(&mut h, 4_300, 7_100, 100);
    assert_eq!(mem.reads(), start + 2, "no read in the three seconds after");
    h.tick(7_300);
    assert_eq!(mem.reads(), start + 3);
}

#[test]
fn a_read_that_fails_while_waiting_shows_the_refusal_and_stops_the_quick_rhythm() {
    let mem = MemFirewall::new(facts_with(|f| f.status = FwStatus::Pending { secs_left: 30 }));
    let mut h = host(&mem, 800, 480);
    h.tick(100);
    mem.set_down(true);
    h.tick(2_100);
    assert!(!h.app.waiting());
    assert_eq!(h.app.refusal(), Some("The firewall state is not available now."));
}

// ---- F-SDK-3802: the engine reports a change through the events port; the screen reads again

#[test]
fn the_engine_reports_a_change_and_the_screen_reads_again_at_once() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 800, 480);
    h.tick(100);
    assert_eq!(mem.reads(), 1);
    mem.set_facts(facts_with(|v| v.status = FwStatus::Off));
    // a moment after the read, then the engine's news
    h.tick(101);
    assert!(h.port_ready("firewall.changed"), "the screen listens for the engine's change");
    assert_eq!(mem.reads(), 2, "read at once, not at the next half minute");
    assert!(has_text(&h.record(), "The firewall is OFF"));
}

#[test]
fn a_change_at_the_moment_of_the_first_read_is_not_read_a_second_time() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 800, 480);
    h.tick(100);
    assert_eq!(mem.reads(), 1, "the first heartbeat reads once; the port's first refresh is the same read");
}

#[test]
fn a_change_reads_again_on_a_phone_and_on_a_tablet() {
    for (_, w, hgt) in SIZES.iter().take(2) {
        let mem = MemFirewall::new(FwFacts::plain_on());
        let mut h = host(&mem, *w, *hgt);
        h.tick(100);
        mem.set_facts(facts_with(|v| v.status = FwStatus::Off));
        h.tick(101);
        assert!(h.port_ready("firewall.changed"));
        assert!(has_text(&h.record(), "The firewall is OFF"), "{w}x{hgt}");
    }
}

#[test]
fn a_finger_reads_again_and_opens_the_rules_after_a_change() {
    let mem = MemFirewall::new(FwFacts::plain_on());
    let mut h = host(&mem, 360, 740);
    h.tick(100);
    mem.set_facts(facts_with(|v| v.status = FwStatus::Off));
    h.tick(101);
    assert!(h.port_ready("firewall.changed"));
    tap(&mut h, "Read again");
    assert_eq!(mem.reads(), 3);
    tap(&mut h, "Open the rules");
    assert_eq!(mem.opened(), 1);
}

#[test]
fn a_rule_added_by_another_route_shows_on_the_open_screen_within_three_seconds_without_a_key_ki_9762() {
    let mem = MemFirewall::new(facts_with(|_| {}));
    let mut h = host(&mem, 800, 480);
    let before = h.app.lines().to_vec();
    h.tick(100);
    mem.set_facts(facts_with(|f| f.open_rules += 1));
    // heartbeats of 100 ms for three seconds: the engine's event may not arrive (the dev route), the timer must still show it
    heartbeats(&mut h, 200, 3_100, 100);
    assert_ne!(h.app.lines(), &before[..], "the new rule is on the screen within 3 s");
}
