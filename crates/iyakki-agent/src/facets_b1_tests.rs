//! The real implementation of the b1 facets answers from the agent (F-SPLIT-03).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{AgentFacetsB1, AiMachine, HeaderValues};
use iyakki_shared::aiprofile::Vis;

use crate::agentapi_gen::AgentApiImpl;

fn tmp(tag: &str) -> PathBuf {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-b1-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_real_scene_facet_reads_hosts_and_asks_for_links_like_the_module() {
    let a = AgentApiImpl;
    assert_eq!(a.scene().host_of("https://pics.example.org/a/b.png?x=1"), "pics.example.org");
    assert_eq!(a.scene().asks_for_link("no link here", 2), crate::scene::reply::asks_for_link("no link here", 2));
}

#[test]
fn the_real_build_facet_says_no_for_a_map_without_this_version() {
    let a = AgentApiImpl;
    assert!(a.av_build().consent("").is_err());
}

#[test]
fn the_build_request_is_recorded_by_the_core_in_its_data_folder_and_the_api_default_says_unavailable() {
    // the Store (a separate program) asks over the facet; before this the call was the quiet default and the card said "unavailable"
    let d = tmp("buildreq");
    crate::facets_b1::request_build_in(Some(&d), &d.join("unused-device-folder")).unwrap();
    assert!(crate::avbuild::take_request(&d), "the marker is there once");
    assert!(!crate::avbuild::take_request(&d), "and only once");
    assert!(!d.join("unused-device-folder").exists(), "a tenant's folder wins and the device folder is left alone");
    // KI-47003: the device core has no tenant variable; it records in its own data folder, which does not have `addons` yet
    let root = iyakki_testkit::TestRoot::new("qibuild");
    let device = root.join("var-lib-iyakki");
    assert!(!device.exists(), "the folder is not there before the request (the real /var/lib/iyakki/addons did not exist either)");
    crate::facets_b1::request_build_in(None, &device).expect("a core without a tenant folder uses its own data folder");
    assert!(device.join("addons").join(".build-request").is_file(), "the marker is written where the install job reads it");
    assert!(crate::avbuild::take_request(&device), "the install job takes it once");
    assert!(!crate::avbuild::take_request(&device));
    // the folder the real facet chooses without the variable is the system's data folder
    assert_eq!(crate::facets_b1::core_data_dir(None), crate::webengine::package_data_dir());
    assert_eq!(crate::facets_b1::core_data_dir(Some(std::path::PathBuf::from("/srv/tenant"))), std::path::PathBuf::from("/srv/tenant"));
    struct Quiet;
    impl iyakki_agent_api::AvBuildFacet for Quiet {}
    assert!(iyakki_agent_api::AvBuildFacet::request_build(&Quiet).unwrap_err().starts_with("unavailable"));
}

#[test]
fn the_real_ai_machine_shows_an_unknown_item_and_names_hidden_ones_by_id() {
    let m = crate::aiprofile::this_machine(0);
    assert_eq!(AiMachine::visibility(&m, "no-such-item", false), Vis::Show);
    for (id, _) in AiMachine::hidden_items(&m) {
        assert!(crate::quickinstall::Item::parse(&id).is_some(), "{id}");
    }
}

struct Mem(Mutex<std::collections::HashMap<String, String>>);
impl HeaderValues for Mem {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, v: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(id.into(), v.into());
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
}

#[test]
fn the_real_header_store_keeps_rules_in_a_file_and_values_behind_the_trait() {
    let _rules = iyakki_testkit::process_lock(iyakki_testkit::names::BROWSER_HEADERS);
    let a = AgentApiImpl;
    let dir = tmp("hdr");
    let s = a.browser_headers().open(&dir.join("rules.json"), Arc::new(Mem(Default::default())));
    assert!(s.list().is_empty());
    let r = iyakki_shared::browserheaders::HeaderRule { id: String::new(), name: "Token".into(), header: "X-Demo".into(), domains: "example.org".into(), prefix: String::new(), path_regex: String::new(), enabled: true, ack: false };
    let added = s.add(r, "secret").unwrap();
    assert_eq!(s.list().len(), 1);
    assert_eq!(s.activate(), 0, "the one enabled rule compiled");
    assert!(s.set_enabled(&added.id, false).is_ok());
    assert!(s.delete(&added.id).is_ok() && s.list().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_real_context_facet_ignores_ordinary_text_and_refuses_a_foreign_undo() {
    let a = AgentApiImpl;
    assert!(a.context_intent().detect("what is the weather").is_none());
    let foreign = iyakki_agent_api::ContextUndo(Arc::new(1u8));
    assert!(a.context_intent().undo(&std::env::temp_dir(), &foreign).is_err());
}

#[test]
fn the_real_registry_facet_is_the_process_wide_one() {
    let a = AgentApiImpl;
    let reg = a.sound_hold_registry();
    reg.announce("b1-test", Arc::new(|| Some("a test player".to_string())), Arc::new(|| {}));
    assert_eq!(crate::soundhold::global().holds("b1-test").as_deref(), Some("a test player"));
    assert!(a.sound_hold_registry().conflict_for_new_player("other", false).is_some());
    reg.forget("b1-test");
    assert!(crate::soundhold::global().holds("b1-test").is_none());
}

#[test]
fn the_real_host_engine_facet_speaks_directly_only_for_engines_that_do() {
    let a = AgentApiImpl;
    assert!(a.host_engines().direct("piper", None, None).is_none(), "piper makes a file, it does not speak by itself");
    assert!(a.host_engines().direct("no-such-engine", None, None).is_none());
}

#[test]
fn the_real_story_reader_starts_idle() {
    let a = AgentApiImpl;
    let r = a.story().new_reader();
    assert!(!r.is_active());
    assert_eq!(r.status(), iyakki_shared::story::Status::Idle);
}
