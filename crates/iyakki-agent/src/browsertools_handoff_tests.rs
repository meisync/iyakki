//! KI-50800: the person signs in for the assistant in the assistant's own tab (a browser they can see) and the assistant goes on in that
//! session. The tools `browser_handoff_login`, `browser_handoff_done` and `browser_assistant_session_status`.

use super::*;

#[test]
fn the_three_tools_are_offered_to_read_only_and_interactive_accounts() {
    for mode in [BrowserAgent::ReadOnly, BrowserAgent::Interactive] {
        let mut p = Role::User.template();
        p.browser_agent = mode;
        let names: Vec<String> = defs_with(&p, true).into_iter().map(|d| d.spec.name).collect();
        for n in ["browser_handoff_login", "browser_handoff_done", "browser_assistant_session_status"] {
            assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
            assert!(TOOLS.contains(&n) && is_browser_tool(n));
        }
    }
}

#[test]
fn the_person_signs_in_in_the_assistants_tab_and_done_lets_the_assistant_continue() {
    let w = world("handoff1", BrowserAgent::Interactive, |_| {});
    w.open("https://app.test/login");
    let r = w.call("browser_handoff_login", json!({})).unwrap();
    assert!(r.contains("app.test") && r.contains("Press Done when finished"), "{r}");
    assert!(r.contains("never type the password"), "the tool says the assistant never types it: {r}");
    // the tab's banner data: the core says which host is waited for
    assert_eq!(w.svc.browser.control_view("alice").handoff_host, "app.test");
    // still waiting: no snapshot, no click, a plain answer
    let r = w.call("browser_handoff_done", json!({})).unwrap();
    assert!(r.contains("has not pressed Done yet") && r.contains("app.test"), "{r}");
    assert!(!r.contains(UNTRUSTED_OPEN), "no page is read while the person signs in: {r}");
    // the person presses Done (the same press as Resume)
    w.svc.browser.resume("alice");
    assert!(w.svc.browser.control_view("alice").handoff_host.is_empty());
    let r = w.call("browser_handoff_done", json!({})).unwrap();
    assert!(r.contains("finished signing in to app.test") && r.contains(UNTRUSTED_OPEN), "{r}");
    // it is taken once
    let e = w.call("browser_handoff_done", json!({})).unwrap_err();
    assert!(e.contains("No sign-in is being waited for"), "{e}");
    let audit = w.audit.lock().unwrap().join("\n");
    assert!(audit.contains("browser.agent.handoff_login app.test") && audit.contains("browser.agent.handoff_done app.test"), "{audit}");
}

#[test]
fn a_new_site_asks_the_look_question_first_and_a_denial_starts_no_wait() {
    let w = world("handoff2", BrowserAgent::ReadOnly, |_| {});
    let (r, q) = w.with_answer("browser_handoff_login", json!({"url": "https://app.test/login"}), Answer::Deny);
    assert_eq!(q.kind, ConsentKind::Look);
    assert!(r.unwrap_err().contains("did not allow you to look at app.test"));
    assert!(w.svc.browser.control_view("alice").handoff_host.is_empty());
    let (r, _) = w.with_answer("browser_handoff_login", json!({"url": "https://app.test/login"}), Answer::AllowSession);
    assert!(r.unwrap().contains("waiting for the person"));
    assert_eq!(w.svc.browser.control_view("alice").handoff_host, "app.test");
}

#[test]
fn the_session_status_is_free_names_the_host_only_and_never_a_cookie() {
    let w = world("handoff3", BrowserAgent::Interactive, |_| {});
    let r = w.call("browser_assistant_session_status", json!({})).unwrap();
    assert!(r.contains("No page is open") && r.contains("ONE browser session"), "{r}");
    w.open("https://app.test/login");
    w.svc.browser.set_audit(Arc::new(|_, _, _| {}));
    let r = w.call("browser_assistant_session_status", json!({})).unwrap();
    assert!(r.contains("app.test") && !r.contains("/login"), "host only: {r}");
    assert!(!r.to_lowercase().contains("cookie value") && !r.contains("="), "{r}");
    w.call("browser_handoff_login", json!({})).unwrap();
    let r = w.call("browser_assistant_session_status", json!({})).unwrap();
    assert!(r.contains("Waiting for the person to sign in to app.test"), "{r}");
    w.no_question();
}

#[test]
fn done_without_a_request_and_a_login_with_no_page_are_clear_errors() {
    let w = world("handoff4", BrowserAgent::ReadOnly, |_| {});
    assert!(w.call("browser_handoff_done", json!({})).unwrap_err().contains("browser_handoff_login first"));
    let e = w.call("browser_handoff_login", json!({})).unwrap_err();
    assert!(e.contains("Give the `url`"), "{e}");
}
