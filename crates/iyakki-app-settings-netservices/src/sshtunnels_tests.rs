//! The SSH tunnels panel on the in-memory port: the list and the chosen tunnel's address, add and edit through the form (checked before they are sent),
//! enable and disable, delete after asking, the test that runs on the port's worker with the host-key question, the keys, who may change anything, a busy
//! manager, and the page at five sizes at both text sizes and under a finger.

use super::kit_tests::*;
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
    assert!(has_text(&l, "Intranet wiki [connected 5 min, page]") && has_text(&l, "Docs proxy [needs you, SOCKS]"));
    assert!(has_text(&l, "Open http://127.0.0.1:18080 in the Browser"));
    press(&mut h, UiKey::Down);
    let l = h.record();
    assert!(has_text(&l, "SOCKS5 proxy for the Browser: 127.0.0.1:18081") && has_text(&l, "The host key changed: it is refused."));
    tap_starting(&mut h, "Intranet wiki");
    assert_eq!(h.app.p.selected(), 0, "a tap on a row chooses it");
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
    tap(&mut h, "On / Off");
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
    assert!(status(&h2).contains("Choose a tunnel first (Up/Down)."));
    assert!(has_text(&h2.record(), "No tunnels yet. Press a to add one."));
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
    at_every_size(&make, &["Add", "On / Off", "Delete"], Some('a'));
    touchable(&make);
}
