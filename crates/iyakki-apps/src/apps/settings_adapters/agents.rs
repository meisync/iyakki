//! The real ports of the `agents` Settings area (Agents, Assistant, Host access, Apps access, App events): the area crate's traits over the agents' configuration and
//! status, the CLI tile's install, the assistant's history and Waiting ledger, the host-folder store, the access broker and the core's app events, through the
//! same old port objects and functions the classic pages use. The panel writes the audit line of what the person did; no adapter audits for it.
//!
//! The slow test of an agent runs on one [`Worker`](super::jobs::Worker) and is polled. The vendor's own sign-in is the shell's: [`crate::agent_login::request`] asks the
//! shell for the dialog, as the old page did (a vendor password is never handled here). A copy of a shared folder and an import of files go through the old copy plan (F-SDK-3705);
//! the folder chooser over the host computer's files and a progress bar are the rows F-SDK-9700 and 9701.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use iyakki_app_settings_agents::ports::{self as p, AgentRow, ContextInfo, CustomDraft, EventRow, Grant, LogLine, ModelOpt, Mount, Preset, SignIn, TestState, Wait, Workspace};
use iyakki_extagentx::CustomCfg;
use iyakki_memx::history::History;
use iyakki_shared::accessbroker::{self as ab, FileLog};
use iyakki_shared::extagent::ExternalAgent;
use iyakki_shared::hostfiles as hf;
use iyakki_shared::settings::ProviderLimits;

use super::jobs::Worker;
use super::Env;

/// The real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::AgentsPort>, Box<dyn p::AssistantPort>, Box<dyn p::HostAccessPort>, Box<dyn p::AppAccessPort>, Box<dyn p::AppEventsPort>) {
    (Box::new(RealAgents::new(env)), Box::new(RealAssistant { env: env.clone() }), Box::new(RealHost::new(env)), Box::new(RealAppAccess { env: env.clone() }), Box::new(RealAppEvents { env: env.clone() }))
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- Agents -------------------------------------------------------------------------------------------------------------------------------

/// The CLI tile's catalogue entry for a built-in agent.
fn cli_id(agent: &str) -> Option<&'static str> {
    match agent {
        iyakki_extagentx::CLAUDE_CODE => Some("claude-code"),
        iyakki_extagentx::COPILOT => Some("github-copilot"),
        _ => None,
    }
}

/// F-SDK-9954: the CLI installer's job as the card shows it. A stop asked by the person is not a failure (no job); the line is the installer's own
/// progress words (a size in MB), never an address.
pub(crate) fn install_view(j: &iyakki_shared::clis::Job) -> Option<p::JobView> {
    install_view_at(j, iyakki_shared::clis::Job::now_secs())
}

/// KI-25000: the same at a given time (`now`, seconds since 1970). An install that has made no progress for longer than its step allows is shown as stopped
/// (never as running); a failure keeps the last lines of its output with addresses, tokens and paths taken out; the elapsed time counts from its start.
pub(crate) fn install_view_at(j: &iyakki_shared::clis::Job, now: u64) -> Option<p::JobView> {
    // the shared redaction takes tokens and query strings out; an install line shows no address at all
    let redact_line = |l: &str| -> String { iyakki_shared::diagshare::redact_line(l).split(' ').map(|w| if w.contains("://") { "[address]" } else { w }).collect::<Vec<_>>().join(" ") };
    let stalled = j.stalled(now);
    let (state, phase) = match (&j.error, j.finished) {
        (Some(e), _) if e == iyakki_shared::clis::INSTALL_STOPPED => return None,
        (Some(e), _) => (p::JobState::Failed(redact_line(e.lines().find(|l| !l.trim().is_empty()).unwrap_or(e))), "Failed".to_string()),
        (None, true) => (p::JobState::Done, "Installed".to_string()),
        _ if stalled => (p::JobState::Failed(iyakki_shared::clis::INSTALL_STALLED.to_string()), "Stopped".to_string()),
        _ => {
            let mut c = j.phase.chars();
            (p::JobState::Running, c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default())
        }
    };
    let percent = (j.total > 0).then(|| (j.done.min(j.total) * 100 / j.total) as u8);
    let line = match &state {
        p::JobState::Failed(why) if stalled => why.clone(),
        _ if j.total > 0 => format!("{} ({} of {} MB)", phase, j.done >> 20, j.total >> 20),
        _ if j.done > 0 => format!("{} ({} MB)", phase, j.done >> 20),
        _ => phase.clone(),
    };
    let tail = match (&j.error, stalled) {
        (Some(e), _) => {
            let lines: Vec<String> = e.lines().filter(|l| !l.trim().is_empty()).map(|l| redact_line(l).chars().take(200).collect()).collect();
            lines[lines.len().saturating_sub(4)..].to_vec()
        }
        _ => vec![redact_line(&j.describe())],
    };
    Some(p::JobView { phase, percent, line, code: None, tail, state, elapsed_secs: j.elapsed(now) })
}

/// F-SDK-9954: the dialog's sign-in as the card shows it, in fixed words: the vendor's own line may hold an address and is never copied.
pub(crate) fn login_view(j: &crate::agent_login::LoginJob) -> Option<p::JobView> {
    use iyakki_extagentx::login::Phase;
    let (state, phase, line) = match &j.phase {
        Phase::Starting => (p::JobState::Running, "Starting", "Starting the sign-in"),
        Phase::Waiting => (p::JobState::Running, "Waiting for you", "Waiting for you to finish in the browser"),
        Phase::Finishing => (p::JobState::Running, "Checking", "Checking the sign-in"),
        Phase::Succeeded => (p::JobState::Done, "Signed in", "Signed in"),
        Phase::Failed(why) => (p::JobState::Failed(why.clone()), "Failed", "The sign-in failed"),
        Phase::Cancelled => return None,
    };
    let code = j.code.clone().filter(|_| state == p::JobState::Running);
    Some(p::JobView { phase: phase.into(), percent: None, line: line.into(), code, tail: Vec::new(), state, elapsed_secs: 0 })
}

/// One line of the model chooser: the label, the note, where the line comes from.
fn model_line(m: &iyakki_extagentx::ModelInfo) -> String {
    format!("{}{}  [{}]{}", m.label, if m.note.is_empty() { String::new() } else { format!(" \u{2014} {}", m.note) }, m.source.label(), if m.available == Some(false) { " not available on your plan" } else { "" })
}

pub(crate) struct RealAgents {
    env: Env,
    test: Worker<Result<String, String>>,
    running: Mutex<Option<String>>,
}

area_port!(RealAgents);

impl RealAgents {
    pub(crate) fn new(env: &Env) -> RealAgents {
        RealAgents { env: env.clone(), test: Worker::default(), running: Mutex::new(None) }
    }

    fn change(&self, f: &mut dyn FnMut(&mut iyakki_shared::extagentcfg::AgentsCfg)) -> Result<(), String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| f(&mut s.agents))
    }

    fn label(&self, id: &str) -> String {
        self.env.agents.agents_cfg().agent(id).map_or(id.to_string(), |a| a.label())
    }

    fn context_workspace(&self) -> Option<(String, std::path::PathBuf)> {
        let reg = iyakki_shared::workspace::Registry::load(&self.env.dir, &self.env.user);
        let id = reg.last.clone().or_else(|| reg.ordered().first().map(|w| w.id.clone()))?;
        let w = reg.get(&id)?;
        std::path::Path::new(&w.root).is_dir().then(|| (w.name.clone(), std::path::PathBuf::from(&w.root)))
    }
}

impl RealAgents {
    /// F-SDK-9955a: the other accounts of Claude Code and Copilot, from the core's list (a core that does not serve accounts adds none). The row of an account says its sign-in is not checked here.
    fn add_accounts(&self, mut rows: Vec<AgentRow>) -> Vec<AgentRow> {
        let base: Vec<AgentRow> = rows.iter().filter(|r| matches!(r.id.as_str(), iyakki_extagentx::CLAUDE_CODE | iyakki_extagentx::COPILOT)).cloned().collect();
        for b in base {
            let Ok(list) = crate::agent().ext_login().accounts(&b.id) else { continue };
            for a in list.into_iter().filter(|a| a.label != iyakki_extagentx::agentaccounts::DEFAULT) {
                let mut r = b.clone();
                r.default = self.env.agents.agents_cfg().default.as_deref() == Some(a.id.as_str());
                r.id = a.id;
                r.account = a.label;
                r.auto = false;
                r.key = false;
                r.model = String::new();
                r.ready = false;
                r.signin = b.installed.then(|| SignIn { signed_out: true, text: "sign-in not checked".into() });
                rows.push(r);
            }
        }
        rows
    }
}

impl p::AgentsPort for RealAgents {
    fn agents(&self) -> Vec<AgentRow> {
        let cfg = self.env.agents.agents_cfg();
        let cache = self.env.agents.ext_status();
        let rows: Vec<AgentRow> = cfg.all()
            .iter()
            .map(|ag| {
                let id = ag.id();
                let st = cache.get(&id);
                let models = iyakki_shared::extagent::models_with(cache.cli_models(&id), ag.as_ref());
                let custom = id.starts_with("custom:");
                let signin = crate::agent_login::AGENTS.iter().find(|a| **a == id.as_str()).filter(|_| st.as_ref().is_some_and(|s| s.installed)).map(|aid| {
                    let s = self.env.agents.agent_login_state(aid, true);
                    SignIn { signed_out: s == crate::agent_login::State::SignedOut, text: crate::agent_login::chip(&s).0 }
                });
                AgentRow {
                    label: ag.label(),
                    account: "default".into(),
                    checked: st.is_some(),
                    installed: st.as_ref().is_some_and(|s| s.installed),
                    ready: st.as_ref().is_some_and(|s| s.ready()),
                    version: st.as_ref().map(|s| s.version.clone()).unwrap_or_default(),
                    fix: st.as_ref().map(|s| s.fix.clone()).unwrap_or_default(),
                    model: ag.cfg_model(),
                    bridged: ag.mode() == iyakki_extagentx::Mode::Bridged,
                    mode: ag.mode().label().to_string(),
                    auto: cfg.cfg_of(&id).is_some_and(|c| c.0),
                    key: !ag.cfg_key_ref().is_empty(),
                    default: cfg.default.as_deref() == Some(id.as_str()),
                    shown: match id.as_str() {
                        iyakki_extagentx::CLAUDE_CODE => cfg.claude.enabled,
                        iyakki_extagentx::COPILOT => cfg.copilot.enabled,
                        _ => true,
                    },
                    pdf: cfg.native_pdf_output(&id),
                    custom,
                    copilot: id == iyakki_extagentx::COPILOT,
                    cli: cli_id(&id).map(Into::into),
                    models_source: models.first().map_or(String::new(), |m| m.source.label().to_string()),
                    models: models.iter().map(|m| ModelOpt { id: m.id.clone(), label: m.label.split(" (").next().unwrap_or(&m.label).to_string(), line: model_line(m) }).collect(),
                    signin,
                    id,
                }
            })
            .collect();
        self.add_accounts(rows)
    }

    /// F-IDE-80: the agents this person lets resume by themselves, from the person's own ledger through the core's facet (never a file of
    /// this program's own). Off, or a core with no ledger: nobody.
    fn auto_resume(&self) -> Vec<String> {
        match crate::agent().host_probe().feature_ledger(&self.env.dir).auto_resume(&self.env.user) {
            Ok(a) if a.enabled => a.agents,
            _ => Vec::new(),
        }
    }

    /// F-IDE-80: add or remove one agent. The page has asked the person (turning it off asks nothing); the facet refuses an "on" with nobody
    /// named and a name that is not a plain word, so a custom command with spaces cannot resume by itself (the stricter choice).
    fn set_auto_resume(&self, id: &str, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let ledger = crate::agent().host_probe().feature_ledger(&self.env.dir);
        let mut agents = match ledger.auto_resume(&self.env.user)? {
            a if a.enabled => a.agents,
            _ => Vec::new(),
        };
        agents.retain(|a| a != id);
        if on {
            agents.push(id.to_string());
        }
        let enabled = !agents.is_empty();
        ledger.set_auto_resume(&self.env.user, enabled, &agents, true)?;
        let label = self.label(id);
        Ok(if on { format!("{label} may resume interrupted work by itself after a restart.") } else { format!("{label} no longer resumes by itself after a restart.") })
    }

    fn check(&self) {
        if self.env.admin {
            self.env.agents.ext_status().refresh(self.env.agents.agents_cfg());
        }
    }

    fn install_plan(&self, id: &str) -> Option<String> {
        cli_id(id).and_then(|c| self.env.agents.cli_install_plan(c))
    }

    fn install(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let cli = cli_id(id).ok_or("That agent is a command you installed yourself; install it the vendor's way.")?;
        self.env.agents.cli_install(cli)?;
        Ok(format!("Installing {cli} (progress is in the CLI tile; this page updates when it is done)."))
    }

    /// F-SDK-9954: the core installer's job for this agent (the CLI tile's installer; the card reads it every beat).
    fn install_job(&self, id: &str) -> Option<p::JobView> {
        install_view(&self.env.agents.cli_job(cli_id(id)?)?)
    }

    fn cancel_install(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let cli = cli_id(id).ok_or("That agent is a command you installed yourself; there is no install of ours to stop.")?;
        self.env.agents.cli_cancel(cli)?;
        Ok("The install is being stopped.".into())
    }

    /// F-SDK-9954: the sign-in the dialog runs (the person's own, so everyone may read it).
    fn login_job(&self, id: &str) -> Option<p::JobView> {
        let agent = crate::agent_login::AGENTS.iter().find(|a| **a == id)?;
        let j = crate::agent_login::job(&self.env.dir, agent)?;
        let v = login_view(&j);
        if v.as_ref().is_none_or(|v| v.state != p::JobState::Running) {
            // the card has seen how it ended
            crate::agent_login::forget_job(&self.env.dir, agent);
        }
        v
    }

    fn cancel_login(&self, id: &str) -> Result<String, String> {
        let agent = crate::agent_login::AGENTS.iter().find(|a| **a == id).ok_or("A custom agent signs in the way its own command does; there is nothing of ours to stop.")?;
        if crate::agent_login::request_cancel(&self.env.dir, agent) {
            Ok("The sign-in is being stopped.".into())
        } else {
            Err("No sign-in is running.".into())
        }
    }

    fn key_names(&self) -> Result<Vec<String>, String> {
        self.env.agents.secret_system_names().map_err(|_| "The system vault is locked or empty. Add the key in Settings \u{2192} Vault first.".to_string())
    }

    fn set_key(&self, id: &str, name: Option<&str>) -> Result<String, String> {
        let key_ref = name.map_or(String::new(), |n| format!("vault:{n}"));
        self.change(&mut |a| match id {
            iyakki_extagentx::CLAUDE_CODE => a.claude.key_ref = key_ref.clone(),
            iyakki_extagentx::COPILOT => a.copilot.key_ref = key_ref.clone(),
            other => {
                if let Some(c) = other.strip_prefix("custom:").and_then(|c| a.custom.iter_mut().find(|x| x.id == c)) {
                    c.key_ref = key_ref.clone();
                }
            }
        })?;
        // the NAME of the vault entry only, never its value
        iyakki_shared::extagent::signlog::emit(format!("agent {id}: api key setting kind=api_key key_entry={} (the key itself is never logged)", name.map_or("none".to_string(), |n| format!("vault:{n}"))));
        Ok(match name {
            None => "No API key: the program's own sign-in is used.".to_string(),
            Some(n) => format!("The key `{n}` from the vault is passed to the program as an environment variable (never on the command line)."),
        })
    }

    fn set_model(&self, id: &str, model: &str, remember: bool) -> Result<String, String> {
        if remember && !iyakki_extagentx::valid_model_id(model) {
            return Err("A model id uses letters, digits and . _ - : / @ + [ ] only: no spaces, quotes or shell characters.".into());
        }
        let m = model.to_string();
        self.change(&mut |a| {
            let (cur, list) = match id {
                iyakki_extagentx::CLAUDE_CODE => (&mut a.claude.model, Some(&mut a.claude.custom_models)),
                iyakki_extagentx::COPILOT => (&mut a.copilot.model, Some(&mut a.copilot.custom_models)),
                other => match other.strip_prefix("custom:").and_then(|c| a.custom.iter_mut().find(|x| x.id == c)) {
                    Some(c) => (&mut c.model, Some(&mut c.custom_models)),
                    None => return,
                },
            };
            *cur = m.clone();
            if let (true, Some(l)) = (remember && !m.is_empty(), list) {
                if !l.contains(&m) && l.len() < 12 {
                    l.push(m.clone());
                }
            }
        })?;
        Ok(if remember { format!("Model set to {model} (remembered for this agent).") } else if model.is_empty() { "The agent chooses its own model.".into() } else { format!("Model: {model}.") })
    }

    fn set_auto(&self, id: &str, on: bool) -> Result<String, String> {
        self.change(&mut |a| match id {
            iyakki_extagentx::CLAUDE_CODE => a.claude.allow_auto = on,
            iyakki_extagentx::COPILOT => a.copilot.allow_auto = on,
            other => {
                if let Some(c) = other.strip_prefix("custom:").and_then(|c| a.custom.iter_mut().find(|x| x.id == c)) {
                    c.allow_auto = on;
                }
            }
        })?;
        Ok(format!("Auto is {} for {}.", if on { "allowed" } else { "off" }, self.label(id)))
    }

    fn set_pdf(&self, id: &str, on: bool) -> Result<String, String> {
        self.change(&mut |a| match id {
            iyakki_extagentx::CLAUDE_CODE => a.claude.native_pdf_output = on,
            iyakki_extagentx::COPILOT => a.copilot.native_pdf_output = on,
            other => {
                if let Some(c) = other.strip_prefix("custom:").and_then(|c| a.custom.iter_mut().find(|x| x.id == c)) {
                    c.native_pdf_output = on;
                }
            }
        })?;
        let label = self.label(id);
        Ok(if on { format!("{label} is marked as writing PDF files itself: the assistant's pdf_create is not offered to it.") } else { format!("{label} is offered the assistant's pdf_create again.") })
    }

    fn mirror(&self) -> String {
        self.env.agents.agents_cfg().mirror_repo
    }

    fn set_mirror(&self, repo: &str) -> Result<String, String> {
        let repo = repo.trim();
        if !repo.is_empty() && !iyakki_extagentx::valid_mirror(repo) {
            return Err("The mirror repository must look like OWNER/NAME (letters, digits, dashes, dots).".into());
        }
        self.change(&mut |a| a.mirror_repo = repo.to_string())?;
        Ok(if repo.is_empty() { "The Copilot cloud route is off: no mirror repository is set.".to_string() } else { format!("The Copilot cloud agent will work on your private mirror {repo}. Nothing is sent until you say yes on a Board row.") })
    }

    fn set_advisor(&self, on: bool) -> Result<String, String> {
        self.change(&mut |a| a.copilot.advisor_only = on)?;
        Ok(if on { "GitHub Copilot is an advisor now: read-only, no IYAKKI tools; you apply its edits.".to_string() } else { "GitHub Copilot works through IYAKKI's tools and approvals again (its own write, shell and web tools stay off).".to_string() })
    }

    fn set_default(&self, id: Option<&str>) -> Result<String, String> {
        // F-SDK-9955a: another account is the default of its kind in the core's own list; the plain id keeps the old setting
        if let Some(i) = id.filter(|i| i.contains('@')) {
            self.env.need_admin()?;
            crate::agent().ext_login().set_default_account(i)?;
            // new chats read `agent.default`: it holds the account id, and the run resolves the account's home and login
            self.change(&mut |a| a.default = Some(i.to_string()))?;
            return Ok(format!("New chats use the account {i}."));
        }
        self.change(&mut |a| a.default = id.map(Into::into))?;
        Ok(match id {
            Some(i) => format!("New chats start with {}.", self.label(i)),
            None => "New chats start with the built-in model.".to_string(),
        })
    }

    fn set_shown(&self, id: &str, shown: bool) -> Result<String, String> {
        if !matches!(id, iyakki_extagentx::CLAUDE_CODE | iyakki_extagentx::COPILOT) {
            return Err("A custom agent is removed with R (or edited with e).".into());
        }
        self.change(&mut |a| {
            let c = if id == iyakki_extagentx::CLAUDE_CODE { &mut a.claude } else { &mut a.copilot };
            c.enabled = shown;
        })?;
        Ok(format!("{} {} in the model list.", self.label(id), if shown { "shown" } else { "hidden" }))
    }

    fn custom(&self, id: &str) -> Option<CustomDraft> {
        self.env.agents.agents_cfg().custom.iter().find(|c| c.id == id).map(|c| CustomDraft { id: c.id.clone(), name: c.name.clone(), command: c.command.clone(), key_env: c.key_env.clone(), models_command: c.models_command.clone() })
    }

    fn save_custom(&self, editing: Option<&str>, d: &CustomDraft) -> Result<String, String> {
        let c = CustomCfg { id: d.id.clone(), name: d.name.clone(), command: d.command.clone(), key_env: d.key_env.clone(), models_command: d.models_command.clone(), ..Default::default() };
        self.change(&mut |a| {
            if let Some(old) = a.custom.iter_mut().find(|x| Some(x.id.as_str()) == editing) {
                let keep = old.clone();
                *old = CustomCfg { model: keep.model, custom_models: keep.custom_models, key_ref: keep.key_ref, allow_auto: keep.allow_auto, native_pdf_output: keep.native_pdf_output, ..c.clone() };
            } else {
                a.custom.push(c.clone());
            }
        })?;
        Ok(format!("Saved the custom agent `{}`. Press d to check it.", d.id))
    }

    fn add_account(&self, kind: &str, label: &str) -> Result<String, String> {
        self.env.need_admin()?;
        crate::agent().ext_login().add_account(kind, label).map(|a| format!("Added the account `{}` of {}.", a.label, self.label(kind)))
    }

    fn remove_account(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (kind, label) = iyakki_extagentx::agentaccounts::parse_id(id).ok_or("There is no such account.")?;
        crate::agent().ext_login().remove_account(&kind, &label)
    }

    fn remove_custom(&self, id: &str) -> Result<String, String> {
        self.change(&mut |a| {
            a.custom.retain(|c| c.id != id);
            if a.default.as_deref() == Some(&format!("custom:{id}")) {
                a.default = None;
            }
        })?;
        Ok(format!("Removed `{id}`."))
    }

    fn test_start(&self, id: &str) -> Result<(), String> {
        self.env.need_admin()?;
        let cfg = self.env.agents.agents_cfg();
        let agent: Box<dyn ExternalAgent> = cfg.agent(id).ok_or("There is no such agent.")?;
        let key_ref = cfg.cfg_of(id).filter(|c| !c.1.is_empty()).map(|c| c.1.clone());
        let agent: Arc<dyn ExternalAgent> = Arc::from(agent);
        let tester = self.env.agents.agent_tester();
        let label = agent.label();
        self.test.start("testing", move || tester.test(agent, key_ref))?;
        *lock(&self.running) = Some(format!("testing {label}"));
        Ok(())
    }

    fn test_poll(&self) -> TestState {
        if let Some(r) = self.test.take() {
            *lock(&self.running) = None;
            return TestState::Done(r.and_then(|x| x));
        }
        match self.test.busy() {
            Some(_) => TestState::Running(lock(&self.running).clone().unwrap_or_else(|| "testing".into())),
            None => TestState::Idle,
        }
    }

    fn login_storage(&self) -> Vec<(String, String)> {
        self.env.agents.login_storage_rows()
    }

    fn login_move(&self, id: &str) -> Result<String, String> {
        if !matches!(id, iyakki_extagentx::CLAUDE_CODE | iyakki_extagentx::COPILOT) {
            return Err("Only Claude Code and GitHub Copilot keep a login to move.".into());
        }
        // the panel or the tool has asked the person; the core's move checks the vault and says in words when it cannot
        let (said, ok) = self.env.agents.login_move_plain(id);
        if ok { Ok(said) } else { Err(said) }
    }

    fn login(&self, id: &str, logout: bool) -> Result<String, String> {
        // F-SDK-9955a: `copilot@work` opens the shell's sign-in window for that account (its own home and vault entry)
        if id.contains('@') {
            let (kind, label) = iyakki_extagentx::agentaccounts::parse_id(id).ok_or("That is not an account of an agent.")?;
            if logout {
                return Err("Signing out of an account is Remove account on this page: it signs the vendor out and forgets the login.".into());
            }
            let known = crate::agent().ext_login().accounts(&kind).map(|v| v.iter().any(|a| a.label == label)).unwrap_or(false);
            if !known {
                return Err(format!("{id} is not an account that was added: add it first."));
            }
            let a = crate::agent_login::AGENTS.iter().find(|a| **a == kind).ok_or("A custom agent has no accounts.")?;
            if !self.env.agents.ext_status().get(&kind).is_some_and(|s| s.installed) {
                return Err(format!("{} is not installed yet; press i to install it first.", crate::agent_login::name_of(&kind)));
            }
            crate::agent_login::request_account(a, &label, false);
            return Ok("The vendor's sign-in for that account opens.".to_string());
        }
        match crate::agent_login::AGENTS.iter().find(|a| **a == id) {
            Some(a) if self.env.agents.ext_status().get(id).is_some_and(|s| s.installed) => {
                crate::agent_login::request(a, logout);
                Ok(if logout { "Signing out..." } else { "The vendor's sign-in opens." }.to_string())
            }
            Some(_) => Err(format!("{} is not installed yet; press i to install it first.", crate::agent_login::name_of(id))),
            None => Err("A custom agent signs in the way its own command does; there is no Login button for it.".into()),
        }
    }

    fn context(&self) -> Option<ContextInfo> {
        let (name, root) = self.context_workspace()?;
        let (n, _) = iyakki_shared::notes::load(&root);
        Some(ContextInfo { workspace: name, agents_may_add: n.settings.agents_may_add.label().to_string(), share_external: n.settings.share_external })
    }

    fn context_cycle_add(&self) -> Result<String, String> {
        let (name, root) = self.context_workspace().ok_or("Open a workspace in the AI IDE first: the project context belongs to a workspace.")?;
        iyakki_shared::notes::edit(&root, |n| {
            n.settings.agents_may_add = n.settings.agents_may_add.next();
            Ok(format!("Agents may add to the project context of {name}: {}. Everyone who clones the project gets this setting.", n.settings.agents_may_add.label()))
        })
    }

    fn context_toggle_share(&self) -> Result<String, String> {
        let (name, root) = self.context_workspace().ok_or("Open a workspace in the AI IDE first: the project context belongs to a workspace.")?;
        iyakki_shared::notes::edit(&root, |n| {
            n.settings.share_external = !n.settings.share_external;
            Ok(format!("{} the context of {name} in CLAUDE.md / AGENTS.md (between the iyakki:context markers). Everyone who clones the project gets this setting.", if n.settings.share_external { "Sharing" } else { "No longer sharing" }))
        })
    }
}

// ---- Assistant ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAssistant {
    env: Env,
}

area_port!(RealAssistant);

/// F-SDK-7498: the Waiting rows as the core answered them, or none when it did not serve them. A served core always answers the four Waiting settings
/// (continue by itself, a separate thread, wakes per day, the longest wait); the UI program's facade leaves `AgentVault` at its defaults (KI-1097), whose
/// answer is an empty list, so an empty list means "not served", never "there are none".
pub(super) fn waits_of(rows: Vec<iyakki_shared::pendingplus::Row>) -> Option<Vec<Wait>> {
    if rows.is_empty() {
        return None;
    }
    Some(rows.into_iter().map(|r| Wait { key: r.key.to_string(), label: r.label.to_string(), value: r.value.to_string(), hint: r.hint.to_string() }).collect())
}

impl RealAssistant {
    /// The Waiting rows of the person's ledger, read through the core (none: not served).
    fn served_waiting(&self) -> Option<Vec<Wait>> {
        let l = self.env.assistant.pending_ledger();
        waits_of(self.env.assistant.pendingplus_settings_rows(&l.pending_settings(&self.env.user), l.pending_wakes_left(&self.env.user)))
    }
}

impl p::AssistantPort for RealAssistant {
    /// F-SDK-8200: the person's `shell` / `app-tools-offer` in the core's app data (the key the shell and the chat tool read); anything but `off` is on.
    fn app_tools_offered(&self) -> bool {
        self.env.core.app_data().get(&self.env.user, "shell", "app-tools-offer").is_none_or(|v| v.trim() != "off")
    }
    fn set_app_tools_offered(&self, on: bool) -> Result<(), String> {
        self.env.core.app_data().set(&self.env.user, "shell", "app-tools-offer", if on { "on" } else { "off" })
    }
    fn remember(&self) -> bool {
        !self.env.settings_get().no_workspace_history
    }
    fn set_remember(&self, on: bool) -> Result<(), String> {
        self.env.settings_update(&mut |s| s.no_workspace_history = !on)
    }
    fn workspaces(&self) -> Vec<Workspace> {
        History::workspaces_of(&*self.env.assistant.kb_source(), &self.env.user).into_iter().map(|w| Workspace { name: w.name, entries: w.entries, chats: w.chats }).collect()
    }
    fn chats(&self, workspace: &str) -> Vec<(String, usize)> {
        History::sessions_of(&*self.env.assistant.kb_source(), &self.env.user, workspace)
    }
    fn forget_workspace(&self, workspace: &str) -> usize {
        History::forget_workspace_of(&*self.env.assistant.kb_source(), &self.env.user, workspace)
    }
    fn forget_chat(&self, workspace: &str, chat: &str) -> usize {
        History::forget_session_of(&*self.env.assistant.kb_source(), &self.env.user, workspace, chat)
    }
    fn presets(&self) -> Vec<Preset> {
        iyakki_shared::bundle_members::bundled_agent_presets(&self.env.dir, &self.env.user).into_iter().map(|pv| Preset { name: pv.name, summary: pv.summary }).collect()
    }
    fn chosen_preset(&self) -> Option<String> {
        iyakki_shared::bundle_members::chosen_agent_preset(&self.env.dir, &self.env.user).map(|pv| pv.name)
    }
    fn choose_preset(&self, name: Option<&str>) -> Result<(), String> {
        iyakki_shared::bundle_members::choose_agent_preset(&self.env.dir, &self.env.user, name)
    }
    fn providers(&self) -> Vec<String> {
        self.env.settings_get().providers.into_iter().map(|pv| pv.id).collect()
    }
    fn limits(&self, provider: Option<&str>) -> (u32, u32) {
        let st = self.env.settings_get();
        match provider {
            None => (st.think_limit_secs, st.silence_limit_secs),
            Some(pv) => st.provider_limits.get(pv).map_or((0, 0), |l| (l.think_secs, l.silence_secs)),
        }
    }
    fn set_limits(&self, provider: Option<&str>, think: u32, silence: u32) -> Result<(), String> {
        if !self.env.admin {
            return Err("Only an administrator changes how long a model may think or stay silent.".into());
        }
        self.env.settings_update(&mut |s| match provider {
            None => {
                s.think_limit_secs = think;
                s.silence_limit_secs = silence;
            }
            Some(pv) if think == 0 && silence == 0 => {
                s.provider_limits.remove(pv);
            }
            Some(pv) => {
                s.provider_limits.insert(pv.to_string(), ProviderLimits { think_secs: think, silence_secs: silence });
            }
        })
    }
    fn waiting(&self) -> Vec<Wait> {
        self.served_waiting().unwrap_or_default()
    }
    /// F-SDK-7498: an empty answer is the facade's quiet default (see [`waits_of`]), so the page says the core did not serve it.
    fn waiting_served(&self) -> bool {
        self.served_waiting().is_some()
    }
    fn waiting_change(&self, key: &str, dir: i32) -> Result<String, String> {
        let l = self.env.assistant.pending_ledger();
        let mut s = l.pending_settings(&self.env.user);
        let value = match key {
            "auto_continue" => if s.auto_continue { "off" } else { "on" }.to_string(),
            "separate_thread" => if s.separate_thread { "off" } else { "on" }.to_string(),
            "max_wakes_per_day" => (i64::from(s.max_wakes_per_day) + if dir == 0 { 1 } else { i64::from(dir) } * 5).clamp(1, 500).to_string(),
            "max_wait_hours" => (i64::try_from(s.max_wait_secs / 3600).unwrap_or(24) + if dir == 0 { 1 } else { i64::from(dir) } * 6).clamp(1, 168).to_string(),
            _ => return Err("There is no such setting.".into()),
        };
        self.env.assistant.pendingplus_apply_setting(&mut s, key, &value)?;
        l.pending_set_settings(&self.env.user, s);
        Ok(value)
    }
}

// ---- Host access --------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealHost {
    env: Env,
    /// The size of each folder by path: none while it is being counted (a thread counts it once).
    sizes: Arc<Mutex<HashMap<String, Option<String>>>>,
    /// F-SDK-9701: the copy that runs on a worker (one at a time).
    job: Arc<Mutex<Option<CopyJob>>>,
}

/// A copy on its worker: the bytes done (the worker adds to it), the files and bytes in all, and the outcome once it has ended.
struct CopyJob {
    done: Arc<std::sync::atomic::AtomicU64>,
    files: usize,
    bytes: u64,
    result: Arc<Mutex<Option<Result<String, String>>>>,
}

/// F-SDK-9700: the host computer's own files for the chooser: the SDK's files port over the host home, listing folders first, no hidden names, and
/// never a path outside the home (the same check the typed path gets: `host_resolve`). Listing only; it changes nothing.
struct HostFs {
    home: std::path::PathBuf,
}

impl iyakki_ui_sdk::files::FilesPort for HostFs {
    fn list(&mut self, dir: &str) -> Result<iyakki_ui_sdk::files::DirListing, iyakki_ui_sdk::files::FilesError> {
        use iyakki_ui_sdk::files::{DirListing, EntryInfo, FilesError};
        let real = hf::host_resolve(&self.home, if dir.is_empty() { "~" } else { dir }).map_err(FilesError::Refused)?;
        let rd = std::fs::read_dir(&real).map_err(|_| FilesError::Refused("That folder cannot be read.".into()))?;
        let mut entries: Vec<EntryInfo> = rd
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            // a link is not followed: it could lead anywhere
            .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some(EntryInfo { name: e.file_name().to_string_lossy().into_owned(), is_dir: m.is_dir(), size: m.len() })
            })
            .collect();
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let truncated = entries.len() > iyakki_ui_sdk::files::MAX_ENTRIES;
        entries.truncate(iyakki_ui_sdk::files::MAX_ENTRIES);
        Ok(DirListing { dir: dir.to_string(), entries, truncated })
    }
    fn read_text(&mut self, _path: &str, _max: usize) -> Result<String, iyakki_ui_sdk::files::FilesError> {
        Err(iyakki_ui_sdk::files::FilesError::Refused("The chooser only lists; it never reads a file.".into()))
    }
}

area_port!(RealHost);

fn mb(b: u64) -> String {
    let m = b as f64 / (1 << 20) as f64;
    if m >= 1024.0 {
        format!("{:.1} GB", m / 1024.0)
    } else {
        format!("{m:.0} MB")
    }
}

impl RealHost {
    pub(crate) fn new(env: &Env) -> RealHost {
        RealHost { env: env.clone(), sizes: Arc::new(Mutex::new(HashMap::new())), job: Arc::new(Mutex::new(None)) }
    }
    fn home(&self) -> Result<std::path::PathBuf, String> {
        hf::host_home().ok_or_else(|| hf::UNAVAILABLE.to_string())
    }
    /// F-SDK-3705: copy `src` (a host file or folder, already checked) into the account's Uploads folder, the old dialog's destination.
    /// The plan is made first; nothing is replaced (`OnExists::Fail`), so a name that exists, nothing to copy or a limit stops it with
    /// a sentence and no file is written. The copy runs on the calling thread: a progress bar and a choice to keep both or replace are
    /// the new row F-SDK-9701.
    fn copy_into_account(&self, src: &std::path::Path) -> Result<usize, String> {
        let dest = self.env.core.file_scope().home_root_for_writes(&self.env.user, &self.env.dir).join("Uploads");
        let plan = hf::plan_import(&[src.to_path_buf()], &dest);
        if plan.items.is_empty() {
            return Err(plan.refused.first().cloned().unwrap_or_else(|| "There is nothing to copy there.".into()));
        }
        if let Some(c) = plan.conflicts.first() {
            return Err(format!("{} already exists in your Uploads folder; nothing was copied. Rename or remove it there first.", c.display()));
        }
        hf::run_import(&plan, &dest, hf::OnExists::Fail, &std::sync::atomic::AtomicU64::new(0)).map(|files| files.len())
    }
}

impl p::HostAccessPort for RealHost {
    fn enabled(&self) -> bool {
        hf::enabled()
    }
    fn unavailable_text(&self) -> String {
        hf::UNAVAILABLE.to_string()
    }
    fn home(&self) -> String {
        hf::host_home().map_or("the computer's home folder".to_string(), |h| h.display().to_string())
    }
    fn mounts(&self) -> Vec<Mount> {
        iyakki_shared::media::MediaStore::new(&self.env.dir, &self.env.user)
            .host_mount_states()
            .into_iter()
            .map(|(m, ok)| {
                let size = if !ok {
                    None
                } else {
                    let mut s = lock(&self.sizes);
                    if !s.contains_key(&m.path) {
                        s.insert(m.path.clone(), None);
                        let (cache, path) = (self.sizes.clone(), m.path.clone());
                        let _ = crate::tab::spawn_named("iyakki-hostfiles-size", None, move || {
                            let st = hf::folder_stats(std::path::Path::new(&path));
                            lock(&cache).insert(path, Some(format!("{}{} files \u{b7} {}", if st.capped { "over " } else { "" }, st.files, mb(st.bytes))));
                        });
                    }
                    s.get(&m.path).cloned().flatten()
                };
                Mount { name: m.name, path: m.path, write: m.write, available: ok, size }
            })
            .collect()
    }
    fn set_write(&self, name: &str, on: bool) -> Result<(), String> {
        hf::HostMounts::load(&self.env.dir, &self.env.user).set_write(name, on)
    }
    fn share(&self, path: &str, name: &str) -> Result<Mount, String> {
        let home = self.home()?;
        let m = hf::HostMounts::load(&self.env.dir, &self.env.user).add(&home, path, (!name.is_empty()).then_some(name), false)?;
        Ok(Mount { name: m.name, path: m.path, write: false, available: true, size: None })
    }
    fn convert_to_copy(&self, name: &str) -> Result<(), String> {
        // F-SDK-3705: the old dialog's "Convert to a copy": copy the shared folder into the account, then stop sharing it. A refusal
        // (a name that already exists, nothing to copy) changes nothing and the share stays.
        let home = self.home()?;
        let mut mounts = hf::HostMounts::load(&self.env.dir, &self.env.user);
        let m = mounts.valid(&home).into_iter().find(|m| m.name == name).ok_or_else(|| format!("host:{name} is not shared, or its folder is not available."))?;
        self.copy_into_account(std::path::Path::new(&m.path))?;
        mounts.remove(name).map(|_| ())
    }
    fn unlink(&self, name: &str) -> Result<(), String> {
        hf::HostMounts::load(&self.env.dir, &self.env.user).remove(name).map(|_| ())
    }
    fn import(&self, path: &str) -> Result<usize, String> {
        // F-SDK-3705: the path is checked as the old dialog's browser did (inside the host home, no hidden folder, links resolved)
        let real = hf::host_resolve(&self.home()?, path)?;
        self.copy_into_account(&real)
    }
    fn trail(&self) -> Vec<String> {
        self.env.audit_log.recent(400).into_iter().filter(|l| l.contains(" host.")).take(40).collect()
    }
    // ---- F-SDK-9700 and F-SDK-9701
    fn host_files(&self) -> Option<Box<dyn iyakki_ui_sdk::files::FilesPort>> {
        if !hf::enabled() {
            return None;
        }
        Some(Box::new(HostFs { home: hf::host_home()? }))
    }
    fn can_plan(&self) -> bool {
        true
    }
    fn plan(&self, path: &str) -> Result<p::ImportPlan, String> {
        let real = hf::host_resolve(&self.home()?, path)?;
        let dest = self.env.core.file_scope().home_root_for_writes(&self.env.user, &self.env.dir).join("Uploads");
        let plan = hf::plan_import(&[real], &dest);
        Ok(p::ImportPlan {
            files: plan.items.len(),
            size: mb(plan.total),
            sample: plan.items.iter().take(5).map(|i| i.rel.display().to_string()).collect(),
            conflicts: plan.conflicts.iter().take(5).map(|c| c.display().to_string()).collect(),
            refused: plan.refused.iter().take(3).cloned().collect(),
        })
    }
    fn copy_start(&self, path: &str, on_exists: p::Overwrite) -> Result<(), String> {
        let mut slot = lock(&self.job);
        if slot.as_ref().is_some_and(|j| lock(&j.result).is_none()) {
            return Err("A copy is running: wait for it to end.".into());
        }
        let real = hf::host_resolve(&self.home()?, path)?;
        let dest = self.env.core.file_scope().home_root_for_writes(&self.env.user, &self.env.dir).join("Uploads");
        let plan = hf::plan_import(&[real], &dest);
        if plan.items.is_empty() {
            return Err(plan.refused.first().cloned().unwrap_or_else(|| "There is nothing to copy there.".into()));
        }
        let (done, result) = (Arc::new(std::sync::atomic::AtomicU64::new(0)), Arc::new(Mutex::new(None)));
        let (files, bytes) = (plan.items.len(), plan.total);
        let (d2, r2) = (done.clone(), result.clone());
        let mode = if on_exists == p::Overwrite::Replace { hf::OnExists::Replace } else { hf::OnExists::KeepBoth };
        crate::tab::spawn_named("iyakki-hostfiles-copy", None, move || {
            let out = hf::run_import(&plan, &dest, mode, &d2).map(|w| format!("Copied {} file{}.", w.len(), if w.len() == 1 { "" } else { "s" }));
            *lock(&r2) = Some(out);
        })
        .map_err(|e| e.to_string())?;
        *slot = Some(CopyJob { done, files, bytes, result });
        Ok(())
    }
    fn copy_progress(&self) -> Option<p::CopyProgress> {
        let mut slot = lock(&self.job);
        let j = slot.as_ref()?;
        let finished = lock(&j.result).clone();
        let bytes_done = j.done.load(std::sync::atomic::Ordering::Relaxed);
        let done = if finished.as_ref().is_some_and(Result::is_ok) { j.files } else { ((bytes_done as u128 * j.files as u128) / j.bytes.max(1) as u128) as usize };
        let out = p::CopyProgress { done: done.min(j.files), total: j.files, finished };
        if out.finished.is_some() {
            *slot = None;
        }
        Some(out)
    }
}

// ---- Apps access --------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAppAccess {
    env: Env,
}

area_port!(RealAppAccess);

impl p::AppAccessPort for RealAppAccess {
    fn grants(&self) -> Vec<Grant> {
        let mut out = Vec::new();
        for h in ab::held_list(&self.env.dir) {
            for (list, revoked) in [(&h.holds, false), (&h.revoked, true)] {
                for c in list {
                    out.push(Grant { installation: h.installation.clone(), app: h.app.clone(), version: h.version.clone(), who: h.who.clone(), capability: c.clone(), revoked });
                }
            }
        }
        out
    }
    fn revoke(&self, installation: &str, capability: &str) -> Result<bool, String> {
        self.env.need_admin()?;
        let done = self.env.appaccess.access_revoke(installation, capability)?;
        if done {
            // the app is told what it may do now (and an events scope taken away ends its registration), whether it runs or not
            let app = ab::held_list(&self.env.dir).into_iter().find(|h| h.installation == installation).map(|h| h.app).unwrap_or_default();
            let owner = installation.split('/').nth(2).filter(|_| installation.starts_with("tile/user/")).unwrap_or(&self.env.user).to_string();
            let _ = self.env.appaccess.app_events().permissions_changed(&owner, &app, &[], &[capability.to_string()], "administrator", false);
        }
        Ok(done)
    }
    fn limit(&self, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String> {
        self.env.need_admin()?;
        self.env.appaccess.access_limit(installation, capability, hours)
    }
    fn log(&self, lines: usize) -> Vec<LogLine> {
        let zone = iyakki_clock::Zone::system_with(None);
        FileLog::open(&self.env.dir).recent(lines).into_iter().map(|e| LogLine { when: iyakki_clock::format(&zone, e.at, "%d %b %H:%M"), person: e.person, app: e.app, capability: e.capability, target: e.target, allowed: e.allowed, reason: e.reason }).collect()
    }
    fn clear_log(&self) {
        if self.env.admin {
            FileLog::open(&self.env.dir).clear();
        }
    }
}

// ---- App events ---------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAppEvents {
    env: Env,
}

area_port!(RealAppEvents);

impl p::AppEventsPort for RealAppEvents {
    fn rows(&self) -> Vec<EventRow> {
        let mut out = Vec::new();
        for (app, regs) in self.env.appaccess.app_events().apps(&self.env.user) {
            for r in regs {
                out.push(EventRow { app: app.clone(), event: r.event, filter: r.filter, enabled: r.enabled, gives: r.gives, pending: r.pending });
            }
        }
        out
    }
    fn set_enabled(&self, app: &str, event: &str, filter: &str, on: bool) -> Result<(), String> {
        self.env.appaccess.app_events().set_enabled(&self.env.user, app, event, filter, on)
    }
    fn take_permission(&self, app: &str, event: &str) -> Result<String, String> {
        let ev = self.env.appaccess.app_events();
        let scope = ev.catalogue().into_iter().find(|e| e.name == event).map(|e| e.scope).ok_or("That event has no permission to take away.")?;
        ev.set_permission(&self.env.user, app, &scope, false, "person").map(|_| scope)
    }
}

// ---- Camera privacy (D-CAM-CONSENT-ALL-1212) ------------------------------------------------------------------------------------------------

/// The Camera privacy page's port over the core's camera facet: the person's own kept yes answers, and the call that takes an app's back.
pub(crate) fn camera_privacy_port(env: &Env) -> Box<dyn p::CamPrivacyPort> {
    Box::new(RealCamPrivacy { env: env.clone() })
}

pub(crate) struct RealCamPrivacy {
    env: Env,
}

area_port!(RealCamPrivacy);

impl p::CamPrivacyPort for RealCamPrivacy {
    fn rows(&self) -> Vec<p::CamPrivacyRow> {
        self.env.core.cameras().camera_grants(&self.env.user).into_iter().map(|g| p::CamPrivacyRow { app: g.app, scope: g.scope.word().to_string(), cameras: g.names.join(", ") }).collect()
    }
    fn revoke(&self, app: &str) -> Result<(), String> {
        // R-2: the person's own press at the screen takes a kept yes back, like every card; a paired computer's press is refused
        if let Some(why) = crate::card_gate::allow_refusal("camera") {
            return Err(why.to_string());
        }
        self.env.core.cameras().remove_camera_grant(&self.env.user, app)
    }
}

// ---- Cameras: WebRTC (D-CAM-WEBRTC-1216) ------------------------------------------------------------------------------------------------------------

/// The Cameras page's port over the core's camera facet: the person's WebRTC choices and the call that changes one. It starts no camera.
pub(crate) fn camera_webrtc_port(env: &Env) -> Box<dyn p::CamWebrtcPort> {
    Box::new(RealCamWebrtc { env: env.clone() })
}

pub(crate) struct RealCamWebrtc {
    env: Env,
}

area_port!(RealCamWebrtc);

impl p::CamWebrtcPort for RealCamWebrtc {
    fn view(&self) -> p::CamWebrtcView {
        let s = self.env.core.cameras().webrtc_status(&self.env.user);
        p::CamWebrtcView {
            engine_note: s.engine_note,
            sender_note: s.sender_note,
            rows: s.rows.into_iter().map(|r| p::CamWebrtcRow { id: r.id, name: r.name, browser: r.browser, share: r.share, always: r.always, may_share: r.may_share, state: r.state }).collect(),
            viewers: s.viewers,
            link: s.link,
        }
    }
    fn set(&self, camera: &str, setting: &str) -> Result<String, String> {
        let setting = iyakki_core_api::cameras::WebrtcSetting::from_word(setting).ok_or_else(|| format!("no such setting: {setting}"))?;
        // R-2: the person's own press at the screen changes it, like every card; a paired computer's press is refused
        if let Some(why) = crate::card_gate::allow_refusal("camera") {
            return Err(why.to_string());
        }
        self.env.core.cameras().webrtc_set(&self.env.user, camera, setting)
    }
}
