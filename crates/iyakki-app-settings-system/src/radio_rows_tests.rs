//! Settings, Radio as one group of setting rows (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md, "plain settings"): a sentence, a bold heading, one
//! rounded group, one control per row at the right (the reconnect tries as a value, the next-station choice as a switch), no More / Fewer buttons and no
//! line of key letters; the old keys still work; three sizes and text 1x and 3x with nothing running off the side.

use super::kit_tests::*;
use crate::ports::*;
use crate::radio::RadioPanel;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::Op;

fn rd(admin: bool) -> (MemRadio, H<RadioPanel>) {
    let m = MemRadio::new(admin);
    let h = host(RadioPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn value_of(h: &mut H<RadioPanel>, name: &str) -> Option<(Role, String)> {
    h.record().ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name).then(|| (x.role, x.value.clone())) } else { None })
}

#[test]
fn the_page_is_a_sentence_and_one_group_of_rows_with_one_control_each() {
    let (_m, mut h) = rd(true);
    let l = h.record();
    assert!(has_text(&l, "How the radio reconnects a live station."), "{:?}", l.texts());
    assert_eq!(value_of(&mut h, "Reconnect tries"), Some((Role::Button, "2 times".to_string())));
    assert_eq!(value_of(&mut h, "Go on to the next station"), Some((Role::Switch, "on".to_string())));
    let n = names(&h.record());
    assert!(!n.iter().any(|x| x == "More" || x == "Fewer"), "no pair of stepper buttons: {n:?}");
    assert!(!has_text(&h.record(), "Keys: r next number of tries"), "no line of key letters");
    assert!(!has_text(&h.record(), "It says \"Reconnecting 1 of 2\" while it does."), "the long sentence is one grey line now");
}

#[test]
fn touching_a_row_changes_it_saves_and_audits_and_the_old_keys_still_work() {
    let (m, mut h) = rd(true);
    tap(&mut h, "Reconnect tries");
    assert_eq!(m.now().retries, 3);
    assert!(m.audited().iter().any(|(a, d)| a == "settings.radio" && d == "retries=3"));
    assert_eq!(value_of(&mut h, "Reconnect tries").unwrap().1, "3 times");
    tap(&mut h, "Go on to the next station");
    assert!(!m.now().auto_switch);
    assert_eq!(value_of(&mut h, "Go on to the next station").unwrap().1, "off");
    key(&mut h, '+');
    assert_eq!(m.now().retries, 4);
    key(&mut h, 'a');
    assert!(m.now().auto_switch);
}

#[test]
fn a_user_sees_the_rows_and_is_told_in_words_that_only_administrators_change_them() {
    let (m, mut h) = rd(false);
    tap(&mut h, "Reconnect tries");
    assert!(has_text(&h.record(), "Only administrators change these.") && m.now().retries == 2);
}

#[test]
fn the_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(RadioPanel::new(Box::new(MemRadio::new(true))), size, scale);
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}
