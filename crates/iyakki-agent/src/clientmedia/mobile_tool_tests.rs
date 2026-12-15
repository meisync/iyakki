//! The chat tools of the Mobile view (`mobile_view_status`, `mobile_view`, `mobile_scopes`; F-MOB-48, D-MOBILE-60).
use super::devicetools::*;
use crate::agent::{Risk, Tools};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct Nothing;
impl Tools for Nothing {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        Vec::new()
    }
    fn call(&self, name: &str, _: &serde_json::Value) -> Result<String, String> {
        Err(format!("inner {name}"))
    }
    fn describe(&self, name: &str, _: &serde_json::Value) -> String {
        format!("inner {name}")
    }
}

struct Fake {
    admin: bool,
    scopes: Mutex<BTreeMap<String, Vec<String>>>,
    log: Mutex<Vec<String>>,
    muted: Mutex<Vec<String>>,
}
impl Backend for Fake {
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn enabled(&self) -> bool {
        true
    }
    fn devices(&self) -> Vec<Row> {
        vec![Row { id: "d1".into(), name: "Maya's phone".into(), by: "root".into(), last_seen: 0, holds: vec![] }, Row { id: "d2".into(), name: "Old tablet".into(), by: "root".into(), last_seen: 0, holds: vec![] }]
    }
    fn set(&self, _: &str, _: &str, _: bool) -> Result<(), String> {
        Err("not in this test".into())
    }
    fn revoke(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn audit(&self, a: &str, d: &str) {
        self.log.lock().unwrap().push(format!("{a} {d}"));
    }
    fn mobile_scopes(&self, id: &str) -> Vec<String> {
        self.scopes.lock().unwrap().get(id).cloned().unwrap_or_default()
    }
    fn set_mobile_scopes(&self, id: &str, scopes: &[&str]) -> Result<(), String> {
        self.scopes.lock().unwrap().insert(id.to_string(), scopes.iter().map(|s| s.to_string()).collect());
        Ok(())
    }
    fn notify_muted(&self, id: &str) -> bool {
        self.muted.lock().unwrap().iter().any(|d| d == id)
    }
    fn set_notify_muted(&self, id: &str, muted: bool) -> Result<(), String> {
        let mut m = self.muted.lock().unwrap();
        m.retain(|d| d != id);
        if muted {
            m.push(id.to_string());
        }
        Ok(())
    }
}

fn tools(admin: bool) -> (DeviceTools, Arc<Fake>) {
    let f = Arc::new(Fake { admin, scopes: Mutex::new(BTreeMap::new()), log: Mutex::new(vec![]), muted: Mutex::new(vec![]) });
    (DeviceTools::new(Arc::new(Nothing), f.clone()), f)
}

fn held(f: &Fake, id: &str) -> Vec<String> {
    f.mobile_scopes(id)
}

#[test]
fn the_status_is_free_and_both_switches_ask_every_time() {
    let (t, _) = tools(true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!(risk("mobile_view_status"), Risk::Safe);
    assert_eq!(risk("mobile_view"), Risk::Ask);
    assert_eq!(risk("mobile_scopes"), Risk::Ask);
    for n in ["mobile_view_status", "mobile_view", "mobile_scopes"] {
        assert!(is_device_tool(n), "{n}");
    }
    // a person's standing grant never covers either: each change is asked on the screen
    for n in ["mobile_view", "mobile_scopes"] {
        assert!(t.grant_blocker(n, &json!({})).is_some(), "{n}");
        assert!(!t.pre_approved(n) && !t.approved_always(n), "{n}");
    }
    assert!(t.preview("mobile_view_status", &json!({})).is_none() && t.refusal("mobile_view_status", &json!({})).is_none());
}

#[test]
fn the_mobile_view_is_off_for_every_device_until_it_is_switched_on_and_on_gives_read_and_answer_only() {
    let (t, f) = tools(true);
    let s = t.call("mobile_view_status", &json!({})).unwrap();
    assert!(s.contains("1. Maya's phone: off") && s.contains("2. Old tablet: off"), "{s}");
    let p = t.preview("mobile_view", &json!({"device": "Old tablet", "on": true})).unwrap();
    assert!(p.contains("Old tablet") && p.contains("off now") && p.contains("would be on") && p.contains("may not pause or stop work or answer approval cards"), "{p}");
    let r = t.call("mobile_view", &json!({"device": "Old tablet", "on": true})).unwrap();
    assert!(r.contains("on for Old tablet") && r.contains("read your work") && r.contains("write to your agents") && r.contains("mobile_scopes"), "{r}");
    assert_eq!(held(&f, "d2"), ["work.read", "work.answer"]);
    assert!(held(&f, "d1").is_empty(), "the other device is untouched");
    let s = t.call("mobile_view_status", &json!({})).unwrap();
    assert!(s.contains("2. Old tablet: on (work.read, work.answer)") && s.contains("1. Maya's phone: off"), "{s}");
    // off takes everything, also what was given one by one
    t.call("mobile_scopes", &json!({"device": "2", "control": true})).unwrap();
    assert_eq!(held(&f, "d2"), ["work.read", "work.answer", "work.control"]);
    let r = t.call("mobile_view", &json!({"device": "2", "on": false})).unwrap();
    assert!(r.contains("off for Old tablet") && r.contains("Remote screen"), "{r}");
    assert!(held(&f, "d2").is_empty());
    // on again is the default again
    t.call("mobile_view", &json!({"device": "2", "on": true})).unwrap();
    assert_eq!(held(&f, "d2"), ["work.read", "work.answer"]);
    let log = f.log.lock().unwrap().join("\n");
    assert!(log.contains("settings.client_mobile_view on Old tablet d2 (chat)") && log.contains("settings.client_mobile_view off Old tablet d2 (chat)"), "{log}");
    // what is needed, and who may
    assert!(t.refusal("mobile_view", &json!({"device": "nobody", "on": true})).is_some());
    assert!(t.refusal("mobile_view", &json!({"device": "1"})).is_some(), "on is needed");
    assert!(t.refusal("mobile_view", &json!({"device": "1", "on": true})).is_none());
    let (t2, f2) = tools(false);
    assert!(t2.call("mobile_view_status", &json!({})).unwrap().contains("Only an administrator"));
    assert!(t2.refusal("mobile_view", &json!({"device": "1", "on": true})).unwrap().contains("Only an administrator"));
    assert!(t2.call("mobile_view", &json!({"device": "1", "on": true})).is_err());
    assert!(held(&f2, "d1").is_empty());
}

#[test]
fn control_and_approve_are_given_one_by_one_only_while_the_mobile_view_is_on_and_the_card_says_what_approve_means() {
    let (t, f) = tools(true);
    // not while the Mobile view is off for the device
    let no = t.refusal("mobile_scopes", &json!({"device": "1", "approve": true})).unwrap();
    assert!(no.contains("off for Maya's phone") && no.contains("mobile_view"), "{no}");
    assert!(t.call("mobile_scopes", &json!({"device": "1", "approve": true})).is_err());
    assert!(t.preview("mobile_scopes", &json!({"device": "1", "approve": true})).unwrap().starts_with("Cannot change it"));
    assert!(held(&f, "d1").is_empty());
    t.call("mobile_view", &json!({"device": "1", "on": true})).unwrap();
    // one of the two must be said
    assert!(t.refusal("mobile_scopes", &json!({"device": "1"})).unwrap().contains("control"));
    assert!(t.refusal("mobile_scopes", &json!({"device": "nobody", "control": true})).is_some());
    // the card says what the phone may do now, what it would, and what approve means
    let p = t.preview("mobile_scopes", &json!({"device": "1", "approve": true})).unwrap();
    assert!(p.contains("Maya's phone") && p.contains("Now it may: read your work") && p.contains("answer an agent's approval card") && p.contains("whoever holds this phone can allow what an agent asks to do on this computer"), "{p}");
    assert!(!p.contains("pause and stop running work"), "control was not asked for: {p}");
    // approve alone leaves control as it was; control alone leaves approve as it was
    let r = t.call("mobile_scopes", &json!({"device": "1", "approve": true})).unwrap();
    assert!(r.contains("Maya's phone") && r.contains("answer an agent's approval card"), "{r}");
    assert_eq!(held(&f, "d1"), ["work.read", "work.answer", "work.approve"]);
    t.call("mobile_scopes", &json!({"device": "1", "control": true})).unwrap();
    assert_eq!(held(&f, "d1"), ["work.read", "work.answer", "work.control", "work.approve"]);
    t.call("mobile_scopes", &json!({"device": "1", "approve": false})).unwrap();
    assert_eq!(held(&f, "d1"), ["work.read", "work.answer", "work.control"]);
    t.call("mobile_scopes", &json!({"device": "1", "control": false, "approve": false})).unwrap();
    assert_eq!(held(&f, "d1"), ["work.read", "work.answer"], "read and answer are the switch's, never this tool's");
    let log = f.log.lock().unwrap().join("\n");
    assert!(log.contains("settings.client_mobile_scopes work.read,work.answer,work.approve Maya's phone d1 (chat)"), "{log}");
    let (t2, _) = tools(false);
    assert!(t2.call("mobile_scopes", &json!({"device": "1", "approve": true})).is_err());
    assert!(t2.refusal("mobile_scopes", &json!({"device": "1", "approve": true})).unwrap().contains("Only an administrator"));
}

// F-MOB-124: the phone's background watching, seen from the computer. The status is free and says only names and on/off; the change asks every time
// and is the person's own mute: it never gives or takes a Mobile view scope.
#[test]
fn the_notification_status_is_free_names_no_work_and_the_mute_asks_every_time_without_touching_the_scopes() {
    let (t, f) = tools(true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!((risk("mobile_notifications"), risk("mobile_notifications_set")), (Risk::Safe, Risk::Ask));
    assert!(is_device_tool("mobile_notifications") && is_device_tool("mobile_notifications_set"));
    assert!(t.grant_blocker("mobile_notifications_set", &json!({})).is_some() && !t.pre_approved("mobile_notifications_set") && !t.approved_always("mobile_notifications_set"));
    f.set_mobile_scopes("d1", &["work.read", "work.answer"]).unwrap();
    let said = t.call("mobile_notifications", &json!({})).unwrap();
    assert!(said.contains("Maya's phone") && said.contains("may be told when an agent waits") && said.contains("Old tablet") && said.contains("Mobile view is off"), "{said}");
    assert!(!said.contains("work.read"), "scope words are not the status: {said}");
    // mute: previewed in words, refused for a device nobody knows, done with an audit line by names only
    assert!(t.preview("mobile_notifications_set", &json!({"device": "Maya's phone", "on": false})).unwrap().contains("Maya's phone"));
    assert!(t.refusal("mobile_notifications_set", &json!({"device": "nobody", "on": false})).is_some());
    assert!(t.refusal("mobile_notifications_set", &json!({"device": "1"})).unwrap().contains("on: true"));
    let done = t.call("mobile_notifications_set", &json!({"device": "1", "on": false})).unwrap();
    assert!(done.contains("switched off") && f.notify_muted("d1") && f.mobile_scopes("d1") == ["work.read", "work.answer"], "{done}");
    assert!(t.call("mobile_notifications", &json!({})).unwrap().contains("switched off on this computer"));
    assert!(f.log.lock().unwrap().iter().any(|l| l.starts_with("settings.client_mobile_notify off Maya's phone d1")), "{:?}", f.log.lock().unwrap());
    t.call("mobile_notifications_set", &json!({"device": "1", "on": true})).unwrap();
    assert!(!f.notify_muted("d1"));
}

#[test]
fn only_an_administrator_changes_the_mute_and_turning_it_on_for_a_device_without_the_mobile_view_says_so() {
    let (t, f) = tools(false);
    assert!(t.refusal("mobile_notifications_set", &json!({"device": "1", "on": false})).unwrap().contains("administrator"));
    assert!(t.call("mobile_notifications", &json!({})).unwrap().contains("administrator"));
    let (t, f2) = tools(true);
    let said = t.call("mobile_notifications_set", &json!({"device": "2", "on": true})).unwrap();
    assert!(said.contains("Mobile view is off for Old tablet") && !f2.notify_muted("d2"), "{said}");
    drop(f);
}
