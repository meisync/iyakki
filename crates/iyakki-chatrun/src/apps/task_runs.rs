//! The core's own runner and hooks of the AI IDE's tasks (F-IDE-94; design docs/development/IDE-BACKGROUND-CORE-DESIGN.md).
//!
//! WHAT: [`runner`] builds the runner of a person's tasks in a workspace over the core's run context, exactly as the IDE built it in the screen
//! program (`iyakki-apps::ide_tasks_run::make_runner`): the Autopilot machinery, the person's model, the person's own tools narrowed to the
//! task's tree, the budget, an external agent (Claude Code) through the bridge with the task's own session. [`hooks`] puts a task's events in the
//! audit log, the person's inbox and the run logs.
//!
//! WHY: the runner is a closure and cannot cross the UI socket (`dist/split/rpc-unserved.txt`), so in the split image the manager in the core had
//! none and no task started (KI-1103). The core now makes its own; the composition root hands these two functions to `iyakki_agent::work_hub`.
//!
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and `core_task_runs` in iyakki-compose.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::{TaskHooksIn, TaskRunnerIn};
use iyakki_shared::agent::RunLimits;
use iyakki_shared::tasks::Runner;

use super::RunCx;

/// The runner of this account's tasks in the workspace `root`; `None` when this core serves no task runner.
pub fn runner(cx: &RunCx, root: &Path) -> Option<Runner> {
    runner_with(cx, root, None)
}

/// The runner of a BACKGROUND run (F-IDE-160): the same, with the plan's card wait in the limits and the plan's wrapper over the run's tools (the
/// agent's commands go to the toolbox).
pub fn background_runner(cx: &RunCx, root: &Path, plan: iyakki_shared::tasks::BackgroundPlan) -> Option<Runner> {
    runner_with(cx, root, Some(plan))
}

fn runner_with(cx: &RunCx, root: &Path, plan: Option<iyakki_shared::tasks::BackgroundPlan>) -> Option<Runner> {
    let (user, base, make_tools) = (cx.session.user.clone(), cx.session.policy.clone(), cx.task_tools_maker());
    let root_s = root.display().to_string();
    let price = cx.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().token_price_cents_per_mtok;
    let reminder = iyakki_shared::toolblock::ReminderCtx { agent_on: true, browser_policy: "off".into(), engine_installed: false, screen_available: false, loaded: None };
    let (audit, audit_user) = (cx.audit.clone(), user.clone());
    let ext_cx = cx.clone();
    let plan_t = plan.clone();
    let parts = TaskRunnerIn {
        backend: cx.chat_backend(),
        tools: Arc::new(move |spec| {
            // the working folder and the file scope are the task's tree: nothing else (the main workspace is not readable)
            let tree = spec.tree.display().to_string();
            let mut p = base.clone();
            p.fs_read = if base.allows_read(&user, &root_s) { vec![tree.clone()] } else { vec![] };
            p.fs_write = if base.allows_write(&user, &root_s) { vec![tree] } else { vec![] };
            let tools = make_tools(p, Some(spec.prompt.clone()), Some(spec.tree.clone()));
            match &plan_t {
                Some(pl) => (pl.wrap)(tools),
                None => tools,
            }
        }),
        limits: match &plan {
            Some(pl) => pl.limits(RunLimits::for_budget(&cx.session.policy.budget, price)),
            None => RunLimits::for_budget(&cx.session.policy.budget, price),
        },
        assist: iyakki_shared::assistrun::Assist::standard(reminder),
        executor: Some(Arc::new(move |spec, tools| {
            let agent = spec.task.agent.as_str();
            // the agent's session is the task's own (`task-<id>`), so `--resume` never crosses tasks; it works in the task's tree
            (agent != "builtin" && !agent.is_empty()).then(|| task_executor(&ext_cx, agent, tools, spec.tree.clone(), spec.task.session.clone(), spec.task.model.clone()))
        })),
        audit: Some(Arc::new(move |k, d| audit.record(&audit_user, k, d))),
        cluster: None,
    };
    cx.services.tasks_facet().autopilot_runner(parts)
}

/// The Autopilot steps of a task carried out by an external agent. An agent that cannot use IYAKKI's tools (advisor only) is refused in words.
fn task_executor(cx: &RunCx, id: &str, tools: Arc<dyn iyakki_shared::agent::Tools>, workspace: std::path::PathBuf, sid: String, model: String) -> iyakki_shared::autopilot::Executor {
    let (cx, id) = (cx.clone(), id.to_string());
    let refusal = cx.agents_cfg().agent(&id).filter(|a| a.mode() != iyakki_extagentx::Mode::Bridged).map(|a| format!("{} can only advise here (it cannot use IYAKKI's tools), so it cannot run a task. Use the built-in model or Claude Code for tasks.", a.label()));
    Arc::new(move |call: iyakki_shared::autopilot::StepCall| {
        let made = match &refusal {
            Some(r) => Err(r.clone()),
            None => super::core_run::make_request(&cx, &id, &call.prompt, tools.clone(), call.limits, call.prepare, Some(workspace.clone()), Some(sid.clone()), model.clone()),
        };
        match made {
            Ok(req) => cx.extagent_facet().start(req),
            Err(e) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let (dtx, _drx) = std::sync::mpsc::channel();
                let _ = tx.send(iyakki_shared::agent::RunEvent::Failed { error: e });
                iyakki_shared::agent::RunHandle::from_parts(rx, dtx)
            }
        }
    })
}

/// The hooks of this account's tasks in the workspace named `workspace`: the audit log, an inbox line when a task ends or needs the person, the
/// run log of every run, and a namespace per task where the machine's cluster runs.
pub fn hooks(cx: &RunCx, workspace: &str) -> TaskHooksIn {
    let (audit, user) = (cx.audit.clone(), cx.session.user.clone());
    let (inbox, user2, ws) = (cx.inbox(), cx.session.user.clone(), workspace.to_string());
    let (runs, user3) = (cx.runs(), cx.session.user.clone());
    TaskHooksIn {
        audit: Some(Arc::new(move |k, d| audit.record(&user, k, d))),
        notify: Some(Arc::new(move |title, text| {
            let _ = inbox.add(&user2, iyakki_shared::inbox::Kind::Agent, &format!("[{ws}] {title}"), text, "tasks", Some(iyakki_shared::inbox::Link::new("inbox", "")), iyakki_clock::now_unix());
        })),
        cluster: cx.services.tasks_facet().cluster(),
        record: Some(Arc::new(move |r| {
            if r.run_id.is_empty() {
                return;
            }
            let log = iyakki_shared::runs::RunLog { id: r.run_id, user: user3.clone(), started: r.started.max(0) as u64, prompt: format!("{}: {}", r.task.title, r.task.goal), status: r.status, events: r.events, session: Some(r.task.session.clone()), task_id: Some(r.task.id.clone()), row: r.task.rows.first().cloned(), agent: Some(r.agent), origin: Some(format!("ide:{}", r.task.session)) };
            let _ = runs.save(&log);
        })),
    }
}
