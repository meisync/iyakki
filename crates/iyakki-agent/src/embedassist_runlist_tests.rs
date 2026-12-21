//! Owner bug 2026-12-04 (Lenovo, Chat app): the Chats list showed only the agent runs of the run store, never the person's own conversations with the
//! assistant. A kept chat (F-SDK-8600) is now also one row of the run store, so the list the Chat app reads has it. Fake transport only.

use std::sync::Arc;

use iyakki_core_api::assistant::{HistoryEntry, HistoryRole};
use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::chat::Message;
use crate::embedassist::{AssistantHost, KeptChat, ServicesHost};
use crate::services::Services;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct NoModel;
impl crate::chat::ChatBackend for NoModel {
    fn provider_name(&self) -> String {
        String::new()
    }
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("no model".into())
    }
    fn complete_tools(&self, _: &[Message], _: &[crate::chat::ToolSpec]) -> Result<crate::chat::ModelTurn, String> {
        Err("no model".into())
    }
}

fn host(tag: &str) -> (Arc<Services>, ServicesHost) {
    let dir = crate::testdir::short("iyakki-runlist", tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let svc = Services::open(&dir.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| iyakki_sec::policy::Role::Admin.template()));
    let h = ServicesHost { services: svc.clone(), chat: Arc::new(NoModel), policy_of };
    (svc, h)
}

fn chat(turns: &[(HistoryRole, &str)]) -> KeptChat {
    KeptChat {
        model_history: turns.iter().map(|(_, t)| Message::user(*t)).collect(),
        shown: turns.iter().map(|(r, t)| HistoryEntry { role: *r, text: (*t).into() }).collect(),
        model: None,
        role: None,
    }
}

#[test]
fn a_kept_chat_is_a_row_in_the_run_store_the_chats_list_reads() {
    let (svc, h) = host("row");
    assert!(svc.runs.list("amy").is_empty());
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "add pypl to the stock widget"), (HistoryRole::Assistant, "Done.")])).unwrap();
    let rows = svc.runs.list("amy");
    assert_eq!(rows.len(), 1, "the conversation is listed");
    assert_eq!(rows[0].prompt, "add pypl to the stock widget");
    assert_eq!(rows[0].status, "completed");
    let (log, _) = svc.runs.load("amy", &rows[0].id).unwrap();
    let lines = iyakki_apps_lines(&log);
    assert!(lines.iter().any(|l| l == "Done."), "the answer is in the transcript: {lines:?}");
}

#[test]
fn keeping_the_same_conversation_again_updates_one_row_and_keeps_its_date() {
    let (svc, h) = host("again");
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "hello"), (HistoryRole::Assistant, "Hi")])).unwrap();
    let first = svc.runs.list("amy")[0].started;
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "hello"), (HistoryRole::Assistant, "Hi"), (HistoryRole::User, "and more"), (HistoryRole::Assistant, "Sure")])).unwrap();
    let rows = svc.runs.list("amy");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].started, first);
    let (log, _) = svc.runs.load("amy", &rows[0].id).unwrap();
    assert!(log.events.iter().any(|e| matches!(e, crate::agent::RunEvent::Note { text } if text == "you: and more")));
}

#[test]
fn another_persons_list_and_other_conversations_stay_apart() {
    let (svc, h) = host("apart");
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "one"), (HistoryRole::Assistant, "a")])).unwrap();
    h.keep_chat("amy", "chat", "chat-1-2", &chat(&[(HistoryRole::User, "two"), (HistoryRole::Assistant, "b")])).unwrap();
    h.keep_chat("bob", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "bobs"), (HistoryRole::Assistant, "c")])).unwrap();
    assert_eq!(svc.runs.list("amy").len(), 2);
    assert_eq!(svc.runs.list("bob").len(), 1);
}

#[test]
fn a_chat_with_no_words_of_the_person_is_not_listed() {
    let (svc, h) = host("empty");
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[])).unwrap();
    assert!(svc.runs.list("amy").is_empty());
}

/// KI-49824 (red first: a turn of the assistant window was in no list of runs that go on, so `runs_stop`, `system_stop_run` and the Runs and System screens
/// could not see or stop it). The services host lists the turn in the run store under the id its conversation has in the list of earlier chats; the run
/// store's stop sets the turn's own stop switch; the end of the turn takes it out of the list; another conversation's end leaves it.
#[test]
fn a_turn_that_goes_on_is_a_run_that_goes_on_in_the_run_store_under_the_chats_own_id_and_its_stop_reaches_the_turn() {
    let (svc, h) = host("live");
    h.keep_chat("amy", "chat", "chat-1-1", &chat(&[(HistoryRole::User, "hello"), (HistoryRole::Assistant, "Hi")])).unwrap();
    let id = svc.runs.list("amy")[0].id.clone();
    assert!(svc.runs.live().is_empty());
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (tx, _rx) = std::sync::mpsc::channel();
    h.run_going("amy", "chat", "chat-1-1", "and now a long story", stop.clone(), tx);
    let live = svc.runs.live();
    assert_eq!(live.len(), 1, "the turn is a run that goes on");
    assert_eq!((live[0].id.as_str(), live[0].user.as_str(), live[0].prompt.as_str()), (id.as_str(), "amy", "and now a long story"));
    h.run_over("amy", "chat", "chat-1-2");
    assert_eq!(svc.runs.live().len(), 1, "another conversation's end leaves it");
    assert!(!stop.load(std::sync::atomic::Ordering::SeqCst));
    assert!(svc.runs.stop_live(&id), "the run store's stop finds it");
    assert!(stop.load(std::sync::atomic::Ordering::SeqCst), "and sets the turn's own stop switch");
    h.run_over("amy", "chat", "chat-1-1");
    assert!(svc.runs.live().is_empty(), "the end of the turn takes it out of the list");
    assert!(!svc.runs.stop_live(&id));
}

fn iyakki_apps_lines(log: &crate::runs::RunLog) -> Vec<String> {
    log.events.iter().filter_map(|e| if let crate::agent::RunEvent::Model { text, .. } = e { Some(text.clone()) } else { None }).collect()
}
