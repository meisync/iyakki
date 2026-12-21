//! How the IDE runs a parallel task for real: the Autopilot machinery with the person's own tools, narrowed to the task's tree.
//! See `docs/PARALLEL-TASKS.md`. Tests put a fake runner in with [`use_runner`].

use std::path::Path;
use crate::apps::ide_port::IdePort;
use crate::apps::ide_port_more::IdePortMore;
use std::sync::{Arc, Mutex};

use iyakki_shared::agent::{RunLimits};
use iyakki_agent_api::{TaskHooksIn, TaskMgr, TaskRunnerIn};
use iyakki_shared::tasks::Runner;


static OVERRIDE: Mutex<Option<Runner>> = Mutex::new(None);

/// Tests and screenshots give the IDE a fake runner (no model, no vendor); `None` goes back to the real one.
pub fn use_runner(r: Option<Runner>) {
    *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = r;
}

/// The runner of a workspace's tasks.
pub fn make_runner(port: &dyn IdePortMore, root: &Path) -> Runner {
    if let Some(r) = OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return r;
    }
    let (user, base, make_tools) = (port.user().to_string(), port.policy().clone(), port.task_tools());
    let root_s = root.display().to_string();
    let price = port.settings().lock().unwrap_or_else(|e| e.into_inner()).get().token_price_cents_per_mtok;
    let reminder = iyakki_shared::toolblock::ReminderCtx { agent_on: true, browser_policy: "off".into(), engine_installed: false, screen_available: false, loaded: None };
    let (external, audit) = (port.external_executor(), port.audit_sink());
    let tools_user = user.clone();
    let parts = TaskRunnerIn {
        backend: port.chat_backend(),
        tools: Arc::new(move |spec| {
            // the working folder and the file scope are the task's tree: nothing else (the main workspace is not readable)
            let tree = spec.tree.display().to_string();
            let mut p = base.clone();
            p.fs_read = if base.allows_read(&tools_user, &root_s) { vec![tree.clone()] } else { vec![] };
            p.fs_write = if base.allows_write(&tools_user, &root_s) { vec![tree] } else { vec![] };
            make_tools(p, Some(spec.prompt.clone()), Some(spec.tree.clone()))
        }),
        limits: RunLimits::for_budget(&port.policy().budget, price),
        assist: iyakki_shared::assistrun::Assist::standard(reminder),
        executor: Some(Arc::new(move |spec, tools| {
            let agent = spec.task.agent.as_str();
            (agent != "builtin" && !agent.is_empty()).then(|| external(agent, tools, spec.tree.clone(), spec.task.session.clone(), spec.task.model.clone()))
        })),
        audit: Some(audit),
        cluster: None,
    };
    // the screen program cannot be given a runner (it is a closure over the core's tool chain): the IDE must still open. Before, this crashed the
    // AI IDE and the screen froze (KI-1103).
    port.tasks_facet().autopilot_runner(parts).unwrap_or_else(unavailable_runner)
}

/// What a task says when this screen cannot run it.
pub const NO_TASK_RUNNER: &str = "Background tasks cannot run from this screen yet (KI-1103). Ask in the chat beside the editor instead.";

/// The run of a task that this screen cannot start: it has already ended, with the reason.
pub fn unavailable_run() -> iyakki_shared::agent::RunHandle {
    let (tx, rx) = std::sync::mpsc::channel();
    let (decisions, _) = std::sync::mpsc::channel();
    let _ = tx.send(iyakki_shared::agent::RunEvent::Failed { error: NO_TASK_RUNNER.to_string() });
    iyakki_shared::agent::RunHandle::from_parts(rx, decisions)
}

/// A runner that ends every task at once with the reason, in words.
pub fn unavailable_runner() -> Runner {
    std::sync::Arc::new(|_spec| unavailable_run())
}

/// The hooks that put a task's events in the audit log and the inbox of the person.
pub fn hooks_with(port: &dyn IdePort, workspace: &str) -> TaskHooksIn {
    let audit = port.audit_sink();
    let (inbox, user2, ws) = (port.inbox(), port.user().to_string(), workspace.to_string());
    let (runs, user3) = (port.runs(), port.user().to_string());
    TaskHooksIn {
        audit: Some(audit),
        notify: Some(Arc::new(move |title, text| {
            let _ = inbox.add(&user2, iyakki_shared::inbox::Kind::Agent, &format!("[{ws}] {title}"), text, "tasks", Some(iyakki_shared::inbox::Link::new("inbox", "")), iyakki_clock::now_unix());
        })),
        // a task gets its own namespace in the machine's cluster when that cluster runs (made when the task is made, deleted with it)
        cluster: port.tasks_facet().cluster(),
        // every run of a task is kept as a run log with the task, row and agent, so RUNS lists and opens it
        record: Some(Arc::new(move |r| {
            if r.run_id.is_empty() {
                return;
            }
            let log = iyakki_shared::runs::RunLog { id: r.run_id, user: user3.clone(), started: r.started.max(0) as u64, prompt: format!("{}: {}", r.task.title, r.task.goal), status: r.status, events: r.events, session: Some(r.task.session.clone()), task_id: Some(r.task.id.clone()), row: r.task.rows.first().cloned(), agent: Some(r.agent), origin: Some(format!("ide:{}", r.task.session)) };
            let _ = runs.save(&log);
        })),
    }
}

/// The managers that are alive, by person and workspace folder: the IDE's Tasks tab and a voice session that means the same workspace get the
/// SAME manager, so a spoken "start a task" lands in the list the person sees and two managers never write one task store.
static LIVE: std::sync::Mutex<Vec<(String, std::path::PathBuf, std::sync::Weak<dyn TaskMgr>)>> = std::sync::Mutex::new(Vec::new());

/// The live manager of this person's workspace, or a new one (kept only as long as someone holds it).
pub fn shared_manager(port: &dyn IdePortMore, root: &Path, features: &Path, name: &str) -> Arc<dyn TaskMgr> {
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    live.retain(|(_, _, w)| w.strong_count() > 0);
    if let Some(m) = live.iter().find(|(u, r, _)| *u == port.user() && r == root).and_then(|(_, _, w)| w.upgrade()) {
        return m;
    }
    let m = manager(port, root, features, name);
    live.push((port.user().to_string(), root.to_path_buf(), Arc::downgrade(&m)));
    m
}

/// A manager for a workspace, with its runner and hooks (the IDE owns it; the workspace chat gets a clone).
pub fn manager(port: &dyn IdePortMore, root: &Path, features: &Path, name: &str) -> Arc<dyn TaskMgr> {
    let m = port.tasks_facet().open_for(port.user(), root, features).expect("the real core opens task managers");
    m.set_hooks(hooks_with(port, name));
    m.set_runner(make_runner(port, root));
    // the Tasks tab tests must not depend on how full the machine is; tests of the cap set their own source
    #[cfg(any(test, feature = "testing"))]
    m.set_memory_source(Some(Arc::new(|| Some(64u64 << 30))));
    m
}

// ------------------------------------------------------------------------------------------------ the IDE's side of the tab

use super::ide::{Confirm, FormKind, IdeApp, MainTab, Modal};
use super::ide_layout::Pane;
use super::ide_tasks::TasksAct;
use super::widgets::Form;

impl IdeApp {
    /// The agents a task may use: (id, model), in the order of the New task form's choice.
    pub(super) fn task_agents(&self, port: &dyn IdePortMore) -> Vec<(String, String)> {
        let mut v = vec![("builtin".to_string(), String::new())];
        let cfg = port.agents_cfg();
        for a in cfg.all() {
            v.push((a.id(), a.cfg_model()));
        }
        v
    }

    /// The runner is made again from the current model and policy whenever something starts, so a model chosen since the
    /// workspace opened is the one a new task gets.
    fn refresh_task_runner(&mut self, port: &dyn IdePortMore) {
        if let Some(w) = self.active_mut() {
            let root = w.root();
            w.tasks.mgr.set_runner(make_runner(port, &root));
        }
    }

    /// Make tasks from the lead's or the person's request. The first error ends it (the ones made stay).
    pub(super) fn spawn_tasks(&mut self, list: Vec<iyakki_shared::tasks::NewTask>, port: &dyn IdePortMore) -> Result<Vec<String>, String> {
        if self.active_ws().is_some_and(|w| w.ro.is_some()) {
            return Err("Read-only: another session has this workspace open.".into());
        }
        if port.policy().cli != iyakki_sec::policy::CliLevel::Full {
            return Err("Tasks run commands in their own folder: your account needs the full command-line permission.".into());
        }
        self.refresh_task_runner(port);
        let mut ids = Vec::new();
        let Some(w) = self.active_mut() else { return Err("no workspace".into()) };
        for n in list {
            let id = w.tasks.mgr.spawn(n)?;
            ids.push(id);
        }
        if let Some(id) = ids.first() {
            w.tasks.select_id(id);
        }
        w.main_tab = MainTab::Tasks;
        w.set_focus(Pane::Main);
        w.tasks.status = Some((format!("{} task(s) started in their own folders", ids.len()), true));
        w.tree.refresh();
        self.redraw = true;
        Ok(ids)
    }

    pub(super) fn open_new_task_form(&mut self, port: &dyn IdePortMore, rows: &str, title: &str) {
        let agents = self.task_agents(port);
        let labels: Vec<String> = {
            let cfg = port.agents_cfg();
            std::iter::once("Built-in assistant".to_string()).chain(cfg.all().iter().map(|a| a.label())).collect()
        };
        let opts: Vec<&str> = labels.iter().map(String::as_str).collect();
        let _ = agents;
        let f = Form::new("New task (runs in its own copy of the workspace)")
            .text("Title", title, "a short name")
            .text("Goal", "", "what it must do, completely: it cannot see the chat")
            .text("Board rows", rows, "optional: F-A-01, F-A-02")
            .choice("Agent", &opts, 0)
            .text("Minutes", "", "optional, default 30")
            .text("Token budget", "", "optional, default 300,000")
            .text("Cost cap (cents)", "", "optional, default none");
        self.modal = Some(Modal::Form(FormKind::NewTask, f));
    }

    /// "Run as task" on the selected board row, or one task per open planned row.
    pub(super) fn run_rows_as_tasks(&mut self, all_planned: bool, port: &dyn IdePortMore) {
        let Some(w) = self.active_ws() else { return };
        let rows: Vec<iyakki_shared::featureboard::Feature> = if all_planned {
            w.board.filtered().into_iter().filter(|f| f.status == "planned" && !f.is_bug()).collect()
        } else {
            w.board.selected().into_iter().collect()
        };
        if rows.is_empty() {
            self.notice = Some(("Select a board row first (or there are no planned rows).".into(), false));
            return;
        }
        let cap = iyakki_shared::tasks::MAX_PER_CALL;
        let list: Vec<iyakki_shared::tasks::NewTask> = rows
            .iter()
            .take(cap)
            .map(|f| {
                let (agent, model) = ("builtin".to_string(), String::new());
                iyakki_shared::tasks::NewTask { title: format!("{} {}", f.id, f.title), goal: format!("Do board row {}: {}", f.id, f.title), rows: vec![f.id.clone()], agent, model, budgets: None, ..Default::default() }
            })
            .collect();
        let more = rows.len().saturating_sub(cap);
        match self.spawn_tasks(list, port) {
            Ok(ids) => {
                if more > 0 {
                    self.notice = Some((format!("Started {} tasks; {more} more rows were left (at most {cap} at once)", ids.len()), true));
                }
            }
            Err(e) => self.notice = Some((e, false)),
        }
    }

    /// A control of an agent's panel on the board (stop, pause, resume, message, open the run).
    pub(super) fn agent_cmd(&mut self, key: &str, c: char) {
        let Some(w) = self.active_mut() else { return };
        if w.ro.is_some() && c != 'o' {
            w.say("Read-only: another session has this workspace open.", false);
            return;
        }
        if w.tasks.mgr.get(key).is_none() {
            let autopilot = iyakki_shared::assign::load(&w.root()).get(key).is_some_and(|a| a.kind == "autopilot");
            match c {
                // an Autopilot of the chat: Stop from the board leaves a request the run reads at its next step; Open run opens its log
                's' if autopilot => {
                    let root = w.root();
                    match iyakki_shared::assign::update(&root, |d| d.request_stop(key)) {
                        Ok(()) => w.say("Stopping the Autopilot at the end of its step. Resume it in the chat.", true),
                        Err(e) => w.say(e, false),
                    }
                    self.redraw = true;
                    return;
                }
                'o' => {
                    let run = iyakki_shared::assign::load(&w.root()).get(key).map(|a| a.run_id.clone()).filter(|r| !r.is_empty());
                    match run {
                        Some(id) => self.request = Some(("runs".into(), format!("run:{id}"))),
                        None => w.say("This run has no log yet.", false),
                    }
                    return;
                }
                _ => {
                    w.say("This agent runs in the chat (Autopilot or an external agent): pause, resume and message it there. Stop works from here for an Autopilot.", false);
                    return;
                }
            }
        }
        let r = match c {
            's' => w.tasks.mgr.stop(key).map(|()| "Stopping the agent.".to_string()),
            'p' => w.tasks.mgr.pause(key).map(|()| "The agent pauses at the end of its step.".to_string()),
            'r' => w.tasks.mgr.resume(key, "").map(|()| "Queued: the agent continues from its saved place.".to_string()),
            'm' => {
                let f = Form::new("Message for the agent").text("Message", "", "guidance: it pauses after its step and continues with this");
                self.modal = Some(Modal::Form(FormKind::GuideAgent(key.to_string()), f));
                self.redraw = true;
                return;
            }
            'o' => {
                // the run log of the task opens in RUNS (the IDE is kept aside and comes back with Back); without one, the Tasks tab
                let run = iyakki_shared::assign::load(&w.root()).get(key).map(|a| a.run_id.clone()).filter(|r| !r.is_empty());
                match run {
                    Some(id) => self.request = Some(("runs".into(), format!("run:{id}"))),
                    None => {
                        w.tasks.select_id(key);
                        self.show_main(MainTab::Tasks);
                    }
                }
                return;
            }
            _ => return,
        };
        match r {
            Ok(m) => w.say(m, true),
            Err(e) => w.say(e, false),
        }
        self.redraw = true;
    }

    /// Start an agent (a parallel task) on each of these rows. They are ready: every dependency is done. The board stays in front.
    pub(super) fn assign_rows(&mut self, rows: Vec<String>, port: &dyn IdePortMore) {
        self.assign_rows_as(rows, "", port)
    }

    /// F-SDK-5950: the same, with a named coding agent (`agent` empty: the task manager chooses). A named agent gets the row's text, tests, files and
    /// acceptance lines as its task (`Feature::task_text`); the task starts on its own branch and is never merged by itself.
    pub(super) fn assign_rows_as(&mut self, rows: Vec<String>, agent: &str, port: &dyn IdePortMore) {
        let Some(w) = self.active_ws() else { return };
        let feats = w.board.file.as_ref().map(|f| f.board.features()).unwrap_or_default();
        let cap = iyakki_shared::tasks::MAX_PER_CALL;
        let list: Vec<iyakki_shared::tasks::NewTask> = rows
            .iter()
            .take(cap)
            .filter_map(|id| feats.iter().find(|f| &f.id == id))
            .map(|f| iyakki_shared::tasks::NewTask { title: format!("{} {}", f.id, f.title), goal: if agent.is_empty() { format!("Do board row {}: {}", f.id, f.title) } else { format!("Do board row {}.\n\n{}", f.id, f.task_text()) }, rows: vec![f.id.clone()], agent: agent.to_string(), ..Default::default() })
            .collect();
        // KI-49811: the Board app was told "asked the IDE" and then heard nothing; every way this ends is said to it, in words
        if list.is_empty() {
            self.tell_board("No agent was started: the rows asked for are not on the board this IDE has open (it may need to read the file again).", false);
            return;
        }
        let tab = self.active_ws().map(|w| w.main_tab);
        match self.spawn_tasks(list, port) {
            Ok(ids) => {
                let said = format!("Started {} agent{} on the ready rows.", ids.len(), if ids.len() == 1 { "" } else { "s" });
                if let (Some(w), Some(t)) = (self.active_mut(), tab) {
                    w.main_tab = t;
                    w.say(said.clone(), true);
                }
                self.tell_board(&said, true);
            }
            Err(e) => {
                self.tell_board(&format!("No agent was started: {e}"), false);
                self.notice = Some((e, false));
            }
        }
    }

    /// Say something to the Board app this IDE hosts (the app shows it and reads its agents again).
    pub(super) fn tell_board(&self, text: &str, ok: bool) {
        if let Some(h) = self.active_ws().and_then(|w| w.board_host.as_ref()) {
            h.link().say(text, ok);
        }
    }

    pub(super) fn tasks_act(&mut self, a: TasksAct, port: &dyn IdePortMore) {
        match a {
            TasksAct::None | TasksAct::Used | TasksAct::Back => {}
            TasksAct::New => self.open_new_task_form(port, "", ""),
            TasksAct::Followup(id) => {
                let f = Form::new("Follow-up for the task").text("Message", "", "what to do next");
                self.modal = Some(Modal::Form(FormKind::TaskFollowup(id), f));
            }
            TasksAct::Discard(id) => {
                if self.active_ws().is_some_and(|w| w.ro.is_some()) {
                    return;
                }
                self.modal = Some(Modal::Confirm(Confirm::DiscardTask(id)));
            }
            TasksAct::Merge(id) => {
                let Some(w) = self.active_mut() else { return };
                if w.ro.is_some() {
                    w.tasks.status = Some(("Read-only: another session has this workspace open.".into(), false));
                    return;
                }
                match w.tasks.mgr.merge_check(&id) {
                    Ok(c) if c.clean && c.files > 0 => self.modal = Some(Modal::Confirm(Confirm::MergeTask(id, c.message))),
                    Ok(c) => {
                        let (title, text) = if c.conflicts.is_empty() && c.blocking.is_empty() { ("Nothing to merge".to_string(), c.message) } else { ("The merge would not go through".to_string(), format!("{} Nothing was changed. You can Rebase on the latest commit (b), open the files in the editor, or Discard the task.", c.message)) };
                        self.modal = Some(Modal::Info(title, text));
                    }
                    Err(e) => w.tasks.status = Some((e, false)),
                }
            }
            TasksAct::Open(rel) => self.open_file(&rel, None, port),
        }
        self.redraw = true;
    }

    pub(super) fn merge_task(&mut self, id: &str, port: &dyn IdePortMore) {
        let Some(w) = self.active_mut() else { return };
        match w.tasks.mgr.merge(id) {
            Ok(m) => {
                w.tasks.status = Some((m.clone(), true));
                w.say(format!("Task merged: {m}"), true);
                w.tree.refresh();
                let p = w.features_path();
                w.editor.reload_clean_with(&*port.edit_port(), &p);
                let _ = w.board.poll_disk();
            }
            Err(e) => w.tasks.status = Some((e, false)),
        }
    }
}

#[cfg(test)]
mod no_runner_tests {
    use super::*;

    #[test]
    fn the_stand_in_run_ends_at_once_with_the_reason() {
        match unavailable_run().events.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok(iyakki_shared::agent::RunEvent::Failed { error }) => assert_eq!(error, NO_TASK_RUNNER),
            _ => panic!("the stand-in run must fail with its reason"),
        }
    }
}
