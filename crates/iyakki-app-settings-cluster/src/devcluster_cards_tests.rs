//! Settings, Clusters (dev cluster) as cards (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): a card per cluster with its chips as badges and its address
//! in words, Test as the main button and the rest (My default, Workspace default, Hide or show, Disconnect, Remove vault profile) in its menu, each on its own
//! cluster; the workspace and the registry as rows instead of a paragraph; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::devcluster::DevClusterPanel;
use crate::ports::*;
use iyakki_settings_panel::cards::{control_name, menu_name};
use iyakki_ui_sdk::list::Op;

fn clusters() -> (MemDevCluster, iyakki_ui_sdk::host::Host<PanelApp<DevClusterPanel>>) {
    let m = MemDevCluster::new();
    m.put(MemDevCluster::local());
    m.put(MemDevCluster::remote());
    let h = host(DevClusterPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn a_cluster_is_a_card_with_test_as_its_main_button_and_the_rest_in_its_menu() {
    let (_m, mut h) = clusters();
    let l = h.record();
    let n = names(&l);
    for gone in ["Test", "My default", "Workspace default", "Next workspace", "Hide / Show", "Disconnect", "Remove vault profile"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose button any more: {n:?}");
    }
    for want in ["Add vault profile", "Look again", &control_name("Test", "k3s"), &menu_name("k3s"), &control_name("Test", "staging"), &menu_name("staging")] {
        assert!(n.iter().any(|x| x == want), "{want}: {n:?}");
    }
    assert!(n.iter().any(|x| x == "Workspace" || x.starts_with("Workspace:")) && n.iter().any(|x| x == "Registry" || x.starts_with("Registry:")), "{n:?}");
    assert!(has_text(&l, "reachable") && has_text(&l, "production-looking"));
}

#[test]
fn a_control_acts_on_its_own_cluster_whichever_card_has_the_focus() {
    let (_m, mut h) = clusters();
    assert_eq!(h.app.p.selected(), 0);
    tap(&mut h, &menu_name("staging"));
    tap(&mut h, &control_name("My default", "staging"));
    assert_eq!(h.app.p.selected(), 1, "the focus moved to the card the control belongs to");
}

#[test]
fn the_cluster_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let m = MemDevCluster::new();
            m.put(MemDevCluster::local());
            m.put(MemDevCluster::remote());
            let mut h = scaled(DevClusterPanel::new(Box::new(m)), size, scale);
            tap(&mut h, &menu_name("k3s"));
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
