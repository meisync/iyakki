//! Tests of `CoreHandsOffPort` (F-IDE-84): the SDK's Hands-off port over the core's facet. The port only maps; a core with no settings is "unavailable", a
//! refusal of the core is its own sentence, the question is the core's, and the workspace path goes down whole and unchanged.
use super::*;
use iyakki_agent_api::{HandsOffFacet, HandsOffInfo, HandsOffQuestion, NoHandsOff};
use iyakki_sec::policy::Role;
use iyakki_ui_sdk::handsoff::{HandsOffError, HandsOffPort};
use std::sync::Mutex;

/// A core that records what the port sent it.
#[derive(Default)]
struct Spy {
    seen: Mutex<Vec<String>>,
}

impl HandsOffFacet for Spy {
    fn state(&self, _p: &iyakki_sec::policy::Policy, user: &str, w: &str) -> Result<HandsOffInfo, String> {
        self.seen.lock().unwrap().push(format!("state {user} {w}"));
        Ok(HandsOffInfo { on: true, secrets: vec!["deploy-key".into()], namespace: "shop-dev".into(), default_namespace: "shop-dev".into(), trusted: true, admin: true, vault_names: vec!["deploy-key".into(), "registry".into()] })
    }
    fn propose(&self, _p: &iyakki_sec::policy::Policy, user: &str, w: &str, on: bool, secrets: &[String], ns: Option<&str>) -> Result<HandsOffQuestion, String> {
        self.seen.lock().unwrap().push(format!("propose {user} {w} {on} {secrets:?} {ns:?}"));
        if secrets.iter().any(|s| s == "invented") {
            return Err("invented is not a secret in the vault: pick names from the list".into());
        }
        Ok(HandsOffQuestion { call: "h1".into(), summary: "Let the agent use deploy-key".into() })
    }
    fn decide(&self, _p: &iyakki_sec::policy::Policy, user: &str, w: &str, call: &str, approve: bool) -> Result<String, String> {
        self.seen.lock().unwrap().push(format!("decide {user} {w} {call} {approve}"));
        Ok("Hands-off is on for this workspace.".into())
    }
}

#[test]
fn the_state_the_question_and_the_yes_go_to_the_core_with_the_whole_workspace_path_and_come_back_as_plain_words() {
    let spy = Arc::new(Spy::default());
    let mut p = CoreHandsOffPort::new(spy.clone(), Role::Admin.template(), "root", "/work/shop");
    let s = p.state().unwrap();
    assert!(s.on && s.admin && s.trusted && s.vault_names == ["deploy-key", "registry"], "{s:?}");
    let ask = p.propose(true, &["deploy-key".into()], None).unwrap();
    assert_eq!((ask.call.as_str(), ask.summary.as_str()), ("h1", "Let the agent use deploy-key"));
    assert_eq!(p.decide("h1", true).unwrap(), "Hands-off is on for this workspace.");
    let seen = spy.seen.lock().unwrap().join("\n");
    assert!(seen.contains("state root /work/shop") && seen.contains("propose root /work/shop true [\"deploy-key\"] None") && seen.contains("decide root /work/shop h1 true"), "{seen}");
}

#[test]
fn a_core_with_no_settings_is_unavailable_and_any_other_refusal_is_the_cores_own_sentence() {
    let mut none = CoreHandsOffPort::new(Arc::new(NoHandsOff), Role::Admin.template(), "root", "/w");
    assert_eq!(none.state().unwrap_err(), HandsOffError::Unavailable);
    assert_eq!(none.propose(false, &[], None).unwrap_err(), HandsOffError::Unavailable);
    let mut p = CoreHandsOffPort::new(Arc::new(Spy::default()), Role::Admin.template(), "root", "/w");
    match p.propose(true, &["invented".into()], None).unwrap_err() {
        HandsOffError::Refused(s) => assert!(s.contains("not a secret in the vault"), "{s}"),
        e => panic!("{e:?}"),
    }
}
