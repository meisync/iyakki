//! Settings, Fleet in the card pattern (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): one sentence, three page buttons, the settings of this computer
//! as one group of rows (work from others, channel, relay), one card per member, request, offer and work item with its own main button (Approve, Join,
//! Accept), the rest in its menu, a switch for trusted; every control acts on ITS card; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::cards::{control_name, menu_name, switch_name};
use crate::fleet::FleetPanel;
use crate::ports::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::list::Op;

type H = iyakki_ui_sdk::host::Host<PanelApp<FleetPanel>>;

fn fleet() -> (MemFleet, H) {
    let m = MemFleet::new();
    m.set_view(MemFleet::workshop());
    let h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn confirm(h: &mut H, danger: bool) {
    assert!(h.app.p.asking(), "no card is open");
    if danger {
        press(h, UiKey::Right);
    }
    press(h, UiKey::Enter);
}

#[test]
fn one_sentence_one_card_per_item_and_no_row_of_sixteen_buttons() {
    let (_m, mut h) = fleet();
    let l = h.record();
    let n = names(&l);
    assert!(has_text(&l, "Pair IYAKKI computers into a fleet"), "{:?}", l.texts());
    for gone in ["Yes / accept", "No / refuse", "Trust", "Administrator", "Accept work", "TLS", "Address", "Integrate", "Finalize", "Leave", "Remove"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose button any more: {n:?}");
    }
    for want in ["Create fleet", "Join a fleet", "Look again", &control_name("Approve", "tablet asks to join workshop"), &control_name("Accept", "Work from laptop: Run the tests"), &control_name("Join", "Our request to 192.168.1.30:7671"), &menu_name("laptop")] {
        assert!(n.iter().any(|x| x == want), "{want}: {n:?}");
    }
    assert!(has_text(&l, "waiting") && has_text(&l, "asks"), "state in words");
}

#[test]
fn a_member_card_has_a_trusted_switch_and_the_rest_in_its_menu_and_acts_on_its_own_member() {
    let (m, mut h) = fleet();
    let l = h.record();
    let sw = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == switch_name("laptop")).then(|| (x.role, x.value.clone())) } else { None });
    assert_eq!(sw, Some((Role::Switch, "off".to_string())), "{:?}", names(&l));
    tap(&mut h, &switch_name("laptop"));
    assert!(h.app.p.question().unwrap().contains("Accept work from laptop without asking"));
    confirm(&mut h, false);
    tap(&mut h, &menu_name("laptop"));
    tap(&mut h, &control_name("Remove", "laptop"));
    assert!(h.app.p.question().unwrap().contains("Remove laptop?"));
    confirm(&mut h, true);
    assert_eq!(m.acts(), vec![FleetAct::Trust("f1".into(), "m2".into(), true), FleetAct::Remove("f1".into(), "m2".into())]);
}

#[test]
fn the_buttons_of_the_requests_act_on_their_own_card_even_when_another_has_the_focus() {
    let (m, mut h) = fleet();
    assert_eq!(h.app.p.selected(), 0);
    tap(&mut h, &control_name("Approve", "tablet asks to join workshop"));
    assert!(h.app.p.question().unwrap().contains("tablet asks to join workshop"));
    confirm(&mut h, false);
    tap(&mut h, &menu_name("Work from laptop: Run the tests"));
    tap(&mut h, &control_name("Decline", "Work from laptop: Run the tests"));
    confirm(&mut h, true);
    assert_eq!(m.acts(), vec![FleetAct::Approve("r1".into()), FleetAct::Decide("i1".into(), false)]);
}

#[test]
fn this_computer_is_one_group_of_rows_with_one_control_each() {
    let (m, mut h) = fleet();
    let l = h.record();
    assert!(has_text(&l, "fingerprint AB12 CD34; listening on port 7671.") && has_text(&l, "Join code 123456789"));
    tap(&mut h, "Work from other members");
    assert!(h.app.p.question().unwrap().contains("change to \"accept no work\""));
    confirm(&mut h, false);
    tap(&mut h, "Relay");
    assert!(h.app.p.question().unwrap().contains("Messages stay signed and sealed with the group key"));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Channel");
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Mode("never".into()), FleetAct::Tls(true)]);
}

#[test]
fn the_fleet_cards_fit_at_360_wide_and_at_three_times_the_text() {
    let make = || {
        let m = MemFleet::new();
        m.set_view(MemFleet::workshop());
        FleetPanel::new(Box::new(m))
    };
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            tap(&mut h, &menu_name("laptop"));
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
    touchable(&make);
}
