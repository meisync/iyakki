//! Settings, Domains in the card pattern (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md, UX-SETTINGS-AUDIT-2026-12-03.md): one sentence at the top, one
//! card per route with its state in words, one main button and a menu for the rest, the listener as a group of rows with the switch on its heading, the
//! certificates as rows, no wall of text and no row of nine buttons; every control acts on ITS card; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::cards::{control_name, menu_name};
use crate::domains::DomainsPanel;
use crate::ports::*;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<DomainsPanel>>;

fn two() -> (MemDomains, H) {
    let m = MemDomains::new();
    m.put(MemDomains::store());
    let mut r = MemDomains::store();
    r.host = "wiki.local".into();
    m.put(r);
    let h = host(DomainsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn one_sentence_one_card_per_route_and_no_row_of_nine_buttons() {
    let (_m, mut h) = two();
    let l = h.record();
    assert!(has_text(&l, "Give a service a name, like store.local."), "{:?}", l.texts());
    for gone in ["Add a name: pick a service", "letting the network use it is a separate step", "Listener on / off", "Trial certificate", "Import certificate"] {
        assert!(!names(&l).iter().any(|n| n == gone) && !has_text(&l, gone), "{gone} is not on the page any more");
    }
    let n = names(&l);
    for want in [control_name("Edit", "store.local"), menu_name("store.local"), control_name("Edit", "wiki.local"), menu_name("wiki.local")] {
        assert!(n.contains(&want), "{want}: {n:?}");
    }
    assert!(!n.iter().any(|x| x == "Edit" || x == "Delete"), "the buttons carry their card's name: {n:?}");
    assert!(n.iter().any(|x| x == "Domain listener switch") && n.iter().any(|x| x == "Ports") && n.iter().any(|x| x == "Firewall"), "{n:?}");
}

#[test]
fn a_control_acts_on_its_own_card_and_the_menu_holds_trial_certificate_and_remove() {
    let (m, mut h) = two();
    tap(&mut h, &control_name("Edit", "wiki.local"));
    assert!(h.app.p.form_open());
    assert_eq!(h.app.p.form().unwrap().value(0), "wiki.local", "the second card's Edit edits the second route");
    press(&mut h, UiKey::Esc);
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Remove (")), "the menu is closed");
    tap(&mut h, &menu_name("wiki.local"));
    tap(&mut h, &control_name("Remove", "wiki.local"));
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Remove the route wiki.local/?"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.routes().len(), 1);
    tap(&mut h, &menu_name("store.local"));
    tap(&mut h, &control_name("Trial certificate", "store.local"));
    assert!(m.certs().unwrap().iter().any(|c| c.name == "trial-store.local"));
}

#[test]
fn the_switch_on_the_listener_heading_turns_it_on_and_the_details_open_with_right_and_left() {
    let (m, mut h) = two();
    tap(&mut h, "Domain listener switch");
    assert!(m.listener_now().running);
    let l = h.record();
    assert!(action_of(&l, "Domain listener switch").is_some());
    assert!(!has_text(&l, "Who may reach it"));
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "Who may reach it"));
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "Who may reach it"));
    // a row of the group opens its form
    tap(&mut h, "Ports");
    assert!(h.app.p.form_open());
}

#[test]
fn the_cards_fit_at_360_wide_and_at_three_times_the_text() {
    let make = || {
        let m = MemDomains::new();
        m.put(MemDomains::store());
        let mut r = MemDomains::store();
        r.host = "a-fairly-long-name-for-a-phone.example.org".into();
        m.put(r);
        DomainsPanel::new(Box::new(m))
    };
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            tap(&mut h, &menu_name("store.local"));
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let iyakki_ui_sdk::list::Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
    touchable(&make);
}
