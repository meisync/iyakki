//! The ports of the `agents` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Agents, Assistant, Host access, Apps
//! access and App events pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of each trait is
//! the shell adapter's. A port call that changes something answers with the words to show (or the reason it was refused); the panel writes the audit line.
//! Work that takes time (the test of an agent) is started with one call and read with a polled call.

use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

macro_rules! area_port {
    ($t:ty) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                lock(&self.inner).admin
            }
            fn audit(&self, a: &str, d: &str) {
                lock(&self.audit).push((a.into(), d.into()));
            }
        }
        impl $t {
            pub fn audited(&self) -> Vec<(String, String)> {
                lock(&self.audit).clone()
            }
            pub fn set_admin(&self, admin: bool) {
                lock(&self.inner).admin = admin;
            }
            /// The next call that can be refused answers with this reason, once.
            pub fn refuse_next(&self, why: &str) {
                lock(&self.inner).refuse = Some(why.to_string());
            }
        }
    };
}

// ---- Agents -------------------------------------------------------------------------------------------------------------------------------

/// One line of the model chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelOpt {
    pub id: String,
    /// The short name shown in the list of models.
    pub label: String,
    /// The whole line of the chooser: the label, the note, where it comes from, whether the plan has it.
    pub line: String,
}

/// Where the person stands with the vendor's own sign-in (never a password).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub signed_out: bool,
    pub text: String,
}

/// One agent as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub id: String,
    pub label: String,
    /// F-SDK-9953: the account of this kind (`default` is today's single login; others are `<kind>@<label>`).
    pub account: String,
    /// The look at the program has been made.
    pub checked: bool,
    pub installed: bool,
    pub ready: bool,
    pub version: String,
    /// What to do when it is not ready.
    pub fix: String,
    /// The model chosen (empty: the agent's own).
    pub model: String,
    /// `Bridged` agents use IYAKKI's tools; the others are advisors.
    pub bridged: bool,
    pub mode: String,
    pub auto: bool,
    pub key: bool,
    pub default: bool,
    pub shown: bool,
    pub pdf: bool,
    pub custom: bool,
    pub copilot: bool,
    /// The name of the program in the CLI tile, when it can be installed from there.
    pub cli: Option<String>,
    pub models: Vec<ModelOpt>,
    pub models_source: String,
    /// The vendor sign-in, when the agent has one and is installed.
    pub signin: Option<SignIn>,
}

/// The fields of the custom agent form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomDraft {
    pub id: String,
    pub name: String,
    pub command: String,
    pub key_env: String,
    pub models_command: String,
}

/// The project context of the workspace last opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextInfo {
    pub workspace: String,
    /// What agents may add: the words of the setting.
    pub agents_may_add: String,
    pub share_external: bool,
}

/// The test of an agent (a slow request, run by the port).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestState {
    Idle,
    Running(String),
    Done(Result<String, String>),
}

/// F-SDK-9953: the longest label of an account.
pub const ACCOUNT_LABEL_MAX: usize = 28;

/// F-SDK-9953: the label rule of an account: lowercase letters, digits, `-` and `_`, 1 to 28.
pub fn valid_account_label(l: &str) -> Result<(), String> {
    if l.is_empty() || l.chars().count() > ACCOUNT_LABEL_MAX || !l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err(format!("A label is lowercase letters, digits, - and _, up to {ACCOUNT_LABEL_MAX}."));
    }
    Ok(())
}

/// Where a long job of an agent (an install, a sign-in) stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobState {
    Running,
    Done,
    /// It failed: what failed, in words.
    Failed(String),
}

/// F-SDK-9954: one install or sign-in job as the card shows it: the phase in words (download, verify, unpack, ready / waiting for you), a percent when
/// the job knows one, a live line, the code the person must enter (sign-in only; a one-time device code, never a password or token) and the tail
/// of the output (the card's details). The page only reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobView {
    pub phase: String,
    pub percent: Option<u8>,
    pub line: String,
    pub code: Option<String>,
    pub tail: Vec<String>,
    pub state: JobState,
    /// KI-25000: seconds since the job started (0: not known).
    pub elapsed_secs: u64,
}

pub trait AgentsPort: AreaPort {
    fn agents(&self) -> Vec<AgentRow>;
    /// Look at the agents again (their version and sign-in status; no model is called).
    fn check(&self);
    /// What installing this agent from the CLI tile would run, in words; none when it cannot be installed from here.
    fn install_plan(&self, id: &str) -> Option<String>;
    fn install(&self, id: &str) -> Result<String, String>;
    /// The names in the system vault (an error when it is locked or empty).
    fn key_names(&self) -> Result<Vec<String>, String>;
    /// Use this vault name as the agent's API key (none: its own sign-in).
    fn set_key(&self, id: &str, name: Option<&str>) -> Result<String, String>;
    fn set_model(&self, id: &str, model: &str, remember: bool) -> Result<String, String>;
    fn set_auto(&self, id: &str, on: bool) -> Result<String, String>;
    /// F-IDE-80: the agents the person lets resume interrupted work by themselves after a restart (empty: off). The default says there is no
    /// such setting here, so a port with no ledger shows nothing and changes nothing.
    fn auto_resume(&self) -> Vec<String> {
        Vec::new()
    }
    /// F-IDE-80: let one agent (or not) resume by itself. The panel has asked the person first; the core asks again where it is served.
    fn set_auto_resume(&self, _id: &str, _on: bool) -> Result<String, String> {
        Err("Resuming by itself is not available on this system.".into())
    }
    fn set_pdf(&self, id: &str, on: bool) -> Result<String, String>;
    fn set_advisor(&self, on: bool) -> Result<String, String>;
    /// F-SDK-5950: the private mirror repository (`OWNER/NAME`) of the Copilot cloud agent; empty = off. The default knows none.
    fn mirror(&self) -> String {
        String::new()
    }
    /// F-SDK-5950: set it (empty clears it). The panel's tool asked the person first.
    fn set_mirror(&self, _repo: &str) -> Result<String, String> {
        Err("The mirror repository cannot be set on this system.".into())
    }
    fn set_default(&self, id: Option<&str>) -> Result<String, String>;
    fn set_shown(&self, id: &str, shown: bool) -> Result<String, String>;
    fn custom(&self, id: &str) -> Option<CustomDraft>;
    fn save_custom(&self, editing: Option<&str>, d: &CustomDraft) -> Result<String, String>;
    fn remove_custom(&self, id: &str) -> Result<String, String>;
    fn test_start(&self, id: &str) -> Result<(), String>;
    /// The test now; a finished one is handed over once.
    fn test_poll(&self) -> TestState;
    /// Start the vendor's own sign-in (or sign-out) where the person sees it.
    fn login(&self, id: &str, logout: bool) -> Result<String, String>;
    /// KI-3938: where the Claude Code and Copilot logins are kept now: (agent id, one sentence). Never a token or a path. The default knows none.
    fn login_storage(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// KI-3938: move one agent's plain-file login into the person's vault (the panel or the tool has asked the person first).
    fn login_move(&self, _id: &str) -> Result<String, String> {
        Err("Keeping logins in the vault is not available on this system.".into())
    }
    /// F-SDK-9953: the kinds an account can be added for: (kind id, name). The default knows the two that keep a login.
    fn account_kinds(&self) -> Vec<(String, String)> {
        vec![("claude-code".to_string(), "Claude Code".into()), ("copilot".to_string(), "GitHub Copilot".into())]
    }
    /// F-SDK-9953: add an account (the page has asked and checked the label). The default says the core does not keep several accounts yet.
    fn add_account(&self, _kind: &str, _label: &str) -> Result<String, String> {
        Err("Several accounts of one agent are not available on this system yet.".into())
    }
    /// F-SDK-9953: remove an account (never `default`; its login leaves the vault, asked first by the page).
    fn remove_account(&self, _id: &str) -> Result<String, String> {
        Err("Several accounts of one agent are not available on this system yet.".into())
    }
    /// F-SDK-9954: the install job of this agent now (none: no job). The default knows no job, so a port with none shows no progress.
    fn install_job(&self, _id: &str) -> Option<JobView> {
        None
    }
    /// F-SDK-9954: stop the install job.
    fn cancel_install(&self, _id: &str) -> Result<String, String> {
        Err("This install cannot be cancelled from here.".into())
    }
    /// F-SDK-9954: the sign-in job of this agent now (none: no job).
    fn login_job(&self, _id: &str) -> Option<JobView> {
        None
    }
    /// F-SDK-9954: stop the sign-in job.
    fn cancel_login(&self, _id: &str) -> Result<String, String> {
        Err("This sign-in cannot be cancelled from here.".into())
    }
    fn context(&self) -> Option<ContextInfo>;
    fn context_cycle_add(&self) -> Result<String, String>;
    fn context_toggle_share(&self) -> Result<String, String>;
}

struct AgentsInner {
    mirror: String,
    admin: bool,
    refuse: Option<String>,
    rows: Vec<AgentRow>,
    checks: usize,
    keys: Vec<String>,
    key_set: Vec<(String, Option<String>)>,
    hold: bool,
    test: TestState,
    logins: Vec<(String, bool)>,
    /// KI-3938: the sentences `login_storage` gives, and the agents moved.
    storage: Vec<(String, String)>,
    moved: Vec<String>,
    context: Option<ContextInfo>,
    installs: Vec<String>,
    customs: Vec<CustomDraft>,
    /// F-IDE-80: the agents allowed to resume by themselves.
    resume: Vec<String>,
    /// F-SDK-9954: the install and sign-in jobs: (agent id, is an install, the view).
    jobs: Vec<(String, bool, JobView)>,
    fail_install: Option<String>,
    /// KI-25001: agents that become signed in and ready at the next `check` (the vendor's sign-in finished outside; only a look at the program shows it).
    signed_in_at_check: Vec<String>,
}

#[derive(Clone)]
pub struct MemAgents {
    inner: Arc<Mutex<AgentsInner>>,
    pub audit: AuditLog,
}

fn agent(id: &str, label: &str, installed: bool, bridged: bool, copilot: bool, cli: Option<&str>) -> AgentRow {
    let models = vec![ModelOpt { id: "default".into(), label: "Default".into(), line: "Default  [built in]".into() }, ModelOpt { id: "big".into(), label: "Big".into(), line: "Big  [from the program]".into() }];
    AgentRow {
        id: id.into(),
        label: label.into(),
        account: "default".into(),
        checked: true,
        installed,
        ready: installed,
        version: if installed { "1.2.3".into() } else { String::new() },
        fix: if installed { String::new() } else { format!("{label} is not installed. Press i to install it.") },
        model: String::new(),
        bridged,
        mode: if bridged { "bridged".into() } else { "advisor".into() },
        auto: false,
        key: false,
        default: false,
        shown: true,
        pdf: false,
        custom: false,
        copilot,
        cli: cli.map(Into::into),
        models,
        models_source: "built in".into(),
        signin: installed.then(|| SignIn { signed_out: false, text: "signed in as a person".into() }),
    }
}

impl MemAgents {
    pub fn new(admin: bool) -> MemAgents {
        let rows = vec![agent("claude-code", "Claude Code", true, true, false, Some("claude-code")), agent("github-copilot", "GitHub Copilot", false, false, true, Some("github-copilot"))];
        let inner = AgentsInner { mirror: String::new(), admin, refuse: None, rows, checks: 0, keys: vec!["anthropic-key".into()], key_set: Vec::new(), hold: false, test: TestState::Idle, logins: Vec::new(), storage: vec![("claude-code".into(), "Claude Code login: in a plain file in your home folder (not yet in the vault)".into())], moved: Vec::new(), context: Some(ContextInfo { workspace: "demo".into(), agents_may_add: "ask first".into(), share_external: false }), installs: Vec::new(), customs: Vec::new(), resume: Vec::new(), jobs: Vec::new(), fail_install: None, signed_in_at_check: Vec::new() };
        MemAgents { inner: Arc::new(Mutex::new(inner)), audit: Default::default() }
    }
    pub fn row(&self, id: &str) -> Option<AgentRow> {
        lock(&self.inner).rows.iter().find(|r| r.id == id).cloned()
    }
    pub fn checks(&self) -> usize {
        lock(&self.inner).checks
    }
    pub fn installs(&self) -> Vec<String> {
        lock(&self.inner).installs.clone()
    }
    pub fn key_sets(&self) -> Vec<(String, Option<String>)> {
        lock(&self.inner).key_set.clone()
    }
    /// The agents whose login was moved into the vault (KI-3938).
    pub fn moved(&self) -> Vec<String> {
        lock(&self.inner).moved.clone()
    }
    pub fn logins(&self) -> Vec<(String, bool)> {
        lock(&self.inner).logins.clone()
    }
    /// The agents allowed to resume by themselves now (F-IDE-80).
    pub fn auto_resume_now(&self) -> Vec<String> {
        lock(&self.inner).resume.clone()
    }
    pub fn no_keys(&self) {
        lock(&self.inner).keys.clear();
    }
    pub fn no_workspace(&self) {
        lock(&self.inner).context = None;
    }
    pub fn context_now(&self) -> Option<ContextInfo> {
        lock(&self.inner).context.clone()
    }
    /// While held, a started test stays running; `release` finishes it with this answer.
    pub fn hold_tests(&self, hold: bool) {
        lock(&self.inner).hold = hold;
    }
    pub fn release(&self, answer: Result<String, String>) {
        let mut i = lock(&self.inner);
        if matches!(i.test, TestState::Running(_)) {
            i.test = TestState::Done(answer);
        }
    }
    /// F-SDK-9954: the next install fails at its unpack phase with this reason.
    pub fn fail_next_install(&self, why: &str) {
        lock(&self.inner).fail_install = Some(why.into());
    }
    /// F-SDK-9954: move every running job one phase on (the fake has no clock: a test steps it, so nothing sleeps).
    pub fn advance(&self) {
        let mut i = lock(&self.inner);
        let fail = i.fail_install.clone();
        let mut finished: Vec<(String, bool)> = Vec::new();
        for j in i.jobs.iter_mut().filter(|j| j.2.state == JobState::Running) {
            let v = &mut j.2;
            if j.1 {
                let (phase, pct) = match v.phase.as_str() {
                    "Starting" => ("Download", 25),
                    "Download" => ("Verify", 50),
                    "Verify" => ("Unpack", 75),
                    _ => ("Ready", 100),
                };
                if phase == "Ready" && fail.is_some() {
                    v.state = JobState::Failed(fail.clone().unwrap_or_default());
                    v.tail.push(format!("installer: failed: {}", fail.clone().unwrap_or_default()));
                    continue;
                }
                v.phase = phase.into();
                v.percent = Some(pct);
                v.line = format!("{phase}...");
                v.tail.push(format!("installer: {phase}"));
                if phase == "Ready" {
                    v.state = JobState::Done;
                    finished.push((j.0.clone(), true));
                }
            } else {
                v.state = JobState::Done;
                v.line = "Signed in".into();
                finished.push((j.0.clone(), false));
            }
        }
        if fail.is_some() && i.jobs.iter().any(|j| matches!(j.2.state, JobState::Failed(_))) {
            i.fail_install = None;
        }
        for (id, install) in finished {
            if let Some(r) = i.rows.iter_mut().find(|r| r.id == id) {
                if install {
                    r.installed = true;
                    r.version = "1.2.3".into();
                    r.fix = String::new();
                    r.signin = Some(SignIn { signed_out: true, text: "not signed in".into() });
                    r.ready = false;
                } else {
                    r.signin = Some(SignIn { signed_out: false, text: "signed in as maria".into() });
                    r.ready = true;
                }
            }
        }
    }
    /// Set what the port says about the sign-in of an agent (a test of a state the real program can be in): none, signed out, signed in, or unknown.
    pub fn set_signin(&self, id: &str, signin: Option<SignIn>) {
        if let Some(r) = lock(&self.inner).rows.iter_mut().find(|r| r.id == id) {
            r.signin = signin;
        }
    }
    /// Set whether the program says it is ready.
    pub fn set_ready(&self, id: &str, ready: bool) {
        if let Some(r) = lock(&self.inner).rows.iter_mut().find(|r| r.id == id) {
            r.ready = ready;
        }
    }
    /// Set whether the look at an agent has been made.
    pub fn set_checked(&self, id: &str, checked: bool) {
        if let Some(r) = lock(&self.inner).rows.iter_mut().find(|r| r.id == id) {
            r.checked = checked;
        }
    }
    /// KI-25001: the next `check` finds this agent signed in (its sign-in finished outside this page).
    pub fn signed_in_at_next_check(&self, id: &str) {
        lock(&self.inner).signed_in_at_check.push(id.into());
    }
    /// KI-25001: this agent is installed and not signed in (as after an install).
    pub fn set_installed(&self, id: &str) {
        if let Some(r) = lock(&self.inner).rows.iter_mut().find(|r| r.id == id) {
            r.installed = true;
            r.version = "1.2.3".into();
            r.fix = String::new();
            r.signin = Some(SignIn { signed_out: true, text: "not signed in".into() });
            r.ready = false;
        }
    }
    /// KI-25001: drop every job (the sign-in window was closed and the shell forgot the job; the row has not been looked at since).
    pub fn forget_jobs(&self) {
        lock(&self.inner).jobs.clear();
    }
    /// Set the words of where each login is kept (what `login_storage` gives).
    pub fn set_storage(&self, rows: &[(&str, &str)]) {
        lock(&self.inner).storage = rows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    }
    pub fn signed_out(&self, id: &str) {
        if let Some(r) = lock(&self.inner).rows.iter_mut().find(|r| r.id == id) {
            r.signin = Some(SignIn { signed_out: true, text: "not signed in".into() });
        }
    }
}

area_port!(MemAgents);

impl MemAgents {
    fn change(&self, id: &str, f: impl FnOnce(&mut AgentRow)) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        match i.rows.iter_mut().find(|r| r.id == id) {
            Some(r) => {
                f(r);
                Ok(())
            }
            None => Err("There is no such agent.".into()),
        }
    }
}

impl AgentsPort for MemAgents {
    fn agents(&self) -> Vec<AgentRow> {
        lock(&self.inner).rows.clone()
    }
    fn check(&self) {
        let mut i = lock(&self.inner);
        i.checks += 1;
        for id in std::mem::take(&mut i.signed_in_at_check) {
            if let Some(r) = i.rows.iter_mut().find(|r| r.id == id) {
                r.signin = Some(SignIn { signed_out: false, text: "signed in as maria".into() });
                r.ready = true;
            }
        }
    }
    fn install_plan(&self, id: &str) -> Option<String> {
        self.row(id).and_then(|r| r.cli).map(|c| format!("This runs the installer for {c}."))
    }
    fn install(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.installs.push(id.into());
        i.jobs.retain(|j| !(j.0 == id && j.1));
        i.jobs.push((id.into(), true, JobView { phase: "Starting".into(), percent: Some(0), line: "Starting the installer".into(), code: None, tail: vec!["installer: started".into()], state: JobState::Running, elapsed_secs: 0 }));
        Ok(format!("Installing {id}."))
    }
    fn install_job(&self, id: &str) -> Option<JobView> {
        let mut i = lock(&self.inner);
        let at = i.jobs.iter().position(|j| j.0 == id && j.1)?;
        let v = i.jobs[at].2.clone();
        if v.state == JobState::Done {
            i.jobs.remove(at);
        }
        Some(v)
    }
    fn cancel_install(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let n = i.jobs.len();
        i.jobs.retain(|j| !(j.0 == id && j.1));
        if i.jobs.len() == n {
            return Err("No install is running.".into());
        }
        Ok("The install was cancelled.".into())
    }
    fn login_job(&self, id: &str) -> Option<JobView> {
        let mut i = lock(&self.inner);
        let at = i.jobs.iter().position(|j| j.0 == id && !j.1)?;
        let v = i.jobs[at].2.clone();
        if v.state == JobState::Done {
            i.jobs.remove(at);
        }
        Some(v)
    }
    fn cancel_login(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let n = i.jobs.len();
        i.jobs.retain(|j| !(j.0 == id && !j.1));
        if i.jobs.len() == n {
            return Err("No sign-in is running.".into());
        }
        Ok("The sign-in was cancelled.".into())
    }
    fn account_kinds(&self) -> Vec<(String, String)> {
        vec![("claude-code".into(), "Claude Code".into()), ("github-copilot".into(), "GitHub Copilot".into())]
    }
    fn add_account(&self, kind: &str, label: &str) -> Result<String, String> {
        valid_account_label(label)?;
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let base = i.rows.iter().find(|r| r.id == kind && !r.custom).cloned().ok_or("There is no such agent.")?;
        let id = format!("{kind}@{label}");
        if i.rows.iter().any(|r| r.id == id) || label == "default" {
            return Err(format!("{} already has an account called `{label}`.", base.label));
        }
        let mut r = base;
        r.id = id.clone();
        r.account = label.into();
        r.default = false;
        r.auto = false;
        r.key = false;
        r.model = String::new();
        r.signin = r.installed.then(|| SignIn { signed_out: true, text: "not signed in".into() });
        r.ready = false;
        i.rows.push(r);
        Ok(format!("Added the account `{label}`."))
    }
    fn remove_account(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let Some(r) = i.rows.iter().find(|r| r.id == id).cloned() else { return Err("There is no such agent.".into()) };
        if r.account == "default" || r.custom {
            return Err("The default account stays; remove a custom command with its own button.".into());
        }
        i.rows.retain(|r| r.id != id);
        Ok(format!("Removed the account `{}`.", r.account))
    }
    fn key_names(&self) -> Result<Vec<String>, String> {
        let i = lock(&self.inner);
        if i.keys.is_empty() {
            Err("The system vault is locked or empty. Add the key to the system vault first (open the Vault page).".into())
        } else {
            Ok(i.keys.clone())
        }
    }
    fn set_key(&self, id: &str, name: Option<&str>) -> Result<String, String> {
        self.change(id, |r| r.key = name.is_some())?;
        lock(&self.inner).key_set.push((id.into(), name.map(Into::into)));
        Ok(match name {
            None => "No API key: the program's own sign-in is used.".to_string(),
            Some(n) => format!("The key `{n}` from the vault is passed to the program as an environment variable (never on the command line)."),
        })
    }
    fn set_model(&self, id: &str, model: &str, remember: bool) -> Result<String, String> {
        self.change(id, |r| {
            r.model = model.into();
            if remember && !model.is_empty() && !r.models.iter().any(|m| m.id == model) {
                r.models.push(ModelOpt { id: model.into(), label: model.into(), line: format!("{model}  [yours]") });
            }
        })?;
        Ok(if remember { format!("Model set to {model} (remembered for this agent).") } else if model.is_empty() { "The agent chooses its own model.".into() } else { format!("Model: {model}.") })
    }
    fn set_auto(&self, id: &str, on: bool) -> Result<String, String> {
        let label = self.row(id).map_or(id.to_string(), |r| r.label);
        self.change(id, |r| r.auto = on)?;
        Ok(format!("Auto is {} for {label}.", if on { "allowed" } else { "off" }))
    }
    fn auto_resume(&self) -> Vec<String> {
        lock(&self.inner).resume.clone()
    }
    fn set_auto_resume(&self, id: &str, on: bool) -> Result<String, String> {
        let label = self.row(id).map_or(id.to_string(), |r| r.label);
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.resume.retain(|a| a != id);
        if on {
            i.resume.push(id.to_string());
        }
        Ok(if on { format!("{label} may resume interrupted work by itself after a restart.") } else { format!("{label} no longer resumes by itself after a restart.") })
    }
    fn set_pdf(&self, id: &str, on: bool) -> Result<String, String> {
        let label = self.row(id).map_or(id.to_string(), |r| r.label);
        self.change(id, |r| r.pdf = on)?;
        Ok(if on { format!("{label} is marked as writing PDF files itself: the assistant's pdf_create is not offered to it.") } else { format!("{label} is offered the assistant's pdf_create again.") })
    }
    fn mirror(&self) -> String {
        lock(&self.inner).mirror.clone()
    }
    fn set_mirror(&self, repo: &str) -> Result<String, String> {
        if !repo.is_empty() && !repo.contains('/') {
            return Err("The mirror repository must look like OWNER/NAME.".into());
        }
        lock(&self.inner).mirror = repo.to_string();
        Ok(format!("mirror {repo}"))
    }
    fn set_advisor(&self, on: bool) -> Result<String, String> {
        self.change("github-copilot", |r| {
            r.bridged = !on;
            r.mode = if on { "advisor".into() } else { "bridged".into() };
        })?;
        Ok(if on { "GitHub Copilot is an advisor now: read-only, no IYAKKI tools; you apply its edits.".into() } else { "GitHub Copilot works through IYAKKI's tools and approvals again (its own write, shell and web tools stay off).".into() })
    }
    fn set_default(&self, id: Option<&str>) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        for r in i.rows.iter_mut() {
            r.default = Some(r.id.as_str()) == id;
        }
        let label = id.and_then(|id| i.rows.iter().find(|r| r.id == id).map(|r| r.label.clone()));
        Ok(match label {
            Some(l) => format!("New chats start with {l}."),
            None => "New chats start with the built-in model.".into(),
        })
    }
    fn set_shown(&self, id: &str, shown: bool) -> Result<String, String> {
        let label = self.row(id).map_or(id.to_string(), |r| r.label);
        self.change(id, |r| r.shown = shown)?;
        Ok(format!("{label} {} in the model list.", if shown { "shown" } else { "hidden" }))
    }
    fn custom(&self, id: &str) -> Option<CustomDraft> {
        lock(&self.inner).customs.iter().find(|c| c.id == id).cloned()
    }
    fn save_custom(&self, editing: Option<&str>, d: &CustomDraft) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        if d.id.is_empty() || !d.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("The id is letters, digits and dashes.".into());
        }
        if d.command.is_empty() {
            return Err("A custom agent needs a command.".into());
        }
        match editing {
            Some(old) => {
                if let Some(c) = i.customs.iter_mut().find(|c| c.id == old) {
                    *c = d.clone();
                }
                if let Some(r) = i.rows.iter_mut().find(|r| r.id == format!("custom:{old}")) {
                    r.label = d.name.clone();
                }
            }
            None => {
                i.customs.push(d.clone());
                let mut r = agent(&format!("custom:{}", d.id), if d.name.is_empty() { &d.id } else { &d.name }, true, false, false, None);
                r.custom = true;
                r.signin = None;
                i.rows.push(r);
            }
        }
        Ok(format!("Saved the custom agent `{}`. Press d to check it.", d.id))
    }
    fn remove_custom(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.customs.retain(|c| c.id != id);
        i.rows.retain(|r| r.id != format!("custom:{id}"));
        Ok(format!("Removed `{id}`."))
    }
    fn test_start(&self, id: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if matches!(i.test, TestState::Running(_)) {
            return Err("A test is already running.".into());
        }
        let label = i.rows.iter().find(|r| r.id == id).map(|r| r.label.clone()).ok_or("There is no such agent.")?;
        i.test = if i.hold { TestState::Running(format!("testing {label}")) } else { TestState::Done(Ok(format!("{label} 1.2.3: answered \u{201c}OK\u{201d}."))) };
        Ok(())
    }
    fn test_poll(&self) -> TestState {
        let mut i = lock(&self.inner);
        match &i.test {
            TestState::Done(_) => std::mem::replace(&mut i.test, TestState::Idle),
            other => other.clone(),
        }
    }
    fn login_storage(&self) -> Vec<(String, String)> {
        lock(&self.inner).storage.clone()
    }
    fn login_move(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.moved.push(id.into());
        i.storage = vec![(id.into(), "login: in the vault".into())];
        Ok(format!("The {id} login is now in your vault."))
    }
    fn login(&self, id: &str, logout: bool) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let Some(r) = i.rows.iter().find(|r| r.id == id) else { return Err("There is no such agent.".into()) };
        if r.custom {
            return Err("A custom agent signs in the way its own command does; there is no Login button for it.".into());
        }
        if !r.installed {
            return Err(format!("{} is not installed yet. Install it first.", r.label));
        }
        i.logins.push((id.into(), logout));
        if logout {
            if let Some(r) = i.rows.iter_mut().find(|r| r.id == id) {
                r.signin = Some(SignIn { signed_out: true, text: "not signed in".into() });
                r.ready = false;
            }
            return Ok("Signing out...".into());
        }
        i.jobs.retain(|j| !(j.0 == id && !j.1));
        i.jobs.push((id.into(), false, JobView { phase: "Waiting for you".into(), percent: None, line: "Waiting for you to finish in the browser".into(), code: Some("ABCD-1234".into()), tail: vec!["login: opened the sign-in page".into()], state: JobState::Running, elapsed_secs: 0 }));
        Ok("The vendor's sign-in opens.".into())
    }
    fn context(&self) -> Option<ContextInfo> {
        lock(&self.inner).context.clone()
    }
    fn context_cycle_add(&self) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let c = i.context.as_mut().ok_or("Open a workspace in the AI IDE first: the project context belongs to a workspace.")?;
        c.agents_may_add = if c.agents_may_add == "ask first" { "never".into() } else { "ask first".into() };
        Ok(format!("Agents may add to the project context of {}: {}. Everyone who clones the project gets this setting.", c.workspace, c.agents_may_add))
    }
    fn context_toggle_share(&self) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let c = i.context.as_mut().ok_or("Open a workspace in the AI IDE first: the project context belongs to a workspace.")?;
        c.share_external = !c.share_external;
        Ok(format!("{} the context of {} in CLAUDE.md / AGENTS.md (between the iyakki:context markers). Everyone who clones the project gets this setting.", if c.share_external { "Sharing" } else { "No longer sharing" }, c.workspace))
    }
}

// ---- Assistant ----------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub name: String,
    pub entries: usize,
    pub chats: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: String,
    pub summary: String,
}

/// One of the Waiting settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub key: String,
    pub label: String,
    pub value: String,
    pub hint: String,
}

pub trait AssistantPort: AreaPort {
    /// F-SDK-8200: are the tools of the open apps offered to the assistant for this person (the core's `shell/app-tools-offer`)? On when never set.
    fn app_tools_offered(&self) -> bool {
        true
    }
    /// F-SDK-8200: switch that offer. The default says it is not available, so a port with no core app data changes nothing.
    fn set_app_tools_offered(&self, _on: bool) -> Result<(), String> {
        Err("This system cannot change that here.".into())
    }
    /// Whether the work of a workspace is remembered.
    fn remember(&self) -> bool;
    fn set_remember(&self, on: bool) -> Result<(), String>;
    fn workspaces(&self) -> Vec<Workspace>;
    /// The chats of one workspace with the entries of each.
    fn chats(&self, workspace: &str) -> Vec<(String, usize)>;
    /// Forget a workspace's history or one chat; how many entries went.
    fn forget_workspace(&self, workspace: &str) -> usize;
    fn forget_chat(&self, workspace: &str, chat: &str) -> usize;
    fn presets(&self) -> Vec<Preset>;
    fn chosen_preset(&self) -> Option<String>;
    fn choose_preset(&self, name: Option<&str>) -> Result<(), String>;
    /// The providers that can have limits of their own.
    fn providers(&self) -> Vec<String>;
    /// Seconds the model may think and stay silent (0: the default); none for all models.
    fn limits(&self, provider: Option<&str>) -> (u32, u32);
    fn set_limits(&self, provider: Option<&str>, think: u32, silence: u32) -> Result<(), String>;
    fn waiting(&self) -> Vec<Wait>;
    /// Switch (dir 0) or step (-1, +1) one Waiting setting: the new value in words, or the refusal.
    fn waiting_change(&self, key: &str, dir: i32) -> Result<String, String>;
    /// F-SDK-7498: the core served the Waiting settings (then [`AssistantPort::waiting`] is what there is). `false` means the core did not answer, which
    /// the page says with a Retry instead of leaving the section out as if there were none. The default is "not served": a port says yes only when it
    /// knows.
    fn waiting_served(&self) -> bool {
        false
    }
}

struct AsstInner {
    admin: bool,
    refuse: Option<String>,
    remember: bool,
    ws: Vec<(String, Vec<(String, usize)>)>,
    presets: Vec<Preset>,
    chosen: Option<String>,
    /// F-SDK-8200: the offer of the open apps' tools to the assistant.
    offer: bool,
    providers: Vec<String>,
    all: (u32, u32),
    per: Vec<(String, (u32, u32))>,
    waits: Vec<(String, String, String, String)>,
    /// F-SDK-7498: the fake core serves the Waiting settings (false: it answers nothing, like a core that does not serve them).
    waits_served: bool,
}

#[derive(Clone)]
pub struct MemAssistant {
    inner: Arc<Mutex<AsstInner>>,
    pub audit: AuditLog,
}

impl MemAssistant {
    pub fn new(admin: bool) -> MemAssistant {
        let ws = vec![("demo".to_string(), vec![("one".to_string(), 3), ("two".to_string(), 5)]), ("notes".to_string(), vec![("a".to_string(), 2)])];
        let waits = vec![("auto_continue".into(), "Continue by itself".into(), "on".into(), "The assistant carries on when what it waited for is done.".into()), ("max_wakes_per_day".into(), "Wakes per day".into(), "20".into(), "How often it may wake up in a day.".into())];
        let inner = AsstInner { admin, refuse: None, remember: true, offer: true, ws, presets: vec![Preset { name: "careful".into(), summary: "Checks twice".into() }], chosen: None, providers: vec!["lemonade".into()], all: (0, 0), per: Vec::new(), waits, waits_served: true };
        MemAssistant { inner: Arc::new(Mutex::new(inner)), audit: Default::default() }
    }

    /// F-SDK-7498: whether the fake core serves the Waiting settings (false: `waiting` answers nothing and `waiting_served` says so).
    pub fn set_waiting_served(&self, served: bool) {
        lock(&self.inner).waits_served = served;
    }
}

area_port!(MemAssistant);

impl AssistantPort for MemAssistant {
    fn app_tools_offered(&self) -> bool {
        lock(&self.inner).offer
    }
    fn set_app_tools_offered(&self, on: bool) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.offer = on;
        Ok(())
    }
    fn remember(&self) -> bool {
        lock(&self.inner).remember
    }
    fn set_remember(&self, on: bool) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.remember = on;
        Ok(())
    }
    fn workspaces(&self) -> Vec<Workspace> {
        lock(&self.inner).ws.iter().map(|(n, c)| Workspace { name: n.clone(), entries: c.iter().map(|x| x.1).sum(), chats: c.len() }).collect()
    }
    fn chats(&self, workspace: &str) -> Vec<(String, usize)> {
        lock(&self.inner).ws.iter().find(|w| w.0 == workspace).map(|w| w.1.clone()).unwrap_or_default()
    }
    fn forget_workspace(&self, workspace: &str) -> usize {
        let mut i = lock(&self.inner);
        let n = i.ws.iter().find(|w| w.0 == workspace).map_or(0, |w| w.1.iter().map(|x| x.1).sum());
        i.ws.retain(|w| w.0 != workspace);
        n
    }
    fn forget_chat(&self, workspace: &str, chat: &str) -> usize {
        let mut i = lock(&self.inner);
        let mut n = 0;
        if let Some(w) = i.ws.iter_mut().find(|w| w.0 == workspace) {
            n = w.1.iter().find(|c| c.0 == chat).map_or(0, |c| c.1);
            w.1.retain(|c| c.0 != chat);
        }
        n
    }
    fn presets(&self) -> Vec<Preset> {
        lock(&self.inner).presets.clone()
    }
    fn chosen_preset(&self) -> Option<String> {
        lock(&self.inner).chosen.clone()
    }
    fn choose_preset(&self, name: Option<&str>) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        if let Some(n) = name {
            if !i.presets.iter().any(|p| p.name == n) {
                return Err(format!("There is no assistant preset called {n} any more."));
            }
        }
        i.chosen = name.map(Into::into);
        Ok(())
    }
    fn providers(&self) -> Vec<String> {
        lock(&self.inner).providers.clone()
    }
    fn limits(&self, provider: Option<&str>) -> (u32, u32) {
        let i = lock(&self.inner);
        match provider {
            None => i.all,
            Some(p) => i.per.iter().find(|x| x.0 == p).map_or((0, 0), |x| x.1),
        }
    }
    fn set_limits(&self, provider: Option<&str>, think: u32, silence: u32) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if !i.admin {
            return Err("Only an administrator changes how long a model may think or stay silent.".into());
        }
        match provider {
            None => i.all = (think, silence),
            Some(p) => {
                i.per.retain(|x| x.0 != p);
                if think != 0 || silence != 0 {
                    i.per.push((p.into(), (think, silence)));
                }
            }
        }
        Ok(())
    }
    fn waiting(&self) -> Vec<Wait> {
        let i = lock(&self.inner);
        if !i.waits_served {
            return Vec::new();
        }
        i.waits.iter().map(|w| Wait { key: w.0.clone(), label: w.1.clone(), value: w.2.clone(), hint: w.3.clone() }).collect()
    }
    fn waiting_served(&self) -> bool {
        lock(&self.inner).waits_served
    }
    fn waiting_change(&self, key: &str, dir: i32) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let w = i.waits.iter_mut().find(|w| w.0 == key).ok_or("There is no such setting.")?;
        w.2 = match key {
            "auto_continue" => if w.2 == "on" { "off" } else { "on" }.to_string(),
            _ => (w.2.parse::<i64>().unwrap_or(20) + if dir == 0 { 1 } else { i64::from(dir) } * 5).clamp(1, 500).to_string(),
        };
        Ok(w.2.clone())
    }
}

// ---- Host access --------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub name: String,
    pub path: String,
    pub write: bool,
    pub available: bool,
    /// How big it is, in words; none while it is being counted.
    pub size: Option<String>,
}

pub trait HostAccessPort: AreaPort {
    /// Host files exist only in the desktop window; the words of why not otherwise.
    fn enabled(&self) -> bool;
    fn unavailable_text(&self) -> String;
    /// The home folder of the computer, for the words of the page.
    fn home(&self) -> String;
    fn mounts(&self) -> Vec<Mount>;
    fn set_write(&self, name: &str, on: bool) -> Result<(), String>;
    /// Share a folder of the computer read-only under this name (empty: the folder's own name).
    fn share(&self, path: &str, name: &str) -> Result<Mount, String>;
    /// Replace the link with a copy inside the account.
    fn convert_to_copy(&self, name: &str) -> Result<(), String>;
    fn unlink(&self, name: &str) -> Result<(), String>;
    /// Copy these files of the computer into the account.
    fn import(&self, path: &str) -> Result<usize, String>;
    /// The audit lines about host files, newest first.
    fn trail(&self) -> Vec<String>;
    // ---- F-SDK-9700 and F-SDK-9701: a chooser over the host computer's own files, and a plan, a polled copy and the keep-both or replace choice. Each has a default
    // that says "not offered" so a port written before them keeps the direct import and the typed path.
    /// The host computer's own files (the folders under its home the page may reach) for the chooser, or `None` where there are none to choose from.
    fn host_files(&self) -> Option<Box<dyn iyakki_ui_sdk::files::FilesPort>> {
        None
    }
    /// Whether this port can show a plan and copy with progress (otherwise the page imports directly, as before).
    fn can_plan(&self) -> bool {
        false
    }
    /// What copying this path into the account would do; nothing is copied.
    fn plan(&self, _path: &str) -> Result<ImportPlan, String> {
        Err("This computer does not make a plan for a copy.".into())
    }
    /// Begin the copy on a worker; read it with [`HostAccessPort::copy_progress`].
    fn copy_start(&self, _path: &str, _on_exists: Overwrite) -> Result<(), String> {
        Err("This computer does not copy in the background.".into())
    }
    /// How far the copy is: `None` when no copy runs; `finished` is set once, with the words of the outcome.
    fn copy_progress(&self) -> Option<CopyProgress> {
        None
    }
}

/// What a copy would do (F-SDK-9701): how many files, how big, the first few names, which ones are already in the account and what was refused.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ImportPlan {
    pub files: usize,
    pub size: String,
    pub sample: Vec<String>,
    pub conflicts: Vec<String>,
    pub refused: Vec<String>,
}

/// What to do with a file that is already in the account. Never a silent replace: the person picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overwrite {
    KeepBoth,
    Replace,
}

/// A running copy: files done of files in all, and the outcome once it has ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyProgress {
    pub done: usize,
    pub total: usize,
    pub finished: Option<Result<String, String>>,
}

struct HostInner {
    admin: bool,
    refuse: Option<String>,
    enabled: bool,
    mounts: Vec<Mount>,
    imports: Vec<String>,
    trail: Vec<String>,
    /// F-SDK-9701: the fake makes plans and copies with progress.
    plan: bool,
    /// F-SDK-9700: the fake has host files to choose from.
    host_files: bool,
    /// The running copy: files in all and done so far; the way it ends.
    job: Option<(usize, usize)>,
    copy_fails: Option<String>,
}

#[derive(Clone)]
pub struct MemHost {
    inner: Arc<Mutex<HostInner>>,
    pub audit: AuditLog,
}

impl MemHost {
    pub fn new(enabled: bool) -> MemHost {
        let mounts = vec![Mount { name: "docs".into(), path: "/home/person/Documents".into(), write: false, available: true, size: Some("12 files · 3 MB".into()) }, Mount { name: "usb".into(), path: "/home/person/usb".into(), write: false, available: false, size: None }];
        MemHost { inner: Arc::new(Mutex::new(HostInner { admin: true, refuse: None, enabled, mounts, imports: Vec::new(), trail: vec!["2026-11-27 host.mount.mode host:docs read-only".into()], plan: false, host_files: true, job: None, copy_fails: None })), audit: Default::default() }
    }
    pub fn mounts_now(&self) -> Vec<Mount> {
        lock(&self.inner).mounts.clone()
    }
    pub fn imports(&self) -> Vec<String> {
        lock(&self.inner).imports.clone()
    }
    /// The fake makes plans and copies with progress (F-SDK-9701); without this it keeps the direct import.
    pub fn with_plan(self) -> MemHost {
        lock(&self.inner).plan = true;
        self
    }
    /// The fake has no host files to choose from (F-SDK-9700).
    pub fn without_host_files(self) -> MemHost {
        lock(&self.inner).host_files = false;
        self
    }
    /// The next copy ends with this failure.
    pub fn fail_copy(&self, why: &str) {
        lock(&self.inner).copy_fails = Some(why.to_string());
    }
}

area_port!(MemHost);

impl HostAccessPort for MemHost {
    fn enabled(&self) -> bool {
        lock(&self.inner).enabled
    }
    fn unavailable_text(&self) -> String {
        "Host files are only available in the desktop window, where the computer's own folders exist.".into()
    }
    fn home(&self) -> String {
        "/home/person".into()
    }
    fn mounts(&self) -> Vec<Mount> {
        lock(&self.inner).mounts.clone()
    }
    fn set_write(&self, name: &str, on: bool) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.mounts.iter_mut().find(|m| m.name == name).map(|m| m.write = on).ok_or_else(|| "There is no such folder.".to_string())
    }
    fn share(&self, path: &str, name: &str) -> Result<Mount, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        if !path.starts_with("/home/person/") {
            return Err("Only folders inside your home folder can be shared.".into());
        }
        let n = if name.is_empty() { path.rsplit('/').next().unwrap_or("folder").to_string() } else { name.to_string() };
        if i.mounts.iter().any(|m| m.name == n) {
            return Err(format!("host:{n} is already shared."));
        }
        let m = Mount { name: n, path: path.into(), write: false, available: true, size: None };
        i.mounts.push(m.clone());
        Ok(m)
    }
    fn convert_to_copy(&self, name: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.mounts.retain(|m| m.name != name);
        Ok(())
    }
    fn unlink(&self, name: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.mounts.retain(|m| m.name != name);
        Ok(())
    }
    fn import(&self, path: &str) -> Result<usize, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.imports.push(path.into());
        Ok(1)
    }
    fn trail(&self) -> Vec<String> {
        lock(&self.inner).trail.clone()
    }
    fn host_files(&self) -> Option<Box<dyn iyakki_ui_sdk::files::FilesPort>> {
        if !lock(&self.inner).host_files {
            return None;
        }
        let mut f = iyakki_ui_sdk::files::MemFiles::new();
        f.put("Documents/a.csv", "1");
        f.put("Documents/b.csv", "2");
        f.put("Documents/notes/c.txt", "3");
        f.put("Pictures/p.png", "4");
        Some(Box::new(f))
    }
    fn can_plan(&self) -> bool {
        lock(&self.inner).plan
    }
    fn plan(&self, path: &str) -> Result<ImportPlan, String> {
        if !path.starts_with("/home/person/") {
            return Err("Only files inside your home folder can be imported.".into());
        }
        Ok(match path {
            "/home/person/Documents" => ImportPlan { files: 3, size: "3 KB".into(), sample: vec!["a.csv".into(), "b.csv".into(), "notes/c.txt".into()], conflicts: vec!["a.csv".into()], refused: Vec::new() },
            _ => ImportPlan::default(),
        })
    }
    fn copy_start(&self, path: &str, on_exists: Overwrite) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.imports.push(format!("{path} {}", if on_exists == Overwrite::Replace { "replace" } else { "keep-both" }));
        i.job = Some((3, 0));
        Ok(())
    }
    fn copy_progress(&self) -> Option<CopyProgress> {
        let mut i = lock(&self.inner);
        let (total, done) = i.job?;
        let done = done + 1;
        if done < total {
            i.job = Some((total, done));
            return Some(CopyProgress { done, total, finished: None });
        }
        i.job = None;
        let end = match i.copy_fails.take() {
            Some(why) => Err(why),
            None => Ok(format!("Copied {total} files.")),
        };
        Some(CopyProgress { done: total, total, finished: Some(end) })
    }
}

// ---- Apps access --------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub installation: String,
    pub app: String,
    pub version: String,
    pub who: String,
    pub capability: String,
    pub revoked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub when: String,
    pub person: String,
    pub app: String,
    pub capability: String,
    pub target: String,
    pub allowed: bool,
    pub reason: String,
}

pub trait AppAccessPort: AreaPort {
    fn grants(&self) -> Vec<Grant>;
    /// Take one capability from one installation. `Ok(false)`: it did not hold it.
    fn revoke(&self, installation: &str, capability: &str) -> Result<bool, String>;
    /// Limit one capability to `hours` (none: no limit). `Ok(false)`: no such grant.
    fn limit(&self, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String>;
    fn log(&self, lines: usize) -> Vec<LogLine>;
    fn clear_log(&self);
}

struct AccessInner {
    admin: bool,
    refuse: Option<String>,
    grants: Vec<Grant>,
    limits: Vec<(String, String, Option<u32>)>,
    log: Vec<LogLine>,
}

#[derive(Clone)]
pub struct MemAppAccess {
    inner: Arc<Mutex<AccessInner>>,
    pub audit: AuditLog,
}

impl MemAppAccess {
    pub fn new(admin: bool) -> MemAppAccess {
        let g = |app: &str, cap: &str| Grant { installation: format!("tile/user/owner/{app}"), app: app.into(), version: "1.0".into(), who: "owner".into(), capability: cap.into(), revoked: false };
        let log = vec![LogLine { when: "27 Nov 10:00".into(), person: "owner".into(), app: "scanner".into(), capability: "camera.view".into(), target: "cam1".into(), allowed: true, reason: String::new() }, LogLine { when: "27 Nov 10:05".into(), person: "owner".into(), app: "scanner".into(), capability: "camera.view".into(), target: "cam2".into(), allowed: false, reason: "not allowed".into() }];
        MemAppAccess { inner: Arc::new(Mutex::new(AccessInner { admin, refuse: None, grants: vec![g("scanner", "camera.view"), g("scanner", "events.battery"), g("notes", "camera.view")], limits: Vec::new(), log })), audit: Default::default() }
    }
    pub fn limits(&self) -> Vec<(String, String, Option<u32>)> {
        lock(&self.inner).limits.clone()
    }
    pub fn log_len(&self) -> usize {
        lock(&self.inner).log.len()
    }
    pub fn grants_now(&self) -> Vec<Grant> {
        lock(&self.inner).grants.clone()
    }
}

area_port!(MemAppAccess);

impl AppAccessPort for MemAppAccess {
    fn grants(&self) -> Vec<Grant> {
        lock(&self.inner).grants.clone()
    }
    fn revoke(&self, installation: &str, capability: &str) -> Result<bool, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        match i.grants.iter_mut().find(|g| g.installation == installation && g.capability == capability && !g.revoked) {
            Some(g) => {
                g.revoked = true;
                Ok(true)
            }
            None => Ok(false),
        }
    }
    fn limit(&self, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        if !i.grants.iter().any(|g| g.installation == installation && g.capability == capability && !g.revoked) {
            return Ok(false);
        }
        i.limits.push((installation.into(), capability.into(), hours));
        Ok(true)
    }
    fn log(&self, lines: usize) -> Vec<LogLine> {
        lock(&self.inner).log.iter().take(lines).cloned().collect()
    }
    fn clear_log(&self) {
        lock(&self.inner).log.clear();
    }
}

// ---- App events ---------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRow {
    pub app: String,
    pub event: String,
    pub filter: String,
    pub enabled: bool,
    pub gives: String,
    pub pending: usize,
}

pub trait AppEventsPort: AreaPort {
    fn rows(&self) -> Vec<EventRow>;
    fn set_enabled(&self, app: &str, event: &str, filter: &str, on: bool) -> Result<(), String>;
    /// Take the permission this event needs away from the app; the scope it was.
    fn take_permission(&self, app: &str, event: &str) -> Result<String, String>;
}

struct EventsInner {
    admin: bool,
    refuse: Option<String>,
    rows: Vec<EventRow>,
    taken: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct MemAppEvents {
    inner: Arc<Mutex<EventsInner>>,
    pub audit: AuditLog,
}

impl MemAppEvents {
    pub fn new() -> MemAppEvents {
        let r = |app: &str, event: &str, filter: &str, gives: &str, pending: usize| EventRow { app: app.into(), event: event.into(), filter: filter.into(), enabled: true, gives: gives.into(), pending };
        let rows = vec![r("clock", "battery.low", "", "the battery level", 2), r("clock", "network.up", "wifi", "when the network comes back", 0)];
        MemAppEvents { inner: Arc::new(Mutex::new(EventsInner { admin: false, refuse: None, rows, taken: Vec::new() })), audit: Default::default() }
    }
    pub fn rows_now(&self) -> Vec<EventRow> {
        lock(&self.inner).rows.clone()
    }
    pub fn taken(&self) -> Vec<(String, String)> {
        lock(&self.inner).taken.clone()
    }
    pub fn empty(&self) {
        lock(&self.inner).rows.clear();
    }
}

impl Default for MemAppEvents {
    fn default() -> Self {
        MemAppEvents::new()
    }
}

area_port!(MemAppEvents);

impl AppEventsPort for MemAppEvents {
    fn rows(&self) -> Vec<EventRow> {
        lock(&self.inner).rows.clone()
    }
    fn set_enabled(&self, app: &str, event: &str, filter: &str, on: bool) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        match i.rows.iter_mut().find(|r| r.app == app && r.event == event && r.filter == filter) {
            Some(r) => {
                r.enabled = on;
                if !on {
                    r.pending = 0;
                }
                Ok(())
            }
            None => Err("That registration is gone.".into()),
        }
    }
    fn take_permission(&self, app: &str, event: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let scope = format!("events.{}", event.split('.').next().unwrap_or(event));
        i.rows.retain(|r| !(r.app == app && r.event.starts_with(event.split('.').next().unwrap_or(event))));
        i.taken.push((app.into(), scope.clone()));
        Ok(scope)
    }
}

// ---- Camera privacy (D-CAM-CONSENT-ALL-1212) ------------------------------------------------------------------------------------------------

/// One kept camera yes: the app, how long it lasts in words ("always", "this session", "while the app is open") and the camera names. Names only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CamPrivacyRow {
    pub app: String,
    pub scope: String,
    pub cameras: String,
}

/// What the Camera privacy page asks of the machine: the kept yes answers of the signed-in person (any person may see and take back their own) and the
/// call that takes one app's back. There is no call that adds one: only the card at a camera view does, so this page cannot widen anything.
pub trait CamPrivacyPort: AreaPort {
    fn rows(&self) -> Vec<CamPrivacyRow>;
    fn revoke(&self, app: &str) -> Result<(), String>;
}

struct CamPrivacyInner {
    admin: bool,
    rows: Vec<CamPrivacyRow>,
    refuse: Option<String>,
}

#[derive(Clone)]
pub struct MemCamPrivacy {
    inner: Arc<Mutex<CamPrivacyInner>>,
    pub audit: AuditLog,
}

impl MemCamPrivacy {
    pub fn new() -> MemCamPrivacy {
        let r = |app: &str, scope: &str, cams: &str| CamPrivacyRow { app: app.into(), scope: scope.into(), cameras: cams.into() };
        MemCamPrivacy { inner: Arc::new(Mutex::new(CamPrivacyInner { admin: false, rows: vec![r("stereo", "always", "Front door, Yard"), r("cameras", "this session", "Front door")], refuse: None })), audit: Default::default() }
    }
    pub fn rows_now(&self) -> Vec<CamPrivacyRow> {
        lock(&self.inner).rows.clone()
    }
    pub fn empty(&self) {
        lock(&self.inner).rows.clear();
    }
}

impl Default for MemCamPrivacy {
    fn default() -> Self {
        MemCamPrivacy::new()
    }
}

area_port!(MemCamPrivacy);

impl CamPrivacyPort for MemCamPrivacy {
    fn rows(&self) -> Vec<CamPrivacyRow> {
        lock(&self.inner).rows.clone()
    }
    fn revoke(&self, app: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let n = i.rows.len();
        i.rows.retain(|r| r.app != app);
        if i.rows.len() == n {
            return Err(format!("{app} holds no kept camera yes."));
        }
        Ok(())
    }
}

// ---- Cameras: WebRTC (D-CAM-WEBRTC-1216) ----------------------------------------------------------------------------------------------------------

/// One camera on the Cameras page: its name and the person's WebRTC choices for it. Names and flags only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CamWebrtcRow {
    pub id: String,
    pub name: String,
    /// The camera the Browser's calls use.
    pub browser: bool,
    /// Shared as a live stream (the switch is on).
    pub share: bool,
    /// Starts without the camera card each time.
    pub always: bool,
    /// The person may share it (their own camera or one plugged into this computer).
    pub may_share: bool,
    pub state: String,
}

/// What the Cameras page shows: the rows and the two honest notes (`Some` while the web engine has no camera path, or no stream sender exists).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CamWebrtcView {
    pub engine_note: Option<String>,
    pub sender_note: Option<String>,
    pub rows: Vec<CamWebrtcRow>,
    pub viewers: u32,
    pub link: Option<String>,
}

/// What the Cameras page asks of the machine: the person's WebRTC choices and one call that changes one. `setting` is one of `browser_calls`, `browser_none`,
/// `share_on`, `share_off`, `always_on`, `always_off`. The call answers the sentence to show. It starts no camera: a start asks the camera card.
pub trait CamWebrtcPort: AreaPort {
    fn view(&self) -> CamWebrtcView;
    fn set(&self, camera: &str, setting: &str) -> Result<String, String>;
}

struct CamWebrtcInner {
    admin: bool,
    rows: Vec<CamWebrtcRow>,
    refuse: Option<String>,
}

#[derive(Clone)]
pub struct MemCamWebrtc {
    inner: Arc<Mutex<CamWebrtcInner>>,
    pub audit: AuditLog,
}

impl MemCamWebrtc {
    /// A laptop camera the person may share and a front door they may only watch.
    pub fn new() -> MemCamWebrtc {
        let r = |id: &str, name: &str, may: bool| CamWebrtcRow { id: id.into(), name: name.into(), browser: false, share: false, always: false, may_share: may, state: "Off".into() };
        MemCamWebrtc { inner: Arc::new(Mutex::new(CamWebrtcInner { admin: false, rows: vec![r("web", "Laptop camera", true), r("door", "Front door", false)], refuse: None })), audit: Default::default() }
    }
    pub fn browser_camera(&self) -> Option<String> {
        lock(&self.inner).rows.iter().find(|r| r.browser).map(|r| r.id.clone())
    }
    pub fn shared(&self) -> Vec<String> {
        lock(&self.inner).rows.iter().filter(|r| r.share).map(|r| r.id.clone()).collect()
    }
    pub fn always(&self) -> Vec<String> {
        lock(&self.inner).rows.iter().filter(|r| r.always).map(|r| r.id.clone()).collect()
    }
}

impl Default for MemCamWebrtc {
    fn default() -> Self {
        MemCamWebrtc::new()
    }
}

area_port!(MemCamWebrtc);

impl CamWebrtcPort for MemCamWebrtc {
    fn view(&self) -> CamWebrtcView {
        CamWebrtcView { engine_note: Some("Engine not built here".into()), sender_note: Some("Stream sender not built yet".into()), rows: lock(&self.inner).rows.clone(), viewers: 0, link: None }
    }
    fn set(&self, camera: &str, setting: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let name = i.rows.iter().find(|r| r.id == camera).map(|r| r.name.clone()).unwrap_or_default();
        let said = match setting {
            "browser_calls" => {
                i.rows.iter_mut().for_each(|r| r.browser = r.id == camera);
                format!("{name} is chosen for the Browser's calls. Engine not built here: pages cannot use it yet.")
            }
            "browser_none" => {
                i.rows.iter_mut().for_each(|r| r.browser = false);
                "No camera is chosen for the Browser's calls.".to_string()
            }
            "share_on" | "share_off" | "always_on" | "always_off" => {
                let r = i.rows.iter_mut().find(|r| r.id == camera).ok_or("no such camera")?;
                match setting {
                    "share_on" => r.share = true,
                    "share_off" => r.share = false,
                    "always_on" => r.always = true,
                    _ => r.always = false,
                }
                match setting {
                    "share_on" => format!("Sharing of {name} is on. Stream sender not built yet: nothing streams."),
                    "share_off" => format!("Sharing of {name} is off."),
                    "always_on" => format!("{name} starts without asking the camera card each time."),
                    _ => format!("{name} asks the camera card every time."),
                }
            }
            other => return Err(format!("no such setting: {other}")),
        };
        for r in i.rows.iter_mut() {
            r.state = if r.browser || r.share { [r.browser.then_some("Chosen for the Browser's calls."), r.share.then_some("Sharing is on.")].into_iter().flatten().collect::<Vec<_>>().join(" ") } else { "Off".into() };
        }
        Ok(said)
    }
}
