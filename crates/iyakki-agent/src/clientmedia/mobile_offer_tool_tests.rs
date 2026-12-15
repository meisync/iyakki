//! The chat tools of the signed pairing offer (F-MOB-07): `mobile_offer` (hard ask, every time), `mobile_offers` (free), `mobile_offer_cancel` (asks).
use super::devicetools::*;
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
    open: Mutex<Vec<(String, String, i64)>>,
    log: Mutex<Vec<String>>,
}
impl Backend for Fake {
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn enabled(&self) -> bool {
        true
    }
    fn devices(&self) -> Vec<Row> {
        vec![]
    }
    fn set(&self, _: &str, _: &str, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn revoke(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn audit(&self, a: &str, d: &str) {
        self.log.lock().unwrap().push(format!("{a} {d}"));
    }
    fn offer_make(&self) -> Result<String, String> {
        self.open.lock().unwrap().push(("abcd0123abcd0123".into(), "ann".into(), 600));
        Ok("Offer for Kitchen (good 10 minutes, works once). Key 1a2b3c4d.. certificate AB:CD:EF:01.. - compare them on the phone.\nLink: https://k.local:8443/connect/m#SECRETBYTES".into())
    }
    fn offer_list(&self) -> Vec<(String, String, i64)> {
        self.open.lock().unwrap().clone()
    }
    fn offer_cancel(&self, id: &str) -> Result<bool, String> {
        let mut o = self.open.lock().unwrap();
        let n = o.len();
        o.retain(|r| r.0 != id);
        Ok(o.len() < n)
    }
}

fn tools(admin: bool) -> (DeviceTools, Arc<Fake>) {
    let f = Arc::new(Fake { admin, open: Mutex::new(vec![]), log: Mutex::new(vec![]) });
    (DeviceTools::new(Arc::new(Nothing), f.clone()), f)
}

#[test]
fn the_list_is_free_making_and_cancelling_ask_every_time_and_no_grant_covers_them() {
    let (t, _) = tools(true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!(risk("mobile_offers"), Risk::Safe);
    assert_eq!(risk("mobile_offer"), Risk::Ask);
    assert_eq!(risk("mobile_offer_cancel"), Risk::Ask);
    for n in ["mobile_offers", "mobile_offer", "mobile_offer_cancel"] {
        assert!(is_device_tool(n), "{n}");
    }
    for n in ["mobile_offer", "mobile_offer_cancel"] {
        assert!(t.grant_blocker(n, &json!({})).is_some() && !t.pre_approved(n) && !t.approved_always(n), "{n}");
    }
    assert!(t.grant_blocker("mobile_offers", &json!({})).is_none());
}

#[test]
fn making_an_offer_is_for_an_administrator_says_what_it_gives_on_the_card_and_is_audited_without_the_link() {
    let (t, f) = tools(true);
    let p = t.preview("mobile_offer", &json!({})).unwrap();
    assert!(p.contains("10 minutes") && p.contains("once") && p.contains("chat") && p.contains("anyone"), "{p}");
    let out = t.call("mobile_offer", &json!({})).unwrap();
    assert!(out.contains("Offer for Kitchen") && out.contains("Link: https://"), "{out}");
    let log = f.log.lock().unwrap().join("\n");
    assert!(log.contains("settings.client_offer") && log.contains("(chat)") && !log.contains("SECRETBYTES") && !log.contains("https://"), "{log}");
    let (t2, f2) = tools(false);
    assert!(t2.refusal("mobile_offer", &json!({})).unwrap().contains("administrator"));
    assert!(t2.call("mobile_offer", &json!({})).is_err());
    assert!(f2.open.lock().unwrap().is_empty());
}

#[test]
fn the_list_numbers_open_offers_never_shows_a_token_and_cancel_takes_the_number() {
    let (t, f) = tools(true);
    assert!(t.call("mobile_offers", &json!({})).unwrap().contains("No pairing offer is open"));
    t.call("mobile_offer", &json!({})).unwrap();
    let l = t.call("mobile_offers", &json!({})).unwrap();
    assert!(l.contains("1. ") && l.contains("ann") && l.contains("10 min") && !l.contains("SECRET"), "{l}");
    assert!(t.refusal("mobile_offer_cancel", &json!({"offer": 7})).unwrap().contains("no open offer number 7"));
    assert!(t.refusal("mobile_offer_cancel", &json!({})).is_some());
    assert!(t.preview("mobile_offer_cancel", &json!({"offer": 1})).unwrap().contains("ann"));
    let out = t.call("mobile_offer_cancel", &json!({"offer": 1})).unwrap();
    assert!(out.contains("cancelled"), "{out}");
    assert!(f.open.lock().unwrap().is_empty());
    assert!(f.log.lock().unwrap().iter().any(|l| l.starts_with("settings.client_offer_cancel") && l.contains("(chat)")));
    let (t2, _) = tools(false);
    assert!(t2.refusal("mobile_offer_cancel", &json!({"offer": 1})).unwrap().contains("administrator"));
    assert!(t2.call("mobile_offers", &json!({})).unwrap().contains("Only an administrator"));
}
