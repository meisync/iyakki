//! The Outgoing view of the Firewall panel (F-SDK-402): the outgoing, forwarding and port-forward rule lists and their forms, a rule that ends by
//! itself, and copy and import of the rules as text.

use super::firewall::*;
use super::ports::*;
use super::tests::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::firewall::FwStatus;

type H = iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>;

fn fixture() -> (MemFirewallSettings, H) {
    let mem = MemFirewallSettings::default();
    let mut h = host(FirewallPanel::new(Box::new(mem.clone())), 1280, 720);
    h.record();
    (mem, h)
}

fn audits(mem: &MemFirewallSettings, action: &str) -> Vec<String> {
    mem.audit_lines().into_iter().filter(|a| a.0 == action).map(|a| a.1).collect()
}

fn msg(h: &H) -> String {
    h.app.0.message().map(|m| m.0.to_string()).unwrap_or_default()
}

fn outgoing_view() -> (MemFirewallSettings, H) {
    let (mem, mut h) = fixture();
    h.app.0.show_tab(4);
    h.record();
    (mem, h)
}

fn rules_view() -> (MemFirewallSettings, H) {
    let (mem, mut h) = fixture();
    h.app.0.show_tab(2);
    h.record();
    (mem, h)
}

fn out_rule(id: u32, allow: bool, dest: &str) -> OutRuleLine {
    OutRuleLine { id, enabled: true, allow, dest: dest.into(), proto: Proto::Tcp, ports: "443".into(), iface: String::new(), note: "web".into() }
}

fn with_outgoing(mem: &MemFirewallSettings) {
    let mut c = FwConfig::default();
    c.outgoing.enabled = true;
    c.outgoing.lists.rules.push(out_rule(1, true, "10.0.0.0/8"));
    c.outgoing.lists.forwards.push(ForwardLine { id: 1, enabled: true, from_iface: "eth0".into(), to_iface: "wlan0".into(), dest: String::new(), proto: Proto::Both, ports: String::new(), note: String::new() });
    c.outgoing.lists.port_forwards.push(PortForwardLine { id: 1, enabled: true, iface: "eth0".into(), proto: Proto::Tcp, port: 8080, to: "192.168.1.20".into(), to_port: 80, note: String::new() });
    c.outgoing.recount();
    mem.set_config(c);
}

#[test]
fn the_outgoing_view_lists_the_three_kinds_of_rule_in_order_with_their_words() {
    let (mem, mut h) = outgoing_view();
    assert!(has_text(&h.record(), "No outgoing, forwarding or port-forward rules yet"));
    with_outgoing(&mem);
    let l = h.record();
    assert!(has_text(&l, "Allow 10.0.0.0/8") && has_text(&l, "TCP ports 443"), "{:?}", l.texts());
    assert!(has_text(&l, "Forward eth0 to wlan0: any destination"));
    assert!(has_text(&l, "Port forward 8080 to 192.168.1.20:80") && has_text(&l, "arriving on eth0"));
    assert!(has_text(&l, "Outgoing rules: on") && has_text(&l, "1 outgoing, 1 forwarding, 1 port forward"));
}

#[test]
fn an_outgoing_rule_is_made_in_a_form_waits_for_apply_and_then_for_keep() {
    let (mem, mut h) = outgoing_view();
    key(&mut h, 'a');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Outgoing rule"));
    press(&mut h, UiKey::Tab);
    typ(&mut h, "10.0.0.0/8");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    typ(&mut h, "443");
    tap(&mut h, "Save");
    assert!(!h.app.0.has_dialog(), "{}", msg(&h));
    assert!(msg(&h).starts_with("Saved the outgoing rule (not applied yet: y)"), "{}", msg(&h));
    assert_eq!(audits(&mem, "firewall.outgoing.add"), vec!["allow 10.0.0.0/8 TCP and UDP"]);
    assert!(mem.current().outgoing.lists.rules.is_empty(), "nothing is in force before Apply");
    assert!(has_text(&h.record(), "Allow 10.0.0.0/8"), "the draft is shown");
    key(&mut h, 'y');
    let r = mem.current().outgoing.lists.rules;
    assert_eq!((r.len(), r[0].ports.as_str(), r[0].allow), (1, "443", true));
    assert_eq!(mem.current().outgoing.rules, 1, "the count follows the list");
    assert_eq!(mem.status(), FwStatus::Pending { secs_left: 60 }, "a change of the outgoing part is a tightening one");
    key(&mut h, 'k');
    assert_eq!(mem.status(), FwStatus::On);
}

fn fill_port_forward(h: &mut H, to: &str) {
    key(h, 'p');
    typ(h, "eth0");
    for _ in 0..2 {
        press(h, UiKey::Tab);
    }
    typ(h, "8080");
    press(h, UiKey::Tab);
    typ(h, to);
    press(h, UiKey::Tab);
    typ(h, "80");
    tap(h, "Save");
}

#[test]
fn a_forwarding_rule_and_a_port_forward_are_checked_before_they_are_kept_as_a_draft() {
    let (mem, mut h) = outgoing_view();
    // the same interface on both sides forwards nothing
    key(&mut h, 'f');
    typ(&mut h, "eth0");
    press(&mut h, UiKey::Tab);
    typ(&mut h, "eth0");
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "same interface"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    // a port forward goes only to a local address
    fill_port_forward(&mut h, "8.8.8.8");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "only forwarded to a computer on a local"), "{:?}", h.record().texts());
    assert!(!h.app.0.has_draft());
    press(&mut h, UiKey::Esc);
    // a good one is kept as a draft
    fill_port_forward(&mut h, "192.168.1.20");
    assert!(!h.app.0.has_dialog(), "{}", msg(&h));
    assert_eq!(audits(&mem, "firewall.outgoing.add"), vec!["8080 to 192.168.1.20:80"]);
    assert!(h.app.0.has_draft() && has_text(&h.record(), "Port forward 8080 to 192.168.1.20:80"));
}

#[test]
fn a_row_is_edited_switched_off_and_deleted_each_with_its_audit_line() {
    let (mem, mut h) = outgoing_view();
    with_outgoing(&mem);
    h.record();
    key(&mut h, 'x');
    assert_eq!(audits(&mem, "firewall.outgoing.toggle"), vec!["outgoing rule 1 off"]);
    assert!(msg(&h).contains("switched off"), "{}", msg(&h));
    key(&mut h, 'e');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Edit outgoing rule"));
    tap(&mut h, "Save");
    assert_eq!(audits(&mem, "firewall.outgoing.edit").len(), 1);
    assert!(!h.app.0.has_dialog(), "{}", msg(&h));
    key(&mut h, 'd');
    assert!(h.app.0.has_dialog() && audits(&mem, "firewall.outgoing.delete").is_empty(), "KI-3999: Delete asks first");
    tap(&mut h, "Yes, remove");
    assert_eq!(audits(&mem, "firewall.outgoing.delete"), vec!["outgoing rule 1"]);
    key(&mut h, 'y');
    assert!(mem.current().outgoing.lists.rules.is_empty(), "the rule is gone");
    assert_eq!(mem.current().outgoing.forwards, 1, "the other kinds are untouched");
}

#[test]
fn someone_who_is_not_an_administrator_changes_no_outgoing_row() {
    let (mem, mut h) = outgoing_view();
    mem.set_admin(false);
    for k in ['a', 'f', 'p', 'g'] {
        key(&mut h, k);
        assert!(!h.app.0.has_dialog(), "{k}");
    }
    assert!(msg(&h).contains("Only administrators"));
    assert!(audits(&mem, "settings.denied").len() >= 4);
}

#[test]
fn a_rule_can_end_by_itself_and_the_list_says_when() {
    let (mem, mut h) = rules_view();
    key(&mut h, 'a');
    press(&mut h, UiKey::Tab);
    typ(&mut h, "nas.local");
    for _ in 0..5 {
        press(&mut h, UiKey::Tab);
    }
    press(&mut h, UiKey::Right);
    tap(&mut h, "Save");
    assert!(!h.app.0.has_dialog(), "{}", msg(&h));
    key(&mut h, 'y');
    let r = mem.current().rules;
    assert_eq!(r[0].expires, 1_000_000 + 3600, "one hour from the port's clock");
    assert!(has_text(&h.record(), "ends in 1 h 0 min"), "{:?}", h.record().texts());
    assert_eq!(expiry_text(0, 5), "no end");
    assert_eq!(expiry_text(5, 10), "ended");
    assert_eq!(expiry_text(10 + 90_000, 10), "ends in 1 d 1 h");
    assert_eq!(expiry_text(10 + 600, 10), "ends in 10 min");
}

#[test]
fn the_rules_are_copied_as_text_and_read_back_as_a_draft_that_waits_for_apply() {
    let (mem, mut h) = rules_view();
    let mut c = FwConfig::default();
    let mut r = FwRule::new(RuleKind::Host, "nas.local");
    r.ports = "22".into();
    c.add(r);
    mem.set_config(c);
    h.record();
    key(&mut h, 'c');
    let text = mem.clipped().expect("the rules are on the clipboard");
    assert!(text.contains("nas.local") && audits(&mem, "firewall.export").len() == 1);
    // another state, then import
    mem.set_config(FwConfig::default());
    key(&mut h, 'i');
    assert!(h.app.0.has_draft() && mem.current().rules.is_empty(), "nothing is in force before Apply");
    assert_eq!(audits(&mem, "firewall.import"), vec!["1 rules"]);
    key(&mut h, 'y');
    assert_eq!(mem.current().rules[0].value, "nas.local");
    // text that is not an export is refused in words
    mem.set_clip("hello");
    key(&mut h, 'i');
    assert!(msg(&h).contains("not an export"), "{}", msg(&h));
}

#[test]
fn the_outgoing_view_draws_inside_the_pane_with_every_control_named() {
    for (w, hgt) in [(360u32, 740u32), (800, 480), (1280, 720), (1024, 600)] {
        let mem = MemFirewallSettings::default();
        with_outgoing(&mem);
        let mut h = host(FirewallPanel::new(Box::new(mem.clone())), w, hgt);
        h.app.0.show_tab(4);
        let l = h.record();
        assert!(has_hit(&l, "Add outgoing rule\u{2026}") && l.a11y().iter().any(|a| a.name.starts_with("More (")), "{w}x{hgt}");
    }
}

#[test]
fn the_panel_says_what_it_is_and_the_port_checks_a_blocking_default_without_an_allow_rule() {
    let p = FirewallPanel::new(Box::new(MemFirewallSettings::default()));
    assert_eq!(p.id(), "firewall");
    let mut o = FwOutgoing { enabled: true, block_by_default: true, ..FwOutgoing::default() };
    assert!(check_outgoing_lists(&o).unwrap_err().contains("at least one allow rule"));
    o.lists.rules.push(out_rule(1, true, ""));
    o.recount();
    assert!(check_outgoing_lists(&o).is_ok());
}

/// KI-3999 (D-FABLE-02): Delete in the Outgoing view opens the confirm card naming the row; Cancel changes nothing; each of the three kinds asks.
#[test]
fn deleting_an_outgoing_row_asks_names_the_row_and_cancel_changes_nothing() {
    let (mem, mut h) = outgoing_view();
    with_outgoing(&mem);
    h.record();
    key(&mut h, 'd');
    assert!(h.app.0.has_dialog(), "a card, not a removal");
    let l = h.record();
    assert!(has_hit(&l, "Yes, remove") && has_hit(&l, "Cancel") && has_text(&l, "not applied yet"), "{:?}", hits(&l).iter().map(|x| x.1.name.clone()).collect::<Vec<_>>());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.0.has_dialog() && !h.app.0.has_draft(), "Cancel leaves no draft");
    assert!(audits(&mem, "firewall.outgoing.delete").is_empty() && mem.current().outgoing.lists.rules.len() == 1);
    // the other kinds ask as well
    for (i, what) in [(1usize, "forwarding rule"), (2, "port forward")] {
        let (mem, mut h) = outgoing_view();
        with_outgoing(&mem);
        h.record();
        for _ in 0..i {
            press(&mut h, UiKey::Down);
        }
        key(&mut h, 'd');
        assert!(h.app.0.has_dialog(), "{what}: Delete asks");
        assert!(audits(&mem, "firewall.outgoing.delete").is_empty());
    }
}
