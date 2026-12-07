//! The Copilot cloud route through the real core services (F-SDK-5950): the agent list a Board row can be handed to names it with the reason while it is not set
//! up (the chat's model list does not), and the calls refuse in words when there is no mirror repository or no GitHub sign-in. No request reaches GitHub here.

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_agent_api::ExtAgentFacet;
use iyakki_extagentx::COPILOT_CLOUD;

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn svc(tag: &str) -> (PathBuf, Arc<crate::services::Services>) {
    let dir = std::env::temp_dir().join(format!("cloud-facet-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let s = crate::services::Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
    s.on_login("tester5c", "pw", false);
    (dir, s)
}

#[test]
fn the_cloud_agent_is_in_the_assign_list_with_its_reason_and_not_in_the_chat_list() {
    let (_d, s) = svc("list");
    let f = s.extagent_facet();
    let entry = f.assign_entries().into_iter().find(|e| e.id == COPILOT_CLOUD).expect("listed");
    assert!(!entry.ready && entry.fix.contains("mirror") && entry.fix.contains("agent.mirror_repo"), "{}", entry.fix);
    assert!(f.entries().iter().all(|e| e.id != COPILOT_CLOUD), "it is not a chat model");
    s.settings.lock().unwrap().update(|c| c.agents.mirror_repo = "meisync/iyakki-agent-mirror".into()).unwrap();
    let again = f.assign_entries().into_iter().find(|e| e.id == COPILOT_CLOUD).unwrap();
    assert!(!again.ready && again.fix.contains("GitHub"), "a mirror but no sign-in: {}", again.fix);
}

#[test]
fn the_calls_refuse_in_words_and_make_no_request_without_a_mirror_or_a_sign_in() {
    let (_d, s) = svc("calls");
    let f = s.extagent_facet();
    let e = f.cloud_assign(vec!["F-X-1".into()], "Row F-X-1: x".into(), vec![]).unwrap_err();
    assert!(e.contains("mirror"), "{e}");
    assert!(f.cloud_tasks().is_empty());
    assert!(f.cloud_status("cc-1").unwrap_err().contains("no Copilot cloud task"));
    assert!(f.cloud_stop("cc-1").is_err() && f.cloud_diff("cc-1").is_err());
}

#[test]
fn a_mirror_that_is_not_owner_slash_name_is_refused_by_the_settings_check() {
    let mut c = iyakki_shared::extagentcfg::AgentsCfg::default();
    c.mirror_repo = "no-slash".into();
    assert!(c.validate().unwrap_err().contains("OWNER/NAME"));
    c.mirror_repo = "meisync/iyakki-agent-mirror".into();
    assert!(c.validate().is_ok());
    c.mirror_repo = String::new();
    assert!(c.validate().is_ok());
}
