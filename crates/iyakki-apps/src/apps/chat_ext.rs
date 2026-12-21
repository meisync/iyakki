//! External coding agents in the chat: which one answers this chat, how a run with one is started, and the footer line.
//! The agents themselves live in `iyakki_agent::extagent`; Settings → Agents configures them.

use super::*;
use crate::apps::chat_port::CxChat;
use iyakki_chatrun::apps::chat_port::UserData;

/// Lane K2: the consent card of a keyless pick, as the chat keeps it until the person answers.
pub(in crate::apps) struct KeylessCard {
    pub(super) session: String,
    pub(super) call: String,
    /// The row that was picked: kept for this chat's runs once the person says yes (F-SDK-9914).
    pub(super) id: String,
}

impl ChatApp {
    /// F-SDK-9914: the free model this chat names to the core for its classic runs (none: the stored choice or the Settings model answer).
    pub(super) fn run_free_model(&self) -> Option<String> {
        self.free_model.clone()
    }

    /// Lane K2: a pick of a keyless row goes the way the core's assistant takes it: a person who has not agreed to the service gets the consent
    /// card (the tool `keyless_enable`, Allow or Deny) and nothing is stored; a person who agreed has the choice stored at once. A session is opened
    /// only to make the pick; it stays open while the card waits, and is closed when the person answers.
    pub(super) fn choose_keyless(&mut self, chat: CxChat<'_>, id: String) {
        if self.run.is_some() || self.pending.is_some() {
            self.error = Some("Wait for the answer to finish, or stop it, before choosing a free model.".into());
            return;
        }
        let user = chat.user().to_string();
        let core = chat.core_handle();
        let assistant = core.assistant();
        let spec = iyakki_core_api::assistant::SessionSpec { conversation: "free-model-pick".into(), title: "Choose a free model".into(), ..Default::default() };
        let sid = match assistant.open(&user, "chat", &spec) {
            Ok(info) => info.id,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        if let Err(e) = assistant.choose(&user, &sid, Some(&id), None) {
            assistant.close(&user, &sid);
            self.error = Some(e);
            return;
        }
        let mut card = None;
        for ev in assistant.poll(&user, &sid) {
            match ev {
                iyakki_core_api::assistant::AssistEvent::Approval { call, summary, .. } => card = Some((call, summary)),
                iyakki_core_api::assistant::AssistEvent::Note { text } => self.push_note(text),
                _ => {}
            }
        }
        match card {
            Some((call, summary)) => {
                self.error = None;
                self.approval = Some((call.clone(), iyakki_ui_sdk::assistant::KEYLESS_ENABLE_TOOL.into(), summary));
                self.approval_detail = String::new();
                self.scroll_px = 0.0;
                self.keyless_ask = Some(KeylessCard { session: sid, call, id: id.clone() });
            }
            None => {
                assistant.close(&user, &sid);
                self.error = None;
                self.free_model = Some(id.clone());
                self.push_note(format!("Kept: the free model {id} (no key). Answers in this chat still come from the Settings model until this chat is connected to it."));
            }
        }
    }

    /// Lane K2: the person's answer to the consent card of a keyless pick (`approve`: Allow). Allow is the core's yes: the consent is stored, the
    /// model list is loaded and the choice is kept; Deny stores nothing. The core's words are shown as notes.
    pub(super) fn keyless_answer(&mut self, chat: CxChat<'_>, approve: bool) {
        let Some(k) = self.keyless_ask.take() else { return };
        self.approval = None;
        let user = chat.user().to_string();
        let core = chat.core_handle();
        let assistant = core.assistant();
        match assistant.decide(&user, &k.session, &k.call, approve) {
            // the yes is stored by the core: this chat's runs name the pick (the core re-reads the consent at every request); a no keeps nothing
            Ok(_) if approve => self.free_model = Some(k.id.clone()),
            Ok(_) => {}
            Err(e) => self.error = Some(e),
        }
        for ev in assistant.poll(&user, &k.session) {
            if let iyakki_core_api::assistant::AssistEvent::Note { text } = ev {
                self.push_note(text);
            }
        }
        assistant.close(&user, &k.session);
    }

    /// The agent that answers this chat (`None`: the built-in model of Settings → Models). The first time it is asked, the
    /// workspace's remembered choice (`.iyakki/agent`) or the system default applies.
    pub(super) fn ext_id(&mut self, cx: &AppCx) -> Option<String> {
        if self.ext_choice.is_none() {
            let remembered = self.project.as_ref().and_then(|p| std::fs::read_to_string(p.root.join(".iyakki/agent")).ok()).map(|s| s.trim().to_string());
            let cfg = CxChat(cx).agents_cfg();
            // the file holds the agent id and, after a space, the model chosen with it
            let (remembered, model) = match remembered.as_deref().map(|r| r.split_once(' ').map_or((r, None), |(a, m)| (a, Some(m.trim())))) {
                Some((a, m)) => (Some(a.to_string()), m.filter(|m| iyakki_extagentx::valid_model_id(m)).map(str::to_string)),
                None => (None, None),
            };
            let id = match remembered {
                Some(r) if r == "-" => None,
                Some(r) if !r.is_empty() => {
                    self.ext_model = model;
                    Some(r)
                }
                _ => {
                    // F-SDK-8600: outside a workspace the model chosen with the default agent comes back with it
                    if self.project.is_none() && cfg.default.is_some() {
                        self.ext_model = cfg.default_model.clone().filter(|m| iyakki_extagentx::valid_model_id(m));
                    }
                    cfg.default.clone()
                }
            };
            self.ext_choice = Some(id.filter(|id| cfg.agent(id).is_some()));
        }
        self.ext_choice.clone().flatten().or_else(|| self.auto_agent(cx))
    }

    /// No provider model is set and exactly one external agent is installed and ready: it answers (a fresh install with only
    /// Claude Code signed in just works). Looked at each time, so it follows the status as it arrives; never when the person
    /// has a provider model.
    pub(super) fn auto_agent(&self, cx: &AppCx) -> Option<String> {
        if CxChat(cx).settings().lock().unwrap_or_else(|e| e.into_inner()).get().chat.is_some() || CxChat(cx).policy().cli != iyakki_sec::policy::CliLevel::Full {
            return None;
        }
        let cfg = CxChat(cx).agents_cfg();
        let all = cx.extagent_facet().entries();
        if all.iter().any(|e| CxChat(cx).ext_status().get(&e.id).is_none()) {
            if !CxChat(cx).ext_status().busy() {
                CxChat(cx).ext_status().refresh(cfg);
            }
            return None;
        }
        let ready: Vec<_> = all.iter().filter(|e| e.ready && CxChat(cx).ext_status().get(&e.id).is_some_and(|s| s.installed)).collect();
        (ready.len() == 1).then(|| ready[0].id.clone())
    }

    /// What the empty chat says, and whether a Login button goes with it: the real reason when the chosen agent is not ready.
    pub(super) fn empty_note(&mut self, cx: &AppCx) -> (String, Option<&'static str>) {
        let configured = CxChat(cx).settings().lock().unwrap_or_else(|e| e.into_inner()).get().chat.is_some();
        match self.ext_id(cx) {
            Some(id) => {
                let label = CxChat(cx).agents_cfg().agent(&id).map_or(id.clone(), |a| a.label());
                let st = CxChat(cx).ext_status().get(&id);
                empty_text(&label, &id, st.as_ref())
            }
            None => (if configured { "Ask anything.".to_string() } else { "No chat model selected yet. Open Settings → Models, add a provider and pick a model, or install and sign in to Claude Code (CLI tile). Or try a free model without a key: choose Model, then Try without a key.".to_string() }, None),
        }
    }

    /// The model used with `agent` in this chat: the one chosen here, else the agent's own setting (empty: the CLI chooses).
    pub(super) fn ext_model_of(&self, cx: &AppCx, agent: &str) -> String {
        match &self.ext_model {
            Some(m) => m.clone(),
            None => CxChat(cx).agents_cfg().agent(agent).map(|a| a.cfg_model()).unwrap_or_default(),
        }
    }

    fn remember_agent(&self, cx: &AppCx, id: Option<&str>) {
        if let Some(p) = &self.project {
            let _ = std::fs::create_dir_all(p.root.join(".iyakki"));
            let line = match (id, &self.ext_model) {
                (Some(i), Some(m)) if !m.is_empty() => format!("{i} {m}"),
                (Some(i), _) => i.to_string(),
                (None, _) => "-".to_string(),
            };
            let _ = std::fs::write(p.root.join(".iyakki/agent"), line);
        } else if CxChat(cx).policy().manage_settings {
            let model = if id.is_some() { self.ext_model.clone().filter(|m| !m.is_empty()) } else { None };
            let _ = CxChat(cx).settings().lock().unwrap_or_else(|e| e.into_inner()).update(|s| {
                s.agents.default = id.map(str::to_string);
                s.agents.default_model = model;
            });
        }
    }

    /// The one-click chip "Built-in model" is offered: an external agent answers this chat, nothing is running, and a built-in model is
    /// set up to take over (Settings -> Models).
    pub(super) fn builtin_chip_shown(&mut self, cx: &AppCx) -> bool {
        self.run.is_none() && self.pending.is_none() && self.models.is_none() && self.ext_id(cx).is_some() && CxChat(cx).settings().lock().unwrap_or_else(|e| e.into_inner()).get().chat.is_some()
    }

    /// The person picked a built-in model: this chat (and new chats of the workspace) use it again.
    pub(super) fn choose_builtin(&mut self, cx: &AppCx) {
        self.ext_choice = Some(None);
        self.ext_model = None;
        self.remember_agent(cx, None);
    }

    /// An agent and one of its models were picked (`custom`: the id was typed, so it is remembered for the agent).
    pub(super) fn choose_agent_model(&mut self, cx: &AppCx, agent: &str, model: String, custom: bool) {
        // another agent starts with its own setting unless a model is given here
        self.ext_model = Some(model.clone());
        if custom {
            super::model_picker::remember_custom(cx, agent, &model);
        }
        self.choose_agent(cx, agent.to_string());
    }

    /// The person picked an agent in the model list. An agent that is not ready is still chosen; the exact fix is shown.
    pub(super) fn choose_agent(&mut self, cx: &AppCx, id: String) {
        let p = CxChat(cx).policy();
        if p.cli != iyakki_sec::policy::CliLevel::Full {
            self.error = Some("Your account may not run commands, so external coding agents are off for it.".into());
            return;
        }
        self.ext_choice = Some(Some(id.clone()));
        self.remember_agent(cx, Some(&id));
        CxChat(cx).audit("chat.agent", &id);
        let cfg = CxChat(cx).agents_cfg();
        match CxChat(cx).ext_status().get(&id) {
            Some(st) if !st.ready() => self.error = Some(st.fix),
            Some(_) => self.error = None,
            None => {
                CxChat(cx).ext_status().refresh(cfg);
                self.error = None;
            }
        }
    }

    /// The index (in `agent_login::AGENTS`) of the agent whose "sign in" fix this error is: the composer row then shows a warning, not an error.
    /// The caller hands over the chosen agent and the status list (it has the context; this file names the shell context at its entry points only).
    pub(super) fn sign_in_agent(id: Option<String>, status: &dyn iyakki_agent_api::ExtStatusApi, error: &str) -> Option<usize> {
        let id = id?;
        let st = status.get(&id)?;
        (!st.ready() && st.installed && st.chip == "sign in" && st.fix == error).then(|| crate::agent_login::AGENTS.iter().position(|a| *a == id)).flatten()
    }

    /// "agent: Claude Code · sonnet · session 1a2b3c4d" for the footer.
    pub(super) fn ext_footer(&mut self, cx: &AppCx) -> Option<String> {
        let id = self.ext_id(cx)?;
        let cfg = CxChat(cx).agents_cfg();
        let a = cfg.agent(&id)?;
        let chosen = self.ext_model_of(cx, &id);
        let model = if chosen.is_empty() || chosen == "default" { "Default".to_string() } else { iyakki_shared::extagent::models_with(CxChat(cx).ext_status().cli_models(&a.as_ref().id()), a.as_ref()).into_iter().find(|m| m.id == chosen).map_or(chosen.clone(), |m| m.label.split(" (").next().unwrap_or(&m.label).to_string()) };
        let sess = self.session.as_ref().and_then(|s| cx.ai().ext_session(&s.id, &id)).map_or("new session".to_string(), |s| format!("session {}", s.chars().take(8).collect::<String>()));
        let state = CxChat(cx).ext_status().get(&id).map_or(String::new(), |s| if s.ready() { String::new() } else { format!(" · {}", s.chip) });
        Some(format!("agent: {} · {model} · {sess}{state} · {}", a.label(), a.mode().label()))
    }

    /// Start a run with the chosen agent: same tools, approvals and policy as the built-in assistant (through the bridge).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_external(&mut self, cx: &AppCx, id: &str, text: &str, tools: Arc<dyn iyakki_shared::agent::Tools>, limits: RunLimits, prepare: Option<iyakki_shared::assistrun::Prepare>, workspace: Option<std::path::PathBuf>) -> Result<Box<dyn iyakki_agent_api::ChatRun>, String> {
        let (sid, model) = (self.session.as_ref().map(|s| s.id.clone()), self.ext_model_of(cx, id));
        crate::apps::core_run::run_external(cx, id, sid, model, text, tools, limits, prepare, workspace)
    }

    /// Why Autopilot cannot drive this agent (`None`: it can).
    pub(super) fn autopilot_refusal(&mut self, cx: &AppCx) -> Option<String> {
        let id = self.ext_id(cx)?;
        crate::apps::core_run::autopilot_refusal(cx, &id)
    }

    /// The Autopilot steps carried out by the agent (see [`crate::apps::core_run::ext_executor`]).
    pub(super) fn ext_executor(&self, cx: &AppCx, id: &str, tools: Arc<dyn iyakki_shared::agent::Tools>, workspace: Option<std::path::PathBuf>) -> iyakki_shared::autopilot::Executor {
        crate::apps::core_run::ext_executor(cx, id, self.session.as_ref().map(|s| s.id.clone()), self.ext_model_of(cx, id), tools, workspace)
    }
}

/// The Autopilot steps of a parallel task carried out by an external agent. The agent session is the task's own (`sid` is
/// `task-<id>`, so `--resume` never crosses tasks) and the agent works in the task's tree. An agent that cannot use IYAKKI's
/// tools (Copilot advises only) is refused with the reason.
pub(in crate::apps) fn task_executor(cx: &AppCx, id: &str, tools: Arc<dyn iyakki_shared::agent::Tools>, workspace: std::path::PathBuf, sid: String, model: String) -> iyakki_shared::autopilot::Executor {
    let (cx, id) = (cx.clone(), id.to_string());
    let refusal = CxChat(&cx).agents_cfg().agent(&id).filter(|a| a.mode() != iyakki_extagentx::Mode::Bridged).map(|a| format!("{} can only advise here (it cannot use IYAKKI's tools), so it cannot run a task. Use the built-in model or Claude Code for tasks.", a.label()));
    Arc::new(move |call: iyakki_shared::autopilot::StepCall| {
        let made = match &refusal {
            Some(r) => Err(r.clone()),
            None => crate::apps::core_run::make_request(&cx, &id, &call.prompt, tools.clone(), call.limits, call.prepare, Some(workspace.clone()), Some(sid.clone()), model.clone()),
        };
        match made {
            Ok(req) => cx.extagent_facet().start(req),
            Err(e) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let (dtx, _drx) = std::sync::mpsc::channel();
                let _ = tx.send(RunEvent::Failed { error: e });
                iyakki_shared::agent::RunHandle::from_parts(rx, dtx)
            }
        }
    })
}

/// The words of an empty chat that an external agent answers: ready, or the real reason (`label: chip` and the fix), and the agent
/// to offer a Login button for when it is signed out.
pub(super) fn empty_text(label: &str, id: &str, st: Option<&iyakki_extagentx::Status>) -> (String, Option<&'static str>) {
    match st {
        Some(s) if !s.ready() => {
            let login = (s.installed && s.chip == "sign in").then(|| crate::agent_login::AGENTS.iter().copied().find(|a| *a == id)).flatten();
            (format!("{label}: {}. {}", s.chip, s.fix), login)
        }
        _ => (format!("Ask anything. {label} answers."), None),
    }
}
