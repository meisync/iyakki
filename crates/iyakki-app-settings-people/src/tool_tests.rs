//! The chat tools of the pages Cloud access and Announce this device (row F-SDK-525, lane U2, 2026-12-02): before this the two pages had no tool at all
//! (KNOWN-ISSUES CHAT-REACHABILITY). A tool that only reads asks nothing; every tool that changes something asks first (`ask`), is audited under the
//! name the page uses, and is refused for an account that is not an administrator before the port is asked. Stricter than the page where the plan is
//! silent: no tool makes an owner, removes a person, deletes a namespace or changes the shared vault; those stay on the page, behind their questions.
//! To remove: delete this file, its `mod` line in `lib.rs` and the `runs_tools`/`run_tool`/`tool_specs` of the two panels.

use super::announce::AnnouncePanel;
use super::cloudroles::CloudRolesPanel;
use super::ports::*;
use iyakki_settings_panel::SettingsPanel;

fn audited(a: &[(String, String)], action: &str, detail: &str) -> bool {
    a.iter().any(|(x, d)| x == action && d == detail)
}

fn roles(m: &MemRoles) -> CloudRolesPanel {
    CloudRolesPanel::new(Box::new(m.clone()))
}

fn ann(m: &MemAnnounce) -> AnnouncePanel {
    AnnouncePanel::new(Box::new(m.clone()))
}

#[test]
fn both_pages_offer_their_tools_run_them_and_every_change_asks() {
    let r = roles(&MemRoles::new(true));
    let a = ann(&MemAnnounce::new(true));
    assert!(r.runs_tools() && a.runs_tools(), "the host sends a call to the page on show only when it says it runs tools");
    let named = |p: &dyn SettingsPanel| p.tool_specs().into_iter().map(|t| (t.name, t.ask)).collect::<Vec<_>>();
    assert_eq!(named(&r), vec![("cloud_access_status".to_string(), false), ("cloud_access_add_person".to_string(), true), ("cloud_access_add_namespace".to_string(), true)]);
    assert_eq!(named(&a), vec![("announce_status".to_string(), false), ("announce_set".to_string(), true)]);
}

#[test]
fn announce_status_reads_and_announce_set_changes_audits_and_an_ordinary_account_is_refused() {
    let m = MemAnnounce::new(true);
    let mut p = ann(&m);
    let s = p.run_tool("announce_status", "{}").unwrap();
    assert!(s.contains("ON") && s.contains("iyakki-1a2b3c.local"), "{s}");
    assert!(m.audited().is_empty(), "reading audits nothing");
    let ok = p.run_tool("announce_set", r#"{"on":false}"#).unwrap();
    assert!(!m.is_on() && ok.contains("no longer announced") && audited(&m.audited(), "settings.announce_name", "off"), "{ok}");
    assert!(p.run_tool("announce_set", "{}").is_err(), "no value: no change");
    assert!(!m.is_on());
    let m = MemAnnounce::new(false);
    let mut p = ann(&m);
    assert_eq!(p.run_tool("announce_set", r#"{"on":false}"#).unwrap_err(), "Only administrators can change this.");
    assert!(m.is_on() && audited(&m.audited(), "settings.denied", "Announce"));
    assert!(p.run_tool("nothing_here", "{}").is_err());
}

#[test]
fn announce_set_shows_the_port_refusal_as_it_is_and_audits_nothing() {
    let m = MemAnnounce::new(true);
    *m.refuse.lock().unwrap() = Some("The firewall rule could not be changed.".into());
    let mut p = ann(&m);
    assert_eq!(p.run_tool("announce_set", r#"{"on":false}"#).unwrap_err(), "The firewall rule could not be changed.");
    assert!(m.is_on() && m.audited().is_empty());
}

#[test]
fn cloud_access_status_lists_the_tenant_and_the_namespaces_and_changes_nothing() {
    let m = MemRoles::new(true);
    let mut p = roles(&m);
    let s = p.run_tool("cloud_access_status", "{}").unwrap();
    for part in ["amy: owner", "bob: member", "docs", "lab"] {
        assert!(s.contains(part), "{part} in {s}");
    }
    assert!(m.audited().is_empty());
    let none = roles(&MemRoles::empty(true)).run_tool("cloud_access_status", "{}").unwrap();
    assert!(none.contains("No roles"), "{none}");
}

#[test]
fn cloud_access_add_person_and_namespace_go_through_the_one_apply_and_are_audited_like_the_page() {
    let m = MemRoles::new(true);
    let mut p = roles(&m);
    let ok = p.run_tool("cloud_access_add_person", r#"{"name":"carol"}"#).unwrap();
    assert!(ok.contains("carol added as member") && m.view().unwrap().tenant.contains(&("carol".to_string(), TRole::Member)));
    assert!(audited(&m.audited(), "settings.cloud_roles", "tenant: carol added as member"));
    let adm = p.run_tool("cloud_access_add_person", r#"{"name":"dave","role":"admin"}"#).unwrap();
    assert!(adm.contains("dave added as admin"), "{adm}");
    let ns = p.run_tool("cloud_access_add_namespace", r#"{"name":"ops"}"#).unwrap();
    assert!(ns.contains("namespace ops created") && audited(&m.audited(), "settings.cloud_roles", "namespace ops created"));
}

#[test]
fn cloud_access_tools_refuse_an_owner_a_bad_name_a_refusal_of_the_port_and_an_ordinary_account() {
    let m = MemRoles::new(true);
    let mut p = roles(&m);
    let e = p.run_tool("cloud_access_add_person", r#"{"name":"eve","role":"owner"}"#).unwrap_err();
    assert!(e.contains("owner") && e.contains("page"), "an owner is made on the page only: {e}");
    assert!(!m.view().unwrap().tenant.iter().any(|(n, _)| n == "eve"));
    assert!(p.run_tool("cloud_access_add_person", r#"{"name":"two names"}"#).is_err() && p.run_tool("cloud_access_add_person", "{}").is_err() && p.run_tool("cloud_access_add_namespace", r#"{"name":""}"#).is_err());
    assert!(p.run_tool("cloud_access_add_person", r#"{"name":"amy","role":"bogus"}"#).is_err(), "a role that is not named is not guessed");
    let dup = p.run_tool("cloud_access_add_person", r#"{"name":"bob"}"#).unwrap_err();
    assert!(dup.contains("Refused: bob is already in the tenant.") && audited(&m.audited(), "settings.cloud_roles.refused", "bob is already in the tenant"), "{dup}");
    let m = MemRoles::new(false);
    let mut p = roles(&m);
    assert_eq!(p.run_tool("cloud_access_add_namespace", r#"{"name":"x"}"#).unwrap_err(), "Only administrators can change this.");
    assert!(audited(&m.audited(), "settings.denied", "Cloud access") && !m.view().unwrap().namespaces.iter().any(|n| n.name == "x"));
}

#[test]
fn the_tool_names_are_not_taken_by_another_page_of_the_area() {
    let mut seen = std::collections::HashSet::new();
    for p in crate::panels_with(Box::new(MemCloud::new(true)), Box::new(MemRoles::new(true)), Box::new(MemNotifs::new(true)), Box::new(MemMatrix::new(true)), Box::new(MemAnnounce::new(true))) {
        for t in p.tool_specs() {
            assert!(seen.insert(t.name.clone()), "{} is offered twice", t.name);
        }
    }
}
