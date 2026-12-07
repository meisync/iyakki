//! Tab and F6 visit every control of the pages of this area in the order they are drawn, and Esc closes an open card menu before it leaves the page
//! (F-SDK-9909 follow-up, 2026-12-07).

use crate::firewall::FirewallPanel;
use crate::ports::*;
use crate::shares::SharesPanel;
use iyakki_settings_panel::cardcheck::{assert_esc_closes_menu_first, assert_walk_in_draw_order};

fn shares() -> SharesPanel {
    let mem = MemShares::default();
    let mut p = mem.clone();
    for n in ["photos", "site"] {
        let mut d = ShareDraft::new(&format!("/home/person/{n}"));
        d.name = n.into();
        p.create(&d).unwrap();
    }
    SharesPanel::new(Box::new(mem))
}

fn firewall() -> FirewallPanel {
    let mem = MemFirewallSettings::default();
    let mut c = FwConfig::default();
    c.set_preset(Preset::Ssh, true);
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    mem.set_config(c);
    FirewallPanel::new(Box::new(mem))
}

#[test]
fn tab_and_f6_walk_the_shared_folders_and_the_firewall_in_the_order_they_are_drawn() {
    assert_walk_in_draw_order(shares(), "Shared folders");
    assert_walk_in_draw_order(firewall(), "Firewall");
}

#[test]
fn esc_closes_an_open_card_menu_first_on_the_shared_folders_and_the_firewall() {
    assert_esc_closes_menu_first(shares(), "More (photos)", "Shared folders");
    assert_esc_closes_menu_first(firewall(), "More (nas.local)", "Firewall");
}
