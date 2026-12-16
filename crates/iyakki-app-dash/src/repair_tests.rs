//! F-SDK-7497 (added 2026-12-02): the other outcomes of the repair plan on the Sources page: Install (hand the person to Store -> Setup), Remove this source
//! (asks first) and the cluster that cannot be asked. To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-7497.
//! Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::dash::{DashPort, MemDash, SourceRepair};
use iyakki_ui_sdk::event::UiKey;

use super::edit_tests::{app, asked, has_control, has_text, host, press, tap, tap_last};
use super::*;

fn names(h: &mut iyakki_ui_sdk::host::Host<DashApp>) -> Vec<String> {
    h.record().a11y().iter().map(|n| n.name.clone()).collect()
}

#[test]
fn a_source_whose_service_is_not_installed_offers_install_and_remove_and_remove_asks_first() {
    let mem = MemDash::demo();
    mem.set_plan("prom", SourceRepair::NotInstalled { label: "Prometheus".into(), item: Some("prometheus".into()) });
    let mut h = host(&mem);
    h.app.open_sources();
    // the first source has no plan: no Install; KI-22002: any source can be removed, so Remove is there
    assert!(!has_control(&h.record(), "Install Prometheus") && has_control(&h.record(), "Remove this source"));
    press(&mut h, UiKey::Down);
    let n = names(&mut h);
    assert!(n.iter().any(|x| x == "Install Prometheus") && n.iter().any(|x| x == "Remove this source") && !n.iter().any(|x| x == "Use cluster address"), "{n:?}");
    // Install hands the person to Store, Setup, with the item chosen: it asks the shell to open it and changes nothing here
    assert!(h.app.take_request().is_none());
    tap(&mut h, "Install Prometheus");
    assert_eq!(h.app.take_request(), Some(("store".to_string(), "setup:prometheus".to_string())));
    assert!(h.app.take_request().is_none(), "the request is taken once");
    // Remove asks first, names the source, and nothing happens before the yes
    tap(&mut h, "Remove this source");
    assert!(h.app.asking());
    assert!(has_text(&h.record(), "Prometheus (lab)"), "{:?}", h.record().texts());
    assert!(asked(&mem, "remove_source").is_empty());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking() && asked(&mem, "remove_source").is_empty());
    tap(&mut h, "Remove this source");
    tap_last(&mut h, "Remove the source");
    assert_eq!(asked(&mem, "remove_source"), vec!["remove_source prom".to_string()]);
    assert!(h.app.status().is_some_and(|s| s.1), "{:?}", h.app.status());
    assert!(h.app.status().is_some_and(|s| s.0.contains("removed")), "{:?}", h.app.status());
    let left = h.record().texts().iter().filter(|t| t.contains("Prometheus (lab)")).count();
    assert_eq!(left, 1, "only the status sentence names it now, the row is gone: {:?}", h.record().texts());
    assert!(!mem.clone().sources().unwrap().iter().any(|s| s.id == "prom"));
}

#[test]
fn a_source_with_no_setup_item_offers_only_remove_and_an_unreachable_cluster_says_why_in_words() {
    let mem = MemDash::demo();
    mem.set_plan("prom", SourceRepair::NotInstalled { label: "Files".into(), item: None });
    let mut h = host(&mem);
    h.app.open_sources();
    press(&mut h, UiKey::Down);
    let n = names(&mut h);
    assert!(n.iter().any(|x| x == "Remove this source") && !n.iter().any(|x| x.starts_with("Install")), "{n:?}");
    let down = MemDash::demo();
    down.set_plan("prom", SourceRepair::NoCluster("k3s is not running".into()));
    let mut d = host(&down);
    d.app.open_sources();
    press(&mut d, UiKey::Down);
    let l = d.record();
    assert!(has_text(&l, "k3s is not running"), "{:?}", l.texts());
    // KI-22002: a cluster that cannot be asked still leaves the source removable
    assert!(has_control(&l, "Remove this source") && !has_control(&l, "Use cluster address"));
}

#[test]
fn the_chat_tool_removes_a_source_after_asking_and_a_second_call_finds_it_gone() {
    let (mut a, mem) = app();
    mem.set_plan("prom", SourceRepair::NotInstalled { label: "Prometheus".into(), item: Some("prometheus".into()) });
    let spec = crate::chat_tools::tool_specs().into_iter().find(|t| t.name == "dash_remove_source").expect("the tool exists");
    assert!(spec.ask, "removing a source asks");
    let ok = a.run_tool("dash_remove_source", r#"{"id":"prom"}"#).unwrap();
    assert!(ok.contains("prom"), "{ok}");
    assert_eq!(asked(&mem, "remove_source"), vec!["remove_source prom".to_string()]);
    assert!(a.run_tool("dash_remove_source", r#"{"id":"prom"}"#).is_err(), "gone already");
}

/// KI-22002 (2026-12-15): a `cluster://` source (or any source with no plan, working or failed) can be removed from the screen, after the question.
#[test]
fn any_source_can_be_removed_from_the_screen_with_no_plan_for_it() {
    let mem = MemDash::demo();
    let id = mem.clone().sources().unwrap()[0].id.clone();
    assert_eq!(mem.clone().repair_plan(&id).unwrap(), SourceRepair::None, "the demo source has no plan");
    let mut h = host(&mem);
    h.app.open_sources();
    assert!(has_control(&h.record(), "Remove this source"));
    tap(&mut h, "Remove this source");
    assert!(h.app.asking());
    assert!(asked(&mem, "remove_source").is_empty(), "nothing happens before the yes");
    tap_last(&mut h, "Remove the source");
    assert_eq!(asked(&mem, "remove_source"), vec![format!("remove_source {id}")]);
    assert!(!mem.clone().sources().unwrap().iter().any(|s| s.id == id));
}

#[test]
fn the_chat_tool_removes_a_source_that_has_no_plan() {
    let (mut a, mem) = app();
    let id = mem.clone().sources().unwrap()[0].id.clone();
    let ok = a.run_tool("dash_remove_source", &format!(r#"{{"id":"{id}"}}"#)).unwrap();
    assert!(ok.contains(&id), "{ok}");
    assert_eq!(asked(&mem, "remove_source"), vec![format!("remove_source {id}")]);
}
