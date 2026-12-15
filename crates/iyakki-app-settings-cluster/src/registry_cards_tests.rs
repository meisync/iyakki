//! Settings, Cluster registry as cards (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): one card per cluster with its kind and state in words, Make
//! active as the main button, Autostart as the switch of a local one and the rest in the menu, each control acting on ITS cluster; the three adders at the
//! top; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::ports::*;
use crate::registry::RegistryPanel;
use iyakki_settings_panel::cards::{control_name, menu_name};
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::list::Op;

type H = iyakki_ui_sdk::host::Host<PanelApp<RegistryPanel>>;

fn page() -> (MemRegistry, H) {
    let m = MemRegistry::new();
    let h = host(RegistryPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn a_cluster_is_a_card_with_make_active_as_its_main_button_and_no_bar_of_thirteen_buttons() {
    let (_m, mut h) = page();
    let l = h.record();
    let n = names(&l);
    for gone in ["Make active", "Autostart", "Rename", "Start or stop", "Test connection", "Visible to users", "Details", "Remove", "Remove and delete data"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose button any more: {n:?}");
    }
    for want in ["Add remote cluster", "Add local cluster", &control_name("Make active", "Lab k3s"), &menu_name("Lab k3s"), &menu_name("Prod")] {
        assert!(n.iter().any(|x| x == want), "{want}: {n:?}");
    }
    assert!(!n.contains(&control_name("Make active", "This machine")), "the active cluster has no Make active");
    assert!(has_text(&l, "active") && has_text(&l, "this machine \u{b7} running") && has_text(&l, "remote \u{b7} unreachable: connection refused"), "{:?}", l.texts());
}

#[test]
fn a_control_acts_on_its_own_cluster_whichever_card_has_the_focus() {
    let (m, mut h) = page();
    assert_eq!(h.app.p.selected(), 0);
    tap(&mut h, &control_name("Make active", "Lab k3s"));
    assert_eq!(m.active(), "lab");
    tap(&mut h, &menu_name("Prod"));
    tap(&mut h, &control_name("Remove", "Prod"));
    assert!(h.app.p.asking(), "removing asks first");
    press(&mut h, UiKey::Esc);
}

#[test]
fn the_registry_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(RegistryPanel::new(Box::new(MemRegistry::new())), size, scale);
            tap(&mut h, &menu_name("Lab k3s"));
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
