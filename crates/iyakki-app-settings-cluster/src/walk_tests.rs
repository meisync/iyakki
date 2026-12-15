//! Tab and F6 visit every control of the pages of this area in the order they are drawn, and Esc closes an open card menu before it leaves the page
//! (F-SDK-9909 follow-up, 2026-12-07).

use crate::devcluster::DevClusterPanel;
use crate::fleet::FleetPanel;
use crate::platform::PlatformPanel;
use crate::ports::*;
use crate::registry::RegistryPanel;
use iyakki_settings_panel::cardcheck::{assert_esc_closes_menu_first, assert_walk_in_draw_order};

fn fleet() -> FleetPanel {
    let m = MemFleet::new();
    m.set_view(MemFleet::workshop());
    FleetPanel::new(Box::new(m))
}

fn dev() -> DevClusterPanel {
    let m = MemDevCluster::new();
    m.put(MemDevCluster::local());
    m.put(MemDevCluster::remote());
    DevClusterPanel::new(Box::new(m))
}

#[test]
fn tab_and_f6_walk_every_page_of_the_cluster_area_in_the_order_it_is_drawn() {
    assert_walk_in_draw_order(fleet(), "Fleet");
    assert_walk_in_draw_order(dev(), "Developer cluster");
    assert_walk_in_draw_order(RegistryPanel::new(Box::new(MemRegistry::new())), "Cluster registry");
    assert_walk_in_draw_order(PlatformPanel::new(Box::new(MemPlatform::new())), "Platform");
}

#[test]
fn esc_closes_an_open_card_menu_first_on_every_card_page_of_the_cluster_area() {
    assert_esc_closes_menu_first(fleet(), "More (laptop)", "Fleet");
    assert_esc_closes_menu_first(dev(), "More (k3s)", "Developer cluster");
    assert_esc_closes_menu_first(RegistryPanel::new(Box::new(MemRegistry::new())), "More (Lab k3s)", "Cluster registry");
    assert_esc_closes_menu_first(PlatformPanel::new(Box::new(MemPlatform::new())), "More (Gitea)", "Platform");
}
