//! F-SDK-8400: the shell's FLOWS and DASH tiles give their app an assistant port (the core's), so the Assistant button, the offer to fix a failed run and the
//! explain-a-number page are in the real shell. To remove: delete this file and its `mod` line in `sdk_apps.rs`.

use crate::apps::sdk_apps::{DashSdkTile, FlowsSdkTile};
use crate::apps::tests::cx_with_admin_store;
use crate::apps::App;
use crate::gfx::Gfx;
use crate::ui::R;

fn draw(t: &mut dyn App, tag: &str) {
    let cx = cx_with_admin_store(tag);
    let mut g = Gfx::new(1280, 720);
    t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
}

#[test]
fn the_flows_tile_gives_its_app_the_assistant_once_it_has_the_core() {
    let mut t = FlowsSdkTile::new();
    assert!(!t.app().has_assistant(), "before the core the empty app has none");
    draw(&mut t, "flows-assist");
    assert!(t.app().has_assistant());
}

#[test]
fn the_dash_tile_gives_its_app_the_assistant_once_it_has_the_core() {
    let mut t = DashSdkTile::new();
    assert!(!t.app().has_assistant());
    draw(&mut t, "dash-assist");
    assert!(t.app().has_assistant());
}
