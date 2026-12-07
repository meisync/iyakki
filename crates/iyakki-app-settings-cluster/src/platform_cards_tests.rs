//! Settings, Platform as cards (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): a card per service and per instance with its state in words, Start or stop
//! as the main button of an instance and the rest in its menu, each control on its own card; no bar of five buttons acting on a chosen line; three sizes
//! and text 1x and 3x.

use super::kit_tests::*;
use crate::platform::PlatformPanel;
use crate::ports::*;
use iyakki_settings_panel::cards::{control_name, menu_name};
use iyakki_ui_sdk::list::Op;

fn page() -> (MemPlatform, iyakki_ui_sdk::host::Host<PanelApp<PlatformPanel>>) {
    let m = MemPlatform::new();
    let h = host(PlatformPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn a_service_and_an_instance_are_cards_and_the_bar_of_buttons_is_gone() {
    let (_m, mut h) = page();
    let l = h.record();
    let n = names(&l);
    for gone in ["Start or stop", "Back up", "Open page", "Details"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose button any more: {n:?}");
    }
    for want in ["Read again".to_string(), control_name("Start or stop", "gitea-main on Lab k3s"), menu_name("gitea-main on Lab k3s"), menu_name("Gitea")] {
        assert!(n.contains(&want), "{want}: {n:?}");
    }
    assert!(has_text(&l, "running") && has_text(&l, "not installed"), "{:?}", l.texts());
}

#[test]
fn the_platform_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(PlatformPanel::new(Box::new(MemPlatform::new())), size, scale);
            tap(&mut h, &menu_name("Gitea"));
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
