//! The real ports of the `agents` Settings area (Agents, Assistant, Host access, Apps access, App events): the area crate's traits over the agents' configuration and
//! status, the CLI tile's install, the assistant's history and Waiting ledger, the host-folder store, the access broker and the core's app events, through the
//! same old port objects and functions the classic pages use. The panel writes the audit line of what the person did; no adapter audits for it.
//!
//! The slow test of an agent runs on one [`Worker`](super::jobs::Worker) and is polled. The vendor's own sign-in is the shell's: [`crate::agent_login::request`] asks the
//! shell for the dialog, as the old page did (a vendor password is never handled here). Not moved: the folder browser of the old Host access dialogs, so making a copy
//! of a shared folder and importing files answer with a sentence that names the classic Settings.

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
use super::{Env, CLASSIC};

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

impl p::AgentsPort for RealAgents {
    fn agents(&self) -> Vec<AgentRow> {
        let cfg = self.env.agents.agents_cfg();
        let cache = self.env.agents.ext_status();
        cfg.all()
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
            .collect()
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

    fn set_advisor(&self, on: bool) -> Result<String, String> {
        self.change(&mut |a| a.copilot.advisor_only = on)?;
        Ok(if on { "GitHub Copilot is an advisor now: read-only, no IYAKKI tools; you apply its edits.".to_string() } else { "GitHub Copilot works through IYAKKI's tools and approvals again (its own write, shell and web tools stay off).".to_string() })
    }

    fn set_default(&self, id: Option<&str>) -> Result<String, String> {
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

    fn login(&self, id: &str, logout: bool) -> Result<String, String> {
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

impl p::AssistantPort for RealAssistant {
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
        let l = self.env.assistant.pending_ledger();
        self.env.assistant.pendingplus_settings_rows(&l.pending_settings(&self.env.user), l.pending_wakes_left(&self.env.user)).into_iter().map(|r| Wait { key: r.key.to_string(), label: r.label.to_string(), value: r.value.to_string(), hint: r.hint.to_string() }).collect()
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
        RealHost { env: env.clone(), sizes: Arc::new(Mutex::new(HashMap::new())) }
    }
    fn home(&self) -> Result<std::path::PathBuf, String> {
        hf::host_home().ok_or_else(|| hf::UNAVAILABLE.to_string())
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
    fn convert_to_copy(&self, _name: &str) -> Result<(), String> {
        Err(CLASSIC.into())
    }
    fn unlink(&self, name: &str) -> Result<(), String> {
        hf::HostMounts::load(&self.env.dir, &self.env.user).remove(name).map(|_| ())
    }
    fn import(&self, _path: &str) -> Result<usize, String> {
        Err(CLASSIC.into())
    }
    fn trail(&self) -> Vec<String> {
        self.env.audit_log.recent(400).into_iter().filter(|l| l.contains(" host.")).take(40).collect()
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
