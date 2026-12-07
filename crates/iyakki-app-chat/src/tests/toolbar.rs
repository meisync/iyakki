//! Lane CT1 (owner, on the Lenovo, 2026-12-03): the on/off switches of the Chat header are checkboxes with their plain label ("My documents", not
//! "My documents: off"), in a row at the TOP of the pane before the action buttons. Tools and Approvals stay chips (more than two values); Copy, File, Edit,
//! Earlier, New chat and Delete chat stay buttons. A checkbox's checked state is the switch's state, and a tap changes it.

use super::*;
use iyakki_ui_sdk::canvas::{Hit, Role};

/// The switches the header can show (a switch is drawn only where the desk offers it).
const SWITCHES: [&str; 7] = ["My documents", "Read aloud", "Agent", "Compress", "Dictate", "Jobs", "Chats"];

/// A desk that offers the switches the header can show, at a size of a small window.
fn offering_all() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DOCUMENTS, SWITCH_READ_ALOUD, SWITCH_AGENT, SWITCH_COMPRESS, SWITCH_DICTATE]);
    (host_over(d.clone(), 800, 480), d)
}

fn switches_shown(l: &DisplayList) -> Vec<String> {
    SWITCHES.iter().filter(|n| hit_of(l, n).is_some()).map(|n| n.to_string()).collect()
}

fn top(l: &DisplayList, name: &str) -> f32 {
    hit_of(l, name).unwrap_or_else(|| panic!("no control {name}: {:?}", names(l))).0.y
}

#[test]
fn the_switches_are_checkboxes_with_their_plain_label_in_a_row_above_the_buttons() {
    let (mut h, _d) = offering_all();
    let l = size(&mut h, 800, 480);
    let shown = switches_shown(&l);
    assert!(shown.len() >= 4, "the screen shows its switches: {:?}", names(&l));
    assert!(!names(&l).iter().any(|n| n.ends_with(": on") || n.ends_with(": off") || n.ends_with(": shown") || n.ends_with(": hidden")), "no switch says on or off in words: {:?}", names(&l));
    let new_chat = top(&l, "New chat");
    for name in &shown {
        assert!(top(&l, name) < new_chat - 0.5, "{name} is above the action buttons");
    }
    // the chips that stay chips and the buttons that stay buttons
    assert!(has(&mut h, "Tools: all"), "Tools is a chip with more than two values: {:?}", names(&l));
    for button in ["New chat", "Earlier", "File"] {
        assert!(has(&mut h, button), "{button} stays a button");
    }
}

#[test]
fn a_checkbox_shows_the_switch_state_and_a_tap_changes_it() {
    let (mut h, d) = offering_all();
    assert!(checked_is(&mut h, "Read aloud", false), "read aloud starts off");
    tap(&mut h, "Read aloud");
    assert!(checked_is(&mut h, "Read aloud", true), "checked after the tap");
    assert!(d.switches_on().contains(&SWITCH_READ_ALOUD.to_string()), "the same switch as before");
    tap(&mut h, "Read aloud");
    assert!(checked_is(&mut h, "Read aloud", false), "unchecked again");
}

#[test]
fn each_checkbox_is_one_target_named_by_its_label_and_a_finger_high_on_a_phone() {
    let (mut h, _d) = offering_all();
    h.resize(360.0, 740.0);
    h.touch = true; // a finger: the minimum target is the touch one
    let l = h.record();
    let shown = switches_shown(&l);
    assert!(!shown.is_empty(), "{:?}", names(&l));
    for name in shown {
        let (r, hit) = hit_of(&l, &name).expect("drawn");
        assert_eq!(hit.role, Role::Button, "{name}");
        assert!(r.h + 0.5 >= 43.5 && r.x >= -0.5 && r.right() <= 360.5 && r.bottom() <= 740.5, "{name} is {r:?}");
    }
}
