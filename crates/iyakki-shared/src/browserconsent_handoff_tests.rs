//! KI-50800: the sign-in the assistant waits for in its tab (host only, never a value).

use super::*;

#[test]
fn a_waited_for_sign_in_shows_on_the_banner_until_done_and_is_taken_once() {
    let b = BrowserState::new();
    assert!(b.control_view("ann").handoff_host.is_empty() && b.handoff_state("ann").is_none());
    b.handoff_begin("ann", "https://www.Gemini.google.com/app");
    assert_eq!(b.control_view("ann").handoff_host, "gemini.google.com");
    assert_eq!(b.handoff_take("ann"), None, "not done yet");
    assert!(b.handoff_finish("ann"));
    assert!(b.control_view("ann").handoff_host.is_empty(), "the banner goes when Done is pressed");
    assert!(!b.handoff_finish("ann"), "a second Done changes nothing");
    assert_eq!(b.handoff_take("ann").as_deref(), Some("gemini.google.com"));
    assert_eq!(b.handoff_take("ann"), None);
}

#[test]
fn resume_is_the_done_press_and_other_people_are_not_touched() {
    let b = BrowserState::new();
    b.handoff_begin("ann", "a.org");
    b.handoff_begin("bob", "b.org");
    b.resume("ann");
    assert!(b.handoff_state("ann").unwrap().done);
    assert_eq!(b.control_view("bob").handoff_host, "b.org");
    b.on_logout("bob");
    assert!(b.handoff_state("bob").is_none());
}

#[test]
fn the_audit_names_the_host_and_nothing_else() {
    let b = BrowserState::new();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    b.set_audit(Arc::new(move |u, e, d| s2.lock().unwrap().push(format!("{u}|{e}|{d}"))));
    b.handoff_begin("ann", "https://a.org/login?token=SECRET");
    b.handoff_finish("ann");
    let all = seen.lock().unwrap().join("\n");
    assert!(all.contains("ann|browser.agent.handoff|a.org") && all.contains("ann|browser.agent.handoff_done|a.org"), "{all}");
    assert!(!all.contains("SECRET") && !all.contains("login"), "{all}");
}

#[test]
fn an_old_control_view_without_the_field_still_reads() {
    let v: ControlView = serde_json::from_str(r#"{"active":false,"doing":"","host":"","taken_over":false,"stopped":false}"#).unwrap();
    assert!(v.handoff_host.is_empty());
}
