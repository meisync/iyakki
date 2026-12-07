//! Tab and F6 visit every control of the pages of this area in the order they are drawn, and Esc closes an open card menu before it leaves the page
//! (F-SDK-9909 follow-up, 2026-12-07).

use crate::bluetooth::BluetoothPanel;
use crate::link::LinkPanel;
use crate::network::NetworkPanel;
use crate::ports::*;
use crate::share::SharePanel;
use crate::shareports::MemShare;
use iyakki_settings_devices::FakeBluetooth;
use iyakki_settings_panel::cardcheck::{assert_esc_closes_menu_first, assert_walk_in_draw_order};
use std::sync::Arc;

fn network() -> NetworkPanel {
    let m = MemNetwork::new();
    m.join_in_use("HomeNet");
    m.put_saved("CafeOpen");
    NetworkPanel::new(Box::new(m))
}

#[test]
fn tab_and_f6_walk_every_page_of_the_network_area_in_the_order_it_is_drawn() {
    assert_walk_in_draw_order(network(), "Network");
    assert_walk_in_draw_order(LinkPanel::new(Box::new(MemLink::new())), "Link");
    assert_walk_in_draw_order(SharePanel::new(Box::new(MemShare::new())), "Share internet");
    assert_walk_in_draw_order(BluetoothPanel::new(Arc::new(FakeBluetooth::working())), "Bluetooth");
}

#[test]
fn esc_closes_an_open_card_menu_first_on_network_and_bluetooth() {
    assert_esc_closes_menu_first(network(), "More (Wi-Fi wlan0)", "Network adapter card");
    assert_esc_closes_menu_first(network(), "More (Saved: CafeOpen)", "Network saved card");
    assert_esc_closes_menu_first(BluetoothPanel::new(Arc::new(FakeBluetooth::working())), "More (K380)", "Bluetooth device card");
}
