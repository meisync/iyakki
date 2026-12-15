// Tests of the top-bar host switch (D-HOSTSWITCH-1, F-FLEET-48), written before the code (2026-12-08). The fleet is the in-memory port and the
// displays are the in-memory display port: no network, no core, no screen.
use crate::event::{Mods, UiKey};
use crate::hostswitch::*;
use crate::machines::*;

use std::cell::RefCell;
use std::rc::Rc;

struct Shared(Rc<RefCell<MemMachines>>);
impl MachinesPort for Shared {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        self.0.borrow_mut().machines()
    }
    fn preview(&mut self, id: &str) -> Option<crate::canvas::Image> {
        self.0.borrow_mut().preview(id)
    }
    fn show(&mut self, id: &str) -> Result<MachinesAsk, MachinesError> {
        self.0.borrow_mut().show(id)
    }
    fn decide(&mut self, c: &str, a: bool) -> Result<String, MachinesError> {
        self.0.borrow_mut().decide(c, a)
    }
    fn back(&mut self) -> Result<String, MachinesError> {
        self.0.borrow_mut().back()
    }
    fn link_words(&mut self) -> String {
        self.0.borrow_mut().link_words()
    }
    fn shown_display(&mut self) -> Option<usize> {
        self.0.borrow_mut().shown_display()
    }
    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        self.0.borrow_mut().host_requests()
    }
    fn host_notice(&mut self, waiting: &[MachinesRequest]) {
        self.0.borrow_mut().host_notice(waiting)
    }
}

struct Disp(Rc<RefCell<MemDisplays>>);
impl HostDisplays for Disp {
    fn displays(&self) -> Vec<DisplayChoice> {
        self.0.borrow().displays()
    }
    fn show_host_on(&mut self, d: usize) -> Result<(), String> {
        self.0.borrow_mut().show_host_on(d)
    }
    fn restore_master(&mut self, d: usize) -> Result<(), String> {
        self.0.borrow_mut().restore_master(d)
    }
}

fn make(displays: usize) -> (HostSwitch, Rc<RefCell<MemMachines>>, Rc<RefCell<MemDisplays>>) {
    let fleet = Rc::new(RefCell::new(MemMachines::sample()));
    {
        let mut f = fleet.borrow_mut();
        f.list[1].working = true; // alpha is up and busy; charlie is not reachable; bravo (this one) is idle
    }
    let d = Rc::new(RefCell::new(MemDisplays::new(displays)));
    let mut s = HostSwitch::new(Box::new(Shared(fleet.clone())), Box::new(Disp(d.clone())));
    s.refresh();
    (s, fleet, d)
}

#[test]
fn the_chip_is_the_current_computers_name_and_the_list_has_the_master_first_with_name_state_and_activity() {
    let (mut s, fleet, _) = make(1);
    assert_eq!(s.chip(), "bravo");
    let rows = s.rows();
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["bravo", "alpha", "charlie"], "the master is the first row");
    assert!(rows[0].is_master && rows[0].current);
    assert_eq!(rows[0].text(), "bravo \u{b7} up \u{b7} idle");
    assert_eq!(rows[1].text(), "alpha \u{b7} up \u{b7} working");
    assert!(rows[1].pickable && !rows[1].current);
    // a computer that is not reachable: greyed, not pickable, says so in one word
    assert_eq!(rows[2].text(), "charlie \u{b7} lost \u{b7} idle");
    assert!(!rows[2].pickable);
    // the chip follows the shown computer
    fleet.borrow_mut().list[1].shown = true;
    s.refresh();
    assert_eq!(s.chip(), "alpha");
    assert!(s.rows()[1].current && !s.rows()[0].current);
}

#[test]
fn picking_a_host_asks_first_and_only_allow_puts_its_screen_on_the_display_the_switch_was_used_on() {
    let (mut s, fleet, disp) = make(2);
    s.open(1); // the switch was used on display 1
    assert_eq!(s.target_display(), 1, "the default is the display the switch was used on");
    match s.pick("a").unwrap() {
        Pick::Asks(a) => assert!(a.summary.contains("alpha"), "{a:?}"),
        other => panic!("{other:?}"),
    }
    assert!(disp.borrow().host_on.is_none() && fleet.borrow().log.is_empty(), "nothing changes before the answer");
    assert_eq!(s.answer(false), Outcome::Denied);
    assert!(disp.borrow().host_on.is_none());
    s.pick("a").unwrap();
    assert_eq!(s.answer(true), Outcome::Showing { name: "alpha".into(), display: 1 });
    assert_eq!(disp.borrow().host_on, Some(1));
    assert_eq!(s.chip(), "alpha");
    assert!(!s.is_open(), "one tap switches: the list closes");
}

#[test]
fn a_host_that_still_has_to_approve_is_not_shown_and_says_so() {
    let (mut s, fleet, disp) = make(1);
    s.open(0);
    s.pick("a").unwrap();
    fleet.borrow_mut().wait_for_host = true; // the core answers "the host has to approve" and shows nothing yet
    match s.answer(true) {
        Outcome::Waiting(w) => assert!(w.contains("approve"), "{w}"),
        other => panic!("{other:?}"),
    }
    assert!(disp.borrow().host_on.is_none(), "no display is taken before the host's person has approved");
    assert_eq!(s.chip(), "bravo");
}

#[test]
fn a_greyed_host_cannot_be_picked_and_asks_nothing() {
    let (mut s, fleet, disp) = make(1);
    s.open(0);
    match s.pick("c") {
        Err(w) => assert!(w.contains("charlie") && w.contains("not reachable"), "{w}"),
        Ok(p) => panic!("{p:?}"),
    }
    assert!(fleet.borrow().log.is_empty() && disp.borrow().log.is_empty());
    assert!(s.is_open(), "the list stays open so the person can pick another");
    // keyboard: Enter on a greyed row does nothing either
    s.key(UiKey::Down, Mods::NONE);
    s.key(UiKey::Down, Mods::NONE);
    assert_eq!(s.focus(), 2);
    assert!(!s.key(UiKey::Enter, Mods::NONE) || s.pending().is_none());
    assert!(s.pending().is_none());
}

#[test]
fn the_way_back_is_the_master_row_and_ctrl_alt_home_and_never_asks() {
    let (mut s, fleet, disp) = make(1);
    s.open(0);
    s.pick("a").unwrap();
    s.answer(true);
    assert_eq!(disp.borrow().host_on, Some(0));
    // the master row
    s.open(0);
    assert_eq!(s.pick("me").unwrap(), Pick::Back);
    assert_eq!(disp.borrow().host_on, None);
    assert!(!fleet.borrow().list[1].shown);
    assert_eq!(s.chip(), "bravo");
    // the chord, from anywhere: it works with the list closed
    s.open(0);
    s.pick("a").unwrap();
    s.answer(true);
    assert!(!s.is_open());
    assert!(s.key(UiKey::Home, Mods { shift: false, ctrl: true, alt: true }));
    assert_eq!(s.chip(), "bravo");
    assert_eq!(disp.borrow().host_on, None);
    // plain Home does nothing
    s.open(0);
    s.pick("a").unwrap();
    s.answer(true);
    assert!(!s.key(UiKey::Home, Mods::NONE));
    assert_eq!(s.chip(), "alpha");
}

#[test]
fn with_two_displays_the_person_picks_which_one_shows_the_host_and_the_other_stays_on_the_master() {
    let (mut s, _, disp) = make(2);
    s.open(0);
    let choices = s.display_choices();
    assert_eq!(choices.iter().map(|c| c.index).collect::<Vec<_>>(), [0, 1]);
    s.set_target_display(1);
    s.pick("a").unwrap();
    assert_eq!(s.answer(true), Outcome::Showing { name: "alpha".into(), display: 1 });
    assert_eq!(disp.borrow().host_on, Some(1));
    assert_eq!(disp.borrow().master_on, vec![0], "display 0 stays on the master");
    // back restores the display that showed the host, not the one that was used for the switch
    s.open(0);
    s.pick("me").unwrap();
    assert_eq!(disp.borrow().host_on, None);
    assert_eq!(disp.borrow().master_on, vec![0, 1]);
    // a display that does not exist is refused, the target stays
    s.set_target_display(1);
    s.set_target_display(7);
    assert_eq!(s.target_display(), 1);
}

#[test]
fn with_one_display_there_is_no_display_choice() {
    let (mut s, _, _) = make(1);
    s.open(0);
    assert!(s.display_choices().is_empty());
}

#[test]
fn the_keyboard_walks_the_list_enter_picks_y_and_n_answer_and_esc_closes() {
    let (mut s, _, _) = make(1);
    s.open(0);
    assert_eq!(s.focus(), 0);
    s.key(UiKey::Down, Mods::NONE);
    assert_eq!(s.focus(), 1);
    s.key(UiKey::Up, Mods::NONE);
    s.key(UiKey::Up, Mods::NONE);
    assert_eq!(s.focus(), 0, "no wrap above the master");
    s.key(UiKey::Down, Mods::NONE);
    assert!(s.key(UiKey::Enter, Mods::NONE));
    assert!(s.pending().is_some(), "Enter on alpha asks");
    assert!(s.key(UiKey::Char('n'), Mods::NONE));
    assert!(s.pending().is_none());
    s.key(UiKey::Enter, Mods::NONE);
    assert!(s.key(UiKey::Char('y'), Mods::NONE));
    assert_eq!(s.chip(), "alpha");
    s.open(0);
    assert!(s.key(UiKey::Esc, Mods::NONE));
    assert!(!s.is_open());
}

#[test]
fn a_fleet_that_cannot_be_read_says_why_and_lists_only_this_computer() {
    let fleet = Rc::new(RefCell::new(MemMachines::new(vec![])));
    let d = Rc::new(RefCell::new(MemDisplays::new(1)));
    let mut s = HostSwitch::new(Box::new(Shared(fleet)), Box::new(Disp(d)));
    s.refresh();
    assert!(s.rows().is_empty());
    assert_eq!(s.chip(), "this computer");
    assert!(!s.visible(), "with no pair group there is nothing to switch: the chip is not drawn");
}

#[test]
fn the_popup_fits_the_screen_at_three_sizes_with_big_enough_targets_for_a_finger() {
    for (w, h, scale, touch) in [(800.0f32, 480.0f32, 1.0f32, true), (1280.0, 720.0, 1.0, false), (3840.0, 2160.0, 2.0, false)] {
        for rows in [2usize, 8] {
            let l = popup_layout((w, h), scale, touch, rows, 2);
            assert_eq!(l.rows.len(), rows);
            let min = if touch { 44.0 * scale } else { 28.0 * scale };
            for r in l.rows.iter().chain(l.displays.iter()) {
                assert!(r.h >= min, "target {} < {min} at {w}x{h}", r.h);
                assert!(r.x >= l.panel.x && r.x + r.w <= l.panel.x + l.panel.w + 0.5 && r.y >= l.panel.y && r.y + r.h <= l.panel.y + l.panel.h + 0.5);
            }
            assert!(l.panel.x >= 0.0 && l.panel.y >= 0.0 && l.panel.x + l.panel.w <= w && l.panel.y + l.panel.h <= h, "{:?} at {w}x{h}", l.panel);
        }
    }
}

#[test]
fn the_chip_text_is_cut_to_fit_and_the_audit_text_names_the_computers_only() {
    assert_eq!(chip_text("alpha", 20), "alpha");
    assert_eq!(chip_text("a-very-long-computer-name-indeed", 12), "a-very-long\u{2026}");
    let (mut s, _, _) = make(1);
    s.open(0);
    s.pick("a").unwrap();
    s.answer(true);
    let lines = s.audit_lines();
    assert!(lines.iter().any(|l| l == "hostswitch.show host=alpha display=0"), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("fp-")), "no fingerprint or picture in an audit line: {lines:?}");
}

/// KI-5973: the master picked a host that does not share its screen. The master's screen says so in one short line (the host's name), never the
/// core's long sentence, never silence; no display is taken and the way back stays what it was.
#[test]
fn a_host_that_is_not_sharing_is_named_in_one_short_line_and_nothing_is_shown() {
    let (mut s, fleet, disp) = make(1);
    fleet.borrow_mut().host_not_sharing.push("a".into());
    s.open(0);
    s.pick("a").unwrap();
    let out = s.answer(true);
    assert_eq!(out, Outcome::Error("alpha is not sharing its screen".into()));
    assert_eq!(s.note(), Some("alpha is not sharing its screen"), "the line the list draws");
    assert!(disp.borrow().host_on.is_none(), "no display is taken");
    assert_eq!(s.chip(), "bravo");
    assert!(s.is_open(), "the list stays open with the line under it");
    // the host's person turns sharing on; the same pick then shows it
    fleet.borrow_mut().host_not_sharing.clear();
    s.pick("a").unwrap();
    assert!(matches!(s.answer(true), Outcome::Showing { ref name, .. } if name == "alpha"));
}

// ---------------------------------------------------------------------------------------------- F-FLEET-49: a host shown by chat

#[test]
fn a_host_shown_by_chat_goes_on_the_display_the_chat_named_and_the_other_display_keeps_the_master() {
    let (mut s, fleet, disp) = make(2);
    assert_eq!(s.place_shown(), None, "nothing is shown: nothing to place");
    {
        let mut f = fleet.borrow_mut();
        f.list[1].shown = true; // `machine_show alpha display 2` in chat
        f.named_display = Some(1);
    }
    s.refresh();
    assert_eq!(s.place_shown(), Some(1));
    assert_eq!(disp.borrow().host_on, Some(1));
    assert_eq!(disp.borrow().master_on, vec![0]);
    assert!(s.audit_lines().iter().any(|l| l.contains("hostswitch.show host=alpha display=1")), "{:?}", s.audit_lines());
    assert_eq!(s.place_shown(), None, "asked again: it is already there");
    // back (the master row) gives display 1 its own screen again
    s.open(0);
    s.pick("me").unwrap();
    assert_eq!(disp.borrow().host_on, None);
    assert_eq!(disp.borrow().master_on, vec![0, 1]);
}

#[test]
fn a_host_shown_by_chat_with_no_display_named_uses_the_display_the_switch_was_last_used_on_and_a_missing_display_is_said() {
    let (mut s, fleet, disp) = make(2);
    s.open(1);
    s.close();
    fleet.borrow_mut().list[1].shown = true;
    s.refresh();
    assert_eq!(s.place_shown(), Some(1), "the target display of the switch");
    // a name for a display this computer does not have: refused in words, nothing moves, the note says so
    s.open(0);
    s.pick("me").unwrap();
    {
        let mut f = fleet.borrow_mut();
        f.list[1].shown = true;
        f.named_display = Some(5);
    }
    s.refresh();
    assert_eq!(s.place_shown(), Some(0), "falls back to the target display (the switch was last opened on display 1)");
    assert!(s.note().unwrap().contains("display 6"), "{:?}", s.note());
    assert_eq!(disp.borrow().host_on, Some(0));
}

#[test]
fn a_host_that_chat_moves_to_another_display_gives_the_first_display_its_own_screen_back() {
    let (mut s, fleet, disp) = make(2);
    {
        let mut f = fleet.borrow_mut();
        f.list[1].shown = true;
        f.named_display = Some(0);
    }
    s.refresh();
    assert_eq!(s.place_shown(), Some(0));
    fleet.borrow_mut().named_display = Some(1);
    s.refresh();
    assert_eq!(s.place_shown(), Some(1));
    assert_eq!(disp.borrow().host_on, Some(1));
    assert_eq!(disp.borrow().master_on, vec![0]);
}

/// KI-5997 (F-FLEET-19): a master asks to see this computer. The top-bar switch is the one thing a person sees whatever they do, so it says so (a number on
/// its label) and tells the port, which leaves a notice in the bell. The card itself is still answered on this computer's own screen, never from here.
#[test]
fn a_master_that_asks_to_see_this_screen_is_named_on_the_chip_and_told_to_the_port_and_answered_nowhere_here() {
    let (mut sw, fleet, _d) = make(1);
    sw.refresh();
    assert_eq!(sw.asks().len(), 0);
    assert_eq!(sw.chip_label(), sw.chip(), "nobody asks: the label is the name as before");
    fleet.borrow_mut().requests = vec![MachinesRequest { id: "m1".into(), name: "alpha".into(), fingerprint: "ab12".into() }];
    sw.refresh();
    assert_eq!(sw.asks().len(), 1);
    assert!(sw.chip_label().starts_with(&sw.chip()) && sw.chip_label().contains("1 ask"), "{}", sw.chip_label());
    assert_eq!(fleet.borrow().notices.last(), Some(&vec!["m1".to_string()]), "the port is told who waits");
    assert!(fleet.borrow().log.iter().all(|l| !l.contains("allow") && !l.contains("deny")), "the switch answers nothing: {:?}", fleet.borrow().log);
    // answered elsewhere: the label is the name again
    fleet.borrow_mut().requests.clear();
    sw.refresh();
    assert_eq!(sw.chip_label(), sw.chip());
}
