//! Test 70 lane sdk70z (2026-12-17): SDK apps drawn over the REAL ports of the core on a Mac build host: the real usage log of the core (F-SDK-219). Not covered: a screen, a finger, a
//! device, a model choosing tools.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::DisplayList;
use iyakki_ui_sdk::look::Look;

use super::AppCx;

fn real_cx(tag: &str) -> AppCx {
    let mut cx = super::conformance_real::cx(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
    cx
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn usage_host(cx: &AppCx, user: &str) -> Host<iyakki_app_usage::UsageApp> {
    let app = iyakki_app_usage::UsageApp::new(Box::new(super::sdk_apps::CoreUsagePort::of(cx, user)));
    Host::new(app, Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[iyakki_app_usage::ID])), Box::new(MemWallpaper::default()))
}

// ---- F-SDK-219: the USAGE app drawn from the core's real usage log

/// The app over `CoreUsagePort` and the real usage log the services keep: the cards count the person's own calls, the legend names the models of those calls, another person's calls are
/// not in "Only me", an administrator's `e` shows everyone's, and a person the policy does not let see everyone is shown neither the button nor anybody else's numbers.
#[test]
fn the_usage_app_draws_the_real_usage_log_of_the_core_for_me_and_for_everyone_and_shows_a_plain_person_no_one_else() {
    let cx = real_cx("sdk70z-usage");
    let user = cx.session.user.clone();
    let svc = iyakki_agent::services::Services::from_handle(&cx.services);
    let now = iyakki_clock::now_unix();
    svc.usage.record_at(now - 600, &user, "test-provider", "model-a", 1200, 800);
    svc.usage.record_at(now - 300, &user, "test-provider", "model-a", 800, 200);
    svc.usage.record_at(now - 200, "somebody-else", "test-provider", "model-b", 50_000, 10_000);
    let mut h = usage_host(&cx, &user);
    let l = h.record();
    let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n == "CALLS: 2"), "two calls of mine in {names:?}");
    assert!(names.iter().any(|n| n == "TOP MODEL: model-a"), "{names:?}");
    assert!(has_text(&l, "model-a") && !has_text(&l, "model-b"), "my models only: {:?}", l.texts());
    // an administrator turns on everyone (the key `e`): the other person's call is counted now
    h.event(&UiEvent::Key(UiKey::Char('e')));
    let l = h.record();
    let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n == "CALLS: 3"), "three calls of everyone in {names:?}");
    assert!(has_text(&l, "model-b"), "{:?}", l.texts());
    // a person whose policy does not let them see everyone: no button, and `e` never shows anyone else
    let mut plain = real_cx("sdk70z-usage-plain");
    plain.session.policy.manage_settings = false;
    let psvc = iyakki_agent::services::Services::from_handle(&plain.services);
    psvc.usage.record_at(now - 100, "plain", "test-provider", "model-c", 100, 100);
    psvc.usage.record_at(now - 90, "somebody-else", "test-provider", "model-d", 9_000, 9_000);
    let mut h = usage_host(&plain, "plain");
    h.event(&UiEvent::Key(UiKey::Char('e')));
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name == "Everyone"), "no Everyone button for a plain person");
    assert!(has_text(&l, "model-c") && !has_text(&l, "model-d"), "{:?}", l.texts());
}
