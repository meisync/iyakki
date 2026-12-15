//! The `assistant` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::assistant_page::Row;
use iyakki_memx::history::History;

fn remember(p: &FakeB, ws: &str, chat: &str, n: usize) {
    let h = History::new(p.kb.clone(), &p.user, ws, Some(chat));
    for i in 0..n {
        h.record("turn", "", &format!("{ws} {chat} step {i}: the registry address is 10.0.0.{i}"));
    }
}

#[test]
fn the_history_switch_is_saved_and_audited_and_busy_settings_are_told() {
    let p = FakeB::new(false, temp_dir("b-as-switch"));
    let mut a = app_on("b-as-switch-app", Tab::Assistant);
    assert!(!p.settings_get().no_workspace_history);
    a.handle_assistant(&Key::Char('h'), &p);
    assert!(p.settings_get().no_workspace_history);
    assert!(said(&a).is_some_and(|m| m.contains("no longer keeps")));
    a.handle_assistant(&Key::Enter, &p);
    assert!(!p.settings_get().no_workspace_history);
    assert_eq!(p.audited().iter().map(|(a, s)| format!("{a}:{s}")).collect::<Vec<_>>(), ["settings.assistant.history:off", "settings.assistant.history:on"]);
    p.busy.store(true, Ordering::SeqCst);
    a.handle_assistant(&Key::Char('h'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("busy")));
    assert_eq!(p.audited().len(), 2);
}

#[test]
fn forgetting_needs_the_same_key_twice_touches_only_that_and_is_audited() {
    let p = FakeB::new(false, temp_dir("b-as-forget"));
    remember(&p, "web-shop", "s_one", 3);
    remember(&p, "data-lab", "s_one", 4);
    let mut a = app_on("b-as-forget-app", Tab::Assistant);
    a.handle_assistant(&Key::Down, &p); // data-lab
    a.handle_assistant(&Key::Char('f'), &p);
    assert!(said_or_failed(&a).contains("Press F again"));
    a.handle_assistant(&Key::Char('f'), &p);
    assert!(said_or_failed(&a).contains("Forgot 4 entries"));
    let left: Vec<String> = History::workspaces_of(&*p.kb, "amy").into_iter().map(|w| w.name).collect();
    assert_eq!(left, vec!["web-shop"]);
    assert!(p.audited().iter().any(|(a, s)| a == "settings.assistant.forget" && s.contains("workspace data-lab")));
}

fn said_or_failed(a: &SettingsApp) -> String {
    a.status().map(|s| s.0.clone()).unwrap_or_default()
}

#[test]
fn the_limits_step_for_an_administrator_and_a_plain_account_is_refused() {
    let p = FakeB::new(true, temp_dir("b-as-limits"));
    let mut a = app_on("b-as-limits-app", Tab::Assistant);
    let rows = a.asst_rows(&p);
    let at = rows.iter().position(|r| matches!(r, Row::Limits(None))).unwrap();
    a.sel[a.tab] = at;
    a.handle_assistant(&Key::Char('t'), &p);
    let after = p.settings_get().think_limit_secs;
    assert!(after > 0, "one step up from none");
    assert!(p.audited().iter().any(|(a, _)| a == "settings.assistant.limits"));
    p.admin.store(false, Ordering::SeqCst);
    a.handle_assistant(&Key::Char('t'), &p);
    assert_eq!(p.settings_get().think_limit_secs, after);
    assert!(failed(&a).is_some_and(|m| m.contains("Only an administrator")));
    a.handle_assistant(&Key::Char('0'), &p);
    assert_eq!(p.settings_get().think_limit_secs, after);
}

#[test]
fn the_waiting_rows_step_the_ledger_settings_and_audit_them() {
    let p = FakeB::new(false, temp_dir("b-as-wait"));
    let mut a = app_on("b-as-wait-app", Tab::Assistant);
    let rows = a.asst_rows(&p);
    let at = rows.iter().position(|r| matches!(r, Row::Waiting("max_wakes_per_day"))).expect("a row for the wakes a day");
    a.sel[a.tab] = at;
    let before = p.ledger.settings.lock().unwrap().max_wakes_per_day;
    a.handle_assistant(&Key::Char('+'), &p);
    assert_eq!(p.ledger.settings.lock().unwrap().max_wakes_per_day, before + 5);
    assert!(p.audited().iter().any(|(a, s)| a == "pending.settings" && s.starts_with("max_wakes_per_day")));
    let at = rows.iter().position(|r| matches!(r, Row::Waiting("auto_continue"))).unwrap();
    a.sel[a.tab] = at;
    let was = p.ledger.settings.lock().unwrap().auto_continue;
    a.handle_assistant(&Key::Enter, &p);
    assert_eq!(p.ledger.settings.lock().unwrap().auto_continue, !was);
}

#[test]
fn the_page_draws_with_a_history_and_a_provider_at_five_sizes() {
    let p = FakeB::new(true, temp_dir("b-as-draw"));
    remember(&p, "web-shop", "s_one", 2);
    let mut lan = iyakki_shared::providers::ProviderCfg::new("lan", iyakki_shared::providers::Kind::Compat);
    lan.base_url = Some("http://127.0.0.1:9/v1".into());
    p.settings_update(&mut |s| s.providers = vec![lan.clone()]).unwrap();
    let mut a = app_on("b-as-draw-app", Tab::Assistant);
    assert!(a.asst_rows(&p).iter().any(|r| matches!(r, Row::Limits(Some(id)) if id == "lan")));
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_assistant(&mut g, r, 1.0, &p);
    }
}
