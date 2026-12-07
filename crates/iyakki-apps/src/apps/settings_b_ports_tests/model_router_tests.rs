//! The `model_router` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::router_page::RouterAct;
use iyakki_shared::router_registry::{Caps, Cost, Profile, Role, Zone};

fn profile(id: &str) -> Profile {
    let (provider, model) = id.split_once('/').unwrap();
    Profile { id: id.into(), provider: provider.into(), model: model.into(), role: Role::Executor, caps: Caps { tools: true, vision: false, audio: false, context: 8192 }, cost: Cost::Low, zone: Zone::Computer, local: true, enabled: true }
}

fn rig(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    let p = FakeB::new(admin, temp_dir(tag));
    *p.router.profiles.lock().unwrap() = vec![profile("lan/big-70b"), profile("lan/small-7b")];
    (p, app_on(&format!("{tag}-app"), Tab::ModelRouter))
}

#[test]
fn a_change_asks_first_and_then_does_what_the_chat_tool_does() {
    let (p, mut a) = rig("b-rt-ask", true);
    assert_eq!(a.router_len(&p), 2);
    a.handle_router(&Key::Char('r'), &p);
    let Some(Modal::Confirm(ConfirmKind::Router(act), text)) = a.modal.take() else { panic!("a card asks first") };
    assert!(text.contains("lan/big-70b") && p.router.asked.lock().unwrap().is_empty(), "nothing changes before the yes");
    a.router_confirm(&p, act);
    let asked = p.router.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "set");
    assert_eq!(asked[0].1["model"]["id"], "lan/big-70b");
    assert_eq!(said(&a).as_deref(), Some("set done"));
}

#[test]
fn a_refusal_of_the_core_is_shown_and_a_user_changes_nothing() {
    let (p, mut a) = rig("b-rt-refuse", true);
    *p.router.refusal.lock().unwrap() = Some("The core said no.".into());
    a.router_confirm(&p, RouterAct::Strategy("fast".into()));
    assert_eq!(failed(&a).as_deref(), Some("The core said no."));
    p.admin.store(false, Ordering::SeqCst);
    a.router_confirm(&p, RouterAct::Remove("fast".into()));
    a.handle_router(&Key::Char('o'), &p);
    assert!(p.router.asked.lock().unwrap().is_empty());
    assert!(!a.has_modal());
    assert!(p.audited().iter().any(|(a, _)| a == "settings.denied"));
    a.handle_router(&Key::Char('k'), &p);
    assert_eq!(p.router.asked.lock().unwrap()[0].0, "cancel", "stopping a run is free for everyone");
}

#[test]
fn the_budget_is_checked_and_an_unchanged_one_says_so() {
    let (p, mut a) = rig("b-rt-budget", true);
    let b = p.router.config_for_test();
    let form = |t: &str, c: &str, at: &str, e: &str| Form::new("b").text("Tokens", t, "").text("Calls", c, "").text("Tries", at, "").text("Rounds", e, "");
    assert!(a.router_budget_submit(&p, &form("x", "1", "1", "1")).is_err());
    assert_eq!(a.router_budget_submit(&p, &form(&b.0, &b.1, &b.2, &b.3)).unwrap_err(), "Nothing changed.");
    assert!(a.router_budget_submit(&p, &form("1000", "3", "2", "1")).is_ok());
    assert!(matches!(a.modal, Some(Modal::Confirm(ConfirmKind::Router(RouterAct::Set(_)), _))));
}

#[test]
fn a_script_is_read_only_from_inside_the_home_folder_and_shown_in_full_first() {
    let (p, mut a) = rig("b-rt-script", true);
    std::fs::create_dir_all(p.dir.join("home")).unwrap();
    std::fs::write(p.dir.join("home/s.js"), "function decide(i) { return null; }").unwrap();
    let f = |n: &str, path: &str| Form::new("s").text("Name", n, "").text("File", path, "");
    assert!(a.router_script_submit(&p, &f("Bad Name", "s.js")).is_err());
    assert!(a.router_script_submit(&p, &f("default", "s.js")).is_err());
    assert!(a.router_script_submit(&p, &f("mine", "../s.js")).unwrap_err().contains("inside your own folder"));
    assert!(a.router_script_submit(&p, &f("mine", "nope.js")).unwrap_err().contains("not there"));
    a.router_script_submit(&p, &f("mine", "s.js")).unwrap();
    assert!(a.router.review.as_ref().is_some_and(|(n, src)| n == "mine" && src.contains("decide")));
    a.handle_router(&Key::Char('y'), &p);
    let Some(Modal::Confirm(ConfirmKind::Router(act), _)) = a.modal.take() else { panic!("adding asks first") };
    a.router_confirm(&p, act);
    assert_eq!(p.router.asked.lock().unwrap()[0].0, "strategy_add");
}

#[test]
fn the_page_draws_with_and_without_models_and_with_a_run_going_at_five_sizes() {
    let (p, mut a) = rig("b-rt-draw", true);
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_router(&mut g, r, 1.0, &p);
    }
    *p.router.progress.lock().unwrap() = Some("step 2 of 5".into());
    p.router.profiles.lock().unwrap().clear();
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_router(&mut g, r, 1.0, &p);
    }
    a.handle_router(&Key::Char('r'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("no models yet")));
}
