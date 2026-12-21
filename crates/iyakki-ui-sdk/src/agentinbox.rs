//! The AI IDE's agent inbox, the part without pixels (F-IDE-130..135; owner 2026-12-06: "I can filter when agents are waiting for me and answer. Or I
//! can pick any agent and interact. I can switch workspace, find the progress").
//!
//! WHAT: [`AgentRun`] is one run of one of the person's workspaces as the core lists it (`WorkApi::agents`); [`Inbox`] sorts the runs into the
//! filters (Waiting for me, Working, Done, Failed, All) with a count each, puts what waits for the person first, keeps the pins and the snoozes,
//! searches, says ONCE when a run starts to wait ([`Notice`]), rolls the runs up per workspace for the switcher ([`SpaceProgress`], recent first)
//! and says the last day in one line. [`AgentsPort`] is what the view is handed: the SDK has no file, socket or device access, so the shell adapter
//! turns it into calls on the core's work facet for the signed-in person. [`MemAgents`] follows the core's rules, so a test is faithful.
//!
//! RULES: an approval card is answered only through [`AgentsPort::answer`], which the VIEW calls only for a press on the card's own button (never
//! from this model, a timer or a default key). Pins, snoozes and the recent list live in memory for the session (keeping them in the core is its own
//! row). The model has no clock: `now` is the core's, handed in with every read.
//!
//! HOW TO REMOVE: delete this file, `agentinboxview.rs`, their two test files and their lines in lib.rs and token_tests.rs.

use std::collections::{BTreeMap, BTreeSet};

use crate::work::{WorkError, WorkLine, WorkspaceRun};

/// What a run waits for from the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Nothing,
    /// It asked something and has no approval card: a reply answers it.
    Question,
    /// An approval card waits: only the person's own press answers it.
    Approval,
    /// It cannot go on and says why.
    Blocked,
}

/// Where a run is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Waiting,
    Working,
    Done,
    Failed,
}

/// The filter bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Waiting,
    Working,
    Done,
    Failed,
    All,
}

impl Filter {
    /// In the order of the bar (and of [`Inbox::counts`]).
    pub const ALL: [Filter; 5] = [Filter::Waiting, Filter::Working, Filter::Done, Filter::Failed, Filter::All];

    pub fn label(self) -> &'static str {
        match self {
            Filter::Waiting => "Waiting for me",
            Filter::Working => "Working",
            Filter::Done => "Done",
            Filter::Failed => "Failed",
            Filter::All => "All",
        }
    }

    fn takes(self, b: Bucket) -> bool {
        matches!((self, b), (Filter::All, _) | (Filter::Waiting, Bucket::Waiting) | (Filter::Working, Bucket::Working) | (Filter::Done, Bucket::Done) | (Filter::Failed, Bucket::Failed))
    }
}

/// One run of one workspace. Names, numbers and one line of where it stands; never the goal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentRun {
    /// The work id (`task-...`, `job-...`, `chat-...`).
    pub id: String,
    pub workspace: String,
    /// The workspace's folder as the core names it (the host opens it); empty when the core did not say.
    pub folder: String,
    pub title: String,
    /// `task`, `job` or `chat`.
    pub kind: String,
    /// The core's state word (`running`, `needs approval` or `needs_approval`, `blocked`, `succeeded`, ...).
    pub state: String,
    /// What it waits for or why it ended, in words.
    pub waits_for: String,
    /// The approval card it waits on: (card id, one line).
    pub card: Option<(String, String)>,
    pub pct: u8,
    /// Plan steps done and in all (0 of 0: not known).
    pub steps_done: u32,
    pub steps_total: u32,
    /// Seconds since 1970 (0: not known or not yet).
    pub started: i64,
    pub last_activity: i64,
    pub ended: i64,
    pub cost_cents: u64,
    pub tokens: u64,
    pub paused: bool,
    pub last_text: String,
    pub agent: String,
    pub model: String,
}

/// `45 s`, `12 min`, `2 h 10 min`, `3 d`: a length of time in the largest units that say it.
pub fn span(secs: i64) -> String {
    const MIN: i64 = 60;
    const HOUR: i64 = 3_600;
    const DAY: i64 = 86_400;
    let s = secs.max(0);
    if s < MIN {
        format!("{s} s")
    } else if s < HOUR {
        format!("{} min", s / MIN)
    } else if s < DAY {
        let m = (s % HOUR) / MIN;
        if m == 0 {
            format!("{} h", s / HOUR)
        } else {
            format!("{} h {m} min", s / HOUR)
        }
    } else {
        format!("{} d", s / DAY)
    }
}

fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

impl AgentRun {
    /// The state as it is said (`needs approval`, whichever way the core spelt it).
    pub fn word(&self) -> String {
        self.state.replace('_', " ")
    }

    /// Is it over (nothing will happen to it by itself)?
    pub fn over(&self) -> bool {
        matches!(self.bucket(), Bucket::Done | Bucket::Failed)
    }

    pub fn bucket(&self) -> Bucket {
        match self.word().as_str() {
            "needs approval" | "needs you" | "blocked" => Bucket::Waiting,
            "succeeded" | "done" | "merged" | "cancelled" | "discarded" => Bucket::Done,
            "failed" | "expired" | "poisoned" => Bucket::Failed,
            // running, leased, queued, paused, interrupted and any word a later core adds: work that is not over
            _ => Bucket::Working,
        }
    }

    pub fn wait(&self) -> Wait {
        match self.word().as_str() {
            "blocked" => Wait::Blocked,
            "needs approval" | "needs you" if self.card.is_some() => Wait::Approval,
            "needs approval" | "needs you" => Wait::Question,
            _ => Wait::Nothing,
        }
    }

    /// `site · Build the docs` (the id when it has no title).
    pub fn name(&self) -> String {
        format!("{} · {}", self.workspace, if self.title.trim().is_empty() { &self.id } else { &self.title })
    }

    /// The share of the work that is done, when the core knows: the plan's steps, else its percent.
    pub fn fraction(&self) -> Option<f32> {
        if self.steps_total > 0 {
            Some((self.steps_done.min(self.steps_total)) as f32 / self.steps_total as f32)
        } else if self.pct > 0 {
            Some(f32::from(self.pct.min(100)) / 100.0)
        } else {
            None
        }
    }

    /// The progress strip in words: the state, the steps (or the percent), how long it runs, the last activity, what it waits for, the cost.
    /// What the core did not say is left out.
    pub fn strip(&self, now: i64) -> String {
        let mut p = vec![if self.paused && !self.over() { "paused".to_string() } else { self.word() }];
        if self.steps_total > 0 {
            p.push(format!("{} of {} steps", self.steps_done.min(self.steps_total), self.steps_total));
        } else if self.pct > 0 {
            p.push(format!("{}%", self.pct.min(100)));
        }
        if self.over() {
            if self.started > 0 && self.ended >= self.started {
                p.push(format!("took {}", span(self.ended - self.started)));
            }
            if !self.waits_for.is_empty() {
                p.push(self.waits_for.clone());
            }
        } else {
            if self.started > 0 {
                p.push(span(now - self.started));
            }
            if self.last_activity > 0 {
                p.push(format!("last activity {} ago", span(now - self.last_activity)));
            }
            if !self.waits_for.is_empty() {
                p.push(format!("waits for: {}", self.waits_for));
            }
        }
        if self.cost_cents > 0 {
            p.push(format!("{} spent", money(self.cost_cents)));
        }
        p.join(" · ")
    }

    /// The order of the list: approvals, questions, blocked, then failed, working, done.
    fn rank(&self) -> u8 {
        match (self.wait(), self.bucket()) {
            (Wait::Approval, _) => 0,
            (Wait::Question, _) => 1,
            (Wait::Blocked, _) => 2,
            (_, Bucket::Failed) => 3,
            (_, Bucket::Working) => 4,
            _ => 5,
        }
    }

    /// What makes a wait "the same wait": the card, or the words when there is no card.
    fn wait_key(&self) -> String {
        format!("{}|{}", self.id, self.card.as_ref().map(|c| c.0.as_str()).unwrap_or(&self.waits_for))
    }
}

/// One line of a run's conversation: `you`, `agent`, `tool` or `note`, and the words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TalkLine {
    pub who: String,
    pub text: String,
}

/// The runs with the core's clock at the read (seconds since 1970).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentList {
    pub now: i64,
    pub runs: Vec<AgentRun>,
}

/// "Something waits for you", said once: the host shows it (a toast, the status line) and may play the attention sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// False for what already waited when the inbox was first read (the person just opened it).
    pub sound: bool,
}

/// One workspace in the switcher with its rolled-up progress.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpaceProgress {
    pub session: String,
    pub folder: String,
    /// Open in an AI IDE window now.
    pub open: bool,
    pub waiting: u32,
    pub working: u32,
    pub done: u32,
    pub failed: u32,
    /// The plan steps of its runs that are not over, added up (0 of 0: none known).
    pub steps_done: u32,
    pub steps_total: u32,
    /// Why nothing new starts there (empty when it is not held).
    pub held: String,
}

impl SpaceProgress {
    /// `2 waiting for you, 1 working · 3 of 7 steps · open in the AI IDE`.
    pub fn line(&self) -> String {
        let mut counts = vec![];
        for (n, w) in [(self.waiting, "waiting for you"), (self.working, "working"), (self.failed, "failed"), (self.done, "done")] {
            if n > 0 {
                counts.push(format!("{n} {w}"));
            }
        }
        let mut p = vec![if counts.is_empty() { "nothing running".to_string() } else { counts.join(", ") }];
        if self.steps_total > 0 {
            p.push(format!("{} of {} steps", self.steps_done, self.steps_total));
        }
        if !self.held.is_empty() {
            p.push(format!("held: {}", self.held));
        }
        p.push(if self.open { "open in the AI IDE" } else { "in the background" }.to_string());
        p.join(" · ")
    }
}

/// F-IDE-138: what the person keeps in the inbox (the pinned runs, the snoozed ones with the second they wake, the workspaces they went to last, newest first).
/// The core keeps it per person; plain words and numbers only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxPrefs {
    pub pins: Vec<String>,
    pub snoozed: Vec<(String, i64)>,
    pub recents: Vec<String>,
}

/// The most pinned runs, snoozed runs and recent workspaces that are kept, and the longest name.
pub const MAX_PREF_RUNS: usize = 200;
pub const MAX_PREF_RECENTS: usize = 20;
pub const MAX_PREF_NAME: usize = 128;

/// F-IDE-139: a run whose conversation holds the searched words, found by the core (also one the person never opened here).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TalkHit {
    pub id: String,
    pub snippet: String,
}

/// F-IDE-150: one subtask (plan row) of a run: `state` is done, working, open, waiting, review or blocked; `owner` the agent that works the run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subtask {
    pub id: String,
    pub title: String,
    pub state: String,
    pub waits_for: String,
    pub owner: String,
}

/// F-IDE-141: a saved start of an agent run for one workspace (the person's own words).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartTemplate {
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub goal: String,
}

/// F-MOB-196: the one sentence for what waits for the person, used by the computer's Home, the shell and the phone's inbox alike.
/// `total` is everything that waits; `at_machine` is the part only the computer may answer (approval cards, blocked runs).
pub fn waiting_phrase(total: u32, at_machine: u32) -> String {
    match (total, at_machine) {
        (0, _) => "Nothing is waiting for you".to_string(),
        (n, 0) => format!("{n} waiting for you"),
        (n, m) => format!("{n} waiting for you, {m} only at the computer"),
    }
}

/// F-MOB-196: how many runs wait for the person (snoozed ones whose time has not come are not counted) and how many of them only the computer may
/// answer. The phone's `mobile.waiting` counts the same way.
pub fn waiting_counts(l: &AgentList, snoozed: &[(String, i64)]) -> (u32, u32) {
    let mut total = 0;
    let mut at_machine = 0;
    for r in l.runs.iter().filter(|r| r.bucket() == Bucket::Waiting && !snoozed.iter().any(|(id, until)| *id == r.id && *until > l.now)) {
        total += 1;
        if r.wait() != Wait::Question {
            at_machine += 1;
        }
    }
    (total, at_machine)
}

/// What the agent inbox asks of the core, for the signed-in person. Every refusal is a sentence.
pub trait AgentsPort {
    /// The person's runs over all workspaces, with the core's clock.
    fn agents(&mut self) -> Result<AgentList, WorkError>;
    /// The person's workspaces that have work in the core (for the switcher: open or not, held or not). A port that cannot say has none.
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        Ok(vec![])
    }
    /// F-MOB-14: how the person's background work is going on this computer, as counts only (what waits for the person, what is blocked, running,
    /// queued, failed, the cost). A port that keeps none says `Unavailable`.
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-MOB-194: the computer's role in fleet work, as a word: `master`, `host` (a slave) or `none`. A port that cannot say says `Unavailable`.
    fn fleet_role(&mut self) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// The conversation of one run.
    fn talk(&mut self, _id: &str) -> Result<Vec<TalkLine>, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// Send the run a message (a reply, a correction). The answer says what happened.
    fn tell(&mut self, _id: &str, _text: &str) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// The PERSON pressed Allow or Deny on this card. Called for that press only.
    fn answer(&mut self, _id: &str, _card: &str, _allow: bool) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    fn pause(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    fn resume(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// Stop the run (it keeps what it did). The VIEW has asked the person already.
    fn cancel(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-150: the subtasks of one run (the plan rows it works through), with the agent that works it. A port that cannot say gives `Unavailable`.
    fn subtasks(&mut self, _id: &str) -> Result<Vec<Subtask>, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-150: a message about one subtask to the agent that works the run. The VIEW asks the person first; the answer says what happened.
    fn tell_subtask(&mut self, _id: &str, _subtask: &str, _text: &str) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-151: hand a stopped run to another model on this computer. Without `confirmed` the core checks the run and answers with its question (nothing
    /// changes); with it the run starts again with `model`, its goal and changes going with it and its conversation staying behind. The VIEW asks the person first.
    fn hand_on_model(&mut self, _id: &str, _model: &str, _confirmed: bool) -> Result<(bool, String), WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-141: the person's saved starts. A port that keeps none says `Unavailable`.
    fn templates(&mut self) -> Result<Vec<StartTemplate>, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-141a: keep these as the person's saved starts (the whole list; the core drops what is not fit).
    fn set_templates(&mut self, _t: &[StartTemplate]) -> Result<(), WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-141: start a new run in a workspace from a saved start. Without `confirmed` the answer is the question the person is asked (nothing starts);
    /// with it the run starts and the answer says so. The VIEW has asked the person first.
    fn start_template(&mut self, _workspace: &str, _title: &str, _goal: &str, _confirmed: bool) -> Result<(bool, String), WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-139: the runs of the person's own whose conversation holds these words (the core looks; at most 20). A port that cannot search says
    /// `Unavailable` and the inbox searches the rows and the conversations it has read.
    fn search_talk(&mut self, _query: &str) -> Result<Vec<TalkHit>, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-138: the pins, snoozes and recent workspaces the core kept for the person. A port that keeps none says `Unavailable` and the inbox keeps them
    /// for the session only.
    fn prefs(&mut self) -> Result<InboxPrefs, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// F-IDE-138: keep these for the person (the whole set; the core bounds it).
    fn set_prefs(&mut self, _p: &InboxPrefs) -> Result<(), WorkError> {
        Err(WorkError::Unavailable)
    }
}

/// An in-memory ledger of runs that follows the core's rules. `log` says what was asked (never the typed words); `reads` counts `agents`.
#[derive(Default)]
pub struct MemAgents {
    runs: Vec<AgentRun>,
    now: i64,
    spaces: Vec<WorkspaceRun>,
    talks: BTreeMap<String, Vec<TalkLine>>,
    kept: Option<InboxPrefs>,
    prefs_off: bool,
    search_off: bool,
    templates: Vec<StartTemplate>,
    subtasks: BTreeMap<String, Vec<Subtask>>,
    off: bool,
    pub log: Vec<String>,
    pub reads: u32,
    background: Option<WorkLine>,
    fleet_role: Option<String>,
}

impl MemAgents {
    /// What the made-up computer says its fleet role is (F-MOB-194); before this call it says nothing.
    pub fn set_fleet_role(&mut self, word: &str) {
        self.fleet_role = Some(word.to_string());
    }

    /// What the made-up computer says about its background work (F-MOB-14); before this call it keeps none.
    pub fn set_background(&mut self, line: WorkLine) {
        self.background = Some(line);
    }

    pub fn new() -> MemAgents {
        MemAgents::default()
    }

    /// A core that serves no work ledger.
    pub fn unavailable() -> MemAgents {
        MemAgents { off: true, ..MemAgents::default() }
    }

    /// The runs the core would list, and its clock.
    pub fn set(&mut self, runs: Vec<AgentRun>, now: i64) {
        self.runs = runs;
        self.now = now;
    }

    pub fn set_workspaces(&mut self, w: Vec<WorkspaceRun>) {
        self.spaces = w;
    }

    pub fn set_talk(&mut self, id: &str, t: Vec<TalkLine>) {
        self.talks.insert(id.to_string(), t);
    }

    /// The subtasks the core would give for one run.
    pub fn set_subtasks(&mut self, id: &str, s: Vec<Subtask>) {
        self.subtasks.insert(id.to_string(), s);
    }

    /// The saved starts the core would give.
    pub fn set_templates(&mut self, t: Vec<StartTemplate>) {
        self.templates = t;
    }

    /// A core that cannot search conversations (its `search_talk` says Unavailable).
    pub fn set_search_off(&mut self) {
        self.search_off = true;
    }

    /// A core that keeps no pins or snoozes (its `prefs` says Unavailable), the runs still served.
    pub fn set_prefs_off(&mut self) {
        self.prefs_off = true;
    }

    fn on(&self) -> Result<(), WorkError> {
        if self.off {
            Err(WorkError::Unavailable)
        } else {
            Ok(())
        }
    }

    fn run_mut(&mut self, id: &str) -> Result<&mut AgentRun, WorkError> {
        self.runs.iter_mut().find(|r| r.id == id).ok_or_else(|| WorkError::Refused(format!("no run {id} in your workspaces")))
    }
}

impl AgentsPort for MemAgents {
    fn fleet_role(&mut self) -> Result<String, WorkError> {
        self.on()?;
        self.fleet_role.clone().ok_or(WorkError::Unavailable)
    }
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        self.on()?;
        self.background.clone().ok_or(WorkError::Unavailable)
    }
    fn subtasks(&mut self, id: &str) -> Result<Vec<Subtask>, WorkError> {
        self.on()?;
        self.run_mut(id)?;
        Ok(self.subtasks.get(id).cloned().unwrap_or_default())
    }
    fn tell_subtask(&mut self, id: &str, subtask: &str, text: &str) -> Result<String, WorkError> {
        self.on()?;
        self.run_mut(id)?;
        if !self.subtasks.get(id).is_some_and(|v| v.iter().any(|s| s.id == subtask)) {
            return Err(WorkError::Refused(format!("no subtask {subtask} in {id}")));
        }
        if text.trim().is_empty() {
            return Err(WorkError::Refused("write the message first".into()));
        }
        self.log.push(format!("tell_subtask {id} {subtask}"));
        Ok(format!("Sent to the agent that works {id}, about {subtask}."))
    }
    fn hand_on_model(&mut self, id: &str, model: &str, confirmed: bool) -> Result<(bool, String), WorkError> {
        self.on()?;
        let model = model.trim().to_string();
        let r = self.run_mut(id)?;
        if model.is_empty() {
            return Err(WorkError::Refused("name the model".into()));
        }
        if !(r.paused || r.over()) {
            return Err(WorkError::Refused(format!("the task is {}: pause it first, then hand it to another model", r.word())));
        }
        if r.model == model {
            return Err(WorkError::Refused(format!("the run already works with {model}")));
        }
        if !confirmed {
            return Ok((false, format!("Hand {id} to the model {model}? Its goal and changes move with it; its conversation does not.")));
        }
        r.model = model.clone();
        r.paused = false;
        r.state = "queued".into();
        r.ended = 0;
        r.waits_for.clear();
        self.log.push(format!("hand_on_model {id} {model}"));
        Ok((true, format!("{id} starts again with {model}: its goal and its changes went with it, its conversation did not.")))
    }
    fn set_templates(&mut self, t: &[StartTemplate]) -> Result<(), WorkError> {
        self.on()?;
        self.templates = t.to_vec();
        self.log.push(format!("set_templates {}", t.len()));
        Ok(())
    }
    fn templates(&mut self) -> Result<Vec<StartTemplate>, WorkError> {
        self.on()?;
        Ok(self.templates.clone())
    }
    fn start_template(&mut self, workspace: &str, title: &str, _goal: &str, confirmed: bool) -> Result<(bool, String), WorkError> {
        self.on()?;
        if !confirmed {
            return Ok((false, format!("Start a new background task \"{title}\" in {workspace}?")));
        }
        self.log.push(format!("start {workspace} {title}"));
        Ok((true, "Started task-99.".into()))
    }
    fn search_talk(&mut self, query: &str) -> Result<Vec<TalkHit>, WorkError> {
        self.on()?;
        if self.search_off {
            return Err(WorkError::Unavailable);
        }
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        Ok(self
            .talks
            .iter()
            .filter_map(|(id, lines)| lines.iter().find(|l| words.iter().all(|w| l.text.to_lowercase().contains(w.as_str()))).map(|l| TalkHit { id: id.clone(), snippet: l.text.clone() }))
            .collect())
    }
    fn prefs(&mut self) -> Result<InboxPrefs, WorkError> {
        self.on()?;
        if self.prefs_off {
            return Err(WorkError::Unavailable);
        }
        Ok(self.kept.clone().unwrap_or_default())
    }
    fn set_prefs(&mut self, p: &InboxPrefs) -> Result<(), WorkError> {
        self.on()?;
        if self.prefs_off {
            return Err(WorkError::Unavailable);
        }
        self.kept = Some(p.clone());
        self.log.push("set_prefs".into());
        Ok(())
    }
    fn agents(&mut self) -> Result<AgentList, WorkError> {
        self.on()?;
        self.reads += 1;
        Ok(AgentList { now: self.now, runs: self.runs.clone() })
    }
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        self.on()?;
        Ok(self.spaces.clone())
    }
    fn talk(&mut self, id: &str) -> Result<Vec<TalkLine>, WorkError> {
        self.on()?;
        self.run_mut(id)?;
        Ok(self.talks.get(id).cloned().unwrap_or_default())
    }
    fn tell(&mut self, id: &str, text: &str) -> Result<String, WorkError> {
        self.on()?;
        if text.trim().is_empty() {
            return Err(WorkError::Refused("write the message first".into()));
        }
        self.run_mut(id)?;
        self.talks.entry(id.to_string()).or_default().push(TalkLine { who: "you".into(), text: text.trim().to_string() });
        self.log.push(format!("tell {id}"));
        Ok(format!("Sent to {id}."))
    }
    fn answer(&mut self, id: &str, card: &str, allow: bool) -> Result<String, WorkError> {
        self.on()?;
        let r = self.run_mut(id)?;
        if r.card.as_ref().map(|c| c.0.as_str()) != Some(card) {
            return Err(WorkError::Refused("that approval is not waiting in this task".into()));
        }
        // the agent goes on after either answer (a refused call is the tool's result)
        r.card = None;
        r.waits_for.clear();
        r.state = "running".into();
        self.log.push(format!("answer {id} {card} {}", if allow { "allow" } else { "deny" }));
        Ok(format!("{} for {id}.", if allow { "Allowed" } else { "Denied" }))
    }
    fn pause(&mut self, id: &str) -> Result<String, WorkError> {
        self.on()?;
        let r = self.run_mut(id)?;
        if r.over() || r.paused {
            return Err(WorkError::Refused(format!("the task is {}", if r.paused { "paused".to_string() } else { r.word() })));
        }
        r.paused = true;
        self.log.push(format!("pause {id}"));
        Ok(format!("Paused {id}."))
    }
    fn resume(&mut self, id: &str) -> Result<String, WorkError> {
        self.on()?;
        let r = self.run_mut(id)?;
        if !(r.paused || r.bucket() == Bucket::Failed) {
            return Err(WorkError::Refused(format!("the task is {}", r.word())));
        }
        r.paused = false;
        if r.over() {
            r.state = "queued".into();
            r.ended = 0;
            r.waits_for.clear();
        }
        self.log.push(format!("resume {id}"));
        Ok(format!("{id} goes on."))
    }
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.on()?;
        let now = self.now;
        let r = self.run_mut(id)?;
        if r.over() {
            return Err(WorkError::Refused(format!("the task is {}", r.word())));
        }
        r.state = "cancelled".into();
        r.card = None;
        r.paused = false;
        r.ended = now;
        self.log.push(format!("cancel {id}"));
        Ok(format!("Stopped {id}. It kept what it did."))
    }
}

/// The inbox: the runs as last read, the person's filter, search, pins, snoozes and recent workspaces.
pub struct Inbox {
    runs: Vec<AgentRun>,
    spaces: Vec<WorkspaceRun>,
    now: i64,
    filter: Filter,
    query: String,
    pins: BTreeSet<String>,
    /// Run id to the second it wakes.
    snoozed: BTreeMap<String, i64>,
    /// The workspaces the person switched to, the last one first.
    recents: Vec<String>,
    /// The waits the person was told about already (`AgentRun::wait_key`).
    told: BTreeSet<String>,
    notice: Option<Notice>,
    first: bool,
    /// The lower-case words of the conversations the person opened, by run (so search finds them).
    talks: BTreeMap<String, String>,
    /// F-IDE-138: a pin, a snooze or a recent workspace changed since the last time the view kept them.
    dirty: bool,
    /// F-IDE-139: the search text the core answered for, and the runs it found (so a run never opened here is found by what it said).
    core_hits: (String, BTreeSet<String>),
}

impl Default for Inbox {
    fn default() -> Inbox {
        Inbox::new()
    }
}

/// Is `q` a part of `name`, or its letters in order (`st` finds `site`)? Any case.
fn fuzzy(name: &str, q: &str) -> bool {
    let (n, q) = (name.to_lowercase(), q.trim().to_lowercase());
    if q.is_empty() || n.contains(&q) {
        return true;
    }
    let mut it = n.chars();
    q.chars().all(|c| it.any(|x| x == c))
}

impl Inbox {
    pub fn new() -> Inbox {
        Inbox { runs: vec![], spaces: vec![], now: 0, filter: Filter::Waiting, query: String::new(), pins: BTreeSet::new(), snoozed: BTreeMap::new(), recents: vec![], told: BTreeSet::new(), notice: None, first: true, talks: BTreeMap::new(), dirty: false, core_hits: (String::new(), BTreeSet::new()) }
    }

    /// What the core says now. Snoozes whose time came end; pins, snoozes and remembered talk of runs that left the ledger go with them; runs that
    /// newly wait for the person make ONE notice.
    pub fn load(&mut self, runs: Vec<AgentRun>, spaces: Vec<WorkspaceRun>, now: i64) {
        self.runs = runs;
        self.spaces = spaces;
        self.now = now;
        let here: BTreeSet<&str> = self.runs.iter().map(|r| r.id.as_str()).collect();
        let before = (self.snoozed.len(), self.pins.len());
        self.snoozed.retain(|id, until| *until > now && here.contains(id.as_str()));
        self.pins.retain(|id| here.contains(id.as_str()));
        self.dirty |= before != (self.snoozed.len(), self.pins.len());
        self.talks.retain(|id, _| here.contains(id.as_str()));
        // the notice: waits that are new since the last read, not snoozed
        let waiting: Vec<&AgentRun> = self.runs.iter().filter(|r| r.bucket() == Bucket::Waiting && !self.snoozed.contains_key(&r.id)).collect();
        let fresh: Vec<&AgentRun> = waiting.iter().copied().filter(|r| !self.told.contains(&r.wait_key())).collect();
        if !fresh.is_empty() {
            let text = match fresh.as_slice() {
                [one] => format!("{} waits for you{}", one.name(), if one.waits_for.is_empty() { String::new() } else { format!(": {}", one.waits_for) }),
                more => format!("{} agents wait for you", more.len()),
            };
            self.notice = Some(Notice { text, sound: !self.first });
        }
        // a wait that ended is forgotten, so the same card id used again later is news again
        let keys: BTreeSet<String> = waiting.iter().map(|r| r.wait_key()).collect();
        self.told = keys;
        self.first = false;
    }

    /// The notice of the last read, once.
    pub fn take_notice(&mut self) -> Option<Notice> {
        self.notice.take()
    }

    /// The core's clock at the last read.
    pub fn now(&self) -> i64 {
        self.now
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
    }

    pub fn get(&self, id: &str) -> Option<&AgentRun> {
        self.runs.iter().find(|r| r.id == id)
    }

    fn is_snoozed(&self, id: &str) -> bool {
        self.snoozed.contains_key(id)
    }

    /// How many runs each filter holds, in the order of [`Filter::ALL`]. A snoozed run is not counted as waiting; the search does not change a count.
    pub fn counts(&self) -> [u32; 5] {
        let mut n = [0u32; 5];
        for r in &self.runs {
            n[4] += 1;
            match r.bucket() {
                Bucket::Waiting if self.is_snoozed(&r.id) => {}
                Bucket::Waiting => n[0] += 1,
                Bucket::Working => n[1] += 1,
                Bucket::Done => n[2] += 1,
                Bucket::Failed => n[3] += 1,
            }
        }
        n
    }

    /// The badge of the tab, the tile and the Home chip: how many runs wait for the person; empty when none does.
    pub fn badge(&self) -> String {
        match self.counts()[0] {
            0 => String::new(),
            n => n.to_string(),
        }
    }

    /// The words of a filter's chip: its label and its count (`Waiting for me 3`; the label alone at 0).
    pub fn chip(&self, f: Filter) -> String {
        let n = self.counts()[Filter::ALL.iter().position(|x| *x == f).unwrap_or(0)];
        if n == 0 {
            f.label().to_string()
        } else {
            format!("{} {n}", f.label())
        }
    }

    fn matches(&self, r: &AgentRun) -> bool {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.core_hits.0 == q && self.core_hits.1.contains(&r.id) {
            return true;
        }
        let hay = format!("{} {} {} {} {} {} {}", r.title, r.workspace, r.waits_for, r.last_text, r.id, r.word(), self.talks.get(&r.id).map(String::as_str).unwrap_or("")).to_lowercase();
        q.split_whitespace().all(|w| hay.contains(w))
    }

    /// The runs of the filter that match the search: pinned first, then what waits for the person (approvals, questions, blocked), failed, working,
    /// done; the most recent activity first within each. A snoozed run is not in Waiting for me (it is in All).
    pub fn rows(&self) -> Vec<AgentRun> {
        let mut v: Vec<&AgentRun> = self.runs.iter().filter(|r| self.filter.takes(r.bucket()) && self.matches(r)).filter(|r| !(self.filter == Filter::Waiting && self.is_snoozed(&r.id))).collect();
        v.sort_by(|a, b| (!self.pins.contains(&a.id), a.rank(), -a.last_activity, &a.id).cmp(&(!self.pins.contains(&b.id), b.rank(), -b.last_activity, &b.id)));
        v.into_iter().cloned().collect()
    }

    /// Pin or unpin a run; true when it is pinned now.
    pub fn pin(&mut self, id: &str) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        self.dirty = true;
        if self.pins.remove(id) {
            false
        } else {
            self.pins.insert(id.to_string());
            true
        }
    }

    pub fn pinned(&self, id: &str) -> bool {
        self.pins.contains(id)
    }

    /// Hide a waiting run from Waiting for me and from the badge for this many minutes (of the core's clock).
    pub fn snooze(&mut self, id: &str, minutes: i64) {
        if self.get(id).is_some() && minutes > 0 {
            self.snoozed.insert(id.to_string(), self.now + minutes * 60);
            self.dirty = true;
        }
    }

    pub fn unsnooze(&mut self, id: &str) {
        self.dirty |= self.snoozed.remove(id).is_some();
    }

    pub fn snoozed_until(&self, id: &str) -> Option<i64> {
        self.snoozed.get(id).copied()
    }

    /// The conversation of a run the person opened: search finds its words from now on.
    pub fn remember_talk(&mut self, id: &str, lines: &[TalkLine]) {
        self.talks.insert(id.to_string(), lines.iter().map(|l| l.text.to_lowercase()).collect::<Vec<_>>().join(" "));
    }

    /// The person went to this workspace: it is first in the switcher from now on.
    pub fn note_switch(&mut self, session: &str) {
        self.recents.retain(|s| s != session);
        self.recents.insert(0, session.to_string());
        self.recents.truncate(MAX_PREF_RECENTS);
        self.dirty = true;
    }

    /// F-IDE-139: the runs the core found for this search text (what the person typed, lower case, trimmed).
    pub fn set_core_hits(&mut self, query: &str, ids: Vec<String>) {
        self.core_hits = (query.trim().to_lowercase(), ids.into_iter().collect());
    }

    /// F-IDE-138: what is kept for the person (to hand to the core).
    pub fn prefs(&self) -> InboxPrefs {
        InboxPrefs { pins: self.pins.iter().cloned().collect(), snoozed: self.snoozed.iter().map(|(k, v)| (k.clone(), *v)).collect(), recents: self.recents.clone() }
    }

    /// F-IDE-138: take what the core kept. Names that are empty or too long, and what is beyond the limits, are left out; nothing is marked as changed.
    /// Snoozes that already ended go at the next read of the runs.
    pub fn set_prefs(&mut self, p: InboxPrefs) {
        let ok = |s: &String| !s.is_empty() && s.len() <= MAX_PREF_NAME && !s.chars().any(char::is_control);
        self.pins = p.pins.into_iter().filter(ok).take(MAX_PREF_RUNS).collect();
        self.snoozed = p.snoozed.into_iter().filter(|(k, _)| ok(k)).take(MAX_PREF_RUNS).collect();
        self.recents = p.recents.into_iter().filter(ok).take(MAX_PREF_RECENTS).collect();
        self.dirty = false;
    }

    /// True once after a change the core has not been told about.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// The switcher: every workspace the core listed or that has a run, with its roll-up; the ones the person went to last first, then the ones
    /// with the most waiting, then by name. `query` narrows by a part of the name or its letters in order.
    pub fn spaces(&self, query: &str) -> Vec<SpaceProgress> {
        let mut by: BTreeMap<String, SpaceProgress> = BTreeMap::new();
        for w in &self.spaces {
            by.insert(w.session.clone(), SpaceProgress { session: w.session.clone(), folder: w.folder.clone(), open: w.open, held: w.held.clone(), ..Default::default() });
        }
        for r in &self.runs {
            let s = by.entry(r.workspace.clone()).or_insert_with(|| SpaceProgress { session: r.workspace.clone(), ..Default::default() });
            if s.folder.is_empty() {
                s.folder = r.folder.clone();
            }
            match r.bucket() {
                Bucket::Waiting => s.waiting += 1,
                Bucket::Working => s.working += 1,
                Bucket::Done => s.done += 1,
                Bucket::Failed => s.failed += 1,
            }
            if !r.over() && r.steps_total > 0 {
                s.steps_done += r.steps_done.min(r.steps_total);
                s.steps_total += r.steps_total;
            }
        }
        let mut v: Vec<SpaceProgress> = by.into_values().filter(|s| fuzzy(&s.session, query)).collect();
        let place = |s: &SpaceProgress| self.recents.iter().position(|r| *r == s.session).unwrap_or(usize::MAX);
        v.sort_by(|a, b| (place(a), std::cmp::Reverse(a.waiting), &a.session).cmp(&(place(b), std::cmp::Reverse(b.waiting), &b.session)));
        v
    }

    /// The last day in one line: what finished and failed in the last 24 hours, what waits and works now, what was spent. Empty when there is
    /// nothing to say.
    pub fn digest(&self) -> String {
        const DAY: i64 = 86_400;
        let recent = |r: &&AgentRun| r.ended > 0 && self.now - r.ended <= DAY;
        let finished = self.runs.iter().filter(|r| r.bucket() == Bucket::Done).filter(recent).count();
        let failed = self.runs.iter().filter(|r| r.bucket() == Bucket::Failed).filter(recent).count();
        let c = self.counts();
        if finished + failed == 0 && c[0] + c[1] == 0 {
            return String::new();
        }
        let cost: u64 = self.runs.iter().map(|r| r.cost_cents).sum();
        let mut p = vec![format!("Last 24 h: {finished} finished, {failed} failed"), format!("now {} waiting for you, {} working", c[0], c[1])];
        if cost > 0 {
            p.push(format!("{} spent", money(cost)));
        }
        p.join(" · ")
    }
}

#[cfg(test)]
#[path = "agentinbox_tests.rs"]
mod tests;
