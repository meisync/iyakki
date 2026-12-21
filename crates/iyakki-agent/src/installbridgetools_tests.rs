//! The install bridge's chat tools over a fake backend: what is free, what asks, the card, the checked arguments, the not-connected words.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::installbridgetools::*;

struct Empty;
impl Tools for Empty {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &Value) -> Result<String, String> {
        Err(format!("unknown {name}"))
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        name.into()
    }
}

#[derive(Default)]
struct RecordingBackend {
    started: Mutex<Vec<(String, StartRequest)>>,
    cancelled: Mutex<Vec<(String, String)>>,
}
impl Backend for RecordingBackend {
    fn status(&self) -> String {
        "2 jobs".into()
    }
    fn tree(&self) -> String {
        "app (App) queued\n  lib (Library) queued".into()
    }
    fn start(&self, who: &str, r: &StartRequest) -> Result<String, String> {
        self.started.lock().unwrap().push((who.into(), r.clone()));
        Ok(format!("Queued {}.", r.id))
    }
    fn cancel(&self, who: &str, id: &str) -> Result<String, String> {
        self.cancelled.lock().unwrap().push((who.into(), id.into()));
        Ok(format!("Cancelled {id}."))
    }
}

fn rig() -> (InstallTools, Arc<RecordingBackend>) {
    let f = Arc::new(RecordingBackend::default());
    (InstallTools::new(Arc::new(Empty), f.clone(), "alice"), f)
}

#[test]
fn status_and_tree_are_free_and_start_and_cancel_ask_every_time() {
    let (t, f) = rig();
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!((risk("install_status"), risk("install_tree"), risk("install_start"), risk("install_cancel")), (Risk::Safe, Risk::Safe, Risk::Ask, Risk::Ask));
    assert!(defs.iter().all(|d| d.spec.description.len() < 300));
    assert_eq!(t.call("install_status", &json!({})).unwrap(), "2 jobs");
    assert!(t.call("install_tree", &json!({})).unwrap().contains("  lib (Library)"));
    assert!(f.started.lock().unwrap().is_empty());
    for n in ["install_start", "install_cancel"] {
        assert!(is_ask_always_install_tool(n));
    }
    assert!(!is_ask_always_install_tool("install_status") && is_install_tool("install_tree") && !is_install_tool("pdf_info"));
}

#[test]
fn start_checks_its_arguments_shows_a_card_and_passes_who_asked() {
    let (t, f) = rig();
    let args = json!({"id": "ffmpeg", "title": "Media tools", "steps": ["download", "check", "unpack"], "needs": ["base"]});
    let card = t.preview("install_start", &args).unwrap();
    assert!(card.contains("Media tools") && card.contains("3 steps") && card.contains("base"), "{card}");
    assert!(t.describe("install_start", &args).contains("ffmpeg"));
    assert!(f.started.lock().unwrap().is_empty(), "asking changes nothing");
    assert_eq!(t.call("install_start", &args).unwrap(), "Queued ffmpeg.");
    let (who, r) = f.started.lock().unwrap()[0].clone();
    assert_eq!(who, "alice");
    assert_eq!((r.id.as_str(), r.start, r.steps.len(), r.needs.clone()), ("ffmpeg", false, 3, vec!["base".to_string()]));
    // a start-up job, defaults
    t.call("install_start", &json!({"id": "svc", "kind": "start", "steps": ["boot"]})).unwrap();
    assert!(f.started.lock().unwrap()[1].1.start);
    for bad in [json!({}), json!({"id": "Bad Id!", "steps": ["a"]}), json!({"id": "x", "steps": []}), json!({"id": "x"}), json!({"id": "x", "steps": ["a"], "kind": "fly"}), json!({"id": "x", "steps": ["a"], "needs": "base"}), json!({"id": "x", "steps": [1]}), json!({"id": "x", "steps": vec!["s"; 21]})] {
        assert!(t.refusal("install_start", &bad).is_some(), "{bad}");
        assert!(t.call("install_start", &bad).is_err(), "{bad}");
    }
    assert_eq!(f.started.lock().unwrap().len(), 2);
}

#[test]
fn cancel_names_the_job_on_its_card_and_passes_who_asked() {
    let (t, f) = rig();
    let args = json!({"id": "ffmpeg"});
    assert!(t.preview("install_cancel", &args).unwrap().contains("ffmpeg"));
    assert!(t.refusal("install_cancel", &json!({})).is_some());
    assert!(t.call("install_cancel", &json!({})).is_err());
    assert_eq!(t.call("install_cancel", &args).unwrap(), "Cancelled ffmpeg.");
    assert_eq!(f.cancelled.lock().unwrap()[0], ("alice".to_string(), "ffmpeg".to_string()));
}

#[test]
fn other_tools_pass_through_and_the_tools_are_not_listed_twice() {
    let (t, _) = rig();
    assert!(t.call("pdf_info", &json!({})).is_err());
    let again = InstallTools::new(Arc::new(InstallTools::new(Arc::new(Empty), Arc::new(RecordingBackend::default()), "a")), Arc::new(RecordingBackend::default()), "a");
    assert_eq!(again.defs().iter().filter(|d| d.spec.name == "install_start").count(), 1);
}

#[test]
fn before_the_core_connects_a_bridge_the_tools_say_so_in_words() {
    // the slot is process-wide and this is the only test that reads it before connect
    let s = SlotBackend;
    let words = s.status();
    assert!(words.contains("not running"), "{words}");
    assert!(s.tree().contains("not running"));
    assert!(s.start("a", &StartRequest { id: "x".into(), title: "X".into(), start: false, steps: vec!["s".into()], needs: vec![] }).unwrap_err().contains("not running"));
    assert!(s.cancel("a", "x").unwrap_err().contains("not running"));
}
