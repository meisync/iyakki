//! The firewall's default posture, measured (security review 2026-12-04, KI-3964): the chain's policy is DROP, and the ONLY inbound ports
//! that a fresh install lets through come from the PRESET "Remote desktop / web mode" (TCP 8443, the local networks; everybody on a cloud
//! machine). A preset is not an entry of the rule list, so the Firewall page's list says "no rule" while 8443 answers: the QEMU NAT address
//! 10.0.2.2 is a private (10/8) source like any LAN address, and it is let in by the preset. These tests pin that down.

use super::model::{Config, Preset, Resolved};
use super::ruleset::{build, eval, Ctx, Packet, DEV_PORT, REMOTE_PORT};
use std::net::IpAddr;

fn open(cfg: &Config, ctx: &Ctx, src: &str, port: u16) -> bool {
    let b = build(cfg, &Resolved::default(), ctx).unwrap();
    eval(&b.ruleset, &Packet::new_tcp("eth0", src.parse::<IpAddr>().unwrap(), port))
}

#[test]
fn a_fresh_install_has_no_rule_in_the_list_and_still_lets_the_web_port_in_through_a_preset() {
    let cfg = Config::default();
    assert!(cfg.rules.is_empty(), "the rule list is empty");
    assert_eq!(cfg.presets, vec![Preset::RemoteDesktop], "one preset is on by default");
    let ctx = Ctx::default();
    for src in ["10.0.2.2", "10.1.2.3", "172.16.0.9", "192.168.1.9", "169.254.7.7"] {
        assert!(open(&cfg, &ctx, src, REMOTE_PORT), "{src} reaches the web port through the preset");
    }
}

#[test]
fn everything_else_is_dropped_the_default_policy_is_deny() {
    let cfg = Config::default();
    let ctx = Ctx::default();
    for port in [21u16, 22, 23, 25, 53, 80, 139, 443, 445, 631, 1883, 3306, 5000, 5432, 5900, 6379, 6443, DEV_PORT, 8080, 9500, 10250, 11434, 30301] {
        assert!(!open(&cfg, &ctx, "192.168.1.9", port), "port {port} is dropped from the local network on a fresh install");
        assert!(!open(&cfg, &ctx, "203.0.113.9", port), "port {port} is dropped from a public address");
    }
    assert!(!open(&cfg, &ctx, "203.0.113.9", REMOTE_PORT), "the web port is closed to a public address on a desktop");
    assert!(!open(&cfg, &ctx, "8.8.8.8", REMOTE_PORT));
}

#[test]
fn a_cloud_machine_lets_everybody_reach_the_web_port_and_nothing_else() {
    let cfg = Config::default();
    let ctx = Ctx { cloud: true, ..Ctx::default() };
    assert!(open(&cfg, &ctx, "203.0.113.9", REMOTE_PORT), "a cloud machine serves its sign-in page to anyone (documented: the preset's 'anywhere on a cloud machine')");
    assert!(!open(&cfg, &ctx, "203.0.113.9", 22) && !open(&cfg, &ctx, "203.0.113.9", DEV_PORT));
}

#[test]
fn without_the_preset_the_web_port_is_closed_as_well() {
    let mut cfg = Config::default();
    cfg.presets.clear();
    assert!(!open(&cfg, &Ctx::default(), "10.0.2.2", REMOTE_PORT));
}
