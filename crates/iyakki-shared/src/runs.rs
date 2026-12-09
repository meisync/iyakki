//! Types moved out of `iyakki_agent::runs` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunMeta {
    pub id: String,
    pub started: u64,
    pub prompt: String,
    pub status: String,
    pub tool_calls: usize,
    /// Where the time went, in milliseconds (0 for runs recorded before this was measured).
    pub model_ms: u64,
    pub tools_ms: u64,
    /// Everything that was ours: building the request, repairing calls, queues, drawing hand-over.
    pub overhead_ms: u64,
    pub first_token_ms: u64,
    pub total_ms: u64,
    pub task_id: Option<String>,
    pub row: Option<String>,
    pub agent: Option<String>,
    /// D-CHAT-PICK-1: where the chat was started, `chat` or `ide:<workspace>`; already resolved by [`origin_of`] for a record written before this.
    #[serde(default)]
    pub origin: Option<String>,
}

/// D-CHAT-PICK-1: the origin of a run for the lists: the recorded one, else (an older record) `ide:` for a task's run or a run that belongs to a
/// workspace chat session, else `chat`. Nothing is rewritten or hidden: the AI IDE lists every run, the Chat app the ones that are `chat`.
pub fn origin_of(origin: Option<&str>, session: Option<&str>, task_id: Option<&str>, agent: Option<&str>) -> String {
    if let Some(o) = origin.filter(|o| !o.is_empty()) {
        return o.to_string();
    }
    if task_id.is_some() || agent.is_some() {
        return "ide:".to_string();
    }
    match session.filter(|s| !s.is_empty()) {
        Some(s) => format!("ide:{s}"),
        None => "chat".to_string(),
    }
}

impl RunMeta {
    /// `Task t1a2b3 · Agent 2 · F-APP-01`, empty for a run that is not a task's.
    pub fn task_label(&self) -> String {
        let Some(t) = &self.task_id else { return String::new() };
        let mut s = format!("Task {t}");
        for p in [&self.agent, &self.row].into_iter().flatten().filter(|x| !x.is_empty()) {
            s.push_str(" · ");
            s.push_str(p);
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Integrity {
    Verified,
    Tampered(String),
}

/// A run that is going on now, for the SYSTEM tile.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LiveRun {
    pub id: String,
    pub user: String,
    /// The start of what was asked.
    pub prompt: String,
    pub started: i64,
    /// Tool calls waiting for an answer.
    pub pending: usize,
    /// Events so far.
    pub steps: usize,
    /// Tokens used so far, when the run has reported them.
    pub tokens: u64,
    /// What happened last, in a few words.
    pub last: String,
}

/// A tool call that is waiting for the person's answer, as the INBOX shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PendingApproval {
    pub run_id: String,
    pub user: String,
    /// The start of what the run was asked.
    pub prompt: String,
    pub call_id: String,
    pub tool: String,
    /// One line on what the call will do.
    pub summary: String,
    /// What exactly will change, when there is more to show.
    pub detail: String,
    /// `low`, `medium` or `high` (over the core socket it comes back through [`risk_word`]: anything else reads as `high`).
    pub risk: &'static str,
    /// When the call started waiting.
    pub since: i64,
}

/// The risk word of an approval that crossed a socket: one of the three static words, and an unknown word reads as the careful one.
pub fn risk_word(w: &str) -> &'static str {
    match w {
        "low" => "low",
        "medium" => "medium",
        _ => "high",
    }
}

/// The wire form of [`PendingApproval`] (`risk` as text).
#[derive(serde::Deserialize)]
struct PendingApprovalWire {
    run_id: String,
    user: String,
    prompt: String,
    call_id: String,
    tool: String,
    summary: String,
    detail: String,
    risk: String,
    since: i64,
}

impl<'de> serde::Deserialize<'de> for PendingApproval {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        <PendingApprovalWire as serde::Deserialize>::deserialize(d).map(PendingApproval::from)
    }
}

impl From<PendingApprovalWire> for PendingApproval {
    fn from(w: PendingApprovalWire) -> PendingApproval {
        PendingApproval { run_id: w.run_id, user: w.user, prompt: w.prompt, call_id: w.call_id, tool: w.tool, summary: w.summary, detail: w.detail, risk: risk_word(&w.risk), since: w.since }
    }
}

// ---- moved from iyakki-agent (F-SPLIT-03) ----
use crate::agent::RunEvent;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunLog {
    pub id: String,
    pub user: String,
    pub started: u64,
    pub prompt: String,
    /// `running`, `completed`, `failed` or `stopped`.
    pub status: String,
    pub events: Vec<RunEvent>,
    /// The chat this run belongs to, so deleting the chat can delete its runs.
    #[serde(default)]
    pub session: Option<String>,
    /// A parallel task's run: the task, the board row and the agent's display name (`Agent 2`). Old logs have none.
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub row: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    /// D-CHAT-PICK-1: `chat` or `ide:<workspace>` (see [`RunMeta::origin`]).
    #[serde(default)]
    pub origin: Option<String>,
}

#[cfg(test)]
mod origin_tests {
    use super::{origin_of, RunLog};

    /// D-CHAT-PICK-1: the recorded origin wins; an older record is the AI IDE's when it is a task's run or belongs to a workspace chat session; else it is a chat.
    #[test]
    fn the_origin_of_a_run_is_the_recorded_one_else_what_the_older_record_holds() {
        assert_eq!(origin_of(Some("chat"), Some("shop"), None, None), "chat");
        assert_eq!(origin_of(Some("ide:shop"), None, None, None), "ide:shop");
        assert_eq!(origin_of(None, None, None, None), "chat");
        assert_eq!(origin_of(Some(""), Some(""), None, None), "chat", "empty words are no words");
        assert_eq!(origin_of(None, Some("shop"), None, None), "ide:shop");
        assert_eq!(origin_of(None, None, Some("t1"), None), "ide:");
        assert_eq!(origin_of(None, None, None, Some("Agent 2")), "ide:");
    }

    /// A record written before the field existed still reads, with no origin.
    #[test]
    fn a_run_record_without_an_origin_still_reads() {
        let old = r#"{"id":"abc","user":"u","started":1,"prompt":"p","status":"completed","events":[]}"#;
        let l: RunLog = serde_json::from_str(old).expect("an old record reads");
        assert_eq!(l.origin, None);
        let back: RunLog = serde_json::from_str(&serde_json::to_string(&RunLog { origin: Some("chat".into()), ..l }).unwrap()).unwrap();
        assert_eq!(back.origin.as_deref(), Some("chat"));
    }
}
