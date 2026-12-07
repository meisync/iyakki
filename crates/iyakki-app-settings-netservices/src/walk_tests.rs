//! Tab and F6 visit every control of the pages of this area in the order they are drawn, and Esc closes an open card menu before it leaves the page
//! (F-SDK-9909 follow-up, 2026-12-07).

use crate::domains::DomainsPanel;
use crate::ports::*;
use crate::remote::{RemotePanel, Section, KEYWORDS};
use crate::sshtunnels::SshTunnelsPanel;
use crate::vpn::VpnPanel;
use iyakki_settings_panel::cardcheck::{assert_esc_closes_menu_first, assert_walk_in_draw_order};
use std::rc::Rc;

fn domains() -> DomainsPanel {
    let m = MemDomains::new();
    m.put(MemDomains::store());
    DomainsPanel::new(Box::new(m))
}

fn tunnels() -> SshTunnelsPanel {
    let m = MemTunnels::new();
    m.put(MemTunnels::wiki());
    SshTunnelsPanel::new(Box::new(m))
}

fn vpn() -> VpnPanel {
    let m = MemVpn::new();
    m.put(MemVpn::office());
    VpnPanel::new(Box::new(m))
}

fn remote() -> RemotePanel {
    RemotePanel::new(Rc::new(MemRemote::new()), "remote", "Remote access", KEYWORDS, &[Section::Web, Section::Sftp, Section::Machines, Section::Connect, Section::Modes])
}

#[test]
fn tab_and_f6_walk_every_page_of_the_netservices_area_in_the_order_it_is_drawn() {
    assert_walk_in_draw_order(domains(), "Domains");
    assert_walk_in_draw_order(tunnels(), "SSH tunnels");
    assert_walk_in_draw_order(vpn(), "VPN");
    assert_walk_in_draw_order(remote(), "Remote access");
}

#[test]
fn esc_closes_an_open_card_menu_first_on_domains_ssh_tunnels_and_vpn() {
    assert_esc_closes_menu_first(domains(), "More (store.local)", "Domains");
    assert_esc_closes_menu_first(tunnels(), "More (Intranet wiki)", "SSH tunnels");
    assert_esc_closes_menu_first(vpn(), "More (Office)", "VPN");
}
