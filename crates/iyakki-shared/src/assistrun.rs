//! Types moved out of `iyakki_agent::assistrun` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.

use std::sync::Arc;
use crate::agent::ToolDef;
use crate::chat::Message;

/// Builds the model's history on the run's own thread (knowledge-base recall, skills, condensing), given the tools that exist.
/// The chat uses it so nothing slow happens on the UI thread.
pub type Prepare = Arc<dyn Fn(&[ToolDef]) -> Vec<Message> + Send + Sync>;

/// KI-32300: the prompt of a FRESH session of an external agent that lost its own: the chat's earlier messages (the person's and the assistant's words, no
/// tool traffic, no system text) as a record, then the new message. Each message is cut to 4000 characters and the record to the latest 60000. A chat with
/// nothing before the new message gives the message itself. `history` may end with the new message (it is not repeated).
pub fn history_prompt(history: &[Message], ask: &str) -> String {
    use crate::chat::Role;
    const ONE: usize = 4000;
    // KI-50901: a tool step is named with its arguments and its result clipped, so an agent that takes over a chat still knows what was already found
    const STEP: usize = 800;
    const ALL: usize = 60_000;
    let ask = ask.trim();
    let clip = |t: &str, n: usize| -> String {
        let t = t.trim();
        if t.chars().count() > n { format!("{}... [clipped]", t.chars().take(n).collect::<String>()) } else { t.to_string() }
    };
    let mut items: Vec<&Message> = history.iter().filter(|m| match m.role {
        Role::User | Role::Assistant => !m.content.trim().is_empty() || !m.tool_calls.is_empty(),
        Role::Tool => !m.content.trim().is_empty(),
        Role::System => false,
    }).collect();
    if items.last().is_some_and(|m| m.role == Role::User && m.content.trim() == ask) {
        items.pop();
    }
    if items.is_empty() {
        return ask.to_string();
    }
    let mut lines: Vec<String> = items.iter().map(|m| match m.role {
        Role::Tool => format!("Tool result ({}): {}", m.tool_name.as_deref().unwrap_or("tool"), clip(&m.content, STEP)),
        _ => {
            let who = if m.role == Role::User { "Person" } else { "Assistant" };
            let calls: Vec<String> = m.tool_calls.iter().map(|c| format!("{}({})", c.name, clip(&c.args.to_string(), 200))).collect();
            let said = clip(&m.content.chars().take(ONE).collect::<String>(), ONE);
            match (said.is_empty(), calls.is_empty()) {
                (_, true) => format!("{who}: {said}"),
                (true, false) => format!("{who} used: {}", calls.join(", ")),
                (false, false) => format!("{who}: {said} [used: {}]", calls.join(", ")),
            }
        }
    }).collect();
    let mut total = 0usize;
    let mut keep = lines.len();
    for (i, l) in lines.iter().enumerate().rev() {
        total += l.chars().count() + 1;
        if total > ALL {
            break;
        }
        keep = i;
    }
    let lines = lines.split_off(keep);
    format!("This is the record of the conversation so far (the agent answering now may not have seen it). Continue from it.\n\n--- CHAT SO FAR ---\n{}\n--- END OF THE RECORD ---\n\nThe person's new message:\n{ask}", lines.join("\n"))
}

/// KI-50901: the prompt a run starts with. A run that resumes the agent's own session sends the message alone; a run that resumes nothing (a new chat, or the
/// person switched the model or provider, or the provider failed mid-turn) starts from the chat's record when one was kept, so no agent answers "this chat has
/// no earlier messages". To remove: send `prompt` always (the switch of model then loses the chat again).
pub fn first_prompt(prompt: &str, resume: Option<&str>, fresh: Option<&dyn Fn() -> String>) -> String {
    match (resume, fresh) {
        (None, Some(f)) => f(),
        _ => prompt.to_string(),
    }
}

// ---- moved from iyakki_agent::assistrun (F-SPLIT-03) ----

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Duration;
use crate::toolblock::{Group, ReminderCtx};


/// What the loop adds around the model. Cheap to clone.
#[derive(Clone)]
pub struct Assist {
    /// Replaces the history given to the run (see [`Prepare`]).
    pub prepare: Option<Prepare>,
    /// The "TOOLS AVAILABLE NOW" block for the request (None = none).
    pub reminder: Option<ReminderCtx>,
    /// Retry once when the model denies a capability it has or asks permission for a read-only lookup.
    pub guard: bool,
    /// Repair tool calls; check arguments against the schema; text protocol fallback.
    pub repair: bool,
    /// Offer only the tool groups the message suggests (plus `more_tools`).
    pub lazy_groups: bool,
    /// Groups the chat's context needs from the first request (a flow open, a dashboard, an IDE workspace, a browser page).
    pub context_groups: BTreeSet<Group>,
    /// Run independent read-only calls of one model turn at the same time.
    pub parallel: bool,
    /// Ask the backend for the answer as it is written (`RunEvent::Delta`).
    pub stream: bool,
    /// Emit `RunEvent::Timing` at the end.
    pub timing: bool,
    /// A time limit per tool call (the table in [`tool_timeout`]) instead of none.
    pub tool_timeouts: bool,
    /// Keep the request under this many (estimated) tokens by shortening old tool results (0 = no cap).
    pub cap_tokens: u64,
    /// Longest tool result kept (0 = the run limits' value).
    pub max_result_chars: usize,
    /// Tell Ollama models not to think before answering (seconds saved per turn; see `providers::set_thread_reasoning`).
    pub fast_reasoning: bool,
    /// Autopilot's final step when no question may be asked (the goal is complete): a closing question is sent back once and `ask_user` is refused.
    pub no_questions: bool,
    /// F-ASK-1: `ask_user` waits for the person's typed answer (a `RunEvent::Approval` of the tool `ask_user` whose detail is the question as JSON) and the answer is its
    /// result; without it the call ends the turn with the question as the answer (the older chat shows buttons). The answer is put in `question_answers` under the call id
    /// (the text [`iyakki_core_api::askuser::encode_wire`] writes) and then `Verdict::Approve` is sent; `Verdict::Deny` is a skip.
    pub blocking_questions: bool,
    /// F-ASK-1: the answers of this run's questions, by call id (a run has its own map, so two sessions never meet).
    pub question_answers: Arc<Mutex<HashMap<String, String>>>,
    /// Set by Autopilot: a step that ends with advice instead of a tool call, while rows are still open, is nudged to act.
    pub autopilot: bool,
    /// Count only what is new: generated tokens plus the part of each prompt that was not already sent (the resent history is not
    /// counted again). Autopilot sets it, so its token budget measures work, not the length of the conversation.
    pub count_new_tokens: bool,
    /// Pure thinking (no answer, no tool call) longer than this abandons the model call: retried once with shorter thinking, then stopped.
    pub think_limit: Duration,
    /// No token of any kind for this long abandons the model call (the same retry).
    pub silence_limit: Duration,
    /// Never wait longer than this for one tool (tests; None = the table in [`tool_timeout`]).
    pub tool_timeout_cap: Option<Duration>,
}

impl Assist {
    pub fn off() -> Assist {
        Assist { prepare: None, reminder: None, guard: false, repair: false, lazy_groups: false, context_groups: BTreeSet::new(), parallel: false, stream: false, timing: false, tool_timeouts: false, cap_tokens: 0, max_result_chars: 0, fast_reasoning: false, no_questions: false, blocking_questions: false, question_answers: Default::default(), autopilot: false, count_new_tokens: false, think_limit: Duration::from_secs(60), silence_limit: Duration::from_secs(120), tool_timeout_cap: None }
    }

    pub fn standard(ctx: ReminderCtx) -> Assist {
        Assist { prepare: None, reminder: Some(ctx), guard: true, repair: true, lazy_groups: true, context_groups: BTreeSet::new(), parallel: true, stream: true, timing: true, tool_timeouts: true, cap_tokens: 6000, max_result_chars: 6000, fast_reasoning: std::env::var("IYAKKI_THINK").is_err(), no_questions: false, blocking_questions: false, question_answers: Default::default(), autopilot: false, count_new_tokens: false, think_limit: Duration::from_secs(60), silence_limit: Duration::from_secs(120), tool_timeout_cap: None }
    }
}

#[cfg(test)]
#[path = "assistrun_tests.rs"]
mod tests;
