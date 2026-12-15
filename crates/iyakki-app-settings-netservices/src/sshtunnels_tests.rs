//! The SSH tunnels panel on the in-memory port: the list and the chosen tunnel's address, add and edit through the form (checked before they are sent),
//! enable and disable, delete after asking, the test that runs on the port's worker with the host-key question, the keys, who may change anything, a busy
//! manager, and the page at five sizes at both text sizes and under a finger.

use super::kit_tests::*;
use crate::cards::{control_name, menu_name, switch_name};
use crate::ports::*;
use crate::sshtunnels::SshTunnelsPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<SshTunnelsPanel>>;

fn tunnels() -> (MemTunnels, H) {
    let m = MemTunnels::new();
    m.put(MemTunnels::wiki());
    let h = host(SshTunnelsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// The steps that add a page tunnel named `name`: the first page of the form (name, host, port, user, jump hosts, key), then the second (what to reach).
fn add_steps(name: &'static str) -> Vec<F> {
    vec![F::T(name), F::T("bastion.example.org"), F::S, F::T("admin"), F::S, F::S, F::S, F::T("wiki.internal.example.org"), F::T("443"), F::S]
}

/// F-SDK-6301: the chosen tunnel's connection log: the last 20 lines read through the port, a secret in a line is masked on the screen
/// and in the copy, and Copy log puts the shown lines on the clipboard.
#[test]
fn the_chosen_tunnels_last_log_lines_are_shown_copyable_and_never_a_secret() {
    let (m, mut h) = tunnels();
    let id = m.tunnels()[0].id.clone();
    let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}: connected")).collect();
    lines.push("auth: password=hunter2 sent".into());
    m.set_log(&id, Some(lines));
    assert!(!has_text(&h.record(), "Connection log"), "the log is not permanently shown under the page");
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "Connection log (the last 20 lines)"), "{:?}", names(&l));
    assert!(!has_text(&l, "line 11: connected") && has_text(&l, "line 12: connected") && has_text(&l, "line 30: connected"), "only the last 20 lines");
    assert!(!has_text(&l, "hunter2") && has_text(&l, "password=[hidden]"), "the secret is masked");
    tap(&mut h, "Copy log");
    let copied = m.clipboard().last().cloned().unwrap_or_default();
    assert!(copied.contains("line 30: connected") && copied.contains("password=[hidden]") && !copied.contains("hunter2"), "{copied}");
    assert!(!copied.contains("line 11: connected"), "the copy is what is shown");
}

/// F-SDK-6301 with the rule of F-SDK-7498: a log the core did not serve says so (never "no lines"), and "Read the log again" reads it.
#[test]
fn a_tunnel_log_the_core_did_not_serve_is_said_and_can_be_read_again() {
    let (m, mut h) = tunnels();
    let id = m.tunnels()[0].id.clone();
    m.set_log(&id, None);
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "Cannot read this log from the core") && !has_text(&l, "No log lines yet"));
    tap(&mut h, "Read the log again");
    assert!(status(&h).contains("still did not answer"), "{}", status(&h));
    m.set_log(&id, Some(vec![]));
    tap(&mut h, "Read the log again");
    let l = h.record();
    assert!(has_text(&l, "No log lines yet") && !has_text(&l, "Cannot read this log"));
}

#[test]
fn the_panel_is_an_administrator_page_with_the_six_tools_of_the_old_page() {
    let m = MemTunnels::new();
    let p = SshTunnelsPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("sshtunnels", "SshTunnelsPort", "SSH tunnels"));
    assert!(p.gate().admin_only && !p.gate().hidden_in_cloud);
    assert!(p.keywords().contains("bastion") && p.keywords().contains("socks"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["ssh_tunnel_list", "ssh_tunnel_add", "ssh_tunnel_edit", "ssh_tunnel_enable", "ssh_tunnel_disable", "ssh_tunnel_delete"]);
    assert!(!t[0].ask && t[1..].iter().all(|x| x.ask), "the list only looks, every change asks");
    assert_eq!(p.summary().unwrap(), "0 tunnels, 0 connected");
    m.put(MemTunnels::wiki());
    assert_eq!(p.summary().unwrap(), "1 tunnel, 1 connected");
}

#[test]
fn the_list_shows_each_tunnel_with_its_state_and_the_chosen_ones_address() {
    let (m, mut h) = tunnels();
    let mut second = MemTunnels::wiki();
    second.id = "t2".into();
    second.name = "Docs proxy".into();
    second.socks = true;
    second.state = LinkState::NeedsYou;
    second.status_line = "needs you".into();
    second.error = Some("The host key changed: it is refused.".into());
    second.needs_you = true;
    second.local_port = 18081;
    second.address = "127.0.0.1:18081".into();
    m.put(second);
    let l = h.record();
    assert!(has_text(&l, "Intranet wiki") && has_text(&l, "connected 5 min") && has_text(&l, "127.0.0.1:18080") && has_text(&l, "bastion.example.org") && has_text(&l, "wiki.internal.example.org:443"), "name, state, local port, the SSH host and what it reaches: {:?}", names(&l));
    assert!(has_text(&l, "Docs proxy") && has_text(&l, "needs you") && has_text(&l, "SOCKS"));
    assert!(!has_text(&l, "Open http://127.0.0.1:18080 in the Browser"), "the details are folded");
    tap(&mut h, "Intranet wiki");
    assert!(has_text(&h.record(), "Open http://127.0.0.1:18080 in the Browser"));
    tap(&mut h, "Intranet wiki");
    assert!(has_text(&l, "Only this computer can use the tunnel.") && has_text(&l, "you confirm a new server once") && !has_text(&l, "comes later"));
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(has_text(&l, "SOCKS5 proxy for the Browser: 127.0.0.1:18081") && has_text(&l, "The host key changed: it is refused."));
    tap(&mut h, "Intranet wiki");
    assert_eq!(h.app.p.selected(), 0, "a tap on a card focuses it");
}

#[test]
fn adding_a_tunnel_through_the_form_saves_it_makes_a_key_copies_its_public_half_and_says_what_to_do_next() {
    let (m, mut h) = tunnels();
    key(&mut h, 'a');
    assert!(h.app.p.form_open());
    fill(&mut h, &add_steps("Docs"));
    assert!(!h.app.p.form_open());
    let t = m.tunnels();
    assert_eq!(t.len(), 2);
    assert_eq!((t[1].name.as_str(), t[1].host.as_str(), t[1].port, t[1].target_port, t[1].enabled), ("Docs", "bastion.example.org", 22, 443, false));
    assert!(status(&h).contains("Docs saved") && status(&h).contains("A new key was made") && status(&h).contains("It is disabled: press Test, then Enable."), "{}", status(&h));
    assert_eq!(m.clipboard().len(), 1, "the public half of the new key is on the clipboard");
    assert!(m.clipboard()[0].starts_with("ssh-ed25519"));
    assert!(m.audit_log().iter().any(|(a, d)| a == "sshtunnel.save" && d == "Docs"), "the manager recorded it");
}

#[test]
fn a_form_that_is_wrong_stays_open_with_the_reason_and_nothing_is_sent() {
    let (m, mut h) = tunnels();
    key(&mut h, 'a');
    let mut steps = add_steps("Docs");
    steps[2] = F::T("x");
    // the SSH port field starts with 22: "22x" is not a number
    fill(&mut h, &steps);
    assert!(h.app.p.form_open(), "the form stays so the person can correct it");
    assert!(status(&h).contains("The SSH port is a number from 1 to 65535"), "{}", status(&h));
    assert_eq!(m.tunnels().len(), 1);
    // a jump host with a bad port
    press(&mut h, UiKey::Esc);
    key(&mut h, 'a');
    let mut steps = add_steps("Docs");
    steps[4] = F::T("me@gate.example.org:abc");
    fill(&mut h, &steps);
    assert!(status(&h).contains("is not a port in the jump host"), "{}", status(&h));
    assert_eq!(m.tunnels().len(), 1);
    // a refusal of the manager is shown in the same way
    press(&mut h, UiKey::Esc);
    m.refuse_next("A tunnel needs a name.");
    key(&mut h, 'a');
    fill(&mut h, &add_steps("Docs"));
    assert!(h.app.p.form_open() && status(&h).contains("A tunnel needs a name."), "{}", status(&h));
}

#[test]
fn editing_keeps_the_tunnel_and_its_enabled_state_and_asks_in_two_steps() {
    let (m, mut h) = tunnels();
    key(&mut h, 'e');
    assert_eq!(h.app.p.form().unwrap().value(0), "Intranet wiki");
    fill(&mut h, &[F::T(" 2"), F::S, F::S, F::S, F::S, F::S]);
    assert!(h.app.p.form_open(), "the second step is open");
    assert_eq!(h.app.p.form().unwrap().value(2), "443");
    assert_eq!(h.app.p.form().unwrap().value(3), "18080");
    fill(&mut h, &[F::S, F::S, F::S, F::S]);
    let t = m.tunnels();
    assert_eq!((t.len(), t[0].name.as_str(), t[0].enabled, t[0].local_port), (1, "Intranet wiki 2", true, 18080));
    assert!(status(&h).contains("Intranet wiki 2 saved") && !status(&h).contains("A new key was made"), "{}", status(&h));
}

#[test]
fn enable_and_disable_say_what_they_do_and_are_recorded() {
    let (m, mut h) = tunnels();
    key(&mut h, 'x');
    assert!(!m.tunnels()[0].enabled);
    assert!(status(&h).contains("Intranet wiki is disabled: it is stopped and kept"));
    tap(&mut h, &switch_name("Intranet wiki"));
    assert!(m.tunnels()[0].enabled);
    assert!(status(&h).contains("is enabled: it starts with this device and reconnects by itself."));
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, _)| a).collect();
    assert_eq!(log, ["sshtunnel.disable", "sshtunnel.enable"]);
}

#[test]
fn delete_asks_first_cancel_keeps_it_and_the_answer_deletes_it_with_its_own_key() {
    let (m, mut h) = tunnels();
    let mut own = MemTunnels::wiki();
    own.own_key = true;
    own.key = "tunnel-t1".into();
    m.tunnels();
    // replace the plain tunnel by one with its own key
    let m2 = MemTunnels::new();
    m2.put(own);
    let mut h2 = host(SshTunnelsPanel::new(Box::new(m2.clone())), TALL);
    key(&mut h2, 'd');
    assert!(h2.app.p.asking());
    assert!(h2.app.p.question().unwrap().contains("Its key is deleted from your vault too."));
    press(&mut h2, UiKey::Esc);
    assert!(!h2.app.p.asking() && m2.tunnels().len() == 1, "Esc turns it down");
    key(&mut h2, 'd');
    press(&mut h2, UiKey::Right);
    press(&mut h2, UiKey::Enter);
    assert!(m2.tunnels().is_empty());
    assert!(status(&h2).contains("Deleted Intranet wiki, its key tunnel-t1."), "{}", status(&h2));
    // the plain one: the Delete key and the button ask as well
    press(&mut h, UiKey::Delete);
    assert!(h.app.p.asking() && !h.app.p.question().unwrap().contains("Its key is deleted"));
    assert_eq!(m.tunnels().len(), 1);
}

#[test]
fn a_test_runs_on_the_ports_worker_the_page_never_waits_and_reads_the_answer_on_the_heartbeat() {
    let (m, mut h) = tunnels();
    key(&mut h, 'T');
    assert_eq!(m.testing().as_deref(), Some("t1"));
    assert!(status(&h).contains("Testing Intranet wiki..."));
    assert!(has_text(&h.record(), "Testing Intranet wiki..."), "the page says a test is running");
    key(&mut h, 'T');
    assert!(status(&h).contains("A test is still running."), "a second test is refused while one runs");
    h.tick(100);
    assert!(status(&h).contains("A test is still running."), "no answer yet");
    m.finish_test();
    h.tick(200);
    assert!(status(&h).contains("Intranet wiki: Connected, the page answered."), "{}", status(&h));
    assert!(h.app.p.status().unwrap().0);
}

#[test]
fn a_new_host_asks_for_its_fingerprint_and_only_a_yes_trusts_it() {
    let (m, mut h) = tunnels();
    m.set_answer(TestAnswer { id: "t1".into(), name: "Intranet wiki".into(), ok: false, lines: vec!["The host key is not trusted yet.".into()], untrusted: Some(("bastion.example.org".into(), 22, "SHA256:abcd".into(), vec!["ssh-ed25519 SHA256:abcd".into()])) });
    key(&mut h, 'T');
    m.finish_test();
    h.tick(10);
    assert!(h.app.p.form_open(), "the question opens by itself");
    assert_eq!(h.app.p.form().unwrap().value(0), "SHA256:abcd");
    // the default answer is No
    fill(&mut h, &[F::S, F::S]);
    assert!(h.app.p.form_open() && m.trusted().is_empty());
    assert!(status(&h).contains("Nothing was trusted"), "{}", status(&h));
    fill(&mut h, &[F::S, F::C(1)]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.trusted(), vec![("bastion.example.org".to_string(), 22, "SHA256:abcd".to_string())]);
    assert!(status(&h).contains("bastion.example.org:22 is trusted"));
}

#[test]
fn retry_and_the_two_copy_buttons() {
    let (m, mut h) = tunnels();
    key(&mut h, 'r');
    assert_eq!(m.retries(), vec!["t1".to_string()]);
    assert!(status(&h).contains("Trying Intranet wiki again."));
    key(&mut h, 'c');
    key(&mut h, 'k');
    assert_eq!(m.clipboard(), vec!["http://127.0.0.1:18080".to_string(), "ssh-ed25519 AAAAC3Nza-fake work-key".to_string()]);
    assert!(status(&h).contains("Copied the public key."));
    let m2 = MemTunnels::new();
    let mut h2 = host(SshTunnelsPanel::new(Box::new(m2)), TALL);
    key(&mut h2, 'e');
    assert!(status(&h2).contains("Choose a tunnel first."));
    assert!(has_text(&h2.record(), "No tunnels yet. Press + Add to make one."));
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_nothing_is_changed() {
    let (m, mut h) = tunnels();
    m.set_admin(false);
    for c in ['a', 'e', 'x', 'd', 'T', 'r'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change SSH tunnels."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(m.tunnels()[0].enabled && m.audit_log().is_empty() && m.testing().is_none() && m.retries().is_empty());
}

#[test]
fn a_busy_manager_is_said_on_the_page_and_in_the_reply_to_a_change() {
    let (m, mut h) = tunnels();
    m.set_busy(Some("The tunnel manager is busy: try again in a moment."));
    assert!(has_text(&h.record(), "The tunnel manager is busy"));
    key(&mut h, 'x');
    assert!(status(&h).contains("The tunnel manager is busy") && !h.app.p.status().unwrap().0);
    assert!(m.tunnels()[0].enabled, "nothing changed");
    m.set_busy(None);
    key(&mut h, 'x');
    assert!(!m.tunnels()[0].enabled);
}

#[test]
fn the_heartbeat_keeps_the_clients_going_every_two_seconds_and_esc_leaves() {
    let (m, mut h) = tunnels();
    h.tick(10);
    assert_eq!(m.ticks(), 1);
    h.tick(1500);
    assert_eq!(m.ticks(), 1, "not before two seconds");
    h.tick(2100);
    assert_eq!(m.ticks(), 2);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemTunnels::new();
        m.put(MemTunnels::wiki());
        SshTunnelsPanel::new(Box::new(m))
    };
    at_every_size(&make, &["+ Add", "Logs", "Intranet wiki"], Some('a'));
    touchable(&make);
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its own tools ----

#[test]
fn the_ssh_tunnel_tools_list_the_tunnels_with_their_address_and_switch_or_remove_one_through_the_port_that_audits() {
    let (m, mut h) = tunnels();
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("ssh_tunnel_list", "{}").unwrap();
    assert!(said.contains("Intranet wiki") && said.contains("connected 5 min") && said.contains("http://127.0.0.1:18080") && said.contains("bastion.example.org"), "{said}");
    p.run_tool("ssh_tunnel_disable", r#"{"id":"t1"}"#).unwrap();
    assert!(!m.tunnels()[0].enabled);
    assert!(m.audit_log().contains(&("sshtunnel.disable".to_string(), "Intranet wiki".to_string())), "{:?}", m.audit_log());
    assert!(p.run_tool("ssh_tunnel_disable", r#"{"id":"t1"}"#).unwrap().contains("already"), "the state it already has changes nothing");
    p.run_tool("ssh_tunnel_enable", r#"{"id":"t1"}"#).unwrap();
    assert!(m.tunnels()[0].enabled);
    assert!(p.run_tool("ssh_tunnel_enable", r#"{"id":"gone"}"#).unwrap_err().contains("gone"));
    // adding and editing take a form with a key choice and a host-key question on the page: the core's own tools do those
    for t in ["ssh_tunnel_add", "ssh_tunnel_edit"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    assert!(p.run_tool("ssh_tunnel_delete", r#"{"id":"t1"}"#).unwrap().contains("Intranet wiki"));
    assert!(m.tunnels().is_empty());
    m.put(MemTunnels::wiki());
    m.set_admin(false);
    assert!(p.run_tool("ssh_tunnel_disable", r#"{"id":"t1"}"#).unwrap_err().contains("administrator"));
    assert!(p.run_tool("ssh_tunnel_list", "{}").is_ok());
}


// ---- the card page (owner request 2026-12-05, "follow the same for ssh") ----

fn two() -> (MemTunnels, H) {
    let (m, h) = tunnels();
    let mut t = MemTunnels::wiki();
    t.id = "t2".into();
    t.name = "Docs proxy".into();
    t.socks = true;
    t.enabled = false;
    t.state = LinkState::Disabled;
    t.status_line = "disabled".into();
    t.local_port = 18081;
    t.address = "127.0.0.1:18081".into();
    m.put(t);
    (m, h)
}

#[test]
fn the_page_has_add_and_logs_in_a_header_and_one_card_per_tunnel_with_no_global_toolbar() {
    let (_m, mut h) = two();
    let l = h.record();
    let rect = |name: &str| l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, x) = o { (x.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no {name}: {:?}", names(&l)));
    assert!(rect("+ Add").x < rect("Logs").x && rect("Intranet wiki").y < rect("Docs proxy").y);
    for old in ["Add", "Edit", "On / Off", "Delete", "Test", "Retry", "Copy URL", "Copy key"] {
        assert!(action_of(&l, old).is_none(), "{old} is not a loose button any more");
    }
    for card in ["Intranet wiki", "Docs proxy"] {
        for c in ["Edit", "Retry", "Test"] {
            assert!(action_of(&l, &control_name(c, card)).is_some(), "{c} on {card}");
        }
        assert!(action_of(&l, &switch_name(card)).is_some() && action_of(&l, &menu_name(card)).is_some());
    }
}

#[test]
fn every_switch_and_button_acts_on_its_own_card() {
    let (m, mut h) = two();
    tap(&mut h, &switch_name("Docs proxy"));
    assert!(m.tunnels()[0].enabled && m.tunnels()[1].enabled, "the second came on, the first stayed on");
    tap(&mut h, &switch_name("Intranet wiki"));
    assert!(!m.tunnels()[0].enabled && m.tunnels()[1].enabled);
    tap(&mut h, &control_name("Retry", "Docs proxy"));
    assert_eq!(m.retries(), vec!["t2".to_string()], "retry went to the card tapped, not to the focused one");
    tap(&mut h, &control_name("Test", "Docs proxy"));
    assert_eq!(m.testing().as_deref(), Some("t2"));
    m.finish_test();
    tap(&mut h, &control_name("Edit", "Docs proxy"));
    assert!(h.app.p.form_open() && h.app.p.form().unwrap().value(0) == "Docs proxy");
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, d)| format!("{a}:{d}")).collect();
    assert_eq!(log, ["sshtunnel.enable:Docs proxy", "sshtunnel.disable:Intranet wiki"]);
}

#[test]
fn the_menu_holds_delete_copy_log_show_command_and_the_two_copies_and_acts_on_its_own_card() {
    let (m, mut h) = two();
    let id = m.tunnels()[1].id.clone();
    m.set_log(&id, Some(vec!["proxy line".into()]));
    assert!(action_of(&h.record(), &control_name("Delete", "Docs proxy")).is_none());
    tap(&mut h, &menu_name("Docs proxy"));
    let l = h.record();
    assert!(action_of(&l, &control_name("Delete", "Intranet wiki")).is_none(), "only this card's menu is open");
    tap(&mut h, &control_name("Copy log", "Docs proxy"));
    assert!(m.clipboard().last().is_some_and(|c| c.contains("proxy line")));
    tap(&mut h, &menu_name("Docs proxy"));
    tap(&mut h, &control_name("Show command", "Docs proxy"));
    assert!(status(&h).contains("ssh -N -D 127.0.0.1:18081"), "{}", status(&h));
    tap(&mut h, &menu_name("Intranet wiki"));
    tap(&mut h, &control_name("Show command", "Intranet wiki"));
    assert!(status(&h).contains("ssh -N -L 127.0.0.1:18080:wiki.internal.example.org:443") && status(&h).contains("admin@bastion.example.org"), "{}", status(&h));
    tap(&mut h, &menu_name("Intranet wiki"));
    tap(&mut h, &control_name("Copy URL", "Intranet wiki"));
    tap(&mut h, &menu_name("Intranet wiki"));
    tap(&mut h, &control_name("Copy key", "Intranet wiki"));
    assert!(m.clipboard().contains(&"http://127.0.0.1:18080".to_string()) && m.clipboard().contains(&"ssh-ed25519 AAAAC3Nza-fake work-key".to_string()));
    tap(&mut h, &menu_name("Docs proxy"));
    tap(&mut h, &control_name("Delete", "Docs proxy"));
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Docs proxy"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.tunnels().iter().map(|t| t.name.clone()).collect::<Vec<_>>(), ["Intranet wiki"]);
}

#[test]
fn add_opens_the_new_tunnel_form_logs_is_a_pane_and_the_keys_work_on_the_focused_card() {
    let (m, mut h) = two();
    tap(&mut h, "+ Add");
    assert!(h.app.p.form_open());
    press(&mut h, UiKey::Esc);
    let ids: Vec<String> = m.tunnels().iter().map(|t| t.id.clone()).collect();
    m.set_log(&ids[0], Some(vec!["wiki says hi".into()]));
    m.set_log(&ids[1], Some(vec!["proxy says hi".into()]));
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "wiki says hi") && has_text(&l, "proxy says hi") && action_of(&l, &switch_name("Docs proxy")).is_none());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Char(' '));
    assert!(m.tunnels()[1].enabled, "Space switches the focused card");
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "SOCKS5 proxy for the Browser"));
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "SOCKS5 proxy for the Browser"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_cards_fit_at_360_wide_and_at_three_times_the_text() {
    let make = || {
        let m = MemTunnels::new();
        m.put(MemTunnels::wiki());
        let mut t = MemTunnels::wiki();
        t.id = "t2".into();
        t.name = "A fairly long tunnel name for a phone".into();
        t.error = Some("The host key changed: it is refused.".into());
        m.put(t);
        SshTunnelsPanel::new(Box::new(m))
    };
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            tap(&mut h, &menu_name("Intranet wiki"));
            tap(&mut h, "A fairly long tunnel name for a phone");
            let l = h.record();
            assert!(big_enough(&l) && has_text(&l, "The host key changed"), "{size:?} {scale}x");
            for o in &l.ops {
                if let iyakki_ui_sdk::list::Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
    touchable(&make);
}
