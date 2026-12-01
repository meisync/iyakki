//! What a chat run asks of the services, answered by the fake port (`FakeChatPort`): no services, no shell context, no network, no sleeping.
//! The tests in `chat.rs` and its sibling files run the same app through the real port (`CxChat`) and prove it changed nothing; these prove what
//! the app may rely on from any port.
// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::path::{Path, PathBuf};
    pub use std::sync::atomic::{AtomicU64, Ordering};
    pub use std::sync::Arc;
    pub use std::sync::Mutex;
    pub use iyakki_agent_api::{ExtStatusApi, SecretRequestsApi, SessionApi, SettingsRef, VaultRead};
    pub use iyakki_shared::extagentcfg::AgentsCfg;
    pub use iyakki_shared::voice::{SpeakOpts, VoiceSettings};
    pub use iyakki_shared::chat::{ChatBackend, Message};
    pub use iyakki_shared::context::{ContextInfo, ContextOptions};
    pub use iyakki_shared::dictfix::{Context as DictContext, Fixed as DictFixed};
    pub use iyakki_shared::services::SessionDeleted;
    pub use iyakki_shared::story::Synth;
    pub use iyakki_core_api::Core;
    pub use iyakki_sec::policy::Policy;
    pub use iyakki_chatrun::apps::RunCx;
}
use moved_names::*;

use std::sync::{Arc, Mutex};

use iyakki_core_fake::FakeCore;
use iyakki_sec::policy::Role;
use iyakki_shared::chat::{ChatBackend, Message, Unconfigured};
use iyakki_shared::context::ContextOptions;

use iyakki_chatrun::apps::chat_port::*;
use crate::apps::tests::{cx_with_admin_store, temp_dir};

fn fake(tag: &str) -> FakeChatPort {
    let dir = temp_dir(tag);
    let store = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    FakeChatPort::new("ada", Role::Admin.template(), &dir, Arc::new(FakeCore::new()), SettingsRef::of_store(&store))
}

struct NoTools;
impl iyakki_shared::agent::Tools for NoTools {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

#[test]
fn the_context_of_a_question_is_the_history_and_the_question() {
    let p = fake("chatfake-context");
    let before = vec![Message::user("hello"), Message::assistant("hi")];
    let (history, info) = p.chat_context("ada", Some("s1"), "system", &before, "what next?", &ContextOptions::default());
    assert_eq!(history.len(), 3);
    assert_eq!(history[2].content, "what next?");
    assert_eq!(info, Default::default());
}

#[test]
fn approved_tool_presses_reach_the_fleet_in_order_and_a_copy_for_a_run_shares_them() {
    let p = fake("chatfake-presses");
    p.note_fleet_press("write_file");
    let for_run = p.shared();
    for_run.note_fleet_press("run_command");
    assert_eq!(p.fleet_presses(), vec!["write_file".to_string(), "run_command".to_string()]);
}

#[test]
fn a_run_on_another_thread_asks_the_context_through_a_shared_port() {
    let p = fake("chatfake-thread");
    let port = p.shared();
    let h = crate::tab::spawn(move || port.chat_context("ada", None, "s", &[], "q", &ContextOptions::default()).0.len());
    assert_eq!(h.join().unwrap(), 1);
}

#[test]
fn deleting_a_chat_is_told_to_the_port_and_counts_the_files_of_its_folder() {
    let p = fake("chatfake-delete");
    let dir = p.session_workdir("s9").unwrap();
    std::fs::write(dir.join("a.txt"), b"x").unwrap();
    let gone = p.delete_session("ada", "s9").unwrap();
    assert_eq!((gone.runs, gone.files), (0, 1));
    assert_eq!(p.deleted_sessions(), vec![("ada".to_string(), "s9".to_string())]);
}

#[test]
fn speech_is_what_the_fake_was_given_and_the_wording_is_kept_as_heard() {
    let p = fake("chatfake-speech");
    assert!(!p.speech_engine_ready());
    assert!(p.transcribe_samples(&[0, 1, 2]).is_err());
    let p = p.with_speech(Ok("open the report".into()), true);
    assert!(p.speech_engine_ready());
    assert_eq!(p.transcribe_samples(&[0; 8]).unwrap(), "open the report");
    let fixed = p.fix_wording("open the report", &iyakki_shared::dictfix::Context::default());
    assert_eq!((fixed.text.as_str(), fixed.changed), ("open the report", false));
}

#[test]
fn the_model_and_the_tools_are_the_ones_the_fake_was_given() {
    let backend: Arc<dyn ChatBackend> = Arc::new(Unconfigured);
    let tools: Arc<dyn iyakki_shared::agent::Tools> = Arc::new(NoTools);
    let p = fake("chatfake-model").with_chat_backend(backend.clone()).with_tools(tools.clone());
    assert!(Arc::ptr_eq(&p.chat_backend(), &backend));
    assert!(Arc::ptr_eq(&p.user_tools(p.policy().clone(), Some("hi"), None), &tools));
}

#[test]
#[should_panic(expected = "with_chat_backend")]
fn a_fake_without_a_model_stops_the_test_and_says_which_piece_is_missing() {
    let _ = fake("chatfake-nomodel").chat_backend();
}

#[test]
#[should_panic(expected = "with_tools")]
fn a_fake_without_tools_stops_the_test_and_says_which_piece_is_missing() {
    let p = fake("chatfake-notools");
    let _ = p.user_tools(p.policy().clone(), None, None);
}

#[test]
fn the_real_port_hands_out_the_model_and_counts_a_press_without_a_fake() {
    let cx = cx_with_admin_store("chatfake-real");
    let p = CxChat(&cx);
    assert!(Arc::ptr_eq(&p.chat_backend(), &cx.chat));
    p.note_fleet_press("write_file");
    assert_eq!(p.shared().user(), "root");
}
