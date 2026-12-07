//! The `app_access` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_core_api::appevents::AppEvents;
use iyakki_shared::accessbroker::appcaps::{record_approval, ApprovalBook, CapabilityRequest};

fn approved(tag: &str, admin: bool) -> FakeB {
    let p = FakeB::new(admin, temp_dir(tag));
    let store = iyakki_agent::store::Store::open(&p.dir);
    let mut book = iyakki_agent::store::approvals::FileBook(&store);
    let reqs: Vec<CapabilityRequest> = ["camera.view", "notify"].iter().map(|c| CapabilityRequest { name: (*c).into(), why: "x".into(), param: None, extra: Default::default() }).collect();
    book.put("tile/user/amy/notes", record_approval("amy", "notes", "1.2", "abc", 5, &reqs));
    p
}

#[test]
fn revoking_asks_the_broker_audits_and_tells_the_app() {
    let p = approved("b-aa-revoke", true);
    p.events.grant("notes", "camera.view");
    let mut a = app_on("b-aa-revoke-app", Tab::AppAccess);
    assert_eq!(SettingsApp::appaccess_len(&p), 2);
    a.handle_appaccess(&Key::Char('r'), &p);
    assert_eq!(*p.access_calls.lock().unwrap(), vec![("tile/user/amy/notes".to_string(), "camera.view".to_string(), None)]);
    assert!(p.audited().iter().any(|(a, s)| a == "access.revoke" && s.starts_with("notes 1.2 camera.view")));
    assert!(said(&a).is_some_and(|m| m.contains("can no longer use camera.view")));
    let told = p.events.poll("amy", "notes", 10);
    assert!(told.iter().all(|e| e.name == "app.permissions") || told.is_empty());
}

#[test]
fn someone_who_is_not_an_administrator_changes_nothing_and_the_refusal_is_audited() {
    let p = approved("b-aa-user", false);
    let mut a = app_on("b-aa-user-app", Tab::AppAccess);
    a.handle_appaccess(&Key::Char('r'), &p);
    a.handle_appaccess(&Key::Char('c'), &p);
    a.handle_appaccess(&Key::Char('e'), &p);
    assert!(p.access_calls.lock().unwrap().is_empty());
    assert_eq!(p.audited().iter().filter(|(a, _)| a == "settings.denied").count(), 3);
    assert!(failed(&a).is_some_and(|m| m.contains("administrators")));
    assert!(!a.has_modal(), "no limit form for a person who may not change it");
}

#[test]
fn a_refusal_of_the_broker_is_shown_and_not_audited_as_done() {
    let p = approved("b-aa-refuse", true);
    *p.access_refusal.lock().unwrap() = Some("The access table cannot be written.".into());
    let mut a = app_on("b-aa-refuse-app", Tab::AppAccess);
    a.handle_appaccess(&Key::Char('r'), &p);
    assert_eq!(failed(&a).as_deref(), Some("The access table cannot be written."));
    assert!(p.audited().is_empty());
}

#[test]
fn a_time_limit_is_checked_passed_to_the_broker_and_audited() {
    let p = approved("b-aa-limit", true);
    let mut a = app_on("b-aa-limit-app", Tab::AppAccess);
    let form = |v: &str| Form::new("Time limit").text("Hours", v, "");
    assert!(a.appaccess_limit_submit(&p, "tile/user/amy/notes", "notify", &form("0")).is_err());
    assert!(a.appaccess_limit_submit(&p, "tile/user/amy/notes", "notify", &form("9000")).is_err());
    assert!(p.access_calls.lock().unwrap().is_empty(), "a bad number never reaches the broker");
    let ok = a.appaccess_limit_submit(&p, "tile/user/amy/notes", "notify", &form("24")).unwrap();
    assert!(ok.contains("24 more hour"));
    let none = a.appaccess_limit_submit(&p, "tile/user/amy/notes", "notify", &form("")).unwrap();
    assert!(none.contains("no time limit"));
    assert_eq!(p.access_calls.lock().unwrap().iter().map(|c| c.2).collect::<Vec<_>>(), vec![Some(24), None]);
    assert!(p.audited().iter().any(|(a, s)| a == "access.limit" && s.ends_with("24 h")));
    p.admin.store(false, Ordering::SeqCst);
    assert!(a.appaccess_limit_submit(&p, "tile/user/amy/notes", "notify", &form("5")).is_err());
}

#[test]
fn clearing_the_log_is_audited_and_the_page_draws_at_five_sizes() {
    let p = approved("b-aa-clear", true);
    let mut a = app_on("b-aa-clear-app", Tab::AppAccess);
    a.handle_appaccess(&Key::Char('c'), &p);
    assert!(p.audited().iter().any(|(a, _)| a == "access.log.clear"));
    assert!(said(&a).is_some_and(|m| m.contains("empty")));
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_appaccess(&mut g, r, 1.0, &p);
    }
}
