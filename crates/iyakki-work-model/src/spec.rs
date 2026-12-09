//! What a work item is, as the master is given it: the kind, the inputs, what it needs from a host, its priority, deadline, retries, budget
//! and its edges in the DAG. A spec never holds a secret value (vault names only), an approval or a capability.

use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::ids::*;

/// The kinds of work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    /// An assistant run on a workspace (today's fleet task and IDE task).
    #[default]
    AgentTask,
    /// A build or a test run (a Job in the host's developer namespace, a detached job).
    Job,
    /// One typed command from the allow-list (see [`Command`]).
    Command,
    /// Read the work of another item and say yes or no.
    Review,
    /// Make a plan: the result is a DAG proposal, never work that starts by itself.
    Plan,
}

/// What the work starts from. Names and digests only: the bytes travel as bundles by digest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inputs {
    /// The workspace's name on the master (`iyakki-src`). Empty for work that needs none.
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub base_commit: String,
    #[serde(default)]
    pub branch: String,
    /// Paths inside the workspace the work is about (a hint for the agent and for conflict checks).
    #[serde(default)]
    pub files: Vec<String>,
    /// Rows of the workspace's feature board the work is for (today's fleet task carries them).
    #[serde(default)]
    pub rows: Vec<String>,
    /// A hash of the shared Context the planner used (not the context): today's `context_digest`.
    #[serde(default)]
    pub context_digest: String,
    /// A bundle the host must have before it starts (the base branch, a source tar), by digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<Digest>,
    /// Names of vault entries the work may ask its own host's person for. Names only; the values never leave a vault.
    #[serde(default)]
    pub vault_names: Vec<String>,
}

/// How far the master's person trusts a host. The master keeps this per host (from the fleet record); a host never claims it for itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// Any member of the pair group.
    #[default]
    Member,
    /// A member the person marked as trusted (today's `fleet_work trust`).
    Trusted,
    /// A trusted developer computer (the switch of 2026-11-16).
    DevComputer,
}

/// What an item needs from the host that runs it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirements {
    #[serde(default)]
    pub cpus: u32,
    #[serde(default)]
    pub mem_mb: u64,
    #[serde(default)]
    pub gpu: bool,
    /// Container images the host must already hold.
    #[serde(default)]
    pub images: Vec<String>,
    /// Tools the host must have (`cargo`, `kubectl`, `claude-code`).
    #[serde(default)]
    pub tools: Vec<String>,
    /// Model classes or names (`vision`, `large`).
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub trust: Trust,
}

/// What a host says it has (its own words) for one lease round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCaps {
    /// How many items it runs at once.
    pub slots: u32,
    #[serde(default)]
    pub cpus: u32,
    #[serde(default)]
    pub mem_mb: u64,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    /// The versions of its layers (F-UPD), `layer=version`: recorded with every lease so a result says what built it.
    #[serde(default)]
    pub layers: Vec<String>,
}

/// Does a host with these words and this trust carry the item?
pub fn fits(need: &Requirements, have: &HostCaps, trust: Trust) -> bool {
    let all = |want: &[String], got: &[String]| want.iter().all(|w| got.contains(w));
    have.slots > 0 && need.cpus <= have.cpus && need.mem_mb <= have.mem_mb && (!need.gpu || have.gpu) && all(&need.images, &have.images) && all(&need.tools, &have.tools) && all(&need.models, &have.models) && need.trust <= trust
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    /// How many runs in all (1 = never retried).
    pub max_attempts: u32,
    /// Wait `backoff_ticks * attempts` before the next run.
    #[serde(default)]
    pub backoff_ticks: u64,
    /// After this many leases that ended with the host gone while the item ran, the item is `poisoned` and no host gets it again.
    pub poison_after: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy { max_attempts: 3, backoff_ticks: 5, poison_after: 3 }
    }
}

/// Limits of one item; 0 means "no limit of this kind".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    /// Ticks in `running`, over all attempts.
    #[serde(default)]
    pub max_run_ticks: u64,
    #[serde(default)]
    pub max_tokens: u64,
    #[serde(default)]
    pub max_cost_cents: u64,
}

/// The kinds of DAG edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// The other item must have succeeded. If it fails this item is blocked; if it is cancelled this item is cancelled too.
    #[default]
    Required,
    /// The other item must have ended, however it ended.
    Optional,
    /// This item runs only when the other one failed (a clean-up, a fallback). If the other one succeeds this item is cancelled as not needed.
    OnFailure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dep {
    pub on: WorkId,
    #[serde(default)]
    pub kind: EdgeKind,
}

/// Who answers the approval cards the work raises. There is no "the master approves" and no "automatic": a card is always answered on the
/// host, by its person or by the modes that person set there (Hands-off, trusted developer computer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPolicy {
    /// The host's own settings decide what asks.
    #[default]
    HostDecides,
    /// Ask the host's person before the item starts, whatever the host's modes say.
    AlwaysAsk,
}

/// Trust but verify.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verify {
    #[default]
    None,
    /// The item is run again by a different host and succeeds only when both results have the same digest.
    Rerun,
}

/// What a `job` item runs: a build or a test in a container of the host's own developer namespace (F-FLEET-18). Plain words and numbers only;
/// the host's own quota and card decide whether it runs, and no secret rides in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobParams {
    /// `build` or `test`.
    pub kind: String,
    pub image: String,
    /// The command as a list of arguments (never a shell line).
    pub command: Vec<String>,
    /// Processors in thousandths (1000 = one).
    pub cpu_m: u32,
    pub mem_mb: u32,
    #[serde(default)]
    pub gpu: bool,
    pub timeout_s: u32,
    /// A commit or branch name the work is about (a reference, not the source).
    #[serde(default)]
    pub source: String,
    /// The SHA-256 (64 lowercase hex digits) of the Git bundle of that commit, written by the master; the host fetches the bundle and refuses it when
    /// its digest differs (D-FLEET-5). Empty: the job brings its own source (F-FLEET-18).
    #[serde(default)]
    pub source_sha256: String,
}

impl JobParams {
    pub fn check(&self) -> WorkResult<()> {
        let bad = |w: &str| Err(WorkError::new(ErrorCode::BadRequest, w.to_string()));
        if !matches!(self.kind.as_str(), "build" | "test") {
            return bad("a job is a build or a test");
        }
        let first = self.image.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
        if self.image.is_empty() || self.image.len() > 200 || !first || !self.image.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':' | '@')) {
            return bad("image: letters, digits and . _ / - : @ only, at most 200, no leading dash");
        }
        if self.command.is_empty() || self.command.len() > 32 || self.command.iter().any(|a| a.is_empty() || a.len() > 512 || a.chars().any(char::is_control)) {
            return bad("command: one to 32 arguments of at most 512 characters each, no control characters");
        }
        if self.command.iter().any(|a| crate::command::looks_secret(a)) {
            return bad("the job looks like it holds a secret: leave it out and let the host use its own vault");
        }
        if !(100..=32_000).contains(&self.cpu_m) || !(256..=262_144).contains(&self.mem_mb) || !(1..=6 * 3600).contains(&self.timeout_s) {
            return bad("limits: processors 0.1 to 32, memory 256 MB to 256 GB, time 1 second to 6 hours");
        }
        if self.source.len() > 64 || !self.source.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':')) {
            return bad("source: a commit or branch name, plain characters only");
        }
        if !self.source_sha256.is_empty() && (self.source_sha256.len() != 64 || !self.source_sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))) {
            return bad("source_sha256: 64 lowercase hex digits (the digest of the source bundle)");
        }
        Ok(())
    }
}

/// A work item as it is assigned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkSpec {
    pub id: WorkId,
    pub idem_key: IdemKey,
    #[serde(default)]
    pub kind: WorkKind,
    pub title: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub inputs: Inputs,
    #[serde(default)]
    pub requires: Requirements,
    /// 0 (whenever) to 255 (first).
    #[serde(default)]
    pub priority: u8,
    /// Ticks from the assign until the item is `expired`; 0 = none.
    #[serde(default)]
    pub deadline_ticks: u64,
    #[serde(default)]
    pub retry: RetryPolicy,
    #[serde(default)]
    pub budget: Budget,
    #[serde(default)]
    pub deps: Vec<Dep>,
    #[serde(default)]
    pub approval: ApprovalPolicy,
    #[serde(default)]
    pub verify: Verify,
    /// For kind `command`: the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Command>,
    /// For kind `job`: what it runs. No other kind carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobParams>,
    /// Push: only this host may take the item. `None`: any host that fits (pull).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<HostId>,
    /// The item may be leased in quiet hours.
    #[serde(default)]
    pub ignore_quiet: bool,
}

pub const MAX_TITLE: usize = 120;
pub const MAX_GOAL: usize = 4000;
pub const MAX_DEPS: usize = 64;
pub const MAX_LIST: usize = 64;
pub const MAX_NAME: usize = 128;
pub const MAX_ID: usize = 64;

impl WorkSpec {
    /// A spec with defaults, for tests and examples: the idempotency key is the id.
    pub fn simple(id: &str) -> WorkSpec {
        WorkSpec { id: WorkId::new(id), idem_key: IdemKey::new(id), title: id.to_string(), ..Default::default() }
    }

    pub fn after(mut self, on: &str, kind: EdgeKind) -> WorkSpec {
        self.deps.push(Dep { on: WorkId::new(on), kind });
        self
    }

    /// Is this a spec the master may take? Sizes, characters, and the rules that tie the fields together.
    pub fn check(&self) -> WorkResult<()> {
        check_name("id", &self.id.0, MAX_ID)?;
        check_name("idempotency key", &self.idem_key.0, MAX_ID)?;
        if self.title.trim().is_empty() || self.title.contains('\n') {
            return Err(WorkError::new(ErrorCode::BadRequest, "title: one line, not empty"));
        }
        check_text("title", &self.title, MAX_TITLE)?;
        check_text("goal", &self.goal, MAX_GOAL)?;
        if self.deps.len() > MAX_DEPS {
            return Err(WorkError::new(ErrorCode::TooLarge, format!("at most {MAX_DEPS} edges into one item")));
        }
        for d in &self.deps {
            check_name("edge", &d.on.0, MAX_ID)?;
            if d.on == self.id {
                return Err(WorkError::new(ErrorCode::Cycle, "an item cannot wait for itself"));
            }
        }
        let i = &self.inputs;
        for (what, s) in [("workspace", &i.workspace), ("base commit", &i.base_commit), ("branch", &i.branch), ("context digest", &i.context_digest)] {
            if !s.is_empty() {
                check_name(what, s, MAX_NAME)?;
            }
        }
        let r = &self.requires;
        for (what, list) in [("files", &i.files), ("board rows", &i.rows), ("vault names", &i.vault_names), ("images", &r.images), ("tools", &r.tools), ("models", &r.models)] {
            if list.len() > MAX_LIST {
                return Err(WorkError::new(ErrorCode::TooLarge, format!("{what}: at most {MAX_LIST}")));
            }
            for s in list {
                check_name(what, s, MAX_NAME)?;
            }
        }
        if let Some(b) = &i.bundle {
            check_digest(b)?;
        }
        if let Some(p) = &self.pin {
            check_name("pinned host", &p.0, MAX_ID)?;
        }
        if self.retry.max_attempts == 0 || self.retry.poison_after == 0 {
            return Err(WorkError::new(ErrorCode::BadRequest, "retry: at least one attempt and a poison count of at least 1"));
        }
        match (&self.kind, &self.command) {
            (WorkKind::Command, None) => return Err(WorkError::new(ErrorCode::BadRequest, "a command item names its command")),
            (WorkKind::Command, Some(c)) => {
                c.check()?;
                // free shell from another computer: the same rule as `dev shell`: the host's person says yes for this one command
                if matches!(c, Command::Shell { .. }) && self.approval != ApprovalPolicy::AlwaysAsk {
                    return Err(WorkError::new(ErrorCode::NeedsGrant, "a shell line always asks the person on the host"));
                }
            }
            (_, Some(_)) => return Err(WorkError::new(ErrorCode::BadRequest, "only a command item carries a command")),
            _ => {}
        }
        match (&self.kind, &self.job) {
            (WorkKind::Job, None) => return Err(WorkError::new(ErrorCode::BadRequest, "a job item names what it runs")),
            (WorkKind::Job, Some(j)) => j.check()?,
            (_, Some(_)) => return Err(WorkError::new(ErrorCode::BadRequest, "only a job item carries a job")),
            _ => {}
        }
        // a secret must not ride in the words
        for s in [&self.title, &self.goal] {
            if crate::command::looks_secret(s) {
                return Err(WorkError::new(ErrorCode::BadRequest, "the words hold something that looks like a credential: put it in the vault and name it"));
            }
        }
        Ok(())
    }
}

/// A DAG proposal. Nothing in it runs until it is accepted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub id: PlanId,
    pub title: String,
    pub items: Vec<WorkSpec>,
}

pub const MAX_PLAN_ITEMS: usize = 256;

/// One step of a planner's plan, as the planner writes it: steps are numbered from 0 here (a person reads them from 1), and the edges
/// say which earlier or later steps this one waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanStep {
    pub title: String,
    pub goal: String,
    /// Files the step changes (kept as inputs; two steps with the same file are for the planner to put in order).
    pub files: Vec<String>,
    /// `required` edges: these steps must have succeeded.
    pub depends_on: Vec<usize>,
    /// `optional` edges: these steps must have ended.
    pub optional_on: Vec<usize>,
    /// `on_failure` edges: this step runs only if one of these failed.
    pub on_failure_of: Vec<usize>,
}

impl Plan {
    /// Make a plan from a planner's steps (the shape of the `task_plan` tool, with the three kinds of edge). Item `n` of plan `p` is `p-n`,
    /// counted from 1. Nothing runs: this is only the drawing. A step that waits for itself, for a step that is not there, or a cycle is
    /// refused in words.
    pub fn from_steps(id: &str, title: &str, steps: &[PlanStep]) -> WorkResult<Plan> {
        check_name("plan id", id, MAX_ID - 8)?;
        if steps.is_empty() {
            return Err(WorkError::new(ErrorCode::BadRequest, "a plan needs at least one step"));
        }
        if steps.len() > MAX_PLAN_ITEMS {
            return Err(WorkError::new(ErrorCode::TooLarge, format!("a plan has 1 to {MAX_PLAN_ITEMS} steps")));
        }
        let item = |n: usize| WorkId::new(&format!("{id}-{}", n + 1));
        let mut items = Vec::with_capacity(steps.len());
        for (n, st) in steps.iter().enumerate() {
            let mut s = WorkSpec::simple(&format!("{id}-{}", n + 1));
            s.title = if st.title.trim().is_empty() { format!("step {}", n + 1) } else { st.title.lines().next().unwrap_or("").trim().to_string() };
            s.goal = st.goal.clone();
            s.inputs.files = st.files.clone();
            for (kind, list) in [(EdgeKind::Required, &st.depends_on), (EdgeKind::Optional, &st.optional_on), (EdgeKind::OnFailure, &st.on_failure_of)] {
                for &d in list {
                    if d == n {
                        return Err(WorkError::new(ErrorCode::Cycle, format!("step {} waits for itself", n + 1)));
                    }
                    if d >= steps.len() {
                        return Err(WorkError::new(ErrorCode::UnknownDep, format!("step {} waits for step {}, and there is no such step (the plan has {})", n + 1, d.wrapping_add(1), steps.len())));
                    }
                    if !s.deps.iter().any(|x| x.on == item(d)) {
                        s.deps.push(Dep { on: item(d), kind });
                    }
                }
            }
            items.push(s);
        }
        let plan = Plan { id: PlanId::new(id), title: title.lines().next().unwrap_or("").trim().to_string(), items };
        crate::dag::validate(&plan.items, &|_| false)?;
        Ok(plan)
    }
}
