//! The core's work ledger as the AI IDE's Background line, the chat tools and the screen read it (F-IDE-92, F-IDE-93; design
//! docs/development/FLEET-WORK-DESIGN.md section 7.1, slice 1).
//!
//! WHAT: plain data ([`WorkDigestView`], [`WorkStatusView`], [`WorkWatchView`], [`WorkReply`]) and the trait [`WorkApi`] with a refusing default for
//! every call. The real one is `iyakki_agent::work_ledger` through `iyakki_agent::work_facet::RealWork`; the wire is
//! `iyakki_ui_rpc::served_work` (the object `CoreWork`).
//!
//! RULES: every call acts for one signed-in account (`user`) and sees only that account's own ledger; reads are free and carry names and numbers
//! only (no goal, no progress text in a digest); a change (marking a session Keep) asks first: without `confirmed` it only returns the question
//! ([`keep_question`]) and writes nothing.
//!
//! This slice adds reads and the Keep switch only. Assigning, cancelling, plans and the fleet come with the later slices (additive methods).
//!
//! HOW TO REMOVE: delete this file, its `pub mod`/`pub use` lines in lib.rs, `served_work.rs` in iyakki-ui-rpc (and its lines in lib.rs, served.rs,
//! served_person.rs, agent_api.rs), `work_facet.rs` in iyakki-agent and the `work` field of `RpcRoots`.

use serde::{Deserialize, Serialize};

/// What a screen shows when the core has no work ledger to give.
pub const WORK_UNAVAILABLE: &str = "unavailable: this core does not serve a work ledger";

/// How is it going: counts, who waits for a person, what is blocked and why, the cost. Names and numbers only.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkDigestView {
    /// Rises with every event; the cursor `watch` goes on from.
    pub cursor: u64,
    /// (state word, how many): `queued`, `leased`, `running`, `needs_approval`, `blocked`, `succeeded`, `failed`, `cancelled`, `expired`, `poisoned`.
    pub counts: Vec<(String, u32)>,
    /// The items that wait for a person's answer (work ids).
    pub waiting: Vec<String>,
    /// (work id, why in words) of every blocked item.
    pub blocked: Vec<(String, String)>,
    /// Spent so far, in cents.
    pub cost_cents: u64,
    pub over_budget: bool,
    pub quiet: bool,
    pub killed: bool,
    /// The sessions (workspaces) marked "keep working when I sign out".
    pub kept: Vec<String>,
}

impl WorkDigestView {
    /// How many items are in a state (0 when none).
    pub fn count(&self, state: &str) -> u32 {
        self.counts.iter().find(|(s, _)| s == state).map(|(_, n)| *n).unwrap_or(0)
    }

    /// Items that are neither over nor waiting for a person: the work that is going on or about to.
    pub fn active(&self) -> u32 {
        self.count("running") + self.count("leased") + self.count("queued")
    }

    /// The Background line of the LOCK SCREEN (F-IDE-102): counts only. No work id, workspace name, reason, cost or Keep list; empty when there is
    /// nothing running, queued, waiting, blocked or failed. Someone who walks up to a locked computer learns that something waits, not what.
    pub fn lock_line(&self) -> String {
        let (run, queued, wait, blocked) = (self.count("running") + self.count("leased"), self.count("queued"), self.count("needs_approval"), self.count("blocked"));
        let failed = self.count("failed") + self.count("poisoned") + self.count("expired");
        let mut parts = vec![];
        for (n, what) in [(run, "running"), (queued, "queued"), (wait, "waiting for you"), (blocked, "blocked"), (failed, "failed")] {
            if n > 0 {
                parts.push(format!("{n} {what}"));
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("Background: {}", parts.join(", "))
        }
    }

    /// The compact Background line of the AI IDE: empty when there is nothing to say.
    pub fn line(&self) -> String {
        let (run, queued, wait, blocked) = (self.count("running") + self.count("leased"), self.count("queued"), self.count("needs_approval"), self.count("blocked"));
        let failed = self.count("failed") + self.count("poisoned") + self.count("expired");
        if run + queued + wait + blocked + failed == 0 {
            return String::new();
        }
        let mut parts = vec![];
        if run > 0 {
            parts.push(format!("{run} running"));
        }
        if queued > 0 {
            parts.push(format!("{queued} queued"));
        }
        if wait > 0 {
            parts.push(format!("{wait} waiting for you"));
        }
        if blocked > 0 {
            parts.push(format!("{blocked} blocked"));
        }
        if failed > 0 {
            parts.push(format!("{failed} failed"));
        }
        if self.cost_cents > 0 {
            parts.push(format!("{}.{:02} spent", self.cost_cents / 100, self.cost_cents % 100));
        }
        format!("Background: {}", parts.join(", "))
    }
}

/// One work item in detail.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkStatusView {
    pub id: String,
    pub state: String,
    /// Why it is in that state, in words (empty when there is nothing to say).
    pub reason: String,
    /// Where it runs (`local` on this computer).
    pub host: String,
    pub attempts: u32,
    pub pct: u8,
    pub last_text: String,
    pub cost_cents: u64,
    pub tokens: u64,
    /// The card it waits on: (id, one line); never the content the card protects.
    pub card: Option<(String, String)>,
    pub paused: bool,
    /// Why a sign-out or a locked home paused it (empty when it is not).
    pub paused_why: String,
}

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkEventView {
    pub cursor: u64,
    pub work: String,
    /// `state` or `progress`.
    pub kind: String,
    /// The state word, or the progress percent as `40%`.
    pub what: String,
}

/// What happened since a cursor. `compacted`: older events were dropped; read the digest for the present and go on from `next`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkWatchView {
    pub events: Vec<WorkEventView>,
    pub next: u64,
    pub compacted: bool,
}

/// The answer to a change: `done` false means "this is the question, nothing was changed".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkReply {
    pub done: bool,
    pub text: String,
}

/// One item of the person's work ledger as a row of a list (F-IDE-104): a run of one of their workspaces (a task, a job), with its state and what it waits for.
/// Names and numbers only: no goal, no command line.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkItemView {
    /// The work id (`task-...`, `job-...`).
    pub id: String,
    /// The session (workspace) it belongs to.
    pub workspace: String,
    pub title: String,
    /// `running`, `queued`, `needs_approval`, `succeeded`, `failed`, ...
    pub state: String,
    /// What it waits for or why it ended, in words (the approval card's line, why it queues, why it failed); empty when nothing holds it.
    pub waits_for: String,
    pub pct: u8,
    pub last_text: String,
    pub paused: bool,
}

impl WorkItemView {
    /// `site: build the docs (running, 40%)`, plus what it waits for.
    pub fn line(&self) -> String {
        let mut s = format!("{}: {} ({}{}{})", self.workspace, if self.title.is_empty() { &self.id } else { &self.title }, self.state.replace('_', " "), if self.pct > 0 { format!(", {}%", self.pct) } else { String::new() }, if self.paused { ", paused" } else { "" });
        if !self.waits_for.is_empty() {
            s.push_str(&format!(" - {}", self.waits_for));
        }
        s.push_str(&format!(" [{}]", self.id));
        s
    }
}

/// What the workspace chat's own agent run tells the core about itself (F-IDE-107). Names and numbers only: no goal, no prompt, no answer text.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatRunView {
    /// The run's own id (letters, digits, `-` and `_`, at most 48): the work id is `chat-<run>`.
    pub run: String,
    /// The workspace (session) it works in.
    pub workspace: String,
    pub title: String,
    /// `running`, `needs_you`, `paused`, `done`, `failed` or `stopped`.
    pub state: String,
    /// One line of how it is going (the core cuts it).
    pub text: String,
    pub pct: u8,
    /// The card it waits on: (card id, one line). A person answers it; nothing else does.
    pub card: Option<(String, String)>,
}

/// What the person sent to a workspace chat run from the agent inbox since the run last looked (F-IDE-142): the answer to the card it waited on and
/// messages. The run takes them once, between its steps.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatRunInbox {
    /// (card id, allowed): the person's own yes or no to the card the run waits on.
    pub answer: Option<(String, bool)>,
    pub messages: Vec<String>,
}

/// One workspace of the person that has a task manager in the core (F-IDE-94). Names and numbers only.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkspaceRunView {
    /// The session name (what Keep is set for and what `digest` filters by).
    pub session: String,
    /// The workspace's folder.
    pub folder: String,
    pub running: u32,
    /// Tasks that wait for the person's answer.
    pub waiting: u32,
    pub queued: u32,
    /// Is it open in an AI IDE window now? (false: it runs in the background)
    pub open: bool,
    /// Does it keep working after sign-out?
    pub keep: bool,
    /// Why nothing new starts there (empty when it is not held).
    pub held: String,
}

impl WorkspaceRunView {
    /// `site: 2 running, 1 waiting for you` (the name alone when nothing is going on).
    pub fn line(&self) -> String {
        let mut parts = vec![];
        for (n, w) in [(self.running, "running"), (self.queued, "queued"), (self.waiting, "waiting for you")] {
            if n > 0 {
                parts.push(format!("{n} {w}"));
            }
        }
        if parts.is_empty() {
            self.session.clone()
        } else {
            format!("{}: {}", self.session, parts.join(", "))
        }
    }
}

/// The limits of background work on this computer (F-IDE-94).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkLimitsView {
    /// At most this many agents run at once on this computer, over all workspaces of all people.
    pub computer: u32,
    /// The largest value the computer's cap can be set to.
    pub computer_max: u32,
    /// Agents running now on this computer.
    pub running: u32,
    /// At most this many run at once in ONE workspace unless the workspace says otherwise (its own setting, in the AI IDE).
    pub workspace_default: u32,
    pub workspace_max: u32,
}

/// One agent run as the AI IDE's agent inbox lists it (F-IDE-130): a row of the ledger joined with what its task knows (steps, times, cost, the
/// agent and the model). Names and numbers, the title and one line of where it stands; never the goal.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkAgentView {
    /// The work id (`task-...`, `job-...`, `chat-...`).
    pub id: String,
    /// The session (workspace) it belongs to, and that workspace's folder when the core knows it (the host opens it; empty otherwise).
    pub workspace: String,
    pub folder: String,
    pub title: String,
    /// `task`, `job` or `chat`.
    pub kind: String,
    /// `running`, `queued`, `needs_approval`, `blocked`, `succeeded`, `failed`, ...
    pub state: String,
    /// What it waits for or why it ended, in words.
    pub waits_for: String,
    /// The approval card it waits on: (card id, one line). A person answers it; nothing else does.
    pub card: Option<(String, String)>,
    pub pct: u8,
    /// Plan steps done and in all (0 of 0: not known).
    pub steps_done: u32,
    pub steps_total: u32,
    /// Seconds since 1970: when it started, when something last happened, when it ended (0: not known or not yet).
    pub started: i64,
    pub last_activity: i64,
    pub ended: i64,
    pub cost_cents: u64,
    pub tokens: u64,
    pub paused: bool,
    pub last_text: String,
    /// `builtin`, `claude-code`, ... and the model's name (empty when the core does not know).
    pub agent: String,
    pub model: String,
}

/// The person's agent runs with the core's clock at the read (so a screen needs no clock of its own to say "12 min").
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkAgentsView {
    pub now: i64,
    pub agents: Vec<WorkAgentView>,
}

/// One line of a run's conversation (F-IDE-131): `you`, `agent`, `tool` or `note`, and the words. The person's own content, given to the person's
/// own screen only (no chat tool reads it).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkTalkView {
    pub who: String,
    pub text: String,
}

/// F-IDE-150: one subtask of a run: a row of the plan the run works through (the plan rows the task owns). `state`: `done`, `working` (the row the agent
/// is on now), `open`, `waiting` (for another row), `review` (parked for the person's OK), `blocked`. `owner` is the agent that works the run.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkSubtaskView {
    pub id: String,
    pub title: String,
    pub state: String,
    /// What it waits for (a row id), empty when nothing holds it.
    pub waits_for: String,
    pub owner: String,
}

/// The subtasks of one run with the agent and model that work it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkSubtasksView {
    pub work: String,
    pub agent: String,
    pub model: String,
    pub subtasks: Vec<WorkSubtaskView>,
}

/// The most subtasks one answer lists and the longest subtask id.
pub const MAX_SUBTASKS: usize = 200;
pub const MAX_SUBTASK_ID: usize = 64;

/// The question before a message about one subtask goes to the agent that works the run.
pub fn tell_subtask_question(work: &str, subtask: &str) -> String {
    format!("Send your message about the subtask {subtask} to the agent that works {work}? A run that works stops at its next step and plans again with it; a run that is paused or over starts again with it.")
}

/// F-IDE-151: the longest model name a hand-on takes.
pub const MAX_MODEL_NAME: usize = 80;

/// The question before a run is handed to another model on this computer (F-IDE-151, D-IDE-151). It says what moves and what does not; no typed text.
pub fn hand_on_model_question(work: &str, model: &str) -> String {
    format!("Hand {work} to the model {model}? The run keeps its work item and starts again with the new model. Its goal and the changes in its working copy move with it; its conversation does not.")
}

/// F-IDE-141: a saved start of an agent run: a title and a goal for one workspace. The person's own words, given back to the person's own screen and chat;
/// starting one is `assign` (the card first).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkTemplateView {
    /// `t1`, `t2`, ... (made by the core, never reused while the template exists).
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub goal: String,
}

/// The most templates a person keeps, and the longest title and goal of one.
pub const MAX_TEMPLATES: usize = 50;
pub const MAX_TEMPLATE_TITLE: usize = 120;
pub const MAX_TEMPLATE_GOAL: usize = 2000;

impl WorkTemplateView {
    /// Is this one fit to keep: a workspace name, a title, and no control characters other than line breaks in the goal.
    pub fn fit(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 16
            && !self.workspace.trim().is_empty()
            && self.workspace.len() <= 128
            && !self.title.trim().is_empty()
            && self.title.len() <= MAX_TEMPLATE_TITLE
            && self.goal.len() <= MAX_TEMPLATE_GOAL
            && ![&self.id, &self.workspace, &self.title].iter().any(|t| t.chars().any(char::is_control))
            && !self.goal.chars().any(|c| c.is_control() && c != '\n')
    }
}

/// F-IDE-139: one run whose conversation holds the words searched for: the work id, its workspace and a short piece of the line (never a line that
/// looks like a credential). The person's own runs only.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkTalkHitView {
    pub work: String,
    pub workspace: String,
    pub snippet: String,
}

/// The longest search text, the most hits and the longest snippet of a search over conversations.
pub const MAX_TALK_QUERY: usize = 100;
pub const MAX_TALK_HITS: usize = 20;
pub const MAX_TALK_SNIPPET: usize = 160;

/// F-IDE-138: what the agent inbox keeps for one person: the pinned runs, the snoozed ones with the second they wake, and the workspaces the person went
/// to last (newest first). Names and numbers only; the core bounds it ([`MAX_INBOX_PREF_RUNS`], [`MAX_INBOX_PREF_RECENTS`], names of at most 128 characters).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InboxPrefsView {
    pub pins: Vec<String>,
    pub snoozed: Vec<(String, i64)>,
    pub recents: Vec<String>,
}

/// The most pinned and the most snoozed runs, and the most recent workspaces, that the core keeps for one person.
pub const MAX_INBOX_PREF_RUNS: usize = 200;
pub const MAX_INBOX_PREF_RECENTS: usize = 20;

impl InboxPrefsView {
    /// The same with every name that is empty, too long or holds a control character left out, and the lists cut to their limits.
    pub fn bounded(self) -> InboxPrefsView {
        let ok = |s: &String| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control);
        InboxPrefsView {
            pins: self.pins.into_iter().filter(ok).take(MAX_INBOX_PREF_RUNS).collect(),
            snoozed: self.snoozed.into_iter().filter(|(k, _)| ok(k)).take(MAX_INBOX_PREF_RUNS).collect(),
            recents: self.recents.into_iter().filter(ok).take(MAX_INBOX_PREF_RECENTS).collect(),
        }
    }
}

/// The most characters of a message to an agent (`tell`).
pub const MAX_TELL: usize = 4000;

/// The questions of the agent inbox's changes (F-IDE-130, F-IDE-131). None repeats typed text.
pub fn resume_question(work: &str) -> String {
    format!("Let {work} go on from where it stopped?")
}
pub fn tell_question(work: &str) -> String {
    format!("Send your message to {work}? A run that works stops at its next step and plans again with it; a run that is paused or over starts again with it.")
}
/// The question a screen shows before the PERSON answers the approval card of a run. Only a person's own press on the card's button may follow it.
pub fn answer_question(work: &str, summary: &str, allow: bool) -> String {
    let s: String = summary.chars().filter(|c| !c.is_control()).take(120).collect();
    format!("{} what {work} asks for: {s}?", if allow { "Allow" } else { "Deny" })
}
/// The question before the AI IDE is asked to show another workspace (F-IDE-132).
pub fn open_question(workspace: &str) -> String {
    format!("Show the workspace {workspace} in the AI IDE? The workspace that is open now keeps running in the background.")
}
/// What a chat tool is told when it tries to answer an approval card: the assistant never does.
pub const ANSWER_IS_THE_PERSONS: &str = "An approval card is answered by the person on the screen (the AI IDE's Agents inbox shows it with Allow and Deny), never by the assistant.";

/// The questions before work is started or changed from the ledger's side (F-IDE-100).
pub fn assign_question(workspace: &str, title: &str) -> String {
    let t: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
    format!("Start a new background task \"{t}\" in {workspace}? It runs in its own copy of the workspace, with the approvals that workspace has.")
}
pub fn cancel_question(work: &str) -> String {
    format!("Stop {work}? It keeps what it did and you can resume it.")
}
pub fn pause_question(work: &str) -> String {
    format!("Pause {work} where it is?")
}
pub fn forget_question(work: &str) -> String {
    format!("Drop {work}? Its working copy is removed and its board rows become free; what it did and did not merge is lost.")
}

/// The question before the computer's cap changes.
pub fn limits_question(computer: u32) -> String {
    format!("Let at most {computer} agents run at once on this computer, over all workspaces? More agents use more memory and model budget at the same time.")
}

/// The question the person answers before a Keep change. It names the session and says what Keep does; it never repeats typed text.
pub fn keep_question(workspace: &str, on: bool) -> String {
    if on {
        format!("Keep working on {workspace} after you sign out? Work that needs no secret and no approval goes on; anything that needs your answer waits for you.")
    } else {
        format!("Stop {workspace} when you sign out?")
    }
}

/// The question before the durable-card switch changes.
pub fn cards_question(on: bool) -> String {
    if on {
        "Keep the approval card of a background work item on disk, and show it again after a restart? Nothing answers it for you, not even time.".into()
    } else {
        "Go back to approval cards that live in memory only (a restart gives the work back)?".into()
    }
}

/// A core that serves no work ledger.
pub struct NoWork;
impl WorkApi for NoWork {}

/// The work ledger of one signed-in person. Every method names the account; a core that serves none refuses in words.
pub trait WorkApi: Send + Sync {
    /// How is it going? `workspace`: only that session's items (empty: all).
    fn digest(&self, _user: &str, _workspace: &str) -> Result<WorkDigestView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// One item in detail.
    fn status(&self, _user: &str, _work: &str) -> Result<WorkStatusView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// What happened after `cursor`, at most `max` events.
    fn watch(&self, _user: &str, _cursor: u64, _max: usize) -> Result<WorkWatchView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Is this session marked Keep?
    fn keep(&self, _user: &str, _workspace: &str) -> Result<bool, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Mark or unmark a session. Without `confirmed` the answer is the question and nothing is written.
    fn set_keep(&self, _user: &str, _workspace: &str, _on: bool, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Are the cards of work items kept on disk (off by default)?
    fn durable_cards(&self, _user: &str) -> Result<bool, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Switch the durable cards. Without `confirmed` the answer is the question and nothing is written.
    fn set_durable_cards(&self, _user: &str, _on: bool, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The person's workspaces that have a task manager in the core, with their counts (F-IDE-94). Read only.
    fn workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The runs of the person's workspaces as a list, read only (F-IDE-104): `workspace` names one session (empty: all), at most `max` rows (1 to 200).
    fn items(&self, _user: &str, _workspace: &str, _max: u32) -> Result<Vec<WorkItemView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The workspace chat's own run tells the core where it stands (F-IDE-107): the core mirrors it as the item `chat-<run>` of the ledger. The run
    /// is the person's own (the call acts for `user`); it changes nothing but its own item.
    fn chat_run_report(&self, _user: &str, _run: &ChatRunView) -> Result<(), String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// What the person asked of the run through the ledger (`cancel`, `pause`): `go`, `pause` or `stop`. The run reads it between its steps and answers
    /// by reporting `paused` or `stopped`.
    fn chat_run_control(&self, _user: &str, _run: &str) -> Result<String, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// What the person sent to the run from the agent inbox (F-IDE-142), taken once: the answer to its card and messages. The run reads it between its steps.
    fn chat_run_inbox(&self, _user: &str, _run: &str) -> Result<ChatRunInbox, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The person's agent runs for the agent inbox (F-IDE-130): every run of every workspace with its steps, times, cost and what it waits for; what
    /// waits for the person first; at most `max` (1 to 200). Read only.
    fn agents(&self, _user: &str, _max: u32) -> Result<WorkAgentsView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The conversation of one run (F-IDE-131), the last `max` lines (1 to 400). Read only; the person's own run only.
    fn talk(&self, _user: &str, _work: &str, _max: u32) -> Result<Vec<WorkTalkView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-150: the subtasks (plan rows) of one run of the person with the agent that works them. Read only; names and states, never the goal.
    fn subtasks(&self, _user: &str, _work: &str) -> Result<WorkSubtasksView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-150: send the agent that works this run a message about one of its subtasks (`subtask` must be one `subtasks` lists). Without `confirmed` the
    /// answer is the question and nothing is sent; with it the message goes the way `tell` goes, led by the subtask's id and title. Never in an audit line.
    fn tell_subtask(&self, _user: &str, _work: &str, _subtask: &str, _text: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-151: hand a stopped run (paused, interrupted, failed or finished) of the person to another model on this computer. The run keeps its work item and
    /// starts again with `model`; the goal and the working copy's changes as a patch move, the conversation does not (D-IDE-151). Without `confirmed` the
    /// answer is the question and nothing changes. The words of the goal and the patch are never in an audit line.
    fn hand_on_model(&self, _user: &str, _work: &str, _model: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-141: the person's saved starts (the person's own file; nothing else reads it).
    fn start_templates(&self, _user: &str) -> Result<Vec<WorkTemplateView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-141: keep these as the person's saved starts (the whole list; the core drops what is not fit and keeps at most [`MAX_TEMPLATES`]). It starts
    /// nothing: a start is `assign`, after the person's yes.
    fn set_start_templates(&self, _user: &str, _templates: &[WorkTemplateView]) -> Result<(), String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-139: search the conversations of the person's OWN runs (the ones of their own workspaces, opened in the inbox or not; never another
    /// person's) for the words in `query` (all of them, any case, in one line): at most `max` runs (1 to [`MAX_TALK_HITS`]), the newest first, each with
    /// a short piece of the first line that matches. A line that looks like a credential is never given. Read only.
    fn search_talk(&self, _user: &str, _query: &str, _max: u32) -> Result<Vec<WorkTalkHitView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-143: the workspaces of the person's own AI IDE list together with the ones that have work in the core (counts zero and not open for a workspace
    /// nothing was started in). Read only; the person's own list.
    fn ide_workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-138: the pins, snoozes and recent workspaces the person's agent inbox kept (the person's own file; nothing else reads it).
    fn inbox_prefs(&self, _user: &str) -> Result<InboxPrefsView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// F-IDE-138: keep them (the whole set, bounded by the core). It changes no run and no setting of the machine, so it asks no card.
    fn set_inbox_prefs(&self, _user: &str, _prefs: &InboxPrefsView) -> Result<(), String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Let a paused, interrupted or failed run go on. Without `confirmed` the answer is the question.
    fn resume(&self, _user: &str, _work: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Send the run a message (a reply to its question, a correction, "summarise"): a working run re-plans with it, a stopped one starts again with
    /// it. Without `confirmed` the answer is the question and nothing is sent. The text is never written to an audit line.
    fn tell(&self, _user: &str, _work: &str, _text: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The PERSON's answer to the approval card a run waits on (F-IDE-130). `confirmed` is the person's own press on the card's button on their screen:
    /// without it the answer is the question and nothing is decided. No assistant, tool, mode or timer may call this with `confirmed`.
    fn answer_card(&self, _user: &str, _work: &str, _card: &str, _allow: bool, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Ask the AI IDE to show one of the person's workspaces (F-IDE-132; the chat tool `switch_workspace`). The core only keeps the request: the AI
    /// IDE takes it (`take_open`) and opens the folder after the account's file rules. Without `confirmed` the answer is the question.
    fn ask_open(&self, _user: &str, _workspace: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The folder of the workspace the person asked to see, once (the AI IDE reads it on its tick). `None`: nothing was asked.
    fn take_open(&self, _user: &str) -> Result<Option<String>, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// The limits of background work on this computer (F-IDE-94). Read only.
    fn limits(&self, _user: &str) -> Result<WorkLimitsView, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Start work from the ledger's side (F-IDE-100): the item is made first and the workspace's manager starts the task. Without `confirmed` the answer
    /// is the question and nothing is made.
    fn assign(&self, _user: &str, _workspace: &str, _title: &str, _goal: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Stop the task of an item (it keeps what it did). Without `confirmed` the answer is the question.
    fn cancel(&self, _user: &str, _work: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Pause the task of an item where it is. Without `confirmed` the answer is the question.
    fn pause(&self, _user: &str, _work: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Drop a task that does not run (its working tree goes). Without `confirmed` the answer is the question.
    fn forget(&self, _user: &str, _work: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
    /// Choose how many agents may run at once on this computer. Without `confirmed` the answer is the question and nothing is written.
    fn set_limits(&self, _user: &str, _computer: u32, _confirmed: bool) -> Result<WorkReply, String> {
        Err(WORK_UNAVAILABLE.into())
    }
}
