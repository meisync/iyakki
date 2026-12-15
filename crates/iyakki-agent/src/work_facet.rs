//! The real [`WorkApi`] (F-IDE-92, F-IDE-93): the signed-in person's own work ledger (`work_ledger::for_user`), read for free, changed after a yes.
//! Reads carry names and numbers only. WHAT/HOW TO REMOVE: see `iyakki_agent_api::facets_work`.

use std::path::{Path, PathBuf};

use iyakki_agent_api::{answer_question, hand_on_model_question, resume_question, tell_question, WorkAgentView, WorkAgentsView, WorkTalkView, assign_question, cancel_question, forget_question, pause_question, cards_question, keep_question, limits_question, WorkApi, InboxPrefsView, WorkDigestView, WorkEventView, WorkItemView, WorkSubtaskView, WorkSubtasksView, WorkTalkHitView, WorkTemplateView, WorkLimitsView, WorkReply, WorkStatusView, WorkWatchView, WorkspaceRunView};
use iyakki_work_model::{EventKind, ItemState};

use crate::work_ledger::{for_user, WorkLedger};

/// The work ledgers of the people of this core, found under its data folder.
pub struct RealWork {
    data: PathBuf,
}

impl RealWork {
    pub fn new(data: &Path) -> RealWork {
        RealWork { data: data.to_path_buf() }
    }
}

fn state_word(s: ItemState) -> &'static str {
    s.word()
}

/// The digest as the screen reads it: the model's counts in a fixed order, reasons in words.
pub fn digest_view(w: &WorkLedger, workspace: &str) -> WorkDigestView {
    let d = w.digest(if workspace.is_empty() { None } else { Some(workspace) });
    WorkDigestView {
        cursor: d.cursor,
        counts: d.counts.into_iter().collect(),
        waiting: d.needs_approval.iter().map(|i| i.to_string()).collect(),
        blocked: d.blocked.iter().map(|(i, r)| (i.to_string(), WorkLedger::words_of(r))).collect(),
        cost_cents: d.cost_cents,
        over_budget: d.over_budget,
        quiet: d.quiet,
        killed: d.killed,
        kept: w.kept(),
    }
}

/// One row of the ledger as the list reads it: what an item waits for in words (the card's line, why it queues, why it ended).
pub fn item_view(r: &crate::work_ledger::ItemRow) -> WorkItemView {
    use iyakki_work_model::ItemState as S;
    let waits_for = match r.state {
        S::NeedsApproval => r.card.as_ref().map(|c| c.1.clone()).unwrap_or_else(|| "waiting for your answer".into()),
        S::Queued if !r.why_waits.is_empty() => r.why_waits.clone(),
        S::Blocked | S::Failed | S::Expired | S::Poisoned | S::Cancelled => WorkLedger::words_of(&r.reason),
        _ => String::new(),
    };
    WorkItemView { id: r.id.clone(), workspace: r.workspace.clone(), title: r.title.clone(), state: state_word(r.state).to_string(), waits_for, pct: r.pct, last_text: r.last_text.clone(), paused: r.paused }
}

pub fn status_view(w: &WorkLedger, work: &str) -> Result<WorkStatusView, String> {
    let s = w.status(work).map_err(|e| e.words)?;
    Ok(WorkStatusView {
        id: s.id.to_string(),
        state: state_word(s.state).to_string(),
        // a queued item says why it waits in the executor's own words (the computer's cap, memory, a hold after sign-out: F-IDE-94)
        reason: {
            let r = WorkLedger::words_of(&s.reason);
            if r.is_empty() && s.state == ItemState::Queued { w.waiting_why(work) } else { r }
        },
        host: s.host.map(|h| h.to_string()).unwrap_or_default(),
        attempts: s.attempts,
        pct: s.pct,
        last_text: s.last_text,
        cost_cents: s.cost_cents,
        tokens: s.tokens,
        card: s.card.map(|c| (c.id, c.summary)),
        paused: s.paused,
        paused_why: w.paused_why(work),
    })
}

pub fn watch_view(w: &WorkLedger, cursor: u64, max: usize) -> WorkWatchView {
    let x = w.watch(cursor, max);
    WorkWatchView {
        events: x
            .events
            .into_iter()
            .map(|e| match e.what {
                EventKind::State { state, .. } => WorkEventView { cursor: e.cursor, work: e.work.to_string(), kind: "state".into(), what: state_word(state).to_string() },
                EventKind::Progress { pct, .. } => WorkEventView { cursor: e.cursor, work: e.work.to_string(), kind: "progress".into(), what: format!("{pct}%") },
            })
            .collect(),
        next: x.next,
        compacted: x.compacted,
    }
}

impl RealWork {
    /// F-IDE-94: the core's own managers tell the ledger where every task of this person stands (after a restart they are opened again first), so
    /// a read is right with no screen open.
    fn fresh(&self, user: &str) {
        let hub = crate::work_hub::for_data(&self.data);
        hub.restore(user);
        hub.sync(user);
    }
}

impl RealWork {
    /// One change of an item through its workspace's manager: names checked, the question first, the yes, then the manager.
    fn change(&self, user: &str, work: &str, confirmed: bool, question: String, f: impl Fn(&crate::work_hub::Hub, &str, &str) -> Result<(), String>, done: String) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 {
            return Err("name the work item (at most 64 characters)".into());
        }
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        if !confirmed {
            return Ok(WorkReply { done: false, text: question });
        }
        f(&hub, user, work)?;
        Ok(WorkReply { done: true, text: done })
    }
}

impl WorkApi for RealWork {
    fn digest(&self, user: &str, workspace: &str) -> Result<WorkDigestView, String> {
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        Ok(digest_view(&w, workspace))
    }
    fn status(&self, user: &str, work: &str) -> Result<WorkStatusView, String> {
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        status_view(&w, work)
    }
    fn watch(&self, user: &str, cursor: u64, max: usize) -> Result<WorkWatchView, String> {
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        Ok(watch_view(&w, cursor, max))
    }
    fn workspaces(&self, user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        Ok(crate::work_hub::for_data(&self.data)
            .workspaces(user)
            .into_iter()
            .map(|i| WorkspaceRunView { keep: w.keep(&i.session), session: i.session, folder: i.folder.display().to_string(), running: i.running as u32, waiting: i.waiting as u32, queued: i.queued as u32, open: i.attached > 0, held: i.held })
            .collect())
    }
    fn subtasks(&self, user: &str, work: &str) -> Result<WorkSubtasksView, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 {
            return Err("name the work item (at most 64 characters)".into());
        }
        self.fresh(user);
        let (agent, model, rows, current) = crate::work_hub::for_data(&self.data).subtasks(user, work)?;
        let owner = if agent.is_empty() { "builtin".to_string() } else { agent.clone() };
        let subtasks = rows
            .into_iter()
            .take(iyakki_agent_api::MAX_SUBTASKS)
            .map(|(id, title, state, waits_for)| {
                let state = if current.as_deref() == Some(id.as_str()) && state == "open" { "working".to_string() } else { state };
                WorkSubtaskView { id, title, state, waits_for, owner: owner.clone() }
            })
            .collect();
        Ok(WorkSubtasksView { work: work.to_string(), agent, model, subtasks })
    }
    fn tell_subtask(&self, user: &str, work: &str, subtask: &str, text: &str, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 || subtask.trim().is_empty() || subtask.len() > iyakki_agent_api::MAX_SUBTASK_ID {
            return Err("name the work item (at most 64 characters) and the subtask".into());
        }
        let t = text.trim();
        if t.is_empty() {
            return Err("write the message first".into());
        }
        if t.chars().count() > iyakki_agent_api::MAX_TELL {
            return Err(format!("a message is at most {} characters", iyakki_agent_api::MAX_TELL));
        }
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        // the subtask must be one the run has, also for the question
        hub.subtasks(user, work).and_then(|(_, _, rows, _)| if rows.iter().any(|r| r.0 == subtask) { Ok(()) } else { Err(format!("no subtask {subtask} in {work} (subtask_status lists them)")) })?;
        if !confirmed {
            return Ok(WorkReply { done: false, text: iyakki_agent_api::tell_subtask_question(work, subtask) });
        }
        hub.tell_subtask(user, work, subtask, t)?;
        Ok(WorkReply { done: true, text: format!("Sent to the agent that works {work}, about {subtask}.") })
    }
    fn hand_on_model(&self, user: &str, work: &str, model: &str, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 {
            return Err("name the work item (at most 64 characters)".into());
        }
        let model = model.trim();
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        hub.hand_on_model(user, work, model, confirmed)?;
        if !confirmed {
            return Ok(WorkReply { done: false, text: hand_on_model_question(work, model) });
        }
        Ok(WorkReply { done: true, text: format!("{work} starts again with {model}: its goal and its changes went with it, its conversation did not. It keeps its work item.") })
    }
    fn start_templates(&self, user: &str) -> Result<Vec<WorkTemplateView>, String> {
        let path = crate::work_ledger::person_dir(&self.data, user)?.join("start_templates.json");
        match std::fs::read_to_string(&path) {
            Ok(t) => Ok(serde_json::from_str::<Vec<WorkTemplateView>>(&t).unwrap_or_default().into_iter().filter(WorkTemplateView::fit).take(iyakki_agent_api::MAX_TEMPLATES).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(format!("could not read the saved starts: {e}")),
        }
    }
    fn set_start_templates(&self, user: &str, templates: &[WorkTemplateView]) -> Result<(), String> {
        let dir = crate::work_ledger::person_dir(&self.data, user)?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not make the work folder: {e}"))?;
        let keep: Vec<&WorkTemplateView> = templates.iter().filter(|t| t.fit()).take(iyakki_agent_api::MAX_TEMPLATES).collect();
        let path = dir.join("start_templates.json");
        let tmp = path.with_extension("tmp");
        let text = serde_json::to_string(&keep).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("could not keep the saved starts: {e}"))
    }
    fn search_talk(&self, user: &str, query: &str, max: u32) -> Result<Vec<WorkTalkHitView>, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        let q = query.trim().to_lowercase();
        if q.is_empty() || q.len() > iyakki_agent_api::MAX_TALK_QUERY {
            return Err(format!("say what to look for (at most {} characters)", iyakki_agent_api::MAX_TALK_QUERY));
        }
        let words: Vec<String> = q.split_whitespace().take(6).map(str::to_string).collect();
        self.fresh(user);
        let hits = crate::work_hub::for_data(&self.data).search_talk(user, &words, (max as usize).clamp(1, iyakki_agent_api::MAX_TALK_HITS));
        Ok(hits.into_iter().map(|(work, workspace, snippet)| WorkTalkHitView { work, workspace, snippet }).collect())
    }
    fn ide_workspaces(&self, user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        let mut out = self.workspaces(user)?;
        let w = for_user(&self.data, user)?;
        for ws in iyakki_shared::workspace::Registry::load(&self.data, user).items {
            if out.iter().any(|o| o.folder == ws.root) {
                continue;
            }
            let session = crate::work_mirror::session_name(Path::new(&ws.root));
            if out.iter().any(|o| o.session == session) {
                continue;
            }
            out.push(WorkspaceRunView { keep: w.keep(&session), session, folder: ws.root, running: 0, waiting: 0, queued: 0, open: false, held: String::new() });
        }
        Ok(out)
    }
    fn items(&self, user: &str, workspace: &str, max: u32) -> Result<Vec<WorkItemView>, String> {
        if workspace.len() > 128 {
            return Err("a session name is at most 128 characters".into());
        }
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        Ok(w.items(if workspace.trim().is_empty() { None } else { Some(workspace.trim()) }, max as usize).into_iter().map(|r| item_view(&r)).collect())
    }
    /// F-IDE-130: the person's runs as the agent inbox lists them: a row of the ledger joined with what its task knows.
    fn agents(&self, user: &str, max: u32) -> Result<WorkAgentsView, String> {
        let w = for_user(&self.data, user)?;
        self.fresh(user);
        let hub = crate::work_hub::for_data(&self.data);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let folders: std::collections::BTreeMap<String, String> = hub.workspaces(user).into_iter().map(|i| (i.session, i.folder.display().to_string())).collect();
        let mut agents = Vec::new();
        for r in w.items(None, max.clamp(1, 200) as usize) {
            let v = item_view(&r);
            let (cost_cents, tokens) = w.status(&r.id).map(|s| (s.cost_cents, s.tokens)).unwrap_or((0, 0));
            let kind = if crate::work_jobs::job_of(&r.id).is_some() {
                "job"
            } else if crate::work_chat::run_of(&r.id).is_some() {
                "chat"
            } else if crate::bgruns::run_of(&r.id).is_some() {
                "background"
            } else {
                "task"
            };
            let mut a = WorkAgentView { folder: folders.get(&v.workspace).cloned().unwrap_or_default(), id: v.id, workspace: v.workspace, title: v.title, kind: kind.into(), state: v.state, waits_for: v.waits_for, card: r.card.clone(), pct: v.pct, cost_cents, tokens, paused: v.paused, last_text: v.last_text, ..Default::default() };
            if let Some((t, root)) = hub.task_behind(user, &r.id) {
                a.folder = root.display().to_string();
                a.steps_done = t.progress_done.min(u32::MAX as usize) as u32;
                a.steps_total = t.progress_total.min(u32::MAX as usize) as u32;
                a.started = if t.started > 0 { t.started } else { t.created };
                // a run that goes again after it once ended has no end yet
                a.ended = if r.state.is_final() { t.ended } else { 0 };
                a.agent = t.agent;
                a.model = t.model;
            }
            let sig = format!("{}|{}|{}|{}|{}", a.state, a.pct, a.steps_done, a.last_text, a.card.as_ref().map(|c| c.0.as_str()).unwrap_or(""));
            a.last_activity = hub.last_activity(user, &a.id, &sig, a.started.max(a.ended), now);
            agents.push(a);
        }
        Ok(WorkAgentsView { now, agents })
    }
    /// F-IDE-132: the chat's "switch to that workspace": kept for the AI IDE to take.
    fn ask_open(&self, user: &str, workspace: &str, confirmed: bool) -> Result<WorkReply, String> {
        // F-IDE-143: a workspace of the person's AI IDE list that has no work in the core is a workspace too
        if iyakki_sec::policy::valid_username(user) && !workspace.trim().is_empty() && workspace.len() <= 128 {
            let ws = workspace.trim();
            let hub = crate::work_hub::for_data(&self.data);
            if !hub.workspaces(user).iter().any(|w| w.session == ws) {
                if let Some(v) = self.ide_workspaces(user)?.into_iter().find(|v| v.session == ws) {
                    if !confirmed {
                        return Ok(WorkReply { done: false, text: iyakki_agent_api::open_question(ws) });
                    }
                    hub.ask_open_root(user, std::path::PathBuf::from(v.folder), ws);
                    return Ok(WorkReply { done: true, text: format!("The AI IDE shows {ws} when it is open (it takes the request within a few seconds).") });
                }
            }
        }
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        let ws = workspace.trim();
        if ws.is_empty() || ws.len() > 128 {
            return Err("name the workspace (work_workspaces lists them)".into());
        }
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        // a workspace that is not this person's is refused before anything is asked
        if !hub.workspaces(user).iter().any(|w| w.session == ws) {
            return Err(format!("no workspace named {ws} has work in the core"));
        }
        if !confirmed {
            return Ok(WorkReply { done: false, text: iyakki_agent_api::open_question(ws) });
        }
        hub.ask_open(user, ws)?;
        Ok(WorkReply { done: true, text: format!("The AI IDE shows {ws} when it is open (it takes the request within a few seconds).") })
    }
    fn take_open(&self, user: &str) -> Result<Option<String>, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        Ok(crate::work_hub::for_data(&self.data).take_open(user).map(|p| p.display().to_string()))
    }
    /// F-IDE-138: the person's pins, snoozes and recent workspaces: one small file in their own work folder (an encrypted home keeps it encrypted).
    fn inbox_prefs(&self, user: &str) -> Result<InboxPrefsView, String> {
        let path = crate::work_ledger::person_dir(&self.data, user)?.join("inbox_prefs.json");
        match std::fs::read_to_string(&path) {
            Ok(t) => Ok(serde_json::from_str::<InboxPrefsView>(&t).map(InboxPrefsView::bounded).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(InboxPrefsView::default()),
            Err(e) => Err(format!("could not read the inbox settings: {e}")),
        }
    }
    fn set_inbox_prefs(&self, user: &str, prefs: &InboxPrefsView) -> Result<(), String> {
        let dir = crate::work_ledger::person_dir(&self.data, user)?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not make the work folder: {e}"))?;
        let path = dir.join("inbox_prefs.json");
        let tmp = path.with_extension("tmp");
        let text = serde_json::to_string(&prefs.clone().bounded()).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("could not keep the inbox settings: {e}"))
    }
    /// F-IDE-131: the conversation of one run of this person.
    fn talk(&self, user: &str, work: &str, max: u32) -> Result<Vec<WorkTalkView>, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 {
            return Err("name the work item (at most 64 characters)".into());
        }
        self.fresh(user);
        Ok(crate::work_hub::for_data(&self.data).talk(user, work, max.clamp(1, 400) as usize)?.into_iter().map(|(who, text)| WorkTalkView { who, text }).collect())
    }
    fn resume(&self, user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        self.change(user, work, confirmed, resume_question(work), |h, u, w| h.resume(u, w), format!("{work} goes on from where it stopped."))
    }
    /// A message to a run. The words go to the run only: not into the question, the reply or an audit line.
    fn tell(&self, user: &str, work: &str, text: &str, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 {
            return Err("name the work item (at most 64 characters)".into());
        }
        let t = text.trim();
        if t.is_empty() {
            return Err("write the message first".into());
        }
        if t.chars().count() > iyakki_agent_api::MAX_TELL {
            return Err(format!("a message is at most {} characters", iyakki_agent_api::MAX_TELL));
        }
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        if !confirmed {
            return Ok(WorkReply { done: false, text: tell_question(work) });
        }
        if let Some(id) = crate::bgruns::run_of(work) {
            // F-IDE-163: a message to a BLOCKED background run is the person's answer to its block (the existing tell path, the person's own press);
            // a run that is not blocked takes no message (the refusal says so)
            crate::bgruns::BgRuns::open(&self.data).unblock(user, id, t)?;
            return Ok(WorkReply { done: true, text: format!("Answered: {work} goes on from where it was blocked.") });
        }
        if crate::work_chat::run_of(work).is_some() {
            crate::work_chat::tell(&self.data, user, work, t)?;
        } else {
            hub.tell(user, work, t)?;
        }
        Ok(WorkReply { done: true, text: format!("Sent to {work}.") })
    }
    /// The person's answer to the card a run waits on. `confirmed` is the person's own press; without it only the question comes back.
    fn answer_card(&self, user: &str, work: &str, card: &str, allow: bool, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if work.trim().is_empty() || work.len() > 64 || card.trim().is_empty() || card.len() > 128 {
            return Err("name the work item (at most 64 characters) and its card (at most 128)".into());
        }
        if let Some(id) = crate::bgruns::run_of(work) {
            // D-BGAGENTS-1: a background run's card (or its review) is the person's own press; nothing else answers it
            self.fresh(user);
            let bg = crate::bgruns::BgRuns::open(&self.data);
            let Some(v) = bg.get(user, id).ok() else { return Err("that approval is not waiting in this run".into()) };
            let Some(c) = v.card.clone().filter(|c| c.id == card) else { return Err("that approval is not waiting in this run".into()) };
            if !confirmed {
                return Ok(WorkReply { done: false, text: answer_question(work, &c.summary, allow) });
            }
            bg.answer(user, id, card, allow)?;
            if v.state == "blocked" {
                return Ok(WorkReply { done: true, text: if allow { format!("Released: {work} goes on from where it was blocked.") } else { format!("Refused: {work} was told no and works without it.") } });
            }
            return Ok(WorkReply { done: true, text: if allow { format!("Allowed: {work} goes on.") } else { format!("Denied: {work} was told no and goes on without it.") } });
        }
        if crate::work_chat::run_of(work).is_some() {
            // F-IDE-142: a workspace chat run lives in the AI IDE's window: the answer is kept for the run, which takes it between its steps
            self.fresh(user);
            let Some((cid, line)) = crate::work_chat::waiting_card(&self.data, user, work).filter(|c| c.0 == card) else { return Err("that approval is not waiting in this run".into()) };
            if !confirmed {
                return Ok(WorkReply { done: false, text: answer_question(work, &line, allow) });
            }
            crate::work_chat::answer(&self.data, user, work, &cid, allow)?;
            return Ok(WorkReply { done: true, text: if allow { format!("Allowed: {work} goes on.") } else { format!("Denied: {work} was told no and goes on without it.") } });
        }
        crate::work_hub::inbox::refuse_other_kinds(work)?;
        let w = for_user(&self.data, user)?;
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        // the card must be the one that waits NOW in this person's own item: a stale or made-up id answers nothing
        let waiting = w.status(work).map_err(|e| e.words)?.card.filter(|c| c.id == card);
        let Some(c) = waiting else { return Err("that approval is not waiting in this task".into()) };
        if hub.task_behind(user, work).is_none() {
            return Err(format!("no task behind {work} in your workspaces"));
        }
        if !confirmed {
            return Ok(WorkReply { done: false, text: answer_question(work, &c.summary, allow) });
        }
        hub.answer(user, work, card, allow)?;
        Ok(WorkReply { done: true, text: if allow { format!("Allowed: {work} goes on.") } else { format!("Denied: {work} was told no and goes on without it.") } })
    }
    fn chat_run_report(&self, user: &str, run: &iyakki_agent_api::ChatRunView) -> Result<(), String> {
        crate::work_chat::report(&self.data, user, run)
    }
    fn chat_run_control(&self, user: &str, run: &str) -> Result<String, String> {
        crate::work_chat::control(&self.data, user, run)
    }
    fn chat_run_inbox(&self, user: &str, run: &str) -> Result<iyakki_agent_api::ChatRunInbox, String> {
        crate::work_chat::take_inbox(&self.data, user, run)
    }
    fn assign(&self, user: &str, workspace: &str, title: &str, goal: &str, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if workspace.trim().is_empty() || workspace.len() > 128 || (title.trim().is_empty() && goal.trim().is_empty()) || title.len() > 200 || goal.len() > 8000 {
            return Err("name the workspace and give the task a title or a goal (a title up to 200 characters, a goal up to 8000)".into());
        }
        let hub = crate::work_hub::for_data(&self.data);
        self.fresh(user);
        if !confirmed {
            return Ok(WorkReply { done: false, text: assign_question(workspace, if title.trim().is_empty() { goal } else { title }) });
        }
        let n = iyakki_shared::tasks::NewTask { title: title.trim().to_string(), goal: goal.trim().to_string(), ..Default::default() };
        let work = hub.assign(user, workspace, n)?;
        Ok(WorkReply { done: true, text: format!("Started {work}. It runs in the background; work_status {work} says how it goes.") })
    }
    fn cancel(&self, user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        self.change(user, work, confirmed, cancel_question(work), |h, u, w| h.cancel(u, w), format!("Stopped {work}. It kept what it did."))
    }
    fn pause(&self, user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        self.change(user, work, confirmed, pause_question(work), |h, u, w| h.pause(u, w), format!("Paused {work}."))
    }
    fn forget(&self, user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        self.change(user, work, confirmed, forget_question(work), |h, u, w| h.forget(u, w), format!("Dropped {work}."))
    }
    fn limits(&self, user: &str) -> Result<WorkLimitsView, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        let hub = crate::work_hub::for_data(&self.data);
        Ok(WorkLimitsView { computer: hub.cap() as u32, computer_max: crate::work_hub::COMPUTER_CAP_MAX as u32, running: hub.running() as u32, workspace_default: crate::tasks::DEFAULT_CONCURRENCY as u32, workspace_max: crate::tasks::HARD_CAP as u32 })
    }
    fn set_limits(&self, user: &str, computer: u32, confirmed: bool) -> Result<WorkReply, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        if computer == 0 || computer as usize > crate::work_hub::COMPUTER_CAP_MAX {
            return Err(format!("choose 1 to {} agents at once", crate::work_hub::COMPUTER_CAP_MAX));
        }
        if !confirmed {
            return Ok(WorkReply { done: false, text: limits_question(computer) });
        }
        let n = crate::work_hub::for_data(&self.data).set_cap(computer as usize)?;
        Ok(WorkReply { done: true, text: format!("At most {n} agents run at once on this computer now. Tasks beyond that wait in their queue and say so.") })
    }
    fn keep(&self, user: &str, workspace: &str) -> Result<bool, String> {
        Ok(for_user(&self.data, user)?.keep(workspace))
    }
    fn set_keep(&self, user: &str, workspace: &str, on: bool, confirmed: bool) -> Result<WorkReply, String> {
        if workspace.trim().is_empty() || workspace.len() > 128 {
            return Err("name the session (the workspace) to keep".into());
        }
        let w = for_user(&self.data, user)?;
        if !confirmed {
            return Ok(WorkReply { done: false, text: keep_question(workspace, on) });
        }
        w.set_keep(workspace, on)?;
        Ok(WorkReply { done: true, text: if on { format!("{workspace} keeps working after you sign out (work that needs no secret and no approval).") } else { format!("{workspace} stops when you sign out.") } })
    }
    fn durable_cards(&self, user: &str) -> Result<bool, String> {
        Ok(for_user(&self.data, user)?.durable_cards())
    }
    fn set_durable_cards(&self, user: &str, on: bool, confirmed: bool) -> Result<WorkReply, String> {
        let w = for_user(&self.data, user)?;
        if !confirmed {
            return Ok(WorkReply { done: false, text: cards_question(on) });
        }
        w.set_durable_cards(on)?;
        Ok(WorkReply { done: true, text: if on { "Approval cards of background work are kept on disk and shown again after a restart.".into() } else { "Approval cards of background work live in memory only again.".into() } })
    }
}

#[cfg(test)]
#[path = "work_facet_tests.rs"]
mod tests;
