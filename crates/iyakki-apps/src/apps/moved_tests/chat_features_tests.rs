// F-IDE-89: the chat tools of the Features screen's ledger, `features_status` (free) and `features_set` (asks). Written before the module
// (red first). They go through the facade getter `host_probe().feature_ledger(..)` for the signed-in person, never the agent's data folder
// by a path of its own, and the ask card never repeats the typed text.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_features::*;

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_shared::agent::Tools;
use iyakki_shared::featureledger::{fold, FeatureStore};
use iyakki_shared::featureledger_auto::{record_start, StartInfo};
use iyakki_shared::settingstools::SettingsTools;
use std::sync::Arc;

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

fn tools(tag: &str) -> (SettingsTools, std::path::PathBuf, String) {
    let cx = crate::apps::tests::cx_with_admin_store(tag);
    let user = cx.session.user.clone();
    let dir = cx.data_dir().to_path_buf();
    let store = iyakki_agent::featuretools::open_person_ledger(&dir, &user).unwrap();
    record_start(&*store, &StartInfo { feature: "F-T-1".into(), title: "A title".into(), summary: "s".into(), branch: "b/t".into(), base: None, agent_kind: "claude-code".into(), model: None, session: None, boot: "b1".into() }, 10).unwrap();
    let env = Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    (t, dir, user)
}

#[test]
fn the_status_is_free_the_set_asks_and_the_prompt_rule_names_both() {
    let (t, _, _) = tools("features-chat-risk");
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    assert_eq!(risk("features_status"), Risk::Safe);
    assert_eq!(risk("features_set"), Risk::Ask);
    assert!(PROMPT_RULE.contains("features_status") && PROMPT_RULE.contains("features_set"));
    let s = t.call("features_status", &json!({})).unwrap();
    assert!(s.contains("F-T-1") && s.contains("A title"), "{s}");
}

#[test]
fn a_park_through_the_set_tool_is_written_to_the_persons_ledger_and_the_card_never_repeats_the_reason() {
    let (t, dir, user) = tools("features-chat-park");
    let card = t.describe("features_set", &json!({"action": "park", "feature": "F-T-1", "text": "a private reason"}));
    assert!(card.contains("F-T-1") && !card.contains("private"), "{card}");
    let r = t.call("features_set", &json!({"action": "park", "feature": "F-T-1", "text": "a private reason"})).unwrap();
    assert!(r.contains("Parked"), "{r}");
    let store = iyakki_agent::featuretools::open_person_ledger(&dir, &user).unwrap();
    assert!(format!("{:?}", fold(&store.events("F-T-1").unwrap()).merge).contains("Parked"));
}

#[test]
fn a_bad_action_an_unknown_feature_and_a_missing_reason_are_refused_in_words() {
    let (t, _, _) = tools("features-chat-bad");
    assert!(t.call("features_set", &json!({"action": "delete", "feature": "F-T-1"})).unwrap_err().contains("action"));
    assert!(t.call("features_set", &json!({"action": "park", "feature": "F-NOPE-1", "text": "x"})).unwrap_err().contains("not in the ledger"));
    assert!(t.call("features_set", &json!({"action": "park", "feature": "F-T-1"})).is_err(), "a park needs its reason");
}
