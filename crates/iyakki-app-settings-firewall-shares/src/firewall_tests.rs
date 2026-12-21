//! The tests of the Firewall panel over the in-memory port: a change saves and writes its audit line, a person who is not an administrator is refused,
//! a busy or refusing engine is said in words, the Status view is the embedded FIREWALL app, and every size draws inside the pane.

use super::firewall::*;
use super::ports::*;
use super::tests::*;
use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::firewall::FwStatus;

fn fixture() -> (MemFirewallSettings, iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>) {
    let mem = MemFirewallSettings::default();
    let mut h = host(FirewallPanel::new(Box::new(mem.clone())), 1280, 720);
    h.record();
    (mem, h)
}

fn audits(mem: &MemFirewallSettings, action: &str) -> Vec<String> {
    mem.audit_lines().into_iter().filter(|a| a.0 == action).map(|a| a.1).collect()
}

fn msg(h: &iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>) -> String {
    h.app.0.message().map(|m| m.0.to_string()).unwrap_or_default()
}

fn with_ssh(mem: &MemFirewallSettings) {
    let mut c = FwConfig::default();
    c.set_preset(Preset::Ssh, true);
    mem.set_config(c);
}

// ----------------------------------------------------------------------------------------------------------------------------- the words

#[test]
fn the_simple_list_shows_presets_then_rules_and_one_custom_port_is_one_line() {
    let mut c = FwConfig::default();
    c.set_preset(Preset::Ssh, true);
    for net in ["192.168.1.0/24", "10.0.0.0/8"] {
        let mut r = FwRule::new(RuleKind::Cidr, net);
        r.ports = "8080".into();
        r.proto = Proto::Tcp;
        r.comment = "Port 8080: wiki".into();
        c.add(r);
    }
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    let e = entries(&c);
    assert_eq!(e.len(), 3, "{e:?}");
    assert_eq!((e[0].title.as_str(), e[0].preset), ("SSH", Some(Preset::Ssh)));
    assert_eq!(e[1].title, "Port 8080: wiki");
    assert_eq!(e[1].rules, vec![1, 2], "both networks are removed with the line");
    assert!(e[1].detail.contains("TCP port 8080") && e[1].detail.contains("your local network"));
    assert_eq!(e[2].title, "nas.local");
}

#[test]
fn the_words_under_the_status_say_what_matters_first() {
    let v = |s: FwStatus| FwView { status: s, last_error: None, ssh_boot: false, warnings: vec![] };
    let t = |l: Vec<(String, crate::ui::Ink)>| l.into_iter().map(|x| x.0).collect::<Vec<_>>().join(" | ");
    assert!(t(status_lines(&v(FwStatus::Pending { secs_left: 42 }), 0, true)).contains("Keep these rules? 42 s left"));
    assert!(t(status_lines(&v(FwStatus::Off), 0, true)).contains("The firewall is off"));
    assert!(t(status_lines(&v(FwStatus::NotProtected("no nft".into())), 0, true)).contains("NOT PROTECTED: no nft"));
    let mut bad = v(FwStatus::On);
    bad.last_error = Some("table busy".into());
    assert!(t(status_lines(&bad, 2, false)).contains("The last change failed and was not applied: table busy"));
    assert!(t(status_lines(&bad, 2, false)).contains("2 change(s) not applied yet"));
    assert!(t(status_lines(&bad, 0, false)).contains("another computer"));
    assert!(t(simple_status(&v(FwStatus::Off), 0, true)).contains("Open: nothing is blocked"));
    assert!(t(simple_status(&bad, 0, true)).contains("Your earlier settings are still in force"));
    assert_eq!(let_in_text(&[(3, 5), (3, 2)], 3).as_deref(), Some("7 let in"));
    assert_eq!(let_in_text(&[(3, 5)], 4), None);
    let b = Blocked { ago_secs: 125, src: "10.0.0.9".into(), proto: "tcp".into(), dport: 22, count: 3 };
    assert_eq!(blocked_line(&b), "2 min ago  10.0.0.9  tcp port 22  x3");
}

#[test]
fn the_mode_is_standard_open_or_locked_down_from_the_settings() {
    let mut c = FwConfig::default();
    assert_eq!(Mode::of(&c), Mode::Standard);
    c.outgoing = FwOutgoing { enabled: true, block_by_default: true, rules: 1, forwards: 0, port_forwards: 0, ..FwOutgoing::default() };
    assert_eq!(Mode::of(&c), Mode::Locked);
    c.enabled = false;
    assert_eq!(Mode::of(&c), Mode::Open);
}

#[test]
fn a_change_that_only_opens_is_kept_and_a_tightening_one_waits_for_keep() {
    let base = FwConfig::default();
    let mut opened = base.clone();
    opened.set_preset(Preset::WebServer, true);
    assert!(opened.only_opens_from(&base) && !base.only_opens_from(&opened));
    assert!(FwConfig { enabled: false, ..base.clone() }.only_opens_from(&base), "switching off only opens");
    assert_eq!(opened.change_count(&base), 1);
}

// -------------------------------------------------------------------------------------------------------- a change saves and audits

#[test]
fn adding_a_preset_from_the_add_list_saves_keeps_at_once_and_audits() {
    let (mem, mut h) = fixture();
    key(&mut h, 'a');
    assert!(h.app.0.has_dialog());
    tap(&mut h, "Allow");
    assert!(mem.current().has(Preset::WebServer), "the first choice of the list is the web server");
    assert_eq!(mem.status(), FwStatus::On, "it only opens, so it is kept at once");
    assert_eq!(audits(&mem, "firewall.keep"), vec!["allowed Web server from Settings"]);
    assert!(msg(&h).contains("Web server is now allowed"), "{}", msg(&h));
    let l = h.record();
    assert!(has_text(&l, "Web server"), "the new line is in the list");
    assert!(!h.app.0.has_draft());
}

#[test]
fn a_custom_port_opens_a_second_form_and_makes_one_rule_for_the_local_network() {
    let (mem, mut h) = fixture();
    key(&mut h, 'a');
    for _ in 0..6 {
        press(&mut h, UiKey::Right);
    }
    tap(&mut h, "Allow");
    assert!(h.app.0.has_dialog(), "Custom port asks for the port next");
    assert!(has_text(&h.record(), "Allow a port"));
    typ(&mut h, "8080");
    tap(&mut h, "Allow");
    let c = mem.current();
    assert_eq!(c.rules.len(), 1);
    assert_eq!((c.rules[0].value.as_str(), c.rules[0].ports.as_str(), c.rules[0].comment.as_str()), ("192.168.1.0/24", "8080", "Port 8080"));
    assert_eq!(audits(&mem, "firewall.keep"), vec!["allowed port 8080"]);
    assert!(!h.app.0.has_dialog());
}

#[test]
fn an_empty_port_is_refused_in_the_form_and_the_form_stays_open() {
    let (mem, mut h) = fixture();
    key(&mut h, 'a');
    for _ in 0..6 {
        press(&mut h, UiKey::Right);
    }
    tap(&mut h, "Allow");
    tap(&mut h, "Allow");
    assert!(h.app.0.has_dialog());
    assert!(has_text(&h.record(), "Type the port to open"));
    assert!(mem.current().rules.is_empty() && mem.audit_lines().iter().all(|a| !a.0.starts_with("firewall.apply") && a.0 != "firewall.keep"));
}

#[test]
fn removing_ssh_asks_first_waits_for_keep_and_keep_and_undo_both_work() {
    let (mem, mut h) = fixture();
    with_ssh(&mem);
    h.record();
    key(&mut h, 'd');
    assert!(h.app.0.has_dialog(), "ssh can lock the person out: ask first");
    assert!(has_hit(&h.record(), "Yes, remove"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.0.has_dialog() && mem.current().has(Preset::Ssh), "Esc turns it down");
    key(&mut h, 'd');
    tap(&mut h, "Yes, remove");
    assert!(!mem.current().has(Preset::Ssh));
    assert_eq!(mem.status(), FwStatus::Pending { secs_left: 60 }, "a tightening change waits for Keep");
    assert_eq!(audits(&mem, "firewall.apply"), vec!["removed SSH from Settings"]);
    assert!(msg(&h).contains("Choose Keep within 60 seconds"));
    // undo
    key(&mut h, 'v');
    assert!(mem.current().has(Preset::Ssh) && mem.status() == FwStatus::On);
    assert_eq!(audits(&mem, "firewall.revert").len(), 1);
    // remove again and keep
    key(&mut h, 'd');
    tap(&mut h, "Yes, remove");
    key(&mut h, 'k');
    assert!(!mem.current().has(Preset::Ssh) && mem.status() == FwStatus::On);
    assert_eq!(audits(&mem, "firewall.keep").len(), 1);
}

#[test]
fn removing_a_plain_rule_needs_no_question_and_the_open_mode_does() {
    let (mem, mut h) = fixture();
    let mut c = FwConfig::default();
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    mem.set_config(c);
    h.record();
    key(&mut h, 'd');
    assert!(!h.app.0.has_dialog() && mem.current().rules.is_empty());
    key(&mut h, '2');
    assert!(h.app.0.has_dialog(), "Open asks first");
    tap(&mut h, "Yes, open");
    assert_eq!(mem.status(), FwStatus::Off);
    assert_eq!(audits(&mem, "firewall.apply"), vec!["removed rule from Settings", "mode open"]);
    key(&mut h, '1');
    assert!(mem.current().enabled && has_text(&h.record(), "FIREWALL ON"));
}

#[test]
fn the_engine_refusing_leaves_a_draft_and_says_why() {
    let (mem, mut h) = fixture();
    mem.refuse_apply(Some("table busy"));
    key(&mut h, 'a');
    tap(&mut h, "Allow");
    assert!(msg(&h).starts_with("Not applied: table busy"), "{}", msg(&h));
    assert!(h.app.0.message().is_some_and(|m| !m.1), "shown as bad news");
    assert!(h.app.0.has_draft() && !mem.current().has(Preset::WebServer));
    assert!(has_hit(&h.record(), "Discard") && has_hit(&h.record(), "Apply"));
    key(&mut h, 'u');
    assert!(!h.app.0.has_draft());
}

// ---------------------------------------------------------------------------------------------------------------------- the rules view

fn rules_view() -> (MemFirewallSettings, iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>) {
    let (mem, mut h) = fixture();
    key(&mut h, 'A');
    assert_eq!(h.app.0.tab(), 2);
    h.record();
    (mem, h)
}

#[test]
fn a_new_rule_is_a_draft_until_apply_then_it_is_kept_and_both_steps_are_audited() {
    let (mem, mut h) = rules_view();
    key(&mut h, 'a');
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog(), "an empty value is refused in the form");
    assert!(has_text(&h.record(), "Type a computer name"));
    press(&mut h, UiKey::Tab);
    typ(&mut h, "nas.local");
    tap(&mut h, "Save");
    assert!(!h.app.0.has_dialog() && h.app.0.has_draft());
    assert!(mem.current().rules.is_empty(), "nothing is in force before Apply");
    assert!(msg(&h).starts_with("Added the rule (not applied yet: y)"), "{}", msg(&h));
    assert_eq!(audits(&mem, "firewall.rule.add").len(), 1);
    assert!(has_text(&h.record(), "1 change(s) not applied yet"));
    key(&mut h, 'y');
    assert_eq!(mem.current().rules.len(), 1);
    assert_eq!(audits(&mem, "firewall.keep"), vec!["from Settings: only opens, kept at once"]);
    assert!(!h.app.0.has_draft());
}

#[test]
fn a_rule_can_be_edited_switched_off_and_deleted_each_with_its_audit_line() {
    let (mem, mut h) = rules_view();
    let mut c = FwConfig::default();
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    mem.set_config(c);
    h.record();
    key(&mut h, 'x');
    assert_eq!(audits(&mem, "firewall.rule.toggle"), vec!["Computer name nas.local off"]);
    assert!(has_text(&h.record(), "change(s) not applied yet"));
    key(&mut h, 'e');
    assert!(h.app.0.has_dialog());
    assert!(has_text(&h.record(), "Edit rule"));
    tap(&mut h, "Save");
    assert_eq!(audits(&mem, "firewall.rule.edit").len(), 1);
    key(&mut h, 'd');
    assert!(h.app.0.has_dialog() && audits(&mem, "firewall.rule.delete").is_empty(), "KI-3999: Delete asks first");
    tap(&mut h, "Yes, remove");
    assert_eq!(audits(&mem, "firewall.rule.delete"), vec!["Computer name nas.local"]);
    key(&mut h, 'y');
    assert!(mem.current().rules.is_empty());
}

/// KI-3999 (D-FABLE-02): Delete in the Advanced view asks with the same card as the simple view, naming the rule; Cancel changes nothing.
#[test]
fn deleting_an_advanced_rule_asks_names_the_rule_and_cancel_changes_nothing() {
    let (mem, mut h) = rules_view();
    let mut c = FwConfig::default();
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    mem.set_config(c);
    h.record();
    key(&mut h, 'd');
    assert!(h.app.0.has_dialog());
    let l = h.record();
    assert!(has_hit(&l, "Yes, remove") && has_hit(&l, "Cancel") && has_text(&l, "nas.local") && has_text(&l, "not applied yet"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.0.has_dialog() && !has_text(&h.record(), "change(s) not applied yet"), "nothing was drafted");
    assert!(audits(&mem, "firewall.rule.delete").is_empty());
    key(&mut h, 'x');
    assert_eq!(audits(&mem, "firewall.rule.toggle").len(), 1, "on/off still needs no card");
}

#[test]
fn disable_now_switches_off_looks_names_up_and_clears_the_log() {
    let (mem, mut h) = rules_view();
    mem.set_blocked(5, vec![Blocked { ago_secs: 3, src: "10.0.0.9".into(), proto: "tcp".into(), dport: 22, count: 1 }]);
    assert!(has_text(&h.record(), "Blocked connections since the rules were applied: 5"));
    key(&mut h, 'r');
    assert_eq!(mem.dns_refreshes(), 1);
    key(&mut h, 'b');
    assert!(has_text(&h.record(), "applied: 0"));
    key(&mut h, 'z');
    assert_eq!(mem.status(), FwStatus::Off);
    assert_eq!(audits(&mem, "firewall.disable"), vec!["emergency off from Settings"]);
    assert!(has_text(&h.record(), "The firewall is off"));
}

#[test]
fn the_presets_view_toggles_a_preset_into_the_draft_and_apply_puts_it_in_force() {
    let (mem, mut h) = fixture();
    h.app.0.show_tab(3);
    h.record();
    let sw = |h: &mut iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>| hits(&h.record()).into_iter().find(|(_, x)| x.name == "SSH on/off").map(|(_, x)| x.value);
    assert_eq!(sw(&mut h).as_deref(), Some("off"));
    press(&mut h, UiKey::Enter);
    assert!(h.app.0.has_draft() && !mem.current().has(Preset::Ssh));
    assert_eq!(audits(&mem, "firewall.presets").len(), 1);
    assert_eq!(sw(&mut h).as_deref(), Some("on"), "the draft is shown");
    key(&mut h, 'y');
    assert!(mem.current().has(Preset::Ssh));
}

#[test]
fn ping_and_the_look_up_interval_are_checked_in_the_basics_form() {
    let (mem, mut h) = rules_view();
    key(&mut h, 'n');
    for _ in 0..3 {
        press(&mut h, UiKey::Tab);
    }
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    typ(&mut h, "0");
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog(), "0 minutes is refused");
    assert_eq!(mem.current().refresh_minutes, 30);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.0.has_dialog());
}

#[test]
fn outgoing_blocking_by_default_needs_an_allow_rule_and_switching_it_on_waits_for_keep() {
    let (mem, mut h) = rules_view();
    key(&mut h, 'g');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog());
    assert!(has_text(&h.record(), "Blocking by default needs"));
    press(&mut h, UiKey::Left);
    tap(&mut h, "Save");
    assert!(!h.app.0.has_dialog());
    assert_eq!(audits(&mem, "firewall.outgoing"), vec!["outgoing rules on"]);
    key(&mut h, 'y');
    assert!(mem.current().outgoing.enabled);
    assert_eq!(mem.status(), FwStatus::Pending { secs_left: 60 }, "outgoing filtering is a tightening change");
}

// ------------------------------------------------------------------------------------------------------- refusals, busy, errors

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_it_is_audited() {
    let (mem, mut h) = fixture();
    mem.set_admin(false);
    for k in ['a', 'd', '1', '2', 'y'] {
        key(&mut h, k);
        assert!(!h.app.0.has_dialog(), "{k}");
        assert_eq!(msg(&h), "Only administrators can change the firewall.");
    }
    assert_eq!(audits(&mem, "settings.denied").len(), 5);
    assert!(mem.current().presets.is_empty() && mem.current().rules.is_empty());
    assert_eq!(h.app.0.gate(), Gate::ADMIN, "the page is hidden from them too");
    assert!(h.app.0.call_tool("firewall_vpn_local_set", r#"{"on":true}"#).is_err());
    assert!(!mem.current().vpn_local);
}

#[test]
fn a_window_on_another_computer_changes_nothing() {
    let (mem, mut h) = fixture();
    mem.set_writable(false);
    key(&mut h, 'a');
    assert_eq!(msg(&h), "This window runs on another computer; it cannot change IYAKKI's firewall.");
    assert!(!h.app.0.has_dialog());
    assert!(has_text(&h.record(), "another computer"));
    assert!(h.app.0.call_tool("firewall_vpn_local_set", r#"{"on":true}"#).is_err());
}

#[test]
fn a_busy_engine_is_said_in_words_on_the_page_and_in_the_reply_to_a_change() {
    let (mem, mut h) = fixture();
    mem.set_busy(true);
    assert!(has_text(&h.record(), BUSY), "the page says it instead of an empty list");
    key(&mut h, 'a');
    assert_eq!(msg(&h), BUSY);
    assert!(!h.app.0.has_dialog());
    h.app.0.show_tab(0);
    tap(&mut h, "Read again");
    assert!(has_text(&h.record(), "The firewall state is not available now."), "the embedded app says it too");
    mem.set_busy(false);
    h.app.0.show_tab(1);
    assert!(has_text(&h.record(), "FIREWALL ON"));
}

#[test]
fn a_tool_read_of_a_busy_engine_is_an_error_not_a_guess() {
    let (mem, mut h) = fixture();
    mem.set_busy(true);
    assert_eq!(h.app.0.call_tool("firewall_vpn_local_status", "{}").unwrap_err(), BUSY);
    assert!(h.app.0.summary().is_none());
}

// ----------------------------------------------------------------------------------------------------- the embedded FIREWALL app

#[test]
fn the_status_view_is_the_firewall_app_and_its_open_the_rules_button_moves_to_the_allowed_view() {
    let (mem, mut h) = fixture();
    h.app.0.show_tab(0);
    let l = h.record();
    assert!(has_hit(&l, "Open the rules") && has_hit(&l, "Read again"), "the app's own buttons");
    assert!(has_text(&l, "The firewall is ON"), "{:?}", l.texts());
    assert_eq!(audits(&mem, "firewall.tile.read").first().map(String::as_str), Some("ON"));
    tap(&mut h, "Open the rules");
    assert_eq!(h.app.0.tab(), 1);
    assert_eq!(audits(&mem, "firewall.tile.open_settings").len(), 1);
    h.app.0.show_tab(0);
    mem.set_status(FwStatus::Off);
    tap(&mut h, "Read again");
    assert!(has_text(&h.record(), "The firewall is OFF"), "{:?}", h.record().texts());
}

#[test]
fn escape_leaves_the_page_from_every_view_and_the_arrows_change_view() {
    let (_mem, mut h) = fixture();
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.0.tab(), 2);
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.0.tab(), 0);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    h.app.0.show_tab(2);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// -------------------------------------------------------------------------------------------------------------- chat tools and facts

#[test]
fn the_chat_tools_keep_their_names_and_only_the_change_tool_asks() {
    let (_mem, h) = fixture();
    let specs = h.app.0.tool_specs();
    let names: Vec<(&str, bool)> = specs.iter().map(|s| (s.name.as_str(), s.ask)).collect();
    assert_eq!(names, vec![("firewall_vpn_local_status", false), ("firewall_counters", false), ("firewall_outgoing_status", false), ("firewall_vpn_local_set", true)]);
    for s in &specs {
        assert!(s.description.len() > 20 && s.schema.starts_with('{'), "{}", s.name);
    }
}

#[test]
fn the_vpn_tool_changes_the_setting_through_the_port_and_audits_and_the_read_tools_answer() {
    let (mem, mut h) = fixture();
    assert!(h.app.0.call_tool("firewall_vpn_local_status", "{}").unwrap().contains("do not count"));
    assert!(h.app.0.call_tool("firewall_vpn_local_set", "{}").is_err(), "on is required");
    assert!(h.app.0.call_tool("firewall_vpn_local_set", "nonsense").is_err());
    let r = h.app.0.call_tool("firewall_vpn_local_set", r#"{"on":true}"#).unwrap();
    assert!(r.contains("now count as"), "{r}");
    assert!(mem.current().vpn_local);
    assert_eq!(audits(&mem, "firewall.keep"), vec!["vpn networks count as local"]);
    assert!(h.app.0.call_tool("firewall_vpn_local_set", r#"{"on":true}"#).unwrap().starts_with("No change"));
    mem.set_blocked(9, vec![]);
    mem.set_counts(vec![(2, 14)]);
    let c = h.app.0.call_tool("firewall_counters", "{}").unwrap();
    assert!(c.contains("9 connection(s) blocked") && c.contains("rule 2: 14 let in"), "{c}");
    assert!(h.app.0.call_tool("firewall_outgoing_status", "{}").unwrap().contains("off"));
    assert!(h.app.0.call_tool("nothing", "{}").is_err());
    key(&mut h, 'x');
}

/// F-SDK-2900: the Settings host calls the page's tools through `SettingsPanel::run_tool`, the same port calls and words as `call_tool`.
#[test]
fn the_settings_host_runs_the_firewall_tools_through_run_tool() {
    let (mem, mut h) = fixture();
    let p = &mut h.app.0;
    assert!(p.runs_tools());
    assert!(p.run_tool("firewall_vpn_local_status", "{}").unwrap().contains("do not count"));
    assert!(p.run_tool("firewall_vpn_local_set", "{}").is_err(), "on is required");
    let r = p.run_tool("firewall_vpn_local_set", r#"{"on":true}"#).unwrap();
    assert!(r.contains("now count as"), "{r}");
    assert!(mem.current().vpn_local);
    assert_eq!(audits(&mem, "firewall.keep"), vec!["vpn networks count as local"]);
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_page_has_its_identity_gate_keywords_summary_and_port() {
    let (mem, h) = fixture();
    let p = &h.app.0;
    assert_eq!((p.id(), p.area(), p.group(), p.port()), ("firewall", "firewall-shares", "Network & sharing", "FirewallSettingsPort"));
    assert_eq!(p.title(), "Firewall");
    assert!(p.keywords().contains("nftables") && p.keywords().contains("lockout"));
    assert_eq!(p.summary().as_deref(), Some("Firewall on, 0 allowed in"));
    with_ssh(&mem);
    assert_eq!(p.summary().as_deref(), Some("Firewall on, 1 allowed in"));
}

// ---------------------------------------------------------------------------------------------------------------------- five sizes

#[test]
fn every_view_and_every_dialog_draws_inside_the_pane_at_five_sizes_and_both_text_sizes() {
    for (w, hh, touch) in SIZES {
        for scale in SCALES {
            for tab in 0..4 {
                let mem = MemFirewallSettings::default();
                let mut c = FwConfig::default();
                c.set_preset(Preset::Ssh, true);
                c.add(FwRule::new(RuleKind::Host, "nas.local"));
                mem.set_config(c);
                mem.set_blocked(4, vec![Blocked { ago_secs: 5, src: "10.0.0.2".into(), proto: "tcp".into(), dport: 22, count: 2 }]);
                mem.set_vpn_line(Some("VPN kill switch is active."));
                let mut h = host(FirewallPanel::new(Box::new(mem)), w as u32, hh as u32);
                h.touch = touch;
                h.text_scale = scale;
                h.resize(w, hh);
                h.app.0.show_tab(tab);
                let l = h.record();
                let n = check_frame(&l, w, hh, touch, scale, &format!("Firewall tab {tab}"));
                assert!(n >= 1, "{w}x{hh} text {scale} tab {tab}: the tabs at least");
                if tab != 0 {
                    // a form and a question on top of the view
                    for k in ['a', 'g', 'd'] {
                        let mut h2 = host(FirewallPanel::new(Box::new(MemFirewallSettings::default())), w as u32, hh as u32);
                        h2.touch = touch;
                        h2.text_scale = scale;
                        h2.resize(w, hh);
                        h2.app.0.show_tab(if k == 'a' { 1 } else { 2 });
                        h2.record();
                        key(&mut h2, k);
                        let l = h2.record();
                        check_frame(&l, w, hh, touch, scale, &format!("Firewall dialog {k}"));
                    }
                }
            }
        }
    }
}

#[test]
fn a_dialog_over_ssh_removal_draws_and_names_its_buttons_at_the_smallest_size() {
    let mem = MemFirewallSettings::default();
    with_ssh(&mem);
    let mut h = host(FirewallPanel::new(Box::new(mem)), 320, 480);
    h.touch = true;
    h.record();
    key(&mut h, 'd');
    let l = h.record();
    assert!(has_hit(&l, "Cancel") && has_hit(&l, "Yes, remove"), "{:?}", hits(&l).iter().map(|x| x.1.name.clone()).collect::<Vec<_>>());
}

#[test]
fn a_firewall_kept_by_the_core_is_said_in_plain_words_and_never_as_not_blocked_or_another_computer() {
    // the UI program has no engine of its own (KI-1081, KI-1088): the port says so as the status text
    let why = "The firewall is kept by the core of IYAKKI, and this program has no way to change it yet.";
    let v = FwView { status: FwStatus::Unavailable(why.into()), last_error: None, ssh_boot: false, warnings: Vec::new() };
    for lines in [status_lines(&v, 0, false), simple_status(&v, 0, false)] {
        let all: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        let all = all.join(" | ");
        assert!(all.contains("kept by the core"), "{all}");
        assert!(!all.contains("NOT blocked") && !all.contains("Nothing is being blocked"), "the page cannot know that: {all}");
        assert!(!all.contains("another computer"), "{all}");
    }
}

/// F-SDK-811: the question that asks before ssh is removed grows in once the host's clock runs, the host asks for frames while it moves, the field of the
/// frame before the first tick is whole (a host with no clock), and the answer works at the end.
#[test]
fn the_remove_question_grows_in_from_the_hosts_clock_and_is_whole_with_no_clock() {
    let (mem, mut h) = fixture();
    with_ssh(&mem);
    h.record();
    key(&mut h, 'd');
    assert!(has_hit(&h.record(), "Yes, remove"), "no clock: the question is whole at once, as it always was");
    assert!(!h.wants_frames());
    h.tick(5000);
    let first = h.record();
    assert!(!has_hit(&first, "Yes, remove"), "the first frame of the entry has no button to tap yet");
    assert!(h.wants_frames(), "the host keeps drawing while the question grows");
    h.tick(5100);
    h.record();
    assert!(h.wants_frames());
    h.tick(5600);
    assert!(has_hit(&h.record(), "Yes, remove"));
    assert!(!h.wants_frames(), "whole: the host may rest");
    tap(&mut h, "Yes, remove");
    assert!(!mem.current().has(Preset::Ssh));
}

// F-SDK-9976 (test first): a form of the Outgoing view is not opened over a default configuration when the core did not give the real one (saving it would write defaults).
#[test]
fn the_outgoing_forms_say_the_core_did_not_answer_and_do_not_open_on_default_settings() {
    let (mem, mut h) = fixture();
    h.app.0.show_tab(4);
    h.record();
    mem.set_busy(true);
    for k in ['g', 'a', 'f', 'p'] {
        key(&mut h, k);
        assert!(!h.app.0.has_dialog(), "key {k} opened a form over default settings");
        assert_eq!(msg(&h), BUSY, "key {k}");
    }
    mem.set_busy(false);
    key(&mut h, 'g');
    assert!(h.app.0.has_dialog(), "with the settings readable the form opens as before");
}

// ---- the rebuild: groups of rows in a scrolling page, test first (written before the page, run red on the old page) 2026-12-06 ----

#[test]
fn the_buttons_are_groups_of_rows_and_the_rules_page_scrolls_to_its_last_row() {
    use iyakki_ui_sdk::event::UiEvent;
    use iyakki_ui_sdk::list::Op;
    let mem = MemFirewallSettings::default();
    let mut h = host(FirewallPanel::new(Box::new(mem.clone())), 800, 300);
    key(&mut h, 'A');
    let l = h.record();
    assert!(has_text(&l, "The list") && has_text(&l, "More"), "{:?}", l.a11y().iter().map(|a| a.name.clone()).collect::<Vec<_>>());
    let mut seen = false;
    for _ in 0..80 {
        let l = h.record();
        let found = l.ops.iter().any(|o| if let Op::Hit(r, x) = o { x.name == "Simple view" && x.action != 0 && r.y >= 0.0 && r.bottom() <= 300.0 } else { false });
        if found {
            seen = true;
            break;
        }
        h.event(&UiEvent::Wheel(-3));
    }
    assert!(seen, "the last row never came into view: the page does not scroll");
}

// ---- F-SDK-9909: a card per entry, rule and preset, each control on its own card; test first 2026-12-07 ----

use iyakki_settings_panel::cards::{control_name, menu_name, switch_name};

fn names_of(l: &iyakki_ui_sdk::list::DisplayList) -> Vec<String> {
    hits(l).into_iter().map(|(_, h)| h.name).collect()
}

fn busy_config() -> FwConfig {
    let mut c = FwConfig::default();
    c.set_preset(Preset::Ssh, true);
    for net in ["192.168.1.0/24", "10.0.0.0/8"] {
        let mut r = FwRule::new(RuleKind::Cidr, net);
        r.ports = "8080".into();
        r.proto = Proto::Tcp;
        r.comment = "Port 8080: wiki".into();
        c.add(r);
    }
    c.add(FwRule::new(RuleKind::Host, "nas.local"));
    c
}

fn tall(mem: &MemFirewallSettings) -> iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>> {
    let mut h = host(FirewallPanel::new(Box::new(mem.clone())), 1280, 3000);
    h.record();
    h
}

#[test]
fn the_allowed_list_is_a_card_per_line_with_remove_in_its_own_menu() {
    let mem = MemFirewallSettings::default();
    mem.set_config(busy_config());
    let mut h = tall(&mem);
    let l = h.record();
    let n = names_of(&l);
    assert!(!n.iter().any(|x| x == "Remove"), "Remove is not a loose row any more: {n:?}");
    for card in ["SSH", "Port 8080: wiki", "nas.local"] {
        assert!(n.contains(&menu_name(card)), "{card}: {n:?}");
    }
    assert!(!n.contains(&control_name("Remove", "SSH")), "the menu is closed");
    tap(&mut h, &menu_name("nas.local"));
    assert!(names_of(&h.record()).contains(&control_name("Remove", "nas.local")));
    // the focus is on the first card; the control of the third acts on the third
    tap(&mut h, &control_name("Remove", "nas.local"));
    assert!(msg(&h).starts_with("Removed"), "{}", msg(&h));
}

#[test]
fn the_rules_are_cards_with_edit_and_a_switch_and_the_presets_are_cards_with_a_switch() {
    let mem = MemFirewallSettings::default();
    mem.set_config(busy_config());
    let mut h = tall(&mem);
    key(&mut h, 'A');
    let n = names_of(&h.record());
    for gone in ["Edit", "Allow on/off", "Delete"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose row any more: {n:?}");
    }
    assert!(n.iter().any(|x| x == "Add rule\u{2026}"), "the adders stay: {n:?}");
    let first = n.iter().find_map(|x| x.strip_prefix("More (").and_then(|r| r.strip_suffix(')')).map(str::to_string)).expect("a rule card");
    assert!(n.contains(&control_name("Edit", &first)) && n.contains(&switch_name(&first)), "{first}: {n:?}");
    tap(&mut h, &control_name("Edit", &first));
    assert!(h.app.0.modal_open(), "Edit opens the form of ITS rule");
}

#[test]
fn the_firewall_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360u32, 740u32), (800, 480), (1280, 720)] {
        for scale in [1.0f32, 3.0] {
            let mem = MemFirewallSettings::default();
            mem.set_config(busy_config());
            let mut h = host(FirewallPanel::new(Box::new(mem)), size.0, size.1);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            h.record();
            tap(&mut h, &menu_name("nas.local"));
            for (r, x) in hits(&h.record()) {
                if x.action != 0 {
                    assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                }
            }
        }
    }
}

// ---- KI-4913: the Presets cards show the keyboard cursor; test first 2026-12-07 ----

fn focused_names(h: &mut iyakki_ui_sdk::host::Host<Wrap<FirewallPanel>>) -> Vec<String> {
    hits(&h.record()).into_iter().filter(|(_, x)| x.state & iyakki_ui_sdk::canvas::Hit::SELECTED != 0).map(|(_, x)| x.name).filter(|n| Preset::ALL.iter().any(|p| p.title() == n)).collect()
}

#[test]
fn the_preset_card_the_cursor_is_on_is_marked_and_up_and_down_move_the_mark() {
    let mem = MemFirewallSettings::default();
    let mut h = tall(&mem);
    h.app.0.show_tab(3);
    h.record();
    let titles: Vec<&str> = Preset::ALL.iter().map(|p| p.title()).collect();
    let first = focused_names(&mut h);
    assert_eq!(first, vec![titles[0].to_string()], "the first preset card has the cursor to begin with: {first:?}");
    press(&mut h, UiKey::Down);
    assert_eq!(focused_names(&mut h), vec![titles[1].to_string()], "Down moves the mark to the next card");
    press(&mut h, UiKey::Up);
    assert_eq!(focused_names(&mut h), vec![titles[0].to_string()], "Up moves it back");
}

/// KI-10201: the setting says on and the engine is off: Standard is not "already" there, it is applied (judged by the engine's real state).
#[test]
fn standard_is_applied_when_the_setting_is_on_but_the_engine_is_off() {
    let (mem, mut h) = fixture();
    assert!(mem.current().enabled);
    mem.set_status(FwStatus::Off);
    h.record();
    key(&mut h, '1');
    assert!(!msg(&h).contains("Already Standard"), "{}", msg(&h));
    assert!(!audits(&mem, "firewall.apply").is_empty() || !audits(&mem, "firewall.keep").is_empty(), "a change was made: {:?}", mem.audit_lines());
    // with the engine really on it is still "already"
    mem.set_status(FwStatus::On);
    h.record();
    key(&mut h, '1');
    assert!(msg(&h).contains("Already Standard"), "{}", msg(&h));
}
