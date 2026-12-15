//! The Domains panel on the in-memory port: the route table, add and edit through the form (the send-to list, the typed port and the VPN address checked
//! before they are sent), remove after asking, the listener (on or off, ports, the firewall opening as a step of its own), trial and imported
//! certificates, the look at the cluster that the port runs on its worker, who may change anything, a busy listener, and the page at five sizes at both
//! text sizes and under a finger.

use super::kit_tests::*;
use crate::domains::DomainsPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<DomainsPanel>>;

fn domains() -> (MemDomains, H) {
    let m = MemDomains::new();
    m.put(MemDomains::store());
    let h = host(DomainsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// Fill the route form, both pages: name, path, send-to (turned `send` places), port, the VPN address as it is; then served-as (`scheme` places),
/// certificate (`cert` places), and the rest as it is.
fn route_steps(host: &'static str, send: usize, port: &'static str, scheme: usize, cert: usize) -> Vec<F> {
    vec![F::T(host), F::S, F::C(send), F::T(port), F::S, F::C(scheme), F::C(cert), F::S, F::S]
}

#[test]
fn the_panel_is_an_administrator_page_with_the_four_tools_of_the_old_page() {
    let m = MemDomains::new();
    let p = DomainsPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("domains", "DomainsPort", "Domains"));
    assert!(p.gate().admin_only);
    assert!(p.keywords().contains("store.local") && p.keywords().contains("wildcard"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["domains_list", "domain_route_add", "domain_route_remove", "domains_listener_set"]);
    assert_eq!(t.iter().filter(|x| !x.ask).count(), 1);
    assert_eq!(p.summary().unwrap(), "0 routes, listener off");
}

#[test]
fn the_table_shows_each_route_with_how_it_is_served_and_the_listener_line() {
    let (m, mut h) = domains();
    let mut r = MemDomains::store();
    r.host = "app.local".into();
    r.scheme = Scheme::Https;
    r.cert = Some("trial-app.local".into());
    r.cert_state = Some("valid for 80 days".into());
    m.put(r);
    let l = h.record();
    assert!(has_text(&l, "Listener: off"));
    assert!(has_text(&l, "\u{2192} port 30580 on this device") && has_text(&l, "http"), "{:?}", names(&l));
    assert!(has_text(&l, "certificate ok") && has_text(&l, "https"));
    assert!(has_text(&l, "Nothing is opened: other computers cannot reach the names."));
    assert!(has_text(&l, "No certificates in the vault yet."));
    key(&mut h, 'x');
    assert!(has_text(&h.record(), "announced"), ".local names are announced while the listener runs");
}

#[test]
fn adding_a_route_through_the_form_saves_it_and_says_where_it_is_served() {
    let (m, mut h) = domains();
    key(&mut h, 'a');
    assert!(h.app.p.form_open());
    fill(&mut h, &route_steps("Docs.Example.org", 0, "8081", 0, 0));
    assert!(!h.app.p.form_open());
    let r = m.routes();
    assert_eq!(r.len(), 2);
    assert_eq!((r[1].host.as_str(), r[1].path.as_str(), r[1].local_port, r[1].scheme), ("docs.example.org", "/", 8081, Scheme::Http));
    assert!(status(&h).contains("Saved docs.example.org/. The listener is off: switch it on from the page."), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "domains.route" && d == "docs.example.org/"));
    // a .local name says it is announced
    key(&mut h, 'a');
    fill(&mut h, &route_steps("wiki.local", 0, "8082", 0, 0));
    assert!(status(&h).contains("The name ends in .local, so it is announced") && status(&h).contains("as long as Announce this device is on (Settings, Network)"));
}

#[test]
fn a_service_of_the_list_needs_no_port_and_a_vpn_address_needs_its_port() {
    let (m, mut h) = domains();
    key(&mut h, 'a');
    // the second choice is the private store: the typed port is not used
    fill(&mut h, &route_steps("shop.local", 1, "", 0, 0));
    assert_eq!(m.routes()[1].send, "store");
    // a VPN address: the last field
    key(&mut h, 'a');
    fill(&mut h, &[F::T("vpn.example.org"), F::S, F::C(2), F::S, F::T("10.8.0.4")]);
    assert!(h.app.p.form_open() && status(&h).contains("Type the VPN address and its port"), "{}", status(&h));
    fill(&mut h, &[F::T(":8080"), F::S, F::S, F::S, F::S]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.routes()[2].peer, "10.8.0.4:8080");
}

#[test]
fn a_wrong_form_stays_open_with_the_reason_and_nothing_is_saved() {
    let (m, mut h) = domains();
    key(&mut h, 'a');
    fill(&mut h, &route_steps("docs.example.org", 0, "abc", 0, 0));
    assert!(h.app.p.form_open() && status(&h).contains("Type the port on this device"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    // https without a certificate
    key(&mut h, 'a');
    fill(&mut h, &route_steps("docs.example.org", 0, "8081", 1, 0));
    assert!(h.app.p.form_open() && status(&h).contains("An https route needs a certificate"), "{}", status(&h));
    assert_eq!(m.routes().len(), 1);
    // the checker of the port says no
    press(&mut h, UiKey::Esc);
    key(&mut h, 'a');
    fill(&mut h, &route_steps("bad name!", 0, "8081", 0, 0));
    assert!(h.app.p.form_open() && status(&h).contains("is not a name a route can have"), "{}", status(&h));
    assert_eq!(m.routes().len(), 1);
}

#[test]
fn an_https_route_can_make_its_trial_certificate_in_the_same_step() {
    let (m, mut h) = domains();
    key(&mut h, 'a');
    fill(&mut h, &route_steps("secure.example.org", 0, "8083", 1, 1));
    let r = &m.routes()[1];
    assert_eq!((r.scheme, r.cert.as_deref()), (Scheme::Https, Some("trial-secure.example.org")));
    assert!(status(&h).contains("Saved secure.example.org/"));
}

#[test]
fn editing_starts_from_the_route_and_keeps_its_place_in_the_table() {
    let (m, mut h) = domains();
    key(&mut h, 'e');
    let f = h.app.p.form().unwrap();
    assert_eq!((f.value(0).as_str(), f.value(1).as_str(), f.value(3).as_str()), ("store.local", "/", "30580"));
    fill(&mut h, &[F::S, F::T("app"), F::S, F::S, F::S, F::S, F::S, F::S, F::S]);
    assert!(!h.app.p.form_open());
    let r = m.routes();
    assert_eq!((r.len(), r[0].path.as_str()), (1, "/app"));
}

#[test]
fn remove_asks_first() {
    let (m, mut h) = domains();
    key(&mut h, 'd');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Remove the route store.local/?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.routes().len(), 1);
    press(&mut h, UiKey::Delete);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.routes().is_empty() && status(&h).contains("Removed store.local/."));
    assert!(has_text(&h.record(), "No names yet. Choose Add to give a service a name, for example store.local."));
}

#[test]
fn the_listener_has_a_switch_ports_with_a_separate_approval_and_a_firewall_step_of_its_own() {
    let (m, mut h) = domains();
    key(&mut h, 'f');
    assert!(!h.app.p.form_open() && status(&h).contains("Switch the listener on first (x)."));
    key(&mut h, 'x');
    assert!(m.listener_now().running && status(&h).contains("It listens on this device only until you open the firewall (f)."), "{}", status(&h));
    assert!(has_text(&h.record(), "Listener: on"));
    // ports: 80 needs its own approval
    key(&mut h, 'p');
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("80"), F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Port 80 needs the right to bind low ports"), "{}", status(&h));
    fill(&mut h, &[F::C(1)]);
    assert!(!h.app.p.form_open() && status(&h).starts_with("Saved."), "{}", status(&h));
    assert_eq!(m.listener_now().http_port, 80);
    key(&mut h, 'p');
    fill(&mut h, &[F::T("x"), F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("The http port is a number from 1 to 65535"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    // the firewall opening
    key(&mut h, 'f');
    fill(&mut h, &[F::C(1), F::C(1)]);
    let l = m.listener_now();
    assert!(l.firewall && l.firewall_until, "{l:?}");
    assert!(status(&h).contains("Other computers on the local network can reach the routes now."));
    assert!(has_text(&h.record(), "Other computers on the local network can reach the names.") && has_text(&h.record(), "Open until the end time"));
    key(&mut h, 'x');
    assert!(!m.listener_now().running && !m.listener_now().firewall, "switching it off closes the opening");
    assert!(status(&h).contains("The listener is off: the ports are closed"));
}

#[test]
fn trial_and_imported_certificates_land_in_the_vault_and_the_page_lists_them() {
    let (m, mut h) = domains();
    key(&mut h, 't');
    assert!(status(&h).contains("A self-signed trial certificate \"trial-store.local\" for store.local is in your vault."), "{}", status(&h));
    assert!(has_text(&h.record(), "trial-store.local: self-signed, valid for 90 days") && has_text(&h.record(), "Kept in your vault"));
    key(&mut h, 'i');
    assert_eq!(h.app.p.form().unwrap().value(1), "store.local", "the host of the chosen route is offered");
    fill(&mut h, &[F::T("my-store"), F::S, F::T("/media/stick/fullchain.pem"), F::T("/media/stick/privkey.pem")]);
    assert!(!h.app.p.form_open());
    assert!(status(&h).contains("Kept in your vault as \"my-store\": valid for 60 days, for store.local.") && status(&h).contains("The key file you picked is still on disk"), "{}", status(&h));
    assert_eq!(m.certs().unwrap().len(), 2);
    // an import with a file missing is refused by the port
    key(&mut h, 'i');
    fill(&mut h, &[F::T("again"), F::S, F::T("/media/stick/fullchain.pem"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Give the name, the host and both files."), "{}", status(&h));
}

#[test]
fn the_cluster_is_looked_at_once_by_itself_and_again_on_request_and_its_services_are_in_the_form() {
    let (m, mut h) = domains();
    assert_eq!(m.looks(), 0);
    h.tick(10);
    assert_eq!(m.looks(), 1, "the first heartbeat starts the look");
    h.tick(20);
    assert_eq!(m.looks(), 1, "never twice by itself");
    assert!(has_text(&h.record(), "2 service(s) found on the local cluster"));
    key(&mut h, 'r');
    assert_eq!(m.looks(), 2);
    assert!(status(&h).contains("Looking at the cluster again."));
    m.set_found(Some(Err("kubectl did not answer".into())));
    assert!(has_text(&h.record(), "Cluster services not listed: kubectl did not answer"));
    key(&mut h, 'a');
    assert!(h.app.p.form_open());
    m.add_send(SendChoice { label: "web in default (port 80)".into(), key: "svc:web".into(), kind: SendKind::Fixed, scheme: None });
    press(&mut h, UiKey::Esc);
    key(&mut h, 'a');
    fill(&mut h, &[F::T("web.local"), F::S, F::C(4), F::S, F::S, F::S, F::S, F::S, F::S]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.routes()[1].send, "svc:web", "a service found on the cluster is a choice of the list");
}

#[test]
fn the_lines_the_listener_tells_on_its_heartbeat_are_shown() {
    let (m, mut h) = domains();
    m.set_tick_lines(vec!["The listener restarted after a network change.".into()]);
    h.tick(10);
    assert!(status(&h).contains("The listener restarted after a network change."));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_nothing_is_changed() {
    let (m, mut h) = domains();
    m.set_admin(false);
    for c in ['a', 'e', 'd', 'x', 'p', 'f', 't', 'i'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change domains."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(!m.listener_now().enabled && m.audit_log().is_empty() && m.routes().len() == 1);
}

#[test]
fn a_busy_listener_is_said_in_the_reply_and_on_the_page() {
    let (m, mut h) = domains();
    m.set_busy(Some("The domain listener is busy: try again in a moment."));
    assert!(has_text(&h.record(), "The domain listener is busy"));
    key(&mut h, 'x');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("The domain listener is busy"));
    assert!(!m.listener_now().enabled);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemDomains::new();
        m.put(MemDomains::store());
        DomainsPanel::new(Box::new(m))
    };
    at_every_size(&make, &["Add", "Domain listener", "Ports"], Some('a'));
    touchable(&make);
}

// ---- F-SDK-7498 (lane W4-W2, 2026-12-02, test first): a core that did not serve the routes is not "no routes yet" ----

#[test]
fn a_core_that_did_not_serve_the_routes_is_said_so_and_is_not_shown_as_no_routes_yet() {
    let m = MemDomains::new();
    m.set_served(false);
    let mut h = host(DomainsPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Cannot read the routes from the core") && has_text(&l, "does not mean there are none"), "{:?}", l.texts());
    assert!(!has_text(&l, "No routes yet"), "an unserved core is not an empty table");
    assert!(has_text(&l, "Look again"), "the button that reads again is still there");
    m.set_served(true);
    let l = h.record();
    assert!(has_text(&l, "No names yet. Choose Add to give a service a name") && !has_text(&l, "Cannot read the routes"), "served and empty says the new words: {:?}", l.texts());
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its reading ----

#[test]
fn the_domains_tool_lists_the_routes_the_listener_and_the_certificates_and_says_when_the_core_did_not_serve_them() {
    let (m, mut h) = domains();
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("domains_list", "{}").unwrap();
    assert!(said.contains("store.local/") && said.contains("port 30580 on this device") && said.contains("Listener: off"), "{said}");
    m.set_served(false);
    assert!(p.run_tool("domains_list", "{}").unwrap_err().contains("Cannot read the routes from the core"), "an unserved core is not an empty list");
    m.set_served(true);
    // adding, removing a route and the listener ask on the page (a form, a question, the firewall step): the core's own tools do those
    for t in ["domain_route_add", "domain_route_remove", "domains_listener_set"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
}
