//! The feature ledger of the AI IDE (docs/development/FEATURE-LEDGER-PLAN.md, slices 1 and 2; rows F-IDE-26 and F-IDE-27).
//!
//! A feature is a stream of append-only events. `fold` reads the current state of one feature from its events. An event kind this
//! program does not know is kept as `Event::Unknown` and written back unchanged; an unknown field of a known event goes to `extra`
//! and is written back. A reader refuses only a higher MAJOR schema version, and says so in words.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

/// The schema version this program writes.
pub const SCHEMA_VERSION: &str = "1.0";
/// The highest MAJOR schema version this program reads.
pub const SCHEMA_MAJOR: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum LedgerError {
    /// An event (or a file header) was written with a higher major version than this program reads.
    NewerSchema { found: String },
    /// A line or event is not what the schema says.
    Malformed(String),
    /// A feature id with a slash, `..`, a leading dot or a character outside letters, digits, `-`, `_`, `.`.
    BadFeatureId(String),
    /// A line in the middle of a file does not parse (a torn LAST line is skipped, not reported here).
    Corrupt { line: usize, why: String },
    Io(String),
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LedgerError::NewerSchema { found } => write!(
                f,
                "this ledger entry uses schema {found}, a newer major version than this IYAKKI reads (schema {SCHEMA_MAJOR}.x). \
                 It is not shown here and is not changed. Update IYAKKI to read it."
            ),
            LedgerError::Malformed(why) => write!(f, "ledger entry is malformed: {why}"),
            LedgerError::BadFeatureId(id) => write!(f, "`{id}` is not a feature id (letters, digits, dash, underscore and dot; no slash or `..`)"),
            LedgerError::Corrupt { line, why } => write!(f, "ledger line {line} is damaged: {why}"),
            LedgerError::Io(why) => write!(f, "ledger file error: {why}"),
        }
    }
}

impl std::error::Error for LedgerError {}

/// Refuses a feature id that could leave its folder or name a hidden file.
pub fn check_id(id: &str) -> Result<(), LedgerError> {
    let ok = !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('.')
        && !id.contains("..")
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if ok {
        Ok(())
    } else {
        Err(LedgerError::BadFeatureId(id.to_string()))
    }
}

fn read_body<T: serde::de::DeserializeOwned>(kind: &str, body: Value) -> Result<T, LedgerError> {
    serde_json::from_value(body).map_err(|e| LedgerError::Malformed(format!("{kind}: {e}")))
}

fn tagged<T: Serialize>(kind: &str, body: &T) -> Value {
    let mut v = serde_json::to_value(body).expect("a ledger event serialises");
    if let Value::Object(m) = &mut v {
        m.insert("kind".to_string(), Value::String(kind.to_string()));
    }
    v
}

// ---- events -------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenedEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub feature: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    pub summary: String,
    /// Custom fields of the feature (owner, client, priority...).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    /// person, copilot, claude-code, built-in, haiku...
    pub agent_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Where a feature stopped when it was interrupted (the saved place a resume continues from).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    /// queued, running, needs_you, stopped, interrupted, done
    pub state: String,
    /// Why it stopped (usage_limit, crash, person...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The text boot id of the machine that wrote this state (restart detection, F-IDE-36).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<String>,
    /// Why it was interrupted: power cut, crash, update, reboot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// Where it stopped, for an `interrupted` state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    #[serde(rename = "impl", default, skip_serializing_if = "Option::is_none")]
    pub impl_pct: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests_written: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests_run: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
    /// Commit, file, test, row or known issue this decision led to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One implementation entry: `item` is `commit`, `test_run` or `row_change`; the other fields depend on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImplementationEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub item: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// red or green
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impl_before: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impl_after: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_before: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_after: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    /// open, ahead, merged, superseded, parked, abandoned
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub text: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The merge status of a task node (the same words as a `merge` event).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MergeFields {
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// One task of a feature's DAG (plan section 7). `depends_on` lists the task ids it waited for; `parent` the task that split it off.
/// A task event may also carry its `state`, `summary` and `merge` (the node's current values, the latest one wins).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskEvent {
    pub at: u64,
    pub by: String,
    pub v: String,
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeFields>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One line of a feature's ledger. `Unknown` keeps the whole original object, so it is written back unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Opened(OpenedEvent),
    Branch(BranchEvent),
    Agent(AgentEvent),
    State(StateEvent),
    Progress(ProgressEvent),
    Decision(DecisionEvent),
    Implementation(ImplementationEvent),
    Merge(MergeEvent),
    Note(NoteEvent),
    Task(TaskEvent),
    Unknown { kind: String, raw: Value },
}

impl Event {
    /// Reads one event object. A higher major schema version is refused (`LedgerError::NewerSchema`), a lower or equal one reads.
    pub fn from_json(value: &Value) -> Result<Event, LedgerError> {
        let obj = value
            .as_object()
            .ok_or_else(|| LedgerError::Malformed("an entry is not an object".to_string()))?;
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| LedgerError::Malformed("no kind".to_string()))?
            .to_string();
        let v = obj
            .get("v")
            .and_then(Value::as_str)
            .ok_or_else(|| LedgerError::Malformed(format!("{kind}: no schema version")))?;
        let major: u32 = v
            .split('.')
            .next()
            .and_then(|m| m.parse().ok())
            .ok_or_else(|| LedgerError::Malformed(format!("schema version `{v}` is not a number")))?;
        if major > SCHEMA_MAJOR {
            return Err(LedgerError::NewerSchema { found: v.to_string() });
        }
        let mut body = obj.clone();
        body.remove("kind");
        let body = Value::Object(body);
        Ok(match kind.as_str() {
            "opened" => Event::Opened(read_body(&kind, body)?),
            "branch" => Event::Branch(read_body(&kind, body)?),
            "agent" => Event::Agent(read_body(&kind, body)?),
            "state" => Event::State(read_body(&kind, body)?),
            "progress" => Event::Progress(read_body(&kind, body)?),
            "decision" => Event::Decision(read_body(&kind, body)?),
            "implementation" => Event::Implementation(read_body(&kind, body)?),
            "merge" => Event::Merge(read_body(&kind, body)?),
            "note" => Event::Note(read_body(&kind, body)?),
            "task" => Event::Task(read_body(&kind, body)?),
            _ => Event::Unknown { kind, raw: value.clone() },
        })
    }

    /// The event as the JSON object written to the ledger (unknown fields included).
    pub fn to_json(&self) -> Value {
        match self {
            Event::Opened(x) => tagged("opened", x),
            Event::Branch(x) => tagged("branch", x),
            Event::Agent(x) => tagged("agent", x),
            Event::State(x) => tagged("state", x),
            Event::Progress(x) => tagged("progress", x),
            Event::Decision(x) => tagged("decision", x),
            Event::Implementation(x) => tagged("implementation", x),
            Event::Merge(x) => tagged("merge", x),
            Event::Note(x) => tagged("note", x),
            Event::Task(x) => tagged("task", x),
            Event::Unknown { raw, .. } => raw.clone(),
        }
    }

    /// The event's time (unix seconds).
    pub fn at(&self) -> u64 {
        match self {
            Event::Opened(x) => x.at,
            Event::Branch(x) => x.at,
            Event::Agent(x) => x.at,
            Event::State(x) => x.at,
            Event::Progress(x) => x.at,
            Event::Decision(x) => x.at,
            Event::Implementation(x) => x.at,
            Event::Merge(x) => x.at,
            Event::Note(x) => x.at,
            Event::Task(x) => x.at,
            Event::Unknown { raw, .. } => raw.get("at").and_then(Value::as_u64).unwrap_or(0),
        }
    }
}

// ---- fold ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateName {
    Queued,
    Running,
    NeedsYou,
    Stopped,
    Interrupted,
    Done,
}

/// A node of the task DAG. `unknown` is true for a `depends_on` id that has no `task` event (shown, never dropped).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskNode {
    pub id: String,
    pub unknown: bool,
    pub title: Option<String>,
    pub state: Option<StateName>,
    pub agent: Option<String>,
    pub branch: Option<String>,
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub merge: MergeStatus,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// `from` waited for `to`.
    DependsOn,
    /// `from` was split off from `to`.
    Parent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
}

/// The task DAG of one feature. `refused` names each cycle in words; the edge that closes a cycle is left out, the rest stays.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Graph {
    pub nodes: Vec<TaskNode>,
    pub edges: Vec<Edge>,
    pub refused: Vec<String>,
}

impl Graph {
    fn deps_map(&self) -> BTreeMap<String, Vec<String>> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in self.edges.iter().filter(|e| e.kind == EdgeKind::DependsOn) {
            map.entry(e.from.clone()).or_default().push(e.to.clone());
        }
        map
    }

    fn sorted_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.nodes.iter().map(|n| n.id.clone()).collect();
        ids.sort();
        ids
    }

    /// The longest chain by `depends_on` edges, first (no dependencies) to last; ties keep the lower task id.
    pub fn critical_path(&self) -> Vec<String> {
        let deps = self.deps_map();
        let mut best: BTreeMap<String, (usize, Option<String>)> = BTreeMap::new();
        let ids = self.sorted_ids();
        for id in &ids {
            depth_of(id, &deps, &mut best);
        }
        let mut end: Option<String> = None;
        let mut end_depth = 0;
        for id in &ids {
            let d = best[id].0;
            if d > end_depth {
                end_depth = d;
                end = Some(id.clone());
            }
        }
        let mut path = Vec::new();
        let mut cur = end;
        while let Some(c) = cur {
            cur = best[&c].1.clone();
            path.push(c);
        }
        path.reverse();
        path
    }

    /// Every task after the tasks it waits for (dependencies first); ties by task id.
    pub fn topological_order(&self) -> Vec<String> {
        let deps = self.deps_map();
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for id in self.sorted_ids() {
            topo_visit(&id, &deps, &mut seen, &mut out);
        }
        out
    }
}

/// Number of tasks in the longest chain ending at `id`, and the task before it on that chain.
fn depth_of(id: &str, deps: &BTreeMap<String, Vec<String>>, best: &mut BTreeMap<String, (usize, Option<String>)>) -> usize {
    if let Some((d, _)) = best.get(id) {
        return *d;
    }
    let mut most = 0;
    let mut pred: Option<String> = None;
    for w in deps.get(id).cloned().unwrap_or_default() {
        let dw = depth_of(&w, deps, best);
        if pred.is_none() || dw > most {
            most = dw;
            pred = Some(w);
        }
    }
    let d = most + 1;
    best.insert(id.to_string(), (d, pred));
    d
}

fn topo_visit(id: &str, deps: &BTreeMap<String, Vec<String>>, seen: &mut std::collections::BTreeSet<String>, out: &mut Vec<String>) {
    if !seen.insert(id.to_string()) {
        return;
    }
    for d in deps.get(id).cloned().unwrap_or_default() {
        topo_visit(&d, deps, seen, out);
    }
    out.push(id.to_string());
}

/// Finds the cycles of the `depends_on` edges. Returns the closing edges (to leave out) and each cycle in words.
struct CycleFinder<'a> {
    adj: &'a BTreeMap<String, Vec<String>>,
    colour: BTreeMap<String, u8>,
    stack: Vec<String>,
    closing: Vec<(String, String)>,
    refused: Vec<String>,
}

impl CycleFinder<'_> {
    fn visit(&mut self, u: &str) {
        self.colour.insert(u.to_string(), 1);
        self.stack.push(u.to_string());
        for w in self.adj.get(u).cloned().unwrap_or_default() {
            match self.colour.get(&w).copied().unwrap_or(0) {
                0 => self.visit(&w),
                1 => {
                    let pos = self.stack.iter().position(|x| *x == w).unwrap_or(0);
                    let path = self.stack[pos..].to_vec();
                    self.refused.push(cycle_words(&path));
                    self.closing.push((u.to_string(), w.clone()));
                }
                _ => {}
            }
        }
        self.stack.pop();
        self.colour.insert(u.to_string(), 2);
    }
}

/// `path[i]` waits for `path[i+1]`, and the last waits for the first: "task B waits for task A, which waits for B".
fn cycle_words(path: &[String]) -> String {
    if path.len() == 1 {
        return format!("task {} waits for itself", path[0]);
    }
    let mut s = format!("task {} waits for task {}", path[0], path[1]);
    for p in &path[2..] {
        s.push_str(&format!(", which waits for {p}"));
    }
    s.push_str(&format!(", which waits for {}", path[0]));
    s
}

fn state_name(s: &str) -> Option<StateName> {
    match s {
        "queued" => Some(StateName::Queued),
        "running" => Some(StateName::Running),
        "needs_you" => Some(StateName::NeedsYou),
        "stopped" => Some(StateName::Stopped),
        "interrupted" => Some(StateName::Interrupted),
        "done" => Some(StateName::Done),
        _ => None,
    }
}

fn merge_status(
    status: &str,
    ahead: Option<u32>,
    how: Option<&str>,
    hash: Option<&str>,
    superseded_by: Option<&str>,
    why: Option<&str>,
) -> Option<MergeStatus> {
    Some(match status {
        "open" => MergeStatus::Open,
        "ahead" => MergeStatus::Ahead(ahead.unwrap_or(0)),
        "merged" => MergeStatus::Merged { how: how.unwrap_or("").to_string(), hash: hash.unwrap_or("").to_string() },
        "superseded" => MergeStatus::Superseded { by: superseded_by.unwrap_or("").to_string() },
        "parked" => MergeStatus::Parked { why: why.unwrap_or("").to_string() },
        "abandoned" => MergeStatus::Abandoned { why: why.unwrap_or("").to_string() },
        _ => return None,
    })
}

/// True when the last state of the feature is running or needs you under an older boot id and no later state exists (the
/// machine restarted while the work was going on).
pub fn interrupted_since(events: &[Event], current_boot: &str) -> bool {
    let last = events.iter().rev().find_map(|e| match e {
        Event::State(s) => Some(s),
        _ => None,
    });
    match last {
        Some(s) => {
            matches!(state_name(&s.state), Some(StateName::Running) | Some(StateName::NeedsYou))
                && s.boot.as_deref().map_or(false, |b| b != current_boot)
        }
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MergeStatus {
    #[default]
    Open,
    Ahead(u32),
    Merged { how: String, hash: String },
    Superseded { by: String },
    Parked { why: String },
    Abandoned { why: String },
}

/// The current state of one feature, folded from its events in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Feature {
    pub id: String,
    pub title: String,
    /// The summary of the latest `opened` event.
    pub summary: String,
    pub goal: Option<String>,
    /// The latest branch event.
    pub branch: Option<BranchEvent>,
    /// Every agent event, in order; the last one is the current agent.
    pub agents: Vec<AgentEvent>,
    pub state: Option<StateName>,
    /// The reason of the latest stop (cleared by the next state change).
    pub stop_reason: Option<String>,
    /// Where the latest interrupted state said the work stopped.
    pub place: Option<Place>,
    /// The task DAG (plan section 7).
    pub graph: Graph,
    /// The first `running` state.
    pub start: Option<u64>,
    /// The last `done` or `stopped` state.
    pub end: Option<u64>,
    pub progress: Option<ProgressEvent>,
    pub merge: MergeStatus,
    pub decisions: Vec<DecisionEvent>,
    pub implementation: Vec<ImplementationEvent>,
    pub notes: Vec<NoteEvent>,
    /// Custom fields from the `opened` events (later ones win).
    pub fields: BTreeMap<String, String>,
}

/// Folds the events of one feature. Unknown kinds and unknown states or merge statuses are skipped (the events stay in the ledger).
pub fn fold(events: &[Event]) -> Feature {
    let mut f = Feature::default();
    let mut order: Vec<String> = Vec::new();
    let mut nodes: BTreeMap<String, TaskNode> = BTreeMap::new();
    let mut defined: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut edges: Vec<Edge> = Vec::new();
    fn ensure(id: &str, order: &mut Vec<String>, nodes: &mut BTreeMap<String, TaskNode>) {
        if !nodes.contains_key(id) {
            order.push(id.to_string());
            nodes.insert(id.to_string(), TaskNode { id: id.to_string(), ..TaskNode::default() });
        }
    }
    fn add_edge(edges: &mut Vec<Edge>, from: &str, to: &str, kind: EdgeKind) {
        if !edges.iter().any(|e| e.from == from && e.to == to && e.kind == kind) {
            edges.push(Edge { from: from.to_string(), to: to.to_string(), kind });
        }
    }
    for e in events {
        match e {
            Event::Opened(o) => {
                f.id = o.feature.clone();
                f.title = o.title.clone();
                f.summary = o.summary.clone();
                f.goal = o.goal.clone();
                f.fields.extend(o.fields.clone());
            }
            Event::Branch(b) => f.branch = Some(b.clone()),
            Event::Agent(a) => f.agents.push(a.clone()),
            Event::State(s) => {
                if let Some(st) = state_name(&s.state) {
                    f.state = Some(st);
                    f.stop_reason = match st {
                        StateName::Stopped => s.reason.clone(),
                        StateName::Interrupted => s.cause.clone(),
                        _ => None,
                    };
                    if st == StateName::Running && f.start.is_none() {
                        f.start = Some(s.at);
                    }
                    if matches!(st, StateName::Done | StateName::Stopped) {
                        f.end = Some(s.at);
                    }
                    if st == StateName::Interrupted {
                        f.place = s.place.clone();
                    }
                }
            }
            Event::Progress(p) => f.progress = Some(p.clone()),
            Event::Decision(d) => f.decisions.push(d.clone()),
            Event::Implementation(i) => f.implementation.push(i.clone()),
            Event::Merge(m) => {
                if let Some(s) = merge_status(
                    &m.status,
                    m.ahead,
                    m.how.as_deref(),
                    m.hash.as_deref(),
                    m.superseded_by.as_deref(),
                    m.why.as_deref(),
                ) {
                    f.merge = s;
                }
            }
            Event::Note(n) => f.notes.push(n.clone()),
            Event::Task(t) => {
                ensure(&t.task, &mut order, &mut nodes);
                defined.insert(t.task.clone());
                for d in &t.depends_on {
                    ensure(d, &mut order, &mut nodes);
                    add_edge(&mut edges, &t.task, d, EdgeKind::DependsOn);
                }
                if let Some(p) = &t.parent {
                    ensure(p, &mut order, &mut nodes);
                    add_edge(&mut edges, &t.task, p, EdgeKind::Parent);
                }
                let node = nodes.get_mut(&t.task).expect("the node was just ensured");
                if let Some(x) = &t.title {
                    node.title = Some(x.clone());
                }
                if let Some(x) = &t.agent {
                    node.agent = Some(x.clone());
                }
                if let Some(x) = &t.branch {
                    node.branch = Some(x.clone());
                }
                if let Some(x) = &t.summary {
                    node.summary = Some(x.clone());
                }
                if let Some(m) = &t.merge {
                    if let Some(s) = merge_status(
                        &m.status,
                        m.ahead,
                        m.how.as_deref(),
                        m.hash.as_deref(),
                        m.superseded_by.as_deref(),
                        m.why.as_deref(),
                    ) {
                        node.merge = s;
                    }
                }
                if let Some(st) = t.state.as_deref().and_then(state_name) {
                    node.state = Some(st);
                    if st == StateName::Running && node.start.is_none() {
                        node.start = Some(t.at);
                    }
                    if matches!(st, StateName::Done | StateName::Stopped) {
                        node.end = Some(t.at);
                    }
                }
            }
            Event::Unknown { .. } => {}
        }
    }
    // a task that no task event defines is an unknown node (shown, never dropped)
    for id in &order {
        if let Some(n) = nodes.get_mut(id) {
            n.unknown = !defined.contains(id);
        }
    }
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in edges.iter().filter(|e| e.kind == EdgeKind::DependsOn) {
        adj.entry(e.from.clone()).or_default().push(e.to.clone());
    }
    let mut finder = CycleFinder { adj: &adj, colour: BTreeMap::new(), stack: Vec::new(), closing: Vec::new(), refused: Vec::new() };
    for id in &order {
        if finder.colour.get(id).copied().unwrap_or(0) == 0 {
            finder.visit(id);
        }
    }
    let closing = finder.closing.clone();
    let refused = finder.refused.clone();
    edges.retain(|e| !(e.kind == EdgeKind::DependsOn && closing.contains(&(e.from.clone(), e.to.clone()))));
    f.graph = Graph {
        nodes: order.iter().filter_map(|id| nodes.get(id).cloned()).collect(),
        edges,
        refused,
    };
    f
}

// ---- stores -------------------------------------------------------------------------------------------------------------

/// The port: where a feature's events live. The model never depends on the backend.
pub trait FeatureStore {
    fn append(&self, feature: &str, event: &Event) -> Result<(), LedgerError>;
    fn events(&self, feature: &str) -> Result<Vec<Event>, LedgerError>;
    fn features(&self) -> Result<Vec<String>, LedgerError>;
}

/// The in-memory store (tests and the browser preview).
#[derive(Default)]
pub struct MemStore {
    inner: Mutex<BTreeMap<String, Vec<Event>>>,
}

impl MemStore {
    pub fn new() -> MemStore {
        MemStore::default()
    }
}

impl FeatureStore for MemStore {
    fn append(&self, feature: &str, event: &Event) -> Result<(), LedgerError> {
        check_id(feature)?;
        let mut map = self.inner.lock().expect("the ledger lock is not poisoned");
        map.entry(feature.to_string()).or_default().push(event.clone());
        Ok(())
    }

    fn events(&self, feature: &str) -> Result<Vec<Event>, LedgerError> {
        check_id(feature)?;
        let map = self.inner.lock().expect("the ledger lock is not poisoned");
        Ok(map.get(feature).cloned().unwrap_or_default())
    }

    fn features(&self) -> Result<Vec<String>, LedgerError> {
        let map = self.inner.lock().expect("the ledger lock is not poisoned");
        Ok(map.keys().cloned().collect())
    }
}

/// What a read of one feature's file gave: its events, and whether a torn last line was skipped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Replay {
    pub events: Vec<Event>,
    /// True when the last line was cut short (a crash while it was written) and was skipped.
    pub torn_tail: bool,
}

/// One JSON line per event in `<root>/<feature>.jsonl`, under a header line that holds the schema version (written once).
pub struct FileStore {
    root: std::path::PathBuf,
    lock: Mutex<()>,
}

impl FileStore {
    /// Opens (and creates) the folder that holds the ledger files.
    pub fn open(root: impl Into<std::path::PathBuf>) -> Result<FileStore, LedgerError> {
        let root = root.into();
        std::fs::create_dir_all(&root).map_err(io_err)?;
        Ok(FileStore { root, lock: Mutex::new(()) })
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// F-IDE-27: the ledger of one person, in `<home>/.data/ide/ledger/`. The HOME must already be a folder: an encrypted home that is not unlocked yet
    /// has no folder, and creating one would put the events on the wrong (plain) disk, so that is refused in words and nothing is created. Only the
    /// folders under the home are made. To remove: this function (callers use [`FileStore::open`] with their own folder).
    pub fn open_for_home(home: impl Into<std::path::PathBuf>) -> Result<FileStore, LedgerError> {
        let home = home.into();
        if !home.is_dir() {
            return Err(LedgerError::Io(format!(
                "the person's home folder is not there ({}); if the home is encrypted, unlock it first, then open the ledger again",
                home.display()
            )));
        }
        FileStore::open(home.join(".data").join("ide").join("ledger"))
    }

    fn path_for(&self, feature: &str) -> Result<std::path::PathBuf, LedgerError> {
        check_id(feature)?;
        Ok(self.root.join(format!("{feature}.jsonl")))
    }

    /// Reads one feature's file: its events in order, and whether a torn last line was skipped.
    pub fn read(&self, feature: &str) -> Result<Replay, LedgerError> {
        let path = self.path_for(feature)?;
        let _guard = self.lock.lock().expect("the ledger lock is not poisoned");
        read_file(&path)
    }
}

fn io_err(e: std::io::Error) -> LedgerError {
    LedgerError::Io(e.to_string())
}

fn header_line() -> String {
    serde_json::to_string(&serde_json::json!({"ledger": "feature-events", "v": SCHEMA_VERSION})).expect("a header serialises")
}

/// The MAJOR number of a schema version text ("1.0" gives 1).
fn major_of(v: &str) -> Option<u32> {
    v.split('.').next().and_then(|m| m.parse().ok())
}

fn read_file(path: &std::path::Path) -> Result<Replay, LedgerError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Replay::default()),
        Err(e) => return Err(io_err(e)),
    };
    let text = String::from_utf8(bytes).map_err(|_| LedgerError::Malformed("the ledger file is not UTF-8".to_string()))?;
    let clean_end = text.is_empty() || text.ends_with('\n');
    let segments: Vec<&str> = text.split('\n').collect();
    let last = segments.len() - 1;
    let mut replay = Replay::default();
    for (i, seg) in segments.iter().enumerate() {
        if seg.is_empty() {
            continue;
        }
        // only the last line, and only when the file does not end with a newline, can be torn
        let is_tail = i == last && !clean_end;
        let value: Value = match serde_json::from_str(seg) {
            Ok(v) => v,
            Err(why) => {
                if is_tail {
                    replay.torn_tail = true;
                    continue;
                }
                return Err(LedgerError::Corrupt { line: i + 1, why: why.to_string() });
            }
        };
        if i == 0 && value.get("ledger").is_some() {
            let v = value.get("v").and_then(Value::as_str).unwrap_or("");
            if major_of(v).map_or(true, |m| m > SCHEMA_MAJOR) {
                return Err(LedgerError::NewerSchema { found: v.to_string() });
            }
            continue;
        }
        match Event::from_json(&value) {
            Ok(e) => replay.events.push(e),
            Err(LedgerError::NewerSchema { found }) => return Err(LedgerError::NewerSchema { found }),
            Err(why) => {
                if is_tail {
                    replay.torn_tail = true;
                    continue;
                }
                return Err(LedgerError::Corrupt { line: i + 1, why: why.to_string() });
            }
        }
    }
    Ok(replay)
}

/// An exclusive lock on `<root>/.append.lock`, held until it is dropped (Unix; elsewhere the store's own lock is all there is).
struct FolderLock {
    #[cfg(unix)]
    _file: std::fs::File,
}

impl FolderLock {
    fn take(root: &std::path::Path) -> Result<FolderLock, LedgerError> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(root.join(".append.lock")).map_err(io_err)?;
            // blocks until the other appender is done; the lock goes with the file handle
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
                return Err(io_err(std::io::Error::last_os_error()));
            }
            Ok(FolderLock { _file: file })
        }
        #[cfg(not(unix))]
        {
            let _ = root;
            Ok(FolderLock {})
        }
    }
}

impl FeatureStore for FileStore {
    /// One write call for the whole line (with the header first on a new file), then fsync. A torn tail left by a crash is
    /// repaired first: a whole event is kept on its own line, a fragment is cut off.
    fn append(&self, feature: &str, event: &Event) -> Result<(), LedgerError> {
        use std::io::Write;
        let path = self.path_for(feature)?;
        let _guard = self.lock.lock().expect("the ledger lock is not poisoned");
        std::fs::create_dir_all(&self.root).map_err(io_err)?;
        // the lock above is this store's; another store of the same folder (another thread's, another process's) must not see our half-written line
        // as a torn tail and cut it off, so the whole append runs under an exclusive lock on a file of the folder
        let _file_lock = FolderLock::take(&self.root)?;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(io_err)?;
        let mut buf = String::new();
        let mut needs_header = file.metadata().map_err(io_err)?.len() == 0;
        if !needs_header {
            let bytes = std::fs::read(&path).map_err(io_err)?;
            if bytes.last() != Some(&b'\n') {
                let start = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                let tail = String::from_utf8_lossy(&bytes[start..]).to_string();
                match serde_json::from_str::<Value>(&tail).ok().map(|v| Event::from_json(&v)) {
                    Some(Ok(_)) => buf.push('\n'),
                    Some(Err(LedgerError::NewerSchema { found })) => return Err(LedgerError::NewerSchema { found }),
                    _ => {
                        file.set_len(start as u64).map_err(io_err)?;
                        needs_header = start == 0;
                    }
                }
            }
        }
        if needs_header {
            buf.push_str(&header_line());
            buf.push('\n');
        }
        buf.push_str(&serde_json::to_string(&event.to_json()).map_err(|e| LedgerError::Malformed(e.to_string()))?);
        buf.push('\n');
        file.write_all(buf.as_bytes()).map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
        Ok(())
    }

    fn events(&self, feature: &str) -> Result<Vec<Event>, LedgerError> {
        Ok(self.read(feature)?.events)
    }

    fn features(&self) -> Result<Vec<String>, LedgerError> {
        let _guard = self.lock.lock().expect("the ledger lock is not poisoned");
        let entries = match std::fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(e)),
        };
        let mut ids = Vec::new();
        for entry in entries {
            let name = entry.map_err(io_err)?.file_name();
            if let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".jsonl")) {
                if check_id(stem).is_ok() {
                    ids.push(stem.to_string());
                }
            }
        }
        ids.sort();
        Ok(ids)
    }
}

/// Copies every event of every feature from one store into another, in order (how a later database store is filled).
/// Returns the number of events copied.
pub fn replay_into(from: &dyn FeatureStore, to: &dyn FeatureStore) -> Result<usize, LedgerError> {
    let mut copied = 0;
    for feature in from.features()? {
        for event in from.events(&feature)? {
            to.append(&feature, &event)?;
            copied += 1;
        }
    }
    Ok(copied)
}

#[cfg(test)]
#[path = "featureledger_tests.rs"]
mod tests;
