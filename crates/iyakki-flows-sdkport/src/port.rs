//! FLOWS on the UI SDK, the shell's side (slice 1: the flow list, the run list and one run's page): the FLOWS app's `FlowsPort` over the account's
//! flows jobs (`FlowsJobs`, the same environment the native tile `iyakki-tile-flows` reads through `JobsPort`). The app is the crate `iyakki-app-flows`;
//! the tile that carries it is `sdk_apps::FlowsSdkTile`, the person's choice like RUNS and RADIO (`display_sdk_apps_set` with app `flows`). The native
//! FLOWS screen (editor, graph, board, defaults, hooks, assistant) stays and stays the default until the next slices.
//!
//! The port turns the engine's `Run` into the plain text the app shows (times as `3m ago`, attempts as `2/4`, pretty JSON for a step's input and
//! output) the way the native tile did, so the app holds no clock and no engine model. A change writes the audit line `flows.tile.<what>`.

use std::sync::Arc;

use iyakki_agent_api::FlowsJobs;
use iyakki_flow::kinds::KindStatus;
use iyakki_flow::model::{Edge, Flow, Node, NodeState, Pos, Run, RunStatus as EngineStatus};
use iyakki_flow::Registry;
use serde_json::{json, Value};
use iyakki_flow::StartRequest;
use iyakki_flows_model::port::{FlowsDraftsPort, FlowsHooksPort, FlowsMetaPort, FlowsRunsPort};
use crate::text::{ago_text, dur_text};
use iyakki_ui_sdk::flows::{EditEdge, EditStep, FlowDraft, FlowRow, FlowsError, FlowsPort, HookRow, KindRow, Prop, PropKind, RunPage, RunRow, RunStatus, StepDetail, StepRow, StepState, TemplateRow, VersionRow, MAX_EXPORT, MAX_HOOKS, MAX_KINDS, MAX_LINES, MAX_TEMPLATES, MAX_VALUE, MAX_VERSIONS};

use crate::jobs::JobsPort;

fn err(s: String) -> FlowsError {
    FlowsError(s.chars().take(300).collect())
}

fn status_of(s: EngineStatus) -> RunStatus {
    match s {
        EngineStatus::Scheduled => RunStatus::Scheduled,
        EngineStatus::Queued => RunStatus::Queued,
        EngineStatus::Running => RunStatus::Running,
        EngineStatus::Blocked => RunStatus::Blocked,
        EngineStatus::Retrying => RunStatus::Retrying,
        EngineStatus::Healing => RunStatus::Healing,
        EngineStatus::Failed => RunStatus::Failed,
        EngineStatus::Succeeded => RunStatus::Succeeded,
        EngineStatus::Cancelled => RunStatus::Cancelled,
    }
}

fn step_state_of(s: NodeState) -> StepState {
    match s {
        NodeState::Pending => StepState::Pending,
        NodeState::Running => StepState::Running,
        NodeState::Retrying => StepState::Retrying,
        NodeState::Waiting => StepState::Waiting,
        NodeState::Succeeded => StepState::Done,
        NodeState::Failed => StepState::Failed,
        NodeState::Skipped => StepState::Skipped,
        NodeState::Interrupted => StepState::Interrupted,
        NodeState::Cancelled => StepState::Cancelled,
    }
}

/// A JSON value as the lines the native tile showed (`(nothing)` for null, pretty text otherwise, at most 400 lines).
fn pretty(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::Null => vec!["(nothing)".into()],
        other => serde_json::to_string_pretty(other).unwrap_or_default().lines().take(MAX_LINES).map(str::to_string).collect(),
    }
}

fn now_ms() -> i64 {
    iyakki_clock::now_unix() * 1000
}

/// The four views of one step of a run, or of the whole run (`step` None): what the native tile's tabs showed.
pub fn detail_of(run: &Run, step: Option<&str>) -> Option<StepDetail> {
    let mut d = StepDetail::default();
    match step {
        Some(n) => {
            let nr = run.nodes.get(n)?;
            if !nr.error.is_empty() {
                d.output.push(format!("error: {}", nr.error));
            }
            if !nr.note.is_empty() {
                d.output.push(format!("note: {}", nr.note));
            }
            d.output.extend(pretty(&nr.output));
            d.input = pretty(&nr.input);
            d.log = if nr.log.is_empty() { vec!["(no log lines for this step)".to_string()] } else { nr.log.clone() };
            if nr.attempts.is_empty() {
                d.attempts.push("(no attempts yet)".into());
            }
            for a in &nr.attempts {
                d.attempts.push(format!(
                    "attempt {} of {} · limit {} ms{} · took {}",
                    a.n,
                    nr.max_attempts.max(a.n),
                    a.timeout_ms,
                    if a.delay_before_ms > 0 { format!(" · waited {} ms before", a.delay_before_ms) } else { String::new() },
                    dur_text(a.ended_ms - a.started_ms)
                ));
                if !a.ok {
                    d.attempts.push(format!("   failed ({}): {}", a.class, a.error));
                }
                d.attempts.extend(a.logs.iter().take(12).map(|l| format!("   | {l}")));
            }
        }
        None => {
            if !run.error.is_empty() {
                d.output.push(format!("error: {}", run.error));
            }
            d.output.extend(pretty(&run.outputs));
            d.input = pretty(&run.inputs);
            let lines: Vec<String> = run.log.iter().map(|l| format!("{}{}", if l.node.is_empty() { String::new() } else { format!("[{}] ", l.node) }, l.text)).collect();
            d.log = if lines.is_empty() { vec!["(no log lines)".into()] } else { lines };
            for p in &run.patches {
                d.attempts.push(format!("{} fixed {}{}: {}", p.by, p.node, if p.simple { " (simple)" } else { "" }, p.summary));
            }
            if run.patches.is_empty() {
                d.attempts.push("No fixes were applied in this run.".into());
            }
        }
    }
    for v in [&mut d.output, &mut d.input, &mut d.log, &mut d.attempts] {
        v.truncate(MAX_LINES);
    }
    Some(d)
}

/// One run as the page of the app.
pub fn page_of(run: &Run, now: i64) -> RunPage {
    let sum = run.summary();
    let steps = run
        .flow
        .nodes
        .iter()
        .map(|n| {
            let nr = run.nodes.get(&n.id);
            let attempts = nr.filter(|x| x.max_attempts > 1).map(|x| format!("{}/{}", x.attempts.len(), x.max_attempts)).unwrap_or_default();
            let (began, took) = match nr {
                Some(x) if x.started_ms > 0 && run.started_ms > 0 => ((x.started_ms - run.started_ms).max(0) as u64, if x.ended_ms > x.started_ms { (x.ended_ms - x.started_ms) as u64 } else { 0 }),
                _ => (0, 0),
            };
            StepRow { id: n.id.clone(), title: n.title().to_string(), state: nr.map(|x| step_state_of(x.state)).unwrap_or(StepState::Pending), attempts, x: n.pos.x, y: n.pos.y, began_ms: began, took_ms: took }
        })
        .collect();
    let edges = run.flow.edges.iter().map(|e| EditEdge { from: e.from.clone(), to: e.to.clone(), port: e.port.clone(), when: e.when.clone() }).collect();
    let started = if run.started_ms == 0 { "not yet".to_string() } else { ago_text(now - run.started_ms) };
    let word = if run.ended_ms > 0 {
        "took"
    } else if run.status == EngineStatus::Blocked {
        "waiting for you"
    } else {
        "running"
    };
    RunPage {
        id: run.id.clone(),
        flow_id: run.flow_id.clone(),
        flow_name: run.flow.name.clone(),
        version: run.version(),
        status: status_of(run.status),
        trigger: run.trigger.kind.clone(),
        timing: format!("started {started} · {word} {}", dur_text(run.duration_ms(now))),
        blocked: run.blocked.clone(),
        error: run.error.clone(),
        progress: format!("{} of {} steps done", sum.nodes_done, sum.nodes_total),
        steps,
        edges,
    }
}


// ------------------------------------------------------------------------------------------------ the editor (F-SDK-1540)

/// Settings whose names say they hold a credential are neither shown nor changed here (they stay in the flow as they are).
fn hidden_setting(key: &str) -> bool {
    let k = key.to_lowercase();
    ["password", "passwd", "token", "secret", "credential", "authorization", "api_key", "apikey"].iter().any(|w| k.contains(w))
}

/// The steps follow each other in one line: every edge goes from a step to the next one by the plain `out` port.
fn is_chain(flow: &Flow) -> bool {
    if flow.nodes.len() < 2 {
        return flow.edges.is_empty();
    }
    let want: Vec<(&str, &str)> = flow.nodes.windows(2).map(|w| (w[0].id.as_str(), w[1].id.as_str())).collect();
    flow.edges.len() == want.len() && flow.edges.iter().all(|e| e.port == "out" && want.contains(&(e.from.as_str(), e.to.as_str())))
}

/// A flow's draft as the steps of the editor: the top-level text, number and switch settings of each node (nested settings and credentials are kept
/// out of the list; saving leaves them as they are).
pub fn draft_of(flow: &Flow, version: u32) -> FlowDraft {
    let steps = flow
        .nodes
        .iter()
        .map(|n| {
            let mut props = Vec::new();
            if let Some(o) = n.config.as_object() {
                for (k, v) in o {
                    if hidden_setting(k) {
                        continue;
                    }
                    let (value, kind) = match v {
                        Value::String(t) => (t.chars().take(MAX_VALUE).collect::<String>(), PropKind::Text),
                        Value::Number(x) => (x.to_string(), PropKind::Number),
                        Value::Bool(b) => (b.to_string(), PropKind::Bool),
                        _ => continue,
                    };
                    props.push(Prop { key: k.clone(), value, kind });
                }
            }
            EditStep { id: n.id.clone(), kind: n.kind.clone(), name: n.name.clone(), props, x: n.pos.x, y: n.pos.y }
        })
        .collect();
    let edges = flow.edges.iter().map(|e| EditEdge { from: e.from.clone(), to: e.to.clone(), port: e.port.clone(), when: e.when.clone() }).collect();
    FlowDraft { id: flow.id.clone(), name: flow.name.clone(), steps, branching: !is_chain(flow), version, edges, graph_edited: false }
}

fn setting_value(old: Option<&Value>, p: &Prop) -> Result<Value, String> {
    Ok(match p.kind {
        PropKind::Text => Value::String(p.value.clone()),
        PropKind::Bool => match p.value.as_str() {
            "true" => json!(true),
            "false" => json!(false),
            _ => return Err(format!("{} must be on or off.", p.key)),
        },
        PropKind::Number => {
            let t = p.value.trim();
            let was_float = old.is_some_and(Value::is_f64);
            match t.parse::<i64>() {
                Ok(i) if !was_float => json!(i),
                _ => {
                    let f: f64 = t.parse().map_err(|_| format!("{} must be a number.", p.key))?;
                    if !f.is_finite() {
                        return Err(format!("{} must be a number.", p.key));
                    }
                    json!(f)
                }
            }
        }
    })
}

/// Write the editor's steps into a flow: settings and names of the steps that were there, new nodes with the kind's default settings, deleted nodes
/// and their edges gone. A straight flow gets its edges made again in the new order; a flow that branches keeps its edges and a new step is joined
/// to the step before it.
pub fn apply_draft(flow: &mut Flow, d: &FlowDraft, reg: &Registry) -> Result<(), String> {
    let chain = is_chain(flow);
    let (x, mut y) = flow.nodes.last().map(|n| (n.pos.x, n.pos.y)).unwrap_or((0.0, 0.0));
    let mut nodes: Vec<Node> = Vec::new();
    for s in &d.steps {
        if s.id.trim().is_empty() || nodes.iter().any(|n| n.id == s.id) {
            return Err("Two steps have the same id.".into());
        }
        let mut node = match flow.nodes.iter().find(|n| n.id == s.id) {
            Some(n) => n.clone(),
            None => {
                let k = reg.get(&s.kind).ok_or_else(|| format!("There is no kind of step called {}.", s.kind))?;
                if matches!(k.status(), KindStatus::Planned(_)) {
                    return Err(format!("The step kind {} is not built yet.", s.kind));
                }
                let mut cfg = serde_json::Map::new();
                for f in k.schema() {
                    if let Some(v) = f.default {
                        cfg.insert(f.key.to_string(), v);
                    }
                }
                y += 140.0;
                let placed = s.x != 0.0 || s.y != 0.0;
                Node::new(&s.id, &s.kind, Value::Object(cfg)).at(if placed { s.x } else { x }, if placed { s.y } else { y })
            }
        };
        node.name = s.name.clone();
        if flow.nodes.iter().any(|o| o.id == s.id) {
            node.pos = Pos { x: s.x, y: s.y };
        }
        if !node.config.is_object() {
            node.config = json!({});
        }
        for p in &s.props {
            let old = node.config.get(&p.key).cloned();
            let v = setting_value(old.as_ref(), p)?;
            if let Some(o) = node.config.as_object_mut() {
                o.insert(p.key.clone(), v);
            }
        }
        nodes.push(node);
    }
    let ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();
    let mut edges: Vec<Edge> = Vec::new();
    if d.graph_edited {
        // the person's own arrows: kept as they are, each between two steps that are there, none to itself, none twice
        for e in &d.edges {
            if !ids.contains(&e.from) || !ids.contains(&e.to) {
                return Err(format!("An arrow goes from {} to {}, and one of them is not a step.", e.from, e.to));
            }
            if e.from == e.to {
                return Err("A step cannot point to itself.".into());
            }
            if edges.iter().any(|o| o.from == e.from && o.to == e.to && o.port == e.port) {
                return Err(format!("There are two arrows from {} to {}.", e.from, e.to));
            }
            edges.push(Edge { from: e.from.clone(), port: if e.port.is_empty() { "out".into() } else { e.port.clone() }, to: e.to.clone(), when: e.when.clone() });
        }
    } else if chain {
        for w in nodes.windows(2) {
            let when = flow.edges.iter().find(|e| e.from == w[0].id && e.to == w[1].id).map(|e| e.when.clone()).unwrap_or_default();
            edges.push(Edge { from: w[0].id.clone(), port: "out".into(), to: w[1].id.clone(), when });
        }
    } else {
        edges.extend(flow.edges.iter().filter(|e| ids.contains(&e.from) && ids.contains(&e.to)).cloned());
        for (i, n) in nodes.iter().enumerate().skip(1) {
            if !flow.nodes.iter().any(|o| o.id == n.id) && !edges.iter().any(|e| e.to == n.id) {
                edges.push(Edge { from: nodes[i - 1].id.clone(), port: "out".into(), to: n.id.clone(), when: String::new() });
            }
        }
    }
    flow.nodes = nodes;
    flow.edges = edges;
    Ok(())
}

/// The kinds a person may add (the ones that are built), in the palette's order.
pub fn kind_rows(reg: &Registry) -> Vec<KindRow> {
    reg.all().into_iter().filter(|k| matches!(k.status(), KindStatus::Ready)).take(MAX_KINDS).map(|k| KindRow { id: k.id().to_string(), label: k.label().to_string(), blurb: k.blurb().to_string() }).collect()
}

/// What an agent changed in a draft since it was last published, one sentence each (the nodes' own record of their last agent change).
pub fn agent_changes_of(flow: &Flow) -> Vec<String> {
    flow.nodes.iter().filter_map(|n| n.modified_by.as_ref().filter(|c| c.who.starts_with("agent")).map(|c| format!("{}: {}", n.title(), c.summary))).collect()
}

pub struct CoreFlowsPort {
    env: JobsPort,
}

impl CoreFlowsPort {
    /// The port over a given environment (the tests').
    pub fn over(env: Arc<dyn FlowsJobs>) -> CoreFlowsPort {
        CoreFlowsPort { env: JobsPort(env) }
    }

    fn audit(&self, what: &str, detail: &str) {
        self.env.audit(&format!("flows.tile.{what}"), detail);
    }
}

impl FlowsPort for CoreFlowsPort {
    fn flows(&mut self) -> Result<Vec<FlowRow>, FlowsError> {
        Ok(self
            .env
            .summaries()
            .into_iter()
            .map(|s| {
                let version = if s.published > 0 { format!("v{}", s.published) } else { "not published".to_string() };
                let mut detail = format!("{version} · {} steps", s.nodes);
                if s.triggers > 0 {
                    detail.push_str(&format!(" · {} trigger{}", s.triggers, if s.triggers == 1 { "" } else { "s" }));
                }
                if s.draft_changed && s.published > 0 {
                    detail.push_str(" · draft changed");
                }
                FlowRow { id: s.id, name: s.name, detail, published: s.published > 0 }
            })
            .collect())
    }

    fn runs(&mut self, flow: Option<&str>) -> Result<Vec<RunRow>, FlowsError> {
        let now = now_ms();
        let mut v = self.env.run_summaries();
        v.sort_by_key(|r| std::cmp::Reverse(r.created_ms));
        Ok(v.into_iter().filter(|r| flow.is_none_or(|f| r.flow_id == f)).map(|r| RunRow { id: r.id, flow_id: r.flow_id, flow_name: r.flow_name, status: status_of(r.status), version: r.version, trigger: r.trigger, when: ago_text(now - r.created_ms) }).collect())
    }

    fn run(&mut self, id: &str) -> Result<RunPage, FlowsError> {
        let run = self.env.get_run(id).ok_or_else(|| FlowsError::new("no such run"))?;
        Ok(page_of(&run, now_ms()))
    }

    fn detail(&mut self, run: &str, step: Option<&str>) -> Result<StepDetail, FlowsError> {
        let r = self.env.get_run(run).ok_or_else(|| FlowsError::new("no such run"))?;
        detail_of(&r, step).ok_or_else(|| FlowsError::new("no such step"))
    }

    fn start(&mut self, flow: &str, draft: bool) -> Result<String, FlowsError> {
        let mut req = StartRequest::new(flow).trigger("manual", &self.env.who());
        req.draft = draft || self.env.published(flow).is_none();
        let o = self.env.start_run(req).map_err(err)?;
        if !o.existing {
            self.env.report_run(&o.run_id, flow);
        }
        self.audit("start", &format!("{flow} {}", o.run_id));
        Ok(o.run_id)
    }

    fn cancel(&mut self, run: &str) -> Result<(), FlowsError> {
        self.env.cancel(run).map_err(err)?;
        self.audit("cancel", run);
        Ok(())
    }

    fn retry(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.env.retry_node(run, step).map_err(err)?;
        self.audit("retry", &format!("{run} {step}"));
        Ok(())
    }

    fn skip(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        let who = self.env.who();
        self.env.skip_node(run, step, &who).map_err(err)?;
        self.audit("skip", &format!("{run} {step}"));
        Ok(())
    }

    fn rerun_from(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.env.rerun_from(run, step).map_err(err)?;
        self.audit("rerun", &format!("{run} {step}"));
        Ok(())
    }

    fn decide(&mut self, run: &str, step: &str, approve: bool) -> Result<(), FlowsError> {
        let who = self.env.who();
        self.env.decide(run, step, approve, &who, "").map_err(err)?;
        self.audit("decide", &format!("{run} {step} {}", if approve { "approve" } else { "reject" }));
        Ok(())
    }

    fn draft(&mut self, flow: &str) -> Result<FlowDraft, FlowsError> {
        let f = self.env.get_draft(flow).ok_or_else(|| FlowsError::new("no such flow"))?;
        let v = self.env.meta_of(flow).published;
        Ok(draft_of(&f, v))
    }

    fn kinds(&mut self) -> Result<Vec<KindRow>, FlowsError> {
        Ok(kind_rows(&Registry::builtin()))
    }

    fn save_draft(&mut self, d: &FlowDraft) -> Result<(), FlowsError> {
        let mut f = self.env.get_draft(&d.id).ok_or_else(|| FlowsError::new("no such flow"))?;
        apply_draft(&mut f, d, &Registry::builtin()).map_err(err)?;
        let who = self.env.who();
        self.env.save_edit(&f, &who, "edited in the FLOWS app", "").map_err(err)?;
        self.audit("save", &d.id);
        Ok(())
    }

    fn publish(&mut self, flow: &str) -> Result<u32, FlowsError> {
        let who = self.env.who();
        let v = self.env.publish(flow, &who, "", "published from the FLOWS app", Some(who.clone())).map_err(err)?;
        self.audit("publish", &format!("{flow} v{v}"));
        Ok(v)
    }

    fn agent_changes(&mut self, flow: &str) -> Result<Vec<String>, FlowsError> {
        let f = self.env.get_draft(flow).ok_or_else(|| FlowsError::new("no such flow"))?;
        Ok(agent_changes_of(&f))
    }

    fn history(&mut self, flow: &str) -> Result<Vec<VersionRow>, FlowsError> {
        if self.env.get_draft(flow).is_none() {
            return Err(FlowsError::new("no such flow"));
        }
        let running = self.env.meta_of(flow).published;
        let now = now_ms();
        let mut v: Vec<VersionRow> = self.env.versions(flow).into_iter().map(|e| VersionRow { version: e.version, by: e.author, when: ago_text(now - e.at_ms), label: e.label, summary: e.changelog.chars().take(160).collect(), current: e.version == running }).collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.version));
        v.truncate(MAX_VERSIONS);
        Ok(v)
    }

    fn rollback(&mut self, flow: &str, to: u32) -> Result<u32, FlowsError> {
        let who = self.env.who();
        let n = self.env.rollback(flow, to, &who).map_err(err)?;
        self.audit("rollback", &format!("{flow} v{to} -> v{n}"));
        Ok(n)
    }

    fn export(&mut self, flow: &str) -> Result<String, FlowsError> {
        let t = self.env.export_json(flow).map_err(err)?;
        if t.chars().count() > MAX_EXPORT {
            return Err(FlowsError::new("This flow is too long to show as text here."));
        }
        Ok(t)
    }

    fn import(&mut self, text: &str) -> Result<String, FlowsError> {
        if text.chars().count() > MAX_EXPORT {
            return Err(FlowsError::new("That text is too long to be a flow."));
        }
        let who = self.env.who();
        let f = self.env.import_json(text, &who).map_err(err)?;
        self.audit("import", &f.id);
        Ok(f.id)
    }

    fn templates(&mut self) -> Result<Vec<TemplateRow>, FlowsError> {
        Ok(iyakki_flow::templates::all().into_iter().take(MAX_TEMPLATES).map(|t| TemplateRow { id: t.id, name: t.name, summary: t.summary, needs: t.needs }).collect())
    }

    fn from_template(&mut self, template: &str, name: &str) -> Result<String, FlowsError> {
        let who = self.env.who();
        let f = self.env.from_template(template, name.trim(), &who).map_err(err)?;
        self.audit("from_template", &format!("{template} {}", f.id));
        Ok(f.id)
    }

    fn new_flow(&mut self, name: &str) -> Result<String, FlowsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(FlowsError::new("A flow needs a name."));
        }
        let spec = json!({"name": name, "nodes": [{"id": "step1", "kind": "notify", "config": {"title": "Hello from FLOWS"}}]});
        let who = self.env.who();
        let f = iyakki_flows_model::spec::build_flow(&spec).and_then(|f| self.env.create_draft(f, &who)).map_err(err)?;
        self.audit("new", &f.id);
        Ok(f.id)
    }

    fn delete_flow(&mut self, flow: &str) -> Result<(), FlowsError> {
        if self.env.run_summaries().iter().any(|r| r.flow_id == flow && !matches!(r.status, EngineStatus::Failed | EngineStatus::Succeeded | EngineStatus::Cancelled)) {
            return Err(FlowsError::new("That flow has a run that goes on. Stop it first."));
        }
        self.env.delete_flow(flow).map_err(err)?;
        self.audit("delete", flow);
        Ok(())
    }

    fn hooks(&mut self, flow: Option<&str>) -> Result<Vec<HookRow>, FlowsError> {
        let now = now_ms() / 1000;
        Ok(self
            .env
            .hook_views(flow)
            .into_iter()
            .take(MAX_HOOKS)
            .map(|h| HookRow {
                public: if h.public_until > now { format!("open to everyone for another {} min", (h.public_until - now + 59) / 60) } else { String::new() },
                last: h.deliveries.last().map_or("no calls yet".to_string(), |d| format!("{} calls, the last: {}", h.deliveries.len(), d.outcome)),
                id: h.id,
                flow_id: h.flow,
                flow_name: h.flow_name,
                enabled: h.enabled,
                published: h.published,
            })
            .collect())
    }

    fn set_hook(&mut self, hook: &str, on: bool) -> Result<(), FlowsError> {
        let who = self.env.who();
        if on {
            self.env.hook_enable(hook, &who).map_err(err)?;
        } else {
            self.env.hook_disable(hook, &who).map_err(err)?;
        }
        self.audit("hook", &format!("{hook} {}", if on { "on" } else { "off" }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_flow::model::{Attempt, NodeRun};

    fn run_with(nodes: &[(&str, NodeRun)]) -> Run {
        let mut flow = iyakki_flow::model::Flow::new("f1", "Morning report");
        for (id, _) in nodes {
            flow.nodes.push(iyakki_flow::model::Node::new(id, "log", serde_json::json!({})));
        }
        let trigger = iyakki_flow::model::TriggerInfo { kind: "manual".into(), ..Default::default() };
        let mut run = iyakki_flow::engine::blank_run("run1", flow, serde_json::json!({}), trigger, 0);
        for (id, nr) in nodes {
            run.nodes.insert(id.to_string(), nr.clone());
        }
        run
    }

    #[test]
    fn the_engines_states_become_the_apps_words_one_to_one() {
        use EngineStatus as E;
        for (e, a) in [(E::Scheduled, RunStatus::Scheduled), (E::Queued, RunStatus::Queued), (E::Running, RunStatus::Running), (E::Blocked, RunStatus::Blocked), (E::Retrying, RunStatus::Retrying), (E::Healing, RunStatus::Healing), (E::Failed, RunStatus::Failed), (E::Succeeded, RunStatus::Succeeded), (E::Cancelled, RunStatus::Cancelled)] {
            assert_eq!(status_of(e).label(), a.label());
            assert_eq!(e.label(), a.label(), "the same words as the native tile");
        }
        assert_eq!(step_state_of(NodeState::Succeeded).label(), "done");
        assert_eq!(step_state_of(NodeState::Waiting).label(), NodeState::Waiting.label());
    }

    #[test]
    fn a_run_becomes_a_page_with_its_steps_attempts_and_progress() {
        let failed = NodeRun { state: NodeState::Failed, max_attempts: 3, attempts: vec![Attempt { n: 1, ..Default::default() }, Attempt { n: 2, ..Default::default() }], error: "no answer".into(), ..Default::default() };
        let done = NodeRun { state: NodeState::Succeeded, ..Default::default() };
        let run = run_with(&[("a", done), ("b", failed)]);
        let p = page_of(&run, 1_000_000);
        assert_eq!(p.steps.len(), 2);
        assert_eq!((p.steps[0].state, p.steps[0].attempts.as_str()), (StepState::Done, ""));
        assert_eq!((p.steps[1].state, p.steps[1].attempts.as_str()), (StepState::Failed, "2/3"));
        assert_eq!(p.progress, "2 of 2 steps done", "the native count: a step that ended, failed or not, is done");
        assert_eq!(p.flow_name, "Morning report");
    }

    #[test]
    fn a_steps_lines_are_the_native_tiles_four_tabs() {
        let nr = NodeRun { state: NodeState::Failed, error: "boom".into(), output: serde_json::json!({"n": 1}), input: serde_json::Value::Null, attempts: vec![Attempt { n: 1, ok: false, class: "retryable".into(), error: "boom".into(), logs: vec!["tried".into()], ..Default::default() }], max_attempts: 2, ..Default::default() };
        let run = run_with(&[("a", nr)]);
        let d = detail_of(&run, Some("a")).unwrap();
        assert_eq!(d.output[0], "error: boom");
        assert!(d.output.iter().any(|l| l.contains("\"n\": 1")));
        assert_eq!(d.input, vec!["(nothing)".to_string()]);
        assert_eq!(d.log, vec!["(no log lines for this step)".to_string()]);
        assert!(d.attempts[0].starts_with("attempt 1 of 2") && d.attempts[1].contains("failed (retryable): boom") && d.attempts[2] == "   | tried", "{:?}", d.attempts);
        assert!(detail_of(&run, Some("zz")).is_none(), "no such step");
        let whole = detail_of(&run, None).unwrap();
        assert_eq!(whole.attempts, vec!["No fixes were applied in this run.".to_string()]);
    }

    fn two_step_flow() -> Flow {
        let mut f = Flow::new("f1", "Morning report");
        f.nodes.push(Node::new("a", "http", json!({"url": "https://x.test/", "timeout_ms": 5000, "ratio": 1.5, "follow": true, "headers": {"X": "1"}, "api_token": "keep"})));
        f.nodes.push(Node::new("b", "log", json!({})));
        f.edges.push(Edge { from: "a".into(), port: "out".into(), to: "b".into(), when: String::new() });
        f
    }

    #[test]
    fn a_flow_becomes_steps_with_their_plain_settings_and_credentials_and_nested_values_stay_out() {
        let d = draft_of(&two_step_flow(), 2);
        assert_eq!((d.steps.len(), d.version, d.branching), (2, 2, false));
        let keys: Vec<(&str, PropKind)> = d.steps[0].props.iter().map(|p| (p.key.as_str(), p.kind)).collect();
        assert!(keys.contains(&("url", PropKind::Text)) && keys.contains(&("timeout_ms", PropKind::Number)) && keys.contains(&("follow", PropKind::Bool)));
        assert!(!keys.iter().any(|k| k.0 == "headers" || k.0 == "api_token"), "{keys:?}");
    }

    #[test]
    fn saving_writes_the_settings_back_keeping_the_types_the_nested_values_and_the_credentials() {
        let mut f = two_step_flow();
        let mut d = draft_of(&f, 0);
        for p in &mut d.steps[0].props {
            match p.key.as_str() {
                "url" => p.value = "https://y.test/".into(),
                "timeout_ms" => p.value = "9000".into(),
                "ratio" => p.value = "2".into(),
                "follow" => p.value = "false".into(),
                _ => {}
            }
        }
        d.steps[0].name = "Read".into();
        apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
        let c = &f.nodes[0].config;
        assert_eq!((c["url"].as_str(), c["timeout_ms"].as_i64(), c["follow"].as_bool()), (Some("https://y.test/"), Some(9000), Some(false)));
        assert!(c["ratio"].is_f64(), "a decimal stays a decimal");
        assert_eq!((c["headers"]["X"].as_str(), c["api_token"].as_str()), (Some("1"), Some("keep")));
        assert_eq!(f.nodes[0].name, "Read");
        let mut bad = d.clone();
        bad.steps[0].props[0].kind = PropKind::Number;
        bad.steps[0].props[0].value = "many".into();
        assert!(apply_draft(&mut f, &bad, &Registry::builtin()).unwrap_err().contains("must be a number"));
    }

    #[test]
    fn a_straight_flow_gets_its_edges_in_the_new_order_and_a_new_step_has_the_kinds_defaults() {
        let reg = Registry::builtin();
        let mut f = two_step_flow();
        let mut d = draft_of(&f, 0);
        d.steps.push(EditStep::new("c", "delay", "wait", vec![]));
        d.steps.swap(0, 1);
        apply_draft(&mut f, &d, &reg).unwrap();
        assert_eq!(f.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["b", "a", "c"]);
        assert_eq!(f.edges.iter().map(|e| (e.from.as_str(), e.to.as_str())).collect::<Vec<_>>(), vec![("b", "a"), ("a", "c")]);
        assert!(f.nodes[2].config.is_object() && f.nodes[2].pos.y > f.nodes[1].pos.y);
        d.steps.push(EditStep::new("z", "nonsense", "", vec![]));
        assert!(apply_draft(&mut f, &d, &reg).unwrap_err().contains("no kind of step"));
        d.steps.pop();
        d.steps.push(d.steps[0].clone());
        assert!(apply_draft(&mut f, &d, &reg).unwrap_err().contains("same id"));
    }

    #[test]
    fn a_flow_that_branches_keeps_its_edges_deleting_a_step_drops_only_its_own_and_a_new_step_joins_the_last() {
        let reg = Registry::builtin();
        let mut f = two_step_flow();
        f.nodes.push(Node::new("c", "log", json!({})));
        f.edges.push(Edge { from: "a".into(), port: "out".into(), to: "c".into(), when: "x".into() });
        let mut d = draft_of(&f, 0);
        assert!(d.branching);
        d.steps.retain(|s| s.id != "b");
        d.steps.push(EditStep::new("n", "notify", "", vec![]));
        apply_draft(&mut f, &d, &reg).unwrap();
        assert_eq!(f.edges.iter().map(|e| (e.from.as_str(), e.to.as_str(), e.when.as_str())).collect::<Vec<_>>(), vec![("a", "c", "x"), ("c", "n", "")]);
    }

    #[test]
    fn the_kinds_to_add_are_the_built_ones_with_words() {
        let k = kind_rows(&Registry::builtin());
        assert!(k.len() > 5 && k.len() <= MAX_KINDS);
        assert!(k.iter().any(|r| r.id == "http") && k.iter().all(|r| !r.label.is_empty()));
    }

    #[test]
    fn a_draft_carries_the_positions_and_the_arrows_and_a_saved_one_writes_the_positions_back() {
        let mut f = two_step_flow();
        f.nodes[0].pos = Pos { x: 10.0, y: 20.0 };
        f.nodes[1].pos = Pos { x: 10.0, y: 150.0 };
        f.edges[0].when = "ok".into();
        let mut d = draft_of(&f, 1);
        assert_eq!((d.steps[0].x, d.steps[0].y, d.steps[1].y), (10.0, 20.0, 150.0));
        assert_eq!((d.edges.len(), d.edges[0].when.as_str(), d.graph_edited), (1, "ok", false));
        d.steps[1].x = 99.0;
        d.steps[1].y = 7.0;
        apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
        assert_eq!((f.nodes[1].pos.x, f.nodes[1].pos.y), (99.0, 7.0));
        assert_eq!(f.edges[0].when, "ok", "a straight flow keeps the condition on a pair that stays");
        let mut g = d.clone();
        g.steps.push(EditStep::new("n", "notify", "", vec![]).at(300.0, 400.0));
        apply_draft(&mut f, &g, &Registry::builtin()).unwrap();
        assert_eq!((f.nodes[2].pos.x, f.nodes[2].pos.y), (300.0, 400.0), "a new step goes where it was put");
    }

    #[test]
    fn the_persons_own_arrows_are_written_as_they_are_and_a_bad_one_is_refused_in_words() {
        let reg = Registry::builtin();
        let mut f = two_step_flow();
        f.nodes.push(Node::new("c", "log", json!({})));
        let mut d = draft_of(&f, 0);
        d.graph_edited = true;
        d.edges = vec![EditEdge::new("a", "c"), EditEdge { when: "yes".into(), ..EditEdge::new("b", "c") }];
        apply_draft(&mut f, &d, &reg).unwrap();
        assert_eq!(f.edges.iter().map(|e| (e.from.as_str(), e.to.as_str(), e.when.as_str(), e.port.as_str())).collect::<Vec<_>>(), vec![("a", "c", "", "out"), ("b", "c", "yes", "out")]);
        let mut bad = d.clone();
        bad.edges.push(EditEdge::new("a", "zz"));
        assert!(apply_draft(&mut f, &bad, &reg).unwrap_err().contains("not a step"));
        let mut bad = d.clone();
        bad.edges.push(EditEdge::new("b", "b"));
        assert!(apply_draft(&mut f, &bad, &reg).unwrap_err().contains("itself"));
        let mut bad = d.clone();
        bad.edges.push(EditEdge::new("a", "c"));
        assert!(apply_draft(&mut f, &bad, &reg).unwrap_err().contains("two arrows"));
        assert_eq!(f.edges.len(), 2, "a refused draft leaves the flow as it was");
        // removing every arrow is allowed: the person's own arrows can be none
        let mut none = d.clone();
        none.edges.clear();
        apply_draft(&mut f, &none, &reg).unwrap();
        assert!(f.edges.is_empty());
    }

    #[test]
    fn a_run_page_has_the_steps_places_the_arrows_and_when_each_step_began_and_how_long_it_took() {
        let a = NodeRun { state: NodeState::Succeeded, started_ms: 1_000_100, ended_ms: 1_000_140, ..Default::default() };
        let b = NodeRun { state: NodeState::Waiting, started_ms: 1_000_160, ..Default::default() };
        let mut run = run_with(&[("a", a), ("b", b)]);
        run.started_ms = 1_000_000;
        run.flow.nodes[0].pos = Pos { x: 5.0, y: 6.0 };
        run.flow.edges.push(Edge { from: "a".into(), port: "out".into(), to: "b".into(), when: "ok".into() });
        let p = page_of(&run, 1_100_000);
        assert_eq!((p.steps[0].x, p.steps[0].y, p.steps[0].began_ms, p.steps[0].took_ms), (5.0, 6.0, 100, 40));
        assert_eq!((p.steps[1].began_ms, p.steps[1].took_ms), (160, 0), "a step that has not ended has no length yet");
        assert_eq!((p.edges.len(), p.edges[0].from.as_str(), p.edges[0].when.as_str()), (1, "a", "ok"));
        let untouched = run_with(&[("a", NodeRun::default())]);
        assert_eq!((page_of(&untouched, 5).steps[0].began_ms, page_of(&untouched, 5).steps[0].took_ms), (0, 0), "a run that has not started has no times");
    }

    #[test]
    fn the_assistants_changes_are_listed_by_step_and_the_persons_own_are_not() {
        use iyakki_flow::model::Change;
        let mut f = two_step_flow();
        f.nodes[0].modified_by = Some(Change { who: "agent:helper".into(), node: "a".into(), summary: "changed the url".into(), at_ms: 1, simple: false });
        f.nodes[1].modified_by = Some(Change { who: "user:admin".into(), node: "b".into(), summary: "renamed".into(), at_ms: 2, simple: false });
        assert_eq!(agent_changes_of(&f), vec!["a: changed the url".to_string()]);
        assert!(agent_changes_of(&Flow::new("x", "X")).is_empty());
    }

    #[test]
    fn the_templates_the_screen_offers_are_the_engines_with_their_needs() {
        let t = iyakki_flow::templates::all();
        assert!(!t.is_empty());
        assert!(t.iter().all(|t| !t.id.is_empty() && !t.name.is_empty()));
    }
}
