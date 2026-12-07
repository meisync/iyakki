//! The chat tools of the clipboard list (`mobile_clipboard`, `mobile_clipboard_send`, `mobile_clipboard_set`, F-MOB-10).
use super::devicetools::*;
use super::permission_capability;
use crate::agent::{Risk, Tools};
use serde_json::json;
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
    rows: Mutex<Vec<Row>>,
    log: Mutex<Vec<String>>,
    sent: Mutex<Vec<String>>,
    looked: Mutex<Vec<Option<String>>>,
    online: Mutex<Vec<String>>,
}
impl Backend for Fake {
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn enabled(&self) -> bool {
        true
    }
    fn devices(&self) -> Vec<Row> {
        self.rows.lock().unwrap().clone()
    }
    fn set(&self, id: &str, perm: &str, on: bool) -> Result<(), String> {
        let cap = permission_capability(perm).ok_or("no")?.to_string();
        let mut rows = self.rows.lock().unwrap();
        let r = rows.iter_mut().find(|r| r.id == id).ok_or("no device")?;
        r.holds.retain(|h| *h != cap);
        if on {
            r.holds.push(cap);
        }
        Ok(())
    }
    fn revoke(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn audit(&self, a: &str, d: &str) {
        self.log.lock().unwrap().push(format!("{a} {d}"));
    }
    fn online(&self, id: &str) -> bool {
        self.online.lock().unwrap().iter().any(|o| o == id)
    }
    fn clip_items(&self) -> Vec<(u32, usize, &'static str)> {
        vec![(2, 11, "phone"), (1, 5, "computer")]
    }
    fn find_computers(&self, subnet: Option<&str>) -> Result<String, String> {
        self.looked.lock().unwrap().push(subnet.map(str::to_string));
        Ok("Found 1 computer.\nDesk  10.8.0.2:8443".into())
    }
    fn clip_send(&self, text: &str) -> Result<u32, String> {
        if text.contains('\0') {
            return Err("This is not plain text, so it is not sent.".into());
        }
        self.sent.lock().unwrap().push(text.to_string());
        Ok(3)
    }
}

fn tools(admin: bool) -> (DeviceTools, Arc<Fake>) {
    let rows = vec![
        Row { id: "d1".into(), name: "Maya's phone".into(), by: "root".into(), last_seen: 0, holds: vec!["clipboard.sync".into()] },
        Row { id: "d2".into(), name: "Old tablet".into(), by: "root".into(), last_seen: 0, holds: vec![] },
    ];
    let f = Arc::new(Fake { admin, rows: Mutex::new(rows), log: Mutex::new(vec![]), sent: Mutex::new(vec![]), looked: Mutex::new(vec![]), online: Mutex::new(vec![]) });
    (DeviceTools::new(Arc::new(Nothing), f.clone()), f)
}

#[test]
fn the_status_is_free_and_the_send_and_the_switch_ask_every_time() {
    let (t, _) = tools(true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!(risk("mobile_clipboard"), Risk::Safe);
    assert_eq!(risk("mobile_clipboard_send"), Risk::Ask);
    assert_eq!(risk("mobile_clipboard_set"), Risk::Ask);
    for n in ["mobile_clipboard", "mobile_clipboard_send", "mobile_clipboard_set"] {
        assert!(is_device_tool(n), "{n}");
    }
    // a person's standing grant never covers the two that ask
    assert!(t.grant_blocker("mobile_clipboard_send", &json!({})).is_some());
    assert!(t.grant_blocker("mobile_clipboard_set", &json!({})).is_some());
    assert!(!t.pre_approved("mobile_clipboard_send") && !t.approved_always("mobile_clipboard_set"));
}

#[test]
fn the_status_names_each_device_switch_and_the_items_by_size_and_origin_never_by_text() {
    let (t, _) = tools(true);
    let s = t.call("mobile_clipboard", &json!({})).unwrap();
    assert!(s.contains("Maya's phone") && s.contains("on"), "{s}");
    assert!(s.contains("Old tablet") && s.contains("off"), "{s}");
    assert!(s.contains("2 items") && s.contains("11 bytes") && s.contains("phone") && s.contains("computer"), "{s}");
    assert!(s.to_lowercase().contains("first") && s.to_lowercase().contains("card"), "the first-use card is said: {s}");
    let (t2, _) = tools(false);
    assert!(t2.call("mobile_clipboard", &json!({})).unwrap().contains("Only an administrator"));
}

#[test]
fn send_puts_a_text_in_the_computers_list_audited_by_size_and_refuses_empty_or_bad_text() {
    let (t, f) = tools(true);
    let r = t.call("mobile_clipboard_send", &json!({"text": "hello phone"})).unwrap();
    assert!(r.contains("11 bytes") && !r.contains("hello phone"), "{r}");
    assert_eq!(f.sent.lock().unwrap().as_slice(), ["hello phone"]);
    let log = f.log.lock().unwrap().join("\n");
    assert!(log.contains("client.clipboard.sync.chat_send") && log.contains("11 bytes") && !log.contains("hello phone"), "{log}");
    assert!(t.refusal("mobile_clipboard_send", &json!({"text": "  "})).is_some());
    assert!(t.refusal("mobile_clipboard_send", &json!({})).is_some());
    assert!(t.call("mobile_clipboard_send", &json!({"text": "a\u{0}b"})).is_err());
    let p = t.preview("mobile_clipboard_send", &json!({"text": "hello phone"})).unwrap();
    assert!(p.contains("hello phone") && p.contains("list"), "the person sees what would be sent: {p}");
    let (t2, f2) = tools(false);
    assert!(t2.call("mobile_clipboard_send", &json!({"text": "x"})).is_err());
    assert!(f2.sent.lock().unwrap().is_empty());
}

#[test]
fn set_switches_the_clipboard_for_one_device_and_says_the_first_use_asks_on_the_computer() {
    let (t, f) = tools(true);
    let r = t.call("mobile_clipboard_set", &json!({"device": "Old tablet", "on": true})).unwrap();
    assert!(r.contains("Old tablet") && r.contains("first") && r.to_lowercase().contains("card"), "{r}");
    assert!(f.rows.lock().unwrap().iter().find(|r| r.id == "d2").unwrap().holds.iter().any(|h| h == "clipboard.sync"));
    t.call("mobile_clipboard_set", &json!({"device": "1", "on": false})).unwrap();
    assert!(!f.rows.lock().unwrap().iter().find(|r| r.id == "d1").unwrap().holds.iter().any(|h| h == "clipboard.sync"));
    let log = f.log.lock().unwrap().join("\n");
    assert!(log.contains("settings.client_permission") && log.contains("clipboard.sync on") && log.contains("clipboard.sync off"), "{log}");
    assert!(t.refusal("mobile_clipboard_set", &json!({"device": "nobody", "on": true})).is_some());
    assert!(t.refusal("mobile_clipboard_set", &json!({"device": "1"})).is_some(), "on is needed");
    let p = t.preview("mobile_clipboard_set", &json!({"device": "Old tablet", "on": true})).unwrap();
    assert!(p.contains("Old tablet") && p.contains("on now"), "{p}");
    let (t2, _) = tools(false);
    assert!(t2.call("mobile_clipboard_set", &json!({"device": "1", "on": true})).is_err());
}

#[test]
fn find_computers_asks_first_refuses_a_public_range_and_audits_by_counts_only() {
    let (t, f) = tools(true);
    let defs = t.defs();
    assert_eq!(defs.iter().find(|d| d.spec.name == "find_computers").unwrap().risk, Risk::Ask, "it probes a network, so it asks");
    assert!(is_device_tool("find_computers"));
    assert!(t.grant_blocker("find_computers", &json!({})).is_some() && !t.pre_approved("find_computers"));
    assert!(t.refusal("find_computers", &json!({"subnet": "8.8.8.0/24"})).unwrap().contains("Only private"));
    assert!(t.refusal("find_computers", &json!({"subnet": "10.0.0.0/16"})).unwrap().contains("too many"));
    assert!(t.refusal("find_computers", &json!({"subnet": "nonsense"})).is_some());
    assert!(t.refusal("find_computers", &json!({"subnet": "10.8.0.0/24"})).is_none());
    let p = t.preview("find_computers", &json!({"subnet": "10.8.0.0/24"})).unwrap();
    assert!(p.contains("10.8.0.0/24") && p.contains("read-only") && p.contains("does not pair"), "{p}");
    assert!(t.preview("find_computers", &json!({"subnet": "8.8.8.0/24"})).unwrap().starts_with("Cannot look"));
    // the fake backend answers; the tool passes the range through and says nothing is recorded
    let r = t.call("find_computers", &json!({"subnet": "10.8.0.0/24"})).unwrap();
    assert!(r.contains("Found 1 computer"), "{r}");
    assert_eq!(f.looked.lock().unwrap().as_slice(), [Some("10.8.0.0/24".to_string())]);
    let (t2, f2) = tools(false);
    assert!(t2.call("find_computers", &json!({})).is_err());
    assert!(f2.looked.lock().unwrap().is_empty());
}

// ---- the phone's Files (F-MOB-70)

#[test]
fn the_files_status_is_free_names_each_device_level_and_the_file_server_and_the_set_asks_every_time() {
    let (t, f) = tools(true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!(risk("mobile_files"), Risk::Safe);
    assert_eq!(risk("mobile_files_set"), Risk::Ask);
    assert!(is_device_tool("mobile_files") && is_device_tool("mobile_files_set"));
    assert!(t.grant_blocker("mobile_files_set", &json!({})).is_some());
    assert!(!t.pre_approved("mobile_files_set") && !t.approved_always("mobile_files_set"));
    f.rows.lock().unwrap()[0].holds = vec!["files.client".into()];
    let s = t.call("mobile_files", &json!({})).unwrap();
    assert!(s.contains("File server of this computer: off"), "{s}");
    assert!(s.contains("Maya's phone: read only") && s.contains("Old tablet: off"), "{s}");
    assert!(s.to_lowercase().contains("every file still asks"), "{s}");
    let (t2, _) = tools(false);
    assert!(t2.call("mobile_files", &json!({})).unwrap().contains("Only an administrator"));
}

#[test]
fn setting_a_files_level_switches_the_two_permissions_audits_without_names_of_files_and_refuses_a_bad_level() {
    let (t, f) = tools(true);
    let r = t.call("mobile_files_set", &json!({"device": "Old tablet", "level": "readwrite"})).unwrap();
    assert!(r.contains("browse, download and save") && r.contains("asks on this computer's screen"), "{r}");
    let holds = |f: &Fake, n: &str| f.rows.lock().unwrap().iter().find(|r| r.name == n).unwrap().holds.clone();
    assert!(holds(&f, "Old tablet").contains(&"files.client".to_string()) && holds(&f, "Old tablet").contains(&"files.client.write".to_string()));
    t.call("mobile_files_set", &json!({"device": "Old tablet", "level": "read"})).unwrap();
    let h = holds(&f, "Old tablet");
    assert!(h.contains(&"files.client".to_string()) && !h.contains(&"files.client.write".to_string()), "{h:?}");
    t.call("mobile_files_set", &json!({"device": "Old tablet", "level": "off"})).unwrap();
    assert!(holds(&f, "Old tablet").iter().all(|h| !h.starts_with("files.")));
    assert!(f.log.lock().unwrap().iter().any(|l| l.contains("settings.client_permission") && l.contains("files readwrite")));
    assert!(t.refusal("mobile_files_set", &json!({"device": "Old tablet", "level": "all"})).unwrap().contains("level"));
    assert!(t.refusal("mobile_files_set", &json!({"device": "nobody", "level": "read"})).is_some());
    let (t2, _) = tools(false);
    assert!(t2.refusal("mobile_files_set", &json!({"device": "Old tablet", "level": "read"})).unwrap().contains("administrator"));
    assert!(t.preview("mobile_files_set", &json!({"device": "Old tablet", "level": "read"})).unwrap().contains("would be read"));
}

#[test]
fn the_permission_table_has_the_two_files_switches_and_the_full_role_holds_both() {
    use crate::clientmedia::{role_caps, DEVICE_PERMISSIONS};
    assert_eq!(permission_capability("files.transfer"), Some("files.client"));
    assert_eq!(permission_capability("files.write"), Some("files.client.write"));
    assert!(DEVICE_PERMISSIONS.iter().any(|p| p.0 == "files.write"));
    let full = role_caps("full").unwrap();
    assert!(full.contains(&"files.client") && full.contains(&"files.client.write"));
    assert!(!role_caps("presenter").unwrap().iter().any(|c| c.starts_with("files.")), "files stay off for every role but full");
}

// ---- F-SET-131 (lane set-b, test first): the device list says who is online now ----

#[test]
fn the_device_list_says_online_now_or_offline_with_the_last_seen_time() {
    let (t, f) = tools(true);
    f.online.lock().unwrap().push("d1".into());
    let s = t.call("client_devices", &json!({})).unwrap();
    let line = |name: &str| s.lines().find(|l| l.contains(name)).unwrap_or_else(|| panic!("{name} in {s}")).to_string();
    assert!(line("Maya's phone").contains("online now") && !line("Maya's phone").contains("offline"), "{s}");
    assert!(line("Old tablet").contains("offline") && line("Old tablet").contains("last seen"), "{s}");
}
