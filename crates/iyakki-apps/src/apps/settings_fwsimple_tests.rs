//! Settings -> Firewall, simple view: the three modes and their words, the list of what is allowed, the words a custom port and a
//! pasted address turn into, and the status lines under the big status. Pure functions only: no engine, no port, no network.

use super::*;
use iyakki_fw::engine::{Status, View};
use iyakki_fw::model::{Config, Kind as FwKind, Preset, Proto, Rule};

fn no_rules() -> Config {
    Config { rules: Vec::new(), presets: Vec::new(), ..Config::default() }
}

fn view(status: Status) -> View {
    View { status, config: Config::default(), rule_states: Vec::new(), hosts: Vec::new(), warnings: Vec::new(), ssh_boot: false, last_error: None, events: Vec::new() }
}

fn port_rule(id: u32, value: &str, ports: &str, proto: Proto, comment: &str) -> Rule {
    let mut r = Rule::new(FwKind::Cidr, value);
    r.id = id;
    r.ports = ports.into();
    r.proto = proto;
    r.comment = comment.into();
    r
}

#[test]
fn a_config_says_standard_when_the_firewall_is_enabled_and_open_when_it_is_not() {
    assert_eq!(Mode::of(&Config { enabled: true, ..Config::default() }), Mode::Standard);
    assert_eq!(Mode::of(&Config { enabled: false, ..Config::default() }), Mode::Open);
}

#[test]
fn the_three_modes_have_their_titles_keys_and_order_and_locked_down_is_never_current() {
    assert_eq!(Mode::ALL, [Mode::Standard, Mode::Open, Mode::Locked]);
    let titles: Vec<&str> = Mode::ALL.iter().map(|m| m.title()).collect();
    assert_eq!(titles, ["Standard", "Open", "Locked down"]);
    let keys: String = Mode::ALL.iter().map(|m| m.key()).collect();
    assert_eq!(keys, "123");
    // Locked down is not available yet, so no configuration maps to it
    assert_ne!(Mode::of(&Config { enabled: true, ..Config::default() }), Mode::Locked);
    assert_ne!(Mode::of(&Config { enabled: false, ..Config::default() }), Mode::Locked);
}

#[test]
fn every_preset_has_a_plain_title_and_a_sentence_about_its_ports() {
    assert_eq!(preset_words(Preset::Ssh), ("SSH", "Computers on your local network can open a remote command line (port 22)."));
    assert_eq!(preset_words(Preset::K3sApi), ("Kubernetes (k3s) API", "Your local network can talk to this computer's cluster (port 6443)."));
    assert_eq!(preset_words(Preset::MediaServer).0, "Media server");
    for p in Preset::ALL {
        let (title, detail) = preset_words(p);
        assert!(!title.is_empty(), "{p:?} has no title");
        assert!(detail.ends_with('.'), "{p:?} detail is not a sentence");
    }
}

#[test]
fn presets_come_first_in_the_list_in_the_order_of_all_presets() {
    let mut c = no_rules();
    c.presets = vec![Preset::WebServer, Preset::Ssh];
    let titles: Vec<String> = items(&c).into_iter().map(|i| i.title).collect();
    // Preset::ALL order: Ssh before WebServer
    assert_eq!(titles, ["SSH", "Web server"]);
}

#[test]
fn two_rules_made_by_one_custom_port_add_show_as_one_line_with_both_ids() {
    let mut c = no_rules();
    c.rules = vec![port_rule(7, "192.0.2.0/24", "8080", Proto::Tcp, "Port 8080"), port_rule(8, "2001:db8::/64", "8080", Proto::Tcp, "Port 8080")];
    let list = items(&c);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].rules, vec![7, 8]);
    assert_eq!(list[0].title, "Port 8080");
    assert_eq!(list[0].detail, "TCP port 8080 from your local network");
    assert_eq!(list[0].preset, None);
}

#[test]
fn a_port_rule_open_to_anyone_is_described_as_reachable_by_anyone_and_all_ports_when_none_is_given() {
    let mut c = no_rules();
    c.rules = vec![port_rule(3, "0.0.0.0/0", "", Proto::Udp, "Port games")];
    let list = items(&c);
    assert_eq!(list[0].detail, "UDP all ports from anyone who can reach this computer");
}

#[test]
fn a_switched_off_port_rule_says_so_in_its_detail() {
    let mut c = no_rules();
    let mut r = port_rule(4, "192.0.2.0/24", "22", Proto::Tcp, "Port 22");
    r.enabled = false;
    c.rules = vec![r];
    assert_eq!(items(&c)[0].detail, "TCP port 22 from your local network (switched off in Advanced)");
}

#[test]
fn a_rule_that_is_not_a_port_rule_is_listed_by_its_source_with_its_kind_and_protocol() {
    let mut c = no_rules();
    let mut r = Rule::new(FwKind::Ip, "192.0.2.9");
    r.id = 11;
    r.comment = "NAS".into();
    c.rules = vec![r];
    let list = items(&c);
    assert_eq!(list[0].title, "192.0.2.9");
    assert_eq!(list[0].detail, "IP: TCP+UDP every port · NAS");
    assert_eq!(list[0].rules, vec![11]);
}

#[test]
fn guess_kind_reads_an_address_a_network_a_range_and_a_name_and_ignores_spaces() {
    assert_eq!(guess_kind(" 192.0.2.1 "), FwKind::Ip);
    assert_eq!(guess_kind("2001:db8::1"), FwKind::Ip);
    assert_eq!(guess_kind("192.0.2.0/24"), FwKind::Cidr);
    assert_eq!(guess_kind("192.0.2.10-192.0.2.50"), FwKind::Range);
    assert_eq!(guess_kind("nas.local"), FwKind::Host);
    // a dash between a name and an address is not a range
    assert_eq!(guess_kind("nas-192.0.2.5"), FwKind::Host);
}

#[test]
fn a_custom_port_for_anyone_makes_a_tcp_rule_pair_for_ipv4_and_ipv6() {
    let mut f = port_form();
    f.set_value(0, "8080");
    f.set_choice(2, 1);
    let rules = port_rules(&f).expect("valid port");
    let values: Vec<&str> = rules.iter().map(|r| r.value.as_str()).collect();
    assert_eq!(values, ["0.0.0.0/0", "::/0"]);
    assert!(rules.iter().all(|r| r.proto == Proto::Tcp && r.ports == "8080" && r.comment == "Port 8080"));
    assert!(rules.iter().all(|r| r.kind == FwKind::Cidr && r.enabled));
}

#[test]
fn a_custom_port_note_is_added_after_the_port_and_cut_to_sixty_characters() {
    let mut f = port_form();
    f.set_value(0, "443");
    f.set_choice(2, 1);
    f.set_value(3, &"n".repeat(70));
    let rules = port_rules(&f).expect("valid port");
    let expected = format!("Port 443: {}", "n".repeat(60));
    assert_eq!(rules[0].comment, expected);
    assert_eq!(rules[0].proto, Proto::Tcp);
}

#[test]
fn an_empty_port_is_refused_with_the_words_the_person_sees() {
    let f = port_form();
    assert_eq!(port_rules(&f).unwrap_err(), "Type the port to open, for example 8080.");
}

#[test]
fn an_address_rule_keeps_the_typed_source_ports_and_note() {
    let mut f = address_form();
    f.set_value(0, " 192.0.2.20 ");
    f.set_value(1, "22");
    f.set_value(2, " admin box ");
    let r = address_rule(&f).expect("valid address");
    assert_eq!(r.kind, FwKind::Ip);
    assert_eq!(r.value, "192.0.2.20");
    assert_eq!(r.ports, "22");
    assert_eq!(r.comment, "admin box");
    assert_eq!(r.proto, Proto::Both);
}

#[test]
fn an_empty_address_is_refused_with_the_words_the_person_sees() {
    let f = address_form();
    assert_eq!(address_rule(&f).unwrap_err(), "Paste or type a computer name, an address, a range or a network.");
}

#[test]
fn the_simple_status_of_an_enabled_firewall_says_what_is_blocked_and_nothing_else_when_all_is_quiet() {
    let lines = simple_status(&view(Status::On), 0, true);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, "Everything that comes in from the network is blocked, except what is allowed below.");
    assert_eq!(lines[0].1, TEXT);
}

#[test]
fn a_pending_change_counts_down_and_says_it_is_undone_by_itself() {
    let lines = simple_status(&view(Status::Pending { secs_left: 42 }), 0, true);
    assert_eq!(lines[0].0, "Keep this change? 42 s left, then it is undone by itself.");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].1, TEXT);
}

#[test]
fn an_open_firewall_and_an_open_for_this_start_have_their_own_words() {
    let off = simple_status(&view(Status::Off), 0, true);
    assert_eq!(off[0].0, "The firewall is Open: nothing is blocked. Choose Standard to protect this computer.");
    let boot = simple_status(&view(Status::OffThisBoot), 0, true);
    assert_eq!(boot[0].0, "Open for this start only (it was asked for when the computer started). It goes back to Standard at the next restart.");
}

#[test]
fn a_firewall_that_is_not_protected_says_so_in_red_with_the_error() {
    let lines = simple_status(&view(Status::NotProtected("no nft".into())), 0, true);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, "NOT PROTECTED: no nft. Nothing is being blocked. Restart the computer; if it stays like this, open Advanced for details.");
    assert_eq!(lines[0].1, ERR);
}

#[test]
fn a_failed_last_change_is_not_repeated_when_the_status_already_says_not_protected() {
    let mut v = view(Status::Unavailable("no kernel support".into()));
    v.last_error = Some("bad port.".into());
    let lines = simple_status(&v, 0, true);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, "no kernel support. Nothing is being blocked.");
}

#[test]
fn a_failed_last_change_is_said_with_the_earlier_settings_still_in_force() {
    let mut v = view(Status::On);
    v.last_error = Some("the rule was refused.".into());
    let lines = simple_status(&v, 0, true);
    assert_eq!(lines.last().unwrap().0, "The last change was not applied: the rule was refused. Your earlier settings are still in force.");
    assert_eq!(lines.last().unwrap().1, ERR);
}

#[test]
fn unapplied_changes_from_advanced_are_counted_and_a_read_only_window_says_it_changes_nothing() {
    let lines = simple_status(&view(Status::On), 3, false);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].0, "3 change(s) from Advanced are not applied yet. Apply them (you then have 60 s to keep them) or Discard them.");
    assert_eq!(lines[2].0, "This window runs on another computer: this page shows IYAKKI's firewall and changes nothing here.");
    assert_eq!(lines[2].1, MUTED);
}

