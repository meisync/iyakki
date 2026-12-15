//! The chat tools for the keyless services over a fake transport: reads are free, the three changes ask every time, enabling and choosing
//! never ride on Auto mode or a session grant, and nothing is sent before the card was approved.

use std::sync::{Arc, Mutex};

use iyakki_proxy::{Upstream, UpstreamResponse};
use serde_json::json;

use crate::agent::{Risk, Tools};
use crate::keylessmodels::Keyless;
use crate::keylesstools::*;

struct Fake(Mutex<Vec<String>>);
impl Upstream for Fake {
    fn request(&self, m: &str, u: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        self.0.lock().unwrap().push(format!("{m} {u}"));
        Ok(UpstreamResponse { status: 200, body: br#"{"data":[{"id":"a/b:free"},{"id":"c/d"}]}"#.to_vec() })
    }
}

fn rig(tag: &str) -> (KeylessTools, Arc<Fake>) {
    let dir = std::env::temp_dir().join(format!("iyakki-keyless-tools-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = Arc::new(Fake(Mutex::new(Vec::new())));
    let kl = Keyless::new(&dir, f.clone(), Arc::new(|_, _| {}), Arc::new(|| 1));
    (KeylessTools::new(Arc::new(crate::assign::tests_support::NoTools), kl, "alice"), f)
}

#[test]
fn reads_are_free_and_the_three_changes_ask_every_time_and_cannot_be_remembered() {
    let (t, _) = rig("risk");
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk);
    assert_eq!((risk("keyless_list"), risk("keyless_models")), (Some(Risk::Safe), Some(Risk::Safe)));
    for n in ASK_TOOLS {
        assert_eq!(risk(n), Some(Risk::Ask), "{n}");
        assert!(!t.pre_approved(n) && !t.approved_always(n), "{n}");
        assert!(t.grant_blocker(n, &json!({})).is_some(), "{n}: never covered by a session grant");
    }
    for n in ["keyless_enable", "keyless_choose"] {
        assert!(crate::agent::hard_ask(n, &json!({})).is_some(), "{n}: asks even in Auto mode");
    }
}

#[test]
fn nothing_is_sent_until_the_card_is_approved_and_the_card_is_the_consent_text() {
    let (t, f) = rig("card");
    let a = json!({"service": "kilo"});
    assert!(t.call("keyless_list", &json!({})).unwrap().contains("off"));
    let card = t.preview("keyless_enable", &a).unwrap();
    assert!(card.contains("leave this computer") && card.contains("200 requests an hour"), "{card}");
    assert!(t.call("keyless_models", &a).unwrap_err().contains("agree"), "the list is not asked before the yes");
    assert!(f.0.lock().unwrap().is_empty());
    // the call of an ask tool runs only after the person approved its card
    assert!(t.call("keyless_enable", &a).unwrap().contains("on"));
    assert_eq!(t.call("keyless_models", &a).unwrap(), "Kilo AI Gateway offers 1 model(s):\na/b:free");
    t.call("keyless_choose", &json!({"service": "kilo", "model": "a/b:free"})).unwrap();
    assert!(t.call("keyless_list", &json!({})).unwrap().contains("chosen a/b:free"));
    t.call("keyless_disable", &a).unwrap();
    assert!(t.call("keyless_models", &a).is_err());
    assert_eq!(f.0.lock().unwrap().len(), 1);
}

#[test]
fn a_bad_service_or_a_key_is_refused_before_anyone_is_asked() {
    let (t, _) = rig("bad");
    assert!(t.refusal("keyless_enable", &json!({"service": "nowhere"})).is_some());
    assert!(t.refusal("keyless_enable", &json!({})).is_some());
    assert!(t.refusal("keyless_choose", &json!({"service": "kilo", "model": "sk-abcdefghijklmnop123456"})).is_some(), "a key is never taken");
    assert!(t.refusal("keyless_enable", &json!({"service": "ovh"})).is_none());
}
