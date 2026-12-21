//! F-SDK-7490n: the Agents half of the Manage models dialog of the model chooser, over the Agents port of Settings. The state word and the buttons a state allows
//! are the tile's own ([`crate::tiles::state_of`], [`crate::tiles::AgentState`]); nothing here keeps a state of its own. The Models half is not this adapter's
//! (the Models port has providers, not an ordered list: see F-SDK-7490o); it says so in words.

use crate::ports::AgentsPort;
use crate::tiles::{state_of, AgentState};
use crate::ports::{JobState, JobView};
use iyakki_ui_sdk::modelmanage::{ManageAction, ManageAgent, ManageJob, ManageModel, ManagePort};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const MODELS_ELSEWHERE: &str = "Models are added, ordered and removed in Settings, Models.";

/// KI-25001: how often the dialog looks at the program again while it waits for a sign-in to show, and for how long it keeps waiting.
const RECHECK_EVERY: Duration = Duration::from_secs(5);
const WATCH_FOR: Duration = Duration::from_secs(600);

type Row = (crate::ports::AgentRow, Option<JobView>, Option<JobView>);

pub struct AgentsManage {
    port: Box<dyn AgentsPort>,
    /// The jobs seen running at the last read: (agent id, is an install). A job that is gone now has ended, and the dialog looks at the program once.
    running: HashSet<(String, bool)>,
    /// KI-25001: agents whose sign-in was started here and does not show yet: when it began and when the program was last looked at.
    watch: HashMap<String, (Instant, Instant)>,
    every: Duration,
}

impl AgentsManage {
    pub fn new(port: Box<dyn AgentsPort>) -> AgentsManage {
        AgentsManage { port, running: HashSet::new(), watch: HashMap::new(), every: RECHECK_EVERY }
    }

    /// How often a sign-in that does not show yet is looked for (tests use zero).
    pub fn with_recheck(mut self, every: Duration) -> AgentsManage {
        self.every = every;
        self
    }

    /// KI-25000/25001: read the rows and their jobs once, and look at the program again when a job ended since the last read or a sign-in is still awaited,
    /// so no row stays stale.
    fn fresh_rows(&mut self) -> Vec<Row> {
        let read = |port: &dyn AgentsPort, rows: Vec<crate::ports::AgentRow>| -> Vec<Row> {
            rows.into_iter()
                .map(|r| {
                    let (inst, login) = (port.install_job(&r.id), port.login_job(&r.id));
                    (r, inst, login)
                })
                .collect()
        };
        let signed_in = |r: &crate::ports::AgentRow| r.ready && r.signin.as_ref().is_some_and(|s| !s.signed_out);
        let rows = read(&*self.port, self.port.agents());
        let mut now_running = HashSet::new();
        for (r, i, l) in &rows {
            if i.as_ref().is_some_and(|v| v.state == JobState::Running) {
                now_running.insert((r.id.clone(), true));
            }
            if l.as_ref().is_some_and(|v| v.state == JobState::Running) {
                now_running.insert((r.id.clone(), false));
            }
        }
        let mut ended = false;
        for k in self.running.iter().filter(|k| !now_running.contains(*k)) {
            ended = true;
            if !k.1 {
                // a sign-in ended: keep looking until the program shows it
                let t = Instant::now();
                self.watch.entry(k.0.clone()).or_insert((t, t));
            }
        }
        self.running = now_running;
        let mut due = false;
        self.watch.retain(|id, (since, _)| since.elapsed() < WATCH_FOR && rows.iter().find(|(r, ..)| &r.id == id).is_some_and(|(r, ..)| !signed_in(r)));
        for (id, (_, last)) in self.watch.iter_mut() {
            if !self.running.contains(&(id.clone(), false)) && last.elapsed() >= self.every {
                *last = Instant::now();
                due = true;
            }
        }
        if !(ended || due) {
            return rows;
        }
        self.port.check();
        let mut fresh = read(&*self.port, self.port.agents());
        // a job read a moment ago and gone now that ended (a finished or failed one is shown once) keeps its first reading; a running one is not carried over
        for (r, i, l) in fresh.iter_mut() {
            if let Some((_, i0, l0)) = rows.iter().find(|(r0, ..)| r0.id == r.id) {
                if i.is_none() {
                    *i = i0.clone().filter(|v| v.state != JobState::Running);
                }
                if l.is_none() {
                    *l = l0.clone().filter(|v| v.state != JobState::Running);
                }
            }
        }
        self.watch.retain(|id, _| fresh.iter().find(|(r, ..)| &r.id == id).is_some_and(|(r, ..)| !signed_in(r)));
        fresh
    }
}

/// The install job as the dialog draws it.
fn job_of(v: &JobView) -> ManageJob {
    ManageJob { percent: v.percent, line: v.line.clone(), elapsed_secs: v.elapsed_secs, tail: v.tail.clone(), failed: if let JobState::Failed(why) = &v.state { Some(why.clone()) } else { None } }
}

fn actions_of(s: &AgentState) -> Vec<ManageAction> {
    let mut v = Vec::new();
    if s.shows_install() {
        v.push(ManageAction::Install);
    }
    if s.shows_sign_in() {
        v.push(ManageAction::SignIn);
    }
    if matches!(s, AgentState::Installing(_)) {
        v.push(ManageAction::Cancel);
    }
    if matches!(s, AgentState::Problem { retry: Some(crate::tiles::Retry::Install), .. }) {
        v.retain(|a| *a != ManageAction::Install);
        v.push(ManageAction::Retry);
    }
    if matches!(s, AgentState::Ready) {
        v.push(ManageAction::Test);
    }
    if matches!(s, AgentState::SignInNeeded | AgentState::Problem { retry: None | Some(crate::tiles::Retry::SignIn), .. }) {
        v.push(ManageAction::Check);
    }
    if s.shows_sign_out() {
        v.push(ManageAction::SignOut);
    }
    v
}

impl ManagePort for AgentsManage {
    fn agents(&mut self) -> Vec<ManageAgent> {
        let storage = self.port.login_storage();
        let rows = self.fresh_rows();
        rows.into_iter()
            .filter(|(r, ..)| r.shown)
            .map(|(r, inst, login)| {
                let stored = storage.iter().find(|(id, _)| *id == r.id).map(|(_, w)| w.as_str());
                let state = state_of(&r, inst.as_ref(), login.as_ref(), stored, false);
                let waiting = self.watch.contains_key(&r.id);
                let detail = match &state {
                    AgentState::SignInNeeded if waiting => "Waiting for the sign-in to show; looking again by itself.".to_string(),
                    AgentState::SignInNeeded => r.signin.as_ref().map_or("Not signed in.".to_string(), |s| format!("{}.", s.text.trim_end_matches('.'))),
                    AgentState::Problem { why, retry: None } => why.clone(),
                    _ => String::new(),
                };
                let job = inst.as_ref().filter(|_| matches!(state, AgentState::Installing(_) | AgentState::Problem { retry: Some(crate::tiles::Retry::Install), .. })).map(job_of);
                ManageAgent {
                    id: r.id.clone(),
                    name: r.label.clone(),
                    state: state.word().to_string(),
                    actions: actions_of(&state),
                    models: r.models.iter().map(|m| m.id.clone()).collect(),
                    default_model: (!r.model.is_empty()).then(|| r.model.clone()),
                    job,
                    detail,
                }
            })
            .collect()
    }

    fn agent_action(&mut self, agent: &str, what: ManageAction) -> Result<String, String> {
        match what {
            ManageAction::Install | ManageAction::Retry => self.port.install(agent),
            ManageAction::Cancel => self.port.cancel_install(agent),
            ManageAction::Check => {
                self.port.check();
                Ok("Looked at the program again.".to_string())
            }
            ManageAction::SignIn => {
                let r = self.port.login(agent, false);
                if r.is_ok() {
                    let t = Instant::now();
                    self.watch.insert(agent.to_string(), (t, t));
                }
                r
            }
            ManageAction::SignOut => self.port.login(agent, true),
            ManageAction::Test => self.port.test_start(agent).map(|()| "The test started; its answer shows in Settings, Agents.".to_string()),
        }
    }

    fn set_default_model(&mut self, agent: &str, model: &str) -> Result<(), String> {
        let known = self.port.agents().into_iter().find(|r| r.id == agent).is_some_and(|r| r.models.iter().any(|m| m.id == model));
        if !known {
            return Err("That agent has no such model.".into());
        }
        self.port.set_model(agent, model, false).map(|_| ())
    }

    fn models(&mut self) -> Vec<ManageModel> {
        Vec::new()
    }

    fn vault_keys(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn add_key_model(&mut self, _vault_name: &str, _model_id: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn add_local_model(&mut self, _name: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn move_model(&mut self, _id: &str, _up: bool) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn remove_model(&mut self, _id: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }
}
