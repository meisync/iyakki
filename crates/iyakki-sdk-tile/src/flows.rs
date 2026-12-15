//! FLOWS in a tile (F-SDK-1163): the SDK's [`FlowsPort`] over a tile's one door (`call("flows", method, json)`), and the other side of the same wire, [`serve`], which
//! answers a call from any [`FlowsPort`]. The app (`iyakki-app-flows`, feature `tile`) is written only against the port, so in the browser it runs unchanged over
//! [`CoreFlows`]; the host checks the manifest's `flows` capability before it forwards anything, the core asks the person where it must and logs the call.
//!
//! The wire is JSON text. A call is `{"flow": ..}`-style arguments by method; the answer is an object, or `{"error": sentence}` when the port refused (the sentence is
//! the port's own and reaches the person in words; a run page's own failure sentence travels as `failure` so the two are never mixed up). A host that does not know the domain refuses the call and the port answers "Flows are not available here.".
//!
//! * lists and pages: `flows` -> `{flows:[{id,name,detail,published}]}`, `runs {flow?}` -> `{runs:[..]}`, `run {id}` -> a page (header, steps with place and timing, arrows),
//!   `detail {run, step?}` -> `{output,input,log,attempts}` (lines of text);
//! * changes of a run: `start {flow, draft}` -> `{id}`, `cancel {run}`, `retry`, `skip`, `rerun_from {run, step}`, `decide {run, step, approve}`;
//! * the editor: `draft {flow}` -> a draft (steps with settings and place, arrows), `kinds`, `save_draft {draft}`, `publish {flow}` -> `{version}`, `agent_changes {flow}`;
//! * around a flow: `history`, `rollback {flow, to}`, `export`, `import {text}`, `templates`, `from_template`, `new_flow`, `delete_flow`, `hooks {flow?}`, `set_hook {hook, on}`.
//!
//! [`serve`] is what a host arm of the `flows` domain calls with the person's port; the tests here run the two ends against each other over the in-memory port.

use iyakki_tile_kit::Source;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::flows::{EditEdge, EditStep, FixCard, FlowDraft, FlowRow, FlowsError, FlowsPort, HookMade, HookRow, KindRow, NextRun, NodeUpdate, Prop, PropKind, RunPage, RunRow, RunStatus, SettingKind, SettingRow, StepDetail, StepPicture, StepRow, StepState, TemplateRow, VersionRow, MAX_CARDS, MAX_NEXT, MAX_PICTURES, MAX_SETTINGS, MAX_UPDATES};
use iyakki_ui_sdk::list::{b64_decode, b64_encode};
use serde_json::{json, Value};

use crate::ports::Shared;

/// The most characters of a refusal sentence that is passed on.
const SENTENCE_CHARS: usize = 300;

// ---------------------------------------------------------------- the words of the wire

fn status_key(s: RunStatus) -> &'static str {
    match s {
        RunStatus::Scheduled => "scheduled",
        RunStatus::Queued => "queued",
        RunStatus::Running => "running",
        RunStatus::Blocked => "blocked",
        RunStatus::Retrying => "retrying",
        RunStatus::Healing => "healing",
        RunStatus::Failed => "failed",
        RunStatus::Succeeded => "succeeded",
        RunStatus::Cancelled => "cancelled",
    }
}

fn status_of(k: &str) -> RunStatus {
    match k {
        "scheduled" => RunStatus::Scheduled,
        "queued" => RunStatus::Queued,
        "running" => RunStatus::Running,
        "blocked" => RunStatus::Blocked,
        "retrying" => RunStatus::Retrying,
        "healing" => RunStatus::Healing,
        "failed" => RunStatus::Failed,
        "cancelled" => RunStatus::Cancelled,
        _ => RunStatus::Succeeded,
    }
}

fn state_key(s: StepState) -> &'static str {
    match s {
        StepState::Pending => "pending",
        StepState::Running => "running",
        StepState::Retrying => "retrying",
        StepState::Waiting => "waiting",
        StepState::Done => "done",
        StepState::Failed => "failed",
        StepState::Skipped => "skipped",
        StepState::Interrupted => "interrupted",
        StepState::Cancelled => "cancelled",
    }
}

fn state_of(k: &str) -> StepState {
    match k {
        "running" => StepState::Running,
        "retrying" => StepState::Retrying,
        "waiting" => StepState::Waiting,
        "done" => StepState::Done,
        "failed" => StepState::Failed,
        "skipped" => StepState::Skipped,
        "interrupted" => StepState::Interrupted,
        "cancelled" => StepState::Cancelled,
        _ => StepState::Pending,
    }
}

fn kind_key(k: PropKind) -> &'static str {
    match k {
        PropKind::Text => "text",
        PropKind::Number => "number",
        PropKind::Bool => "bool",
    }
}

fn kind_of(k: &str) -> PropKind {
    match k {
        "number" => PropKind::Number,
        "bool" => PropKind::Bool,
        _ => PropKind::Text,
    }
}

// ---------------------------------------------------------------- the data, to JSON and back

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}

fn lines(v: &Value, k: &str) -> Vec<String> {
    list(v, k).filter_map(|l| l.as_str().map(str::to_string)).collect()
}

fn edge_json(e: &EditEdge) -> Value {
    json!({"from": e.from, "to": e.to, "port": e.port, "when": e.when})
}

fn edge_of(v: &Value) -> EditEdge {
    EditEdge { from: text(v, "from"), to: text(v, "to"), port: text(v, "port"), when: text(v, "when") }
}

fn page_json(p: &RunPage) -> Value {
    json!({
        "id": p.id, "flow_id": p.flow_id, "flow_name": p.flow_name, "version": p.version, "status": status_key(p.status), "trigger": p.trigger, "timing": p.timing,
        "blocked": p.blocked, "failure": p.error, "progress": p.progress,
        "steps": p.steps.iter().map(|s| json!({"id": s.id, "title": s.title, "state": state_key(s.state), "attempts": s.attempts, "x": s.x, "y": s.y, "began_ms": s.began_ms, "took_ms": s.took_ms})).collect::<Vec<_>>(),
        "edges": p.edges.iter().map(edge_json).collect::<Vec<_>>(),
    })
}

fn page_of(v: &Value) -> RunPage {
    RunPage {
        id: text(v, "id"),
        flow_id: text(v, "flow_id"),
        flow_name: text(v, "flow_name"),
        version: num(v, "version") as u32,
        status: status_of(&text(v, "status")),
        trigger: text(v, "trigger"),
        timing: text(v, "timing"),
        blocked: text(v, "blocked"),
        error: text(v, "failure"),
        progress: text(v, "progress"),
        steps: list(v, "steps").map(|s| StepRow { id: text(s, "id"), title: text(s, "title"), state: state_of(&text(s, "state")), attempts: text(s, "attempts"), x: num(s, "x") as f32, y: num(s, "y") as f32, began_ms: num(s, "began_ms") as u64, took_ms: num(s, "took_ms") as u64 }).collect(),
        edges: list(v, "edges").map(edge_of).collect(),
    }
}

fn draft_json(d: &FlowDraft) -> Value {
    json!({
        "id": d.id, "name": d.name, "branching": d.branching, "version": d.version, "graph_edited": d.graph_edited,
        "steps": d.steps.iter().map(|s| json!({"id": s.id, "kind": s.kind, "name": s.name, "x": s.x, "y": s.y, "props": s.props.iter().map(|p| json!({"key": p.key, "value": p.value, "kind": kind_key(p.kind)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "edges": d.edges.iter().map(edge_json).collect::<Vec<_>>(),
        "meta": meta_json(&d.meta),
    })
}

/// F-SDK-8404 meta: the triggers, inputs and outputs of a draft on the wire. A port that holds none sends `held: false` and the host leaves the engine's alone on a save.
fn meta_json(m: &iyakki_ui_sdk::flows::FlowMeta) -> Value {
    let param = |p: &iyakki_ui_sdk::flows::FlowParam| json!({"name": p.name, "ty": p.ty, "required": p.required, "default": p.default, "description": p.description});
    json!({
        "held": m.held,
        "triggers": m.triggers.iter().map(|t| json!({"id": t.id, "kind": t.kind, "detail": t.detail, "enabled": t.enabled})).collect::<Vec<_>>(),
        "inputs": m.inputs.iter().map(param).collect::<Vec<_>>(),
        "outputs": m.outputs.iter().map(param).collect::<Vec<_>>(),
    })
}

fn meta_of(v: &Value) -> iyakki_ui_sdk::flows::FlowMeta {
    use iyakki_ui_sdk::flows::{FlowMeta, FlowParam, FlowTrigger};
    let Some(m) = v.get("meta").filter(|m| m.is_object()) else { return FlowMeta::default() };
    let param = |p: &Value| FlowParam { name: text(p, "name"), ty: text(p, "ty"), required: flag(p, "required"), default: text(p, "default"), description: text(p, "description") };
    FlowMeta {
        held: flag(m, "held"),
        triggers: list(m, "triggers").map(|t| FlowTrigger { id: text(t, "id"), kind: text(t, "kind"), detail: text(t, "detail"), enabled: flag(t, "enabled") }).collect(),
        inputs: list(m, "inputs").map(param).collect(),
        outputs: list(m, "outputs").map(param).collect(),
    }
}

fn draft_of(v: &Value) -> FlowDraft {
    FlowDraft {
        id: text(v, "id"),
        name: text(v, "name"),
        branching: flag(v, "branching"),
        version: num(v, "version") as u32,
        graph_edited: flag(v, "graph_edited"),
        steps: list(v, "steps")
            .map(|s| EditStep { id: text(s, "id"), kind: text(s, "kind"), name: text(s, "name"), x: num(s, "x") as f32, y: num(s, "y") as f32, props: list(s, "props").map(|p| Prop { key: text(p, "key"), value: text(p, "value"), kind: kind_of(&text(p, "kind")) }).collect() })
            .collect(),
        edges: list(v, "edges").map(edge_of).collect(),
        meta: meta_of(v),
    }
}

// ---------------------------------------------------------------- the tile's side

/// The flows port over the tile's door.
pub struct CoreFlows<S: Source>(Shared<S>);

impl<S: Source> CoreFlows<S> {
    pub fn new(s: Shared<S>) -> CoreFlows<S> {
        CoreFlows(s)
    }

    fn ask(&mut self, method: &str, args: Value) -> Result<Value, FlowsError> {
        match self.0.call("flows", method, &args) {
            Ok(v) => match v.get("error").and_then(Value::as_str) {
                Some(e) => Err(FlowsError(e.chars().take(SENTENCE_CHARS).collect())),
                None => Ok(v),
            },
            Err(e) if e.trim().is_empty() => Err(FlowsError::new("Flows are not available here.")),
            Err(e) => Err(FlowsError(e.chars().take(SENTENCE_CHARS).collect())),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), FlowsError> {
        self.ask(method, args).map(|_| ())
    }
}

impl<S: Source> FlowsPort for CoreFlows<S> {
    fn flows(&mut self) -> Result<Vec<FlowRow>, FlowsError> {
        let v = self.ask("flows", json!({}))?;
        Ok(list(&v, "flows").map(|f| FlowRow { id: text(f, "id"), name: text(f, "name"), detail: text(f, "detail"), published: flag(f, "published") }).collect())
    }

    fn runs(&mut self, flow: Option<&str>) -> Result<Vec<RunRow>, FlowsError> {
        let v = self.ask("runs", json!({"flow": flow}))?;
        Ok(list(&v, "runs")
            .map(|r| RunRow { id: text(r, "id"), flow_id: text(r, "flow_id"), flow_name: text(r, "flow_name"), status: status_of(&text(r, "status")), version: num(r, "version") as u32, trigger: text(r, "trigger"), when: text(r, "when") })
            .collect())
    }

    fn run(&mut self, id: &str) -> Result<RunPage, FlowsError> {
        Ok(page_of(&self.ask("run", json!({"id": id}))?))
    }

    fn detail(&mut self, run: &str, step: Option<&str>) -> Result<StepDetail, FlowsError> {
        let v = self.ask("detail", json!({"run": run, "step": step}))?;
        Ok(StepDetail { output: lines(&v, "output"), input: lines(&v, "input"), log: lines(&v, "log"), attempts: lines(&v, "attempts") })
    }

    fn start(&mut self, flow: &str, draft: bool) -> Result<String, FlowsError> {
        Ok(text(&self.ask("start", json!({"flow": flow, "draft": draft}))?, "id"))
    }

    fn cancel(&mut self, run: &str) -> Result<(), FlowsError> {
        self.done("cancel", json!({"run": run}))
    }

    fn retry(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.done("retry", json!({"run": run, "step": step}))
    }

    fn skip(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.done("skip", json!({"run": run, "step": step}))
    }

    fn rerun_from(&mut self, run: &str, step: &str) -> Result<(), FlowsError> {
        self.done("rerun_from", json!({"run": run, "step": step}))
    }

    fn decide(&mut self, run: &str, step: &str, approve: bool) -> Result<(), FlowsError> {
        self.done("decide", json!({"run": run, "step": step, "approve": approve}))
    }

    fn draft(&mut self, flow: &str) -> Result<FlowDraft, FlowsError> {
        Ok(draft_of(&self.ask("draft", json!({"flow": flow}))?))
    }

    fn kinds(&mut self) -> Result<Vec<KindRow>, FlowsError> {
        let v = self.ask("kinds", json!({}))?;
        Ok(list(&v, "kinds").map(|k| KindRow { id: text(k, "id"), label: text(k, "label"), blurb: text(k, "blurb") }).collect())
    }

    fn save_draft(&mut self, d: &FlowDraft) -> Result<(), FlowsError> {
        self.done("save_draft", json!({"draft": draft_json(d)}))
    }

    fn publish(&mut self, flow: &str) -> Result<u32, FlowsError> {
        Ok(num(&self.ask("publish", json!({"flow": flow}))?, "version") as u32)
    }

    fn agent_changes(&mut self, flow: &str) -> Result<Vec<String>, FlowsError> {
        Ok(lines(&self.ask("agent_changes", json!({"flow": flow}))?, "lines"))
    }

    fn history(&mut self, flow: &str) -> Result<Vec<VersionRow>, FlowsError> {
        let v = self.ask("history", json!({"flow": flow}))?;
        Ok(list(&v, "versions").map(|r| VersionRow { version: num(r, "version") as u32, by: text(r, "by"), when: text(r, "when"), label: text(r, "label"), summary: text(r, "summary"), current: flag(r, "current") }).collect())
    }

    fn rollback(&mut self, flow: &str, to: u32) -> Result<u32, FlowsError> {
        Ok(num(&self.ask("rollback", json!({"flow": flow, "to": to}))?, "version") as u32)
    }

    fn export(&mut self, flow: &str) -> Result<String, FlowsError> {
        Ok(text(&self.ask("export", json!({"flow": flow}))?, "text"))
    }

    fn import(&mut self, text_in: &str) -> Result<String, FlowsError> {
        Ok(text(&self.ask("import", json!({"text": text_in}))?, "id"))
    }

    fn templates(&mut self) -> Result<Vec<TemplateRow>, FlowsError> {
        let v = self.ask("templates", json!({}))?;
        Ok(list(&v, "templates").map(|t| TemplateRow { id: text(t, "id"), name: text(t, "name"), summary: text(t, "summary"), needs: lines(t, "needs") }).collect())
    }

    fn from_template(&mut self, template: &str, name: &str) -> Result<String, FlowsError> {
        Ok(text(&self.ask("from_template", json!({"template": template, "name": name}))?, "id"))
    }

    fn new_flow(&mut self, name: &str) -> Result<String, FlowsError> {
        Ok(text(&self.ask("new_flow", json!({"name": name}))?, "id"))
    }

    fn delete_flow(&mut self, flow: &str) -> Result<(), FlowsError> {
        self.done("delete_flow", json!({"flow": flow}))
    }

    fn hooks(&mut self, flow: Option<&str>) -> Result<Vec<HookRow>, FlowsError> {
        let v = self.ask("hooks", json!({"flow": flow}))?;
        Ok(list(&v, "hooks")
            .map(|h| HookRow { id: text(h, "id"), flow_id: text(h, "flow_id"), flow_name: text(h, "flow_name"), enabled: flag(h, "enabled"), published: flag(h, "published"), public: text(h, "public"), last: text(h, "last") })
            .collect())
    }

    fn set_hook(&mut self, hook: &str, on: bool) -> Result<(), FlowsError> {
        self.done("set_hook", json!({"hook": hook, "on": on}))
    }

    // F-SDK-8403: the calls added by lane A2. To remove: delete this block and the arms under the same mark in `serve`; the port's defaults refuse in words again.
    fn settings(&mut self) -> Result<Vec<SettingRow>, FlowsError> {
        let v = self.ask("settings", json!({}))?;
        Ok(list(&v, "settings")
            .take(MAX_SETTINGS)
            .map(|r| SettingRow { id: text(r, "id"), group: text(r, "group"), label: text(r, "label"), value: text(r, "value"), hint: text(r, "hint"), kind: if text(r, "kind") == "step" { SettingKind::Step } else { SettingKind::Toggle } })
            .collect())
    }

    fn change_setting(&mut self, id: &str, up: bool) -> Result<(), FlowsError> {
        self.done("change_setting", json!({"id": id, "up": up}))
    }

    fn create_hook(&mut self, flow: &str) -> Result<HookMade, FlowsError> {
        let v = self.ask("create_hook", json!({"flow": flow}))?;
        Ok(made_of(&v))
    }

    fn regenerate_hook(&mut self, hook: &str) -> Result<HookMade, FlowsError> {
        let v = self.ask("regenerate_hook", json!({"hook": hook}))?;
        Ok(made_of(&v))
    }

    fn hook_open(&mut self, hook: &str) -> Result<Vec<String>, FlowsError> {
        Ok(lines(&self.ask("hook_open", json!({"hook": hook}))?, "lines"))
    }

    fn node_updates(&mut self, flow: &str) -> Result<Vec<NodeUpdate>, FlowsError> {
        let v = self.ask("node_updates", json!({"flow": flow}))?;
        Ok(list(&v, "updates")
            .take(MAX_UPDATES)
            .map(|u| NodeUpdate { step: text(u, "step"), title: text(u, "title"), kind: text(u, "kind"), to_version: num(u, "to_version") as u32, waiting: num(u, "waiting") as u32, going: num(u, "going") as u32, compatible: flag(u, "compatible") })
            .collect())
    }

    fn apply_node_update(&mut self, flow: &str, step: Option<&str>) -> Result<String, FlowsError> {
        Ok(text(&self.ask("apply_node_update", json!({"flow": flow, "step": step}))?, "text"))
    }

    fn fix_cards(&mut self, run: &str) -> Result<Vec<FixCard>, FlowsError> {
        let v = self.ask("fix_cards", json!({"run": run}))?;
        Ok(list(&v, "cards").take(MAX_CARDS).map(|c| FixCard { id: text(c, "id"), step: text(c, "step"), diagnosis: text(c, "diagnosis"), proposal: text(c, "proposal") }).collect())
    }

    fn decide_fix(&mut self, run: &str, card: &str, approve: bool) -> Result<(), FlowsError> {
        self.done("decide_fix", json!({"run": run, "card": card, "approve": approve}))
    }

    fn ask_fix(&mut self, run: &str) -> Result<String, FlowsError> {
        Ok(text(&self.ask("ask_fix", json!({"run": run}))?, "text"))
    }

    fn pictures(&mut self, run: &str, step: &str) -> Result<Vec<StepPicture>, FlowsError> {
        let v = self.ask("pictures", json!({"run": run, "step": step}))?;
        // a picture that is not readable or not within the limits is left out (the page then shows the others), never drawn
        Ok(list(&v, "pictures").take(MAX_PICTURES).filter_map(|p| image_of(p.get("image").unwrap_or(&Value::Null)).ok().map(|image| StepPicture { label: text(p, "label"), image })).collect())
    }

    fn next_runs(&mut self) -> Result<Vec<NextRun>, FlowsError> {
        let v = self.ask("next_runs", json!({}))?;
        Ok(list(&v, "runs").take(MAX_NEXT).map(|r| NextRun { flow_id: text(r, "flow_id"), flow_name: text(r, "flow_name"), trigger: text(r, "trigger"), when: text(r, "when") }).collect())
    }

    fn qa_report(&mut self, run: &str) -> Result<Vec<String>, FlowsError> {
        Ok(lines(&self.ask("qa_report", json!({"run": run}))?, "lines"))
    }
}

/// F-SDK-8403: a made or renewed webhook from the answer of the one call that carries its secret. The answer text is read here and dropped by the caller;
/// the host keeps no copy (the port's own audit lines name the hook, never the address).
fn made_of(v: &Value) -> HookMade {
    HookMade::new(&text(v, "id"), &text(v, "flow"), &text(v, "address"), &text(v, "signing"))
}

fn image_of(v: &Value) -> Result<Image, String> {
    let data = b64_decode(v.get("data").and_then(Value::as_str).unwrap_or("")).ok_or("The picture was not readable.")?;
    let format = ImageFormat::from_key(&text(v, "format")).ok_or("The picture was not readable.")?;
    let image = Image { format, width: num(v, "width") as u32, height: num(v, "height") as u32, seq: num(v, "seq") as u64, data: std::sync::Arc::new(data) };
    image.check().map(|()| image)
}

// ---------------------------------------------------------------- the host's side

/// Answer one call of the `flows` domain from a port: the text is the JSON [`CoreFlows`] reads. A call that is not JSON or names no method is an error of the
/// call; a refusal of the port is the answer `{"error": sentence}`.
pub fn serve(port: &mut dyn FlowsPort, method: &str, json_args: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json_args).map_err(|_| "the arguments are not JSON".to_string())?;
    let s = |k: &str| text(&a, k);
    let opt = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    let ok = |r: Result<(), FlowsError>| r.map(|()| json!({}));
    let out: Result<Value, FlowsError> = match method {
        "flows" => port.flows().map(|v| json!({"flows": v.iter().map(|f| json!({"id": f.id, "name": f.name, "detail": f.detail, "published": f.published})).collect::<Vec<_>>()})),
        "runs" => port.runs(opt("flow").as_deref()).map(|v| json!({"runs": v.iter().map(|r| json!({"id": r.id, "flow_id": r.flow_id, "flow_name": r.flow_name, "status": status_key(r.status), "version": r.version, "trigger": r.trigger, "when": r.when})).collect::<Vec<_>>()})),
        "run" => port.run(&s("id")).map(|p| page_json(&p)),
        "detail" => port.detail(&s("run"), opt("step").as_deref()).map(|d| json!({"output": d.output, "input": d.input, "log": d.log, "attempts": d.attempts})),
        "start" => port.start(&s("flow"), flag(&a, "draft")).map(|id| json!({"id": id})),
        "cancel" => ok(port.cancel(&s("run"))),
        "retry" => ok(port.retry(&s("run"), &s("step"))),
        "skip" => ok(port.skip(&s("run"), &s("step"))),
        "rerun_from" => ok(port.rerun_from(&s("run"), &s("step"))),
        "decide" => ok(port.decide(&s("run"), &s("step"), flag(&a, "approve"))),
        "draft" => port.draft(&s("flow")).map(|d| draft_json(&d)),
        "kinds" => port.kinds().map(|v| json!({"kinds": v.iter().map(|k| json!({"id": k.id, "label": k.label, "blurb": k.blurb})).collect::<Vec<_>>()})),
        "save_draft" => ok(port.save_draft(&draft_of(a.get("draft").unwrap_or(&Value::Null)))),
        "publish" => port.publish(&s("flow")).map(|v| json!({"version": v})),
        "agent_changes" => port.agent_changes(&s("flow")).map(|l| json!({"lines": l})),
        "history" => port.history(&s("flow")).map(|v| json!({"versions": v.iter().map(|r| json!({"version": r.version, "by": r.by, "when": r.when, "label": r.label, "summary": r.summary, "current": r.current})).collect::<Vec<_>>()})),
        "rollback" => port.rollback(&s("flow"), num(&a, "to") as u32).map(|v| json!({"version": v})),
        "export" => port.export(&s("flow")).map(|t| json!({"text": t})),
        "import" => port.import(&s("text")).map(|id| json!({"id": id})),
        "templates" => port.templates().map(|v| json!({"templates": v.iter().map(|t| json!({"id": t.id, "name": t.name, "summary": t.summary, "needs": t.needs})).collect::<Vec<_>>()})),
        "from_template" => port.from_template(&s("template"), &s("name")).map(|id| json!({"id": id})),
        "new_flow" => port.new_flow(&s("name")).map(|id| json!({"id": id})),
        "delete_flow" => ok(port.delete_flow(&s("flow"))),
        "hooks" => port.hooks(opt("flow").as_deref()).map(|v| json!({"hooks": v.iter().map(|h| json!({"id": h.id, "flow_id": h.flow_id, "flow_name": h.flow_name, "enabled": h.enabled, "published": h.published, "public": h.public, "last": h.last})).collect::<Vec<_>>()})),
        "set_hook" => ok(port.set_hook(&s("hook"), flag(&a, "on"))),
        // F-SDK-8403: the calls added by lane A2
        "settings" => port.settings().map(|v| json!({"settings": v.iter().take(MAX_SETTINGS).map(|r| json!({"id": r.id, "group": r.group, "label": r.label, "value": r.value, "hint": r.hint, "kind": if r.kind == SettingKind::Step { "step" } else { "toggle" }})).collect::<Vec<_>>()})),
        "change_setting" => ok(port.change_setting(&s("id"), flag(&a, "up"))),
        "create_hook" => port.create_hook(&s("flow")).map(|h| made_json(h)),
        "regenerate_hook" => port.regenerate_hook(&s("hook")).map(|h| made_json(h)),
        "hook_open" => port.hook_open(&s("hook")).map(|l| json!({"lines": l})),
        "node_updates" => port.node_updates(&s("flow")).map(|v| json!({"updates": v.iter().take(MAX_UPDATES).map(|u| json!({"step": u.step, "title": u.title, "kind": u.kind, "to_version": u.to_version, "waiting": u.waiting, "going": u.going, "compatible": u.compatible})).collect::<Vec<_>>()})),
        "apply_node_update" => port.apply_node_update(&s("flow"), opt("step").as_deref()).map(|t| json!({"text": t})),
        "fix_cards" => port.fix_cards(&s("run")).map(|v| json!({"cards": v.iter().take(MAX_CARDS).map(|c| json!({"id": c.id, "step": c.step, "diagnosis": c.diagnosis, "proposal": c.proposal})).collect::<Vec<_>>()})),
        "decide_fix" => ok(port.decide_fix(&s("run"), &s("card"), flag(&a, "approve"))),
        "ask_fix" => port.ask_fix(&s("run")).map(|t| json!({"text": t})),
        "pictures" => port.pictures(&s("run"), &s("step")).map(|v| json!({"pictures": v.iter().take(MAX_PICTURES).map(|p| json!({"label": p.label, "image": {"format": p.image.format.key(), "width": p.image.width, "height": p.image.height, "seq": p.image.seq, "data": b64_encode(&p.image.data)}})).collect::<Vec<_>>()})),
        "next_runs" => port.next_runs().map(|v| json!({"runs": v.iter().take(MAX_NEXT).map(|r| json!({"flow_id": r.flow_id, "flow_name": r.flow_name, "trigger": r.trigger, "when": r.when})).collect::<Vec<_>>()})),
        "qa_report" => port.qa_report(&s("run")).map(|l| json!({"lines": l})),
        _ => return Err("unknown method".into()),
    };
    Ok(match out {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e.sentence()}).to_string(),
    })
}

/// F-SDK-8403: the answer that carries a webhook's address and signing secret. Only the two calls that make or renew a secret use it; no list carries one.
fn made_json(mut h: HookMade) -> Value {
    let v = json!({"id": h.id, "flow": h.flow, "address": h.address(), "signing": h.signing()});
    h.wipe();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::flows::MemFlows;

    /// A host that serves the `flows` domain from an in-memory port and remembers every call.
    struct Host {
        port: MemFlows,
        log: Vec<String>,
        mode: &'static str,
    }

    impl Source for Host {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "flows");
            self.log.push(format!("{method} {json}"));
            match self.mode {
                "gone" => Err("unknown service".into()),
                "garbled" => Ok("this is not json".into()),
                "silent" => Ok(String::new()),
                _ => serve(&mut self.port, method, json),
            }
        }
    }

    fn rig(mode: &'static str) -> (CoreFlows<Host>, MemFlows, Shared<Host>) {
        let mem = MemFlows::demo();
        let shared = Shared::new(Host { port: mem.clone(), log: Vec::new(), mode });
        (CoreFlows::new(shared.clone()), mem, shared)
    }

    #[test]
    fn the_lists_and_a_run_page_come_through_the_wire_as_they_went_in() {
        let (mut p, mut mem, _) = rig("");
        assert_eq!(p.flows().unwrap(), mem.flows().unwrap());
        assert_eq!(p.runs(None).unwrap(), mem.runs(None).unwrap());
        assert_eq!(p.runs(Some("f2")).unwrap().len(), 1);
        let page = p.run("run1").unwrap();
        assert_eq!(page, mem.run("run1").unwrap(), "positions, times and arrows too");
        assert_eq!((page.steps[0].took_ms, page.steps[1].y, page.edges.len()), (40, 110.0, 2));
        assert_eq!(p.detail("run1", Some("a")).unwrap(), mem.detail("run1", Some("a")).unwrap());
        assert_eq!(p.detail("run1", None).unwrap().attempts, vec!["No fixes were applied in this run.".to_string()]);
        assert_eq!(p.run("zz").unwrap_err().sentence(), "no such run");
    }

    #[test]
    fn the_changes_of_a_run_reach_the_port_and_a_refusal_comes_back_in_words() {
        let (mut p, mem, shared) = rig("");
        let id = p.start("f2", false).unwrap();
        assert_eq!(id, "new1");
        p.retry("run2", "b").unwrap();
        p.skip("run2", "b").unwrap();
        p.rerun_from("run2", "a").unwrap();
        p.decide("run1", "b", true).unwrap();
        p.cancel("new1").unwrap();
        assert!(mem.audit().iter().map(|a| a.0.as_str()).collect::<Vec<_>>().starts_with(&["flows.tile.start", "flows.tile.retry"]));
        assert_eq!(p.decide("run1", "b", true).unwrap_err().sentence(), "that step is not waiting for you");
        assert_eq!(p.cancel("new1").unwrap_err().sentence(), "that run is not going on");
        mem.fail_next("the engine is busy");
        assert_eq!(p.flows().unwrap_err().sentence(), "the engine is busy");
        assert!(shared.call("flows", "flows", &json!({})).is_ok(), "the host still answers after a refusal");
    }

    #[test]
    fn a_draft_with_its_places_and_arrows_is_edited_saved_and_published_over_the_wire() {
        let (mut p, mem, _) = rig("");
        let mut d = p.draft("f1").unwrap();
        assert_eq!(d, mem.saved_draft("f1").unwrap());
        assert_eq!((d.steps.len(), d.edges.len(), d.steps[2].y), (3, 2, 220.0));
        assert_eq!(p.kinds().unwrap().len(), 4);
        d.steps[0].props[0].value = "https://example.org/".into();
        d.edges.push(EditEdge { when: "ok".into(), ..EditEdge::new("a", "c") });
        d.graph_edited = true;
        d.steps[2].x = 40.0;
        p.save_draft(&d).unwrap();
        assert_eq!(mem.saved_draft("f1").unwrap(), d, "what was sent is what was kept");
        d.edges.push(EditEdge::new("a", "zz"));
        assert!(p.save_draft(&d).unwrap_err().sentence().contains("not a step"));
        assert_eq!(p.publish("f1").unwrap(), 4);
        mem.set_agent_changes("f1", vec!["added a step".into()]);
        assert_eq!(p.agent_changes("f1").unwrap(), vec!["added a step".to_string()]);
        assert!(p.draft("zz").is_err());
    }

    // F-SDK-8404 meta: the triggers, inputs and outputs of a flow cross the wire both ways (a port that holds none sends none and `held` stays false)
    #[test]
    fn the_triggers_inputs_and_outputs_of_a_draft_cross_the_wire_both_ways() {
        use iyakki_ui_sdk::flows::{FlowMeta, FlowParam, FlowTrigger};
        let (mut p, mem, _) = rig("");
        assert!(!p.draft("f1").unwrap().meta.held, "the memory port holds none");
        let mut d = mem.saved_draft("f1").unwrap();
        d.meta = FlowMeta {
            held: true,
            triggers: vec![FlowTrigger { id: "t1".into(), kind: "cron".into(), detail: "0 7 * * *".into(), enabled: false }],
            inputs: vec![FlowParam { name: "city".into(), ty: "text".into(), required: true, default: "Rome".into(), description: "where".into() }],
            outputs: vec![FlowParam { name: "report".into(), ty: "json".into(), required: false, default: String::new(), description: String::new() }],
        };
        mem.set_draft(d.clone());
        assert_eq!(p.draft("f1").unwrap().meta, d.meta, "read over the wire");
        let mut e = d.clone();
        e.meta.triggers[0].enabled = true;
        e.meta.inputs.push(FlowParam { name: "days".into(), ty: "number".into(), required: false, default: "3".into(), description: String::new() });
        p.save_draft(&e).unwrap();
        assert_eq!(mem.saved_draft("f1").unwrap().meta, e.meta, "written over the wire");
    }

    #[test]
    fn history_roll_back_export_import_templates_new_delete_and_webhooks_travel_too() {
        let (mut p, mem, _) = rig("");
        assert_eq!(p.history("f1").unwrap().iter().map(|v| v.version).collect::<Vec<_>>(), vec![3, 2, 1]);
        assert_eq!(p.rollback("f1", 1).unwrap(), 4);
        let t = p.export("f1").unwrap();
        assert!(t.starts_with("flow Morning report"));
        let id = p.import(&t).unwrap();
        assert!(mem.saved_draft(&id).is_some());
        assert!(p.import("nope").unwrap_err().sentence().contains("not an exported flow"));
        assert_eq!(p.templates().unwrap()[0].needs, vec!["a mail account".to_string()]);
        let made = p.from_template("backup", "").unwrap();
        assert!(mem.saved_draft(&made).is_some());
        let n = p.new_flow("Wire flow").unwrap();
        p.delete_flow(&n).unwrap();
        assert!(mem.saved_draft(&n).is_none());
        assert_eq!(p.delete_flow("f1").unwrap_err().sentence(), "That flow has a run that goes on. Stop it first.");
        assert_eq!(p.hooks(None).unwrap()[0].last, "2 calls, the last 3m ago");
        assert_eq!(p.hooks(Some("f2")).unwrap().len(), 0);
        p.set_hook("h1", false).unwrap();
        assert!(!p.hooks(None).unwrap()[0].enabled);
    }

    #[test]
    fn a_host_that_does_not_know_the_domain_or_answers_badly_gives_a_sentence_not_a_crash() {
        let (mut gone, _, _) = rig("gone");
        assert_eq!(gone.flows().unwrap_err().sentence(), "unknown service");
        let (mut garbled, _, _) = rig("garbled");
        assert_eq!(garbled.runs(None).unwrap_err().sentence(), "the answer was not readable");
        let (mut silent, _, _) = rig("silent");
        assert_eq!(silent.flows().unwrap(), vec![], "an empty answer is an empty list");
        assert!(silent.start("f1", false).unwrap().is_empty());
        let (mut ok, mut mem, _) = rig("");
        assert_eq!(serve(&mut mem, "nope", "{}").unwrap_err(), "unknown method");
        assert!(serve(&mut mem, "flows", "not json").unwrap_err().contains("not JSON"));
        let long = ok.run("zz").unwrap_err();
        assert!(long.sentence().chars().count() <= SENTENCE_CHARS);
    }

    #[test]
    fn every_wire_word_for_a_state_reads_back_as_itself() {
        for s in [RunStatus::Scheduled, RunStatus::Queued, RunStatus::Running, RunStatus::Blocked, RunStatus::Retrying, RunStatus::Healing, RunStatus::Failed, RunStatus::Succeeded, RunStatus::Cancelled] {
            assert_eq!(status_of(status_key(s)), s);
        }
        for s in [StepState::Pending, StepState::Running, StepState::Retrying, StepState::Waiting, StepState::Done, StepState::Failed, StepState::Skipped, StepState::Interrupted, StepState::Cancelled] {
            assert_eq!(state_of(state_key(s)), s);
        }
        for k in [PropKind::Text, PropKind::Number, PropKind::Bool] {
            assert_eq!(kind_of(kind_key(k)), k);
        }
    }

    /// F-SDK-8403 (test first): the calls of lane A2 (settings, webhook make and renew with the secret in the answer of that call only, node updates, fix cards,
    /// the request for the assistant, pictures, the QA report, next runs) travel over the wire and read back as they went in. To remove: delete this test and the
    /// methods under "F-SDK-8403" in `CoreFlows` and `serve`; the port's defaults refuse in words again.
    #[test]
    fn settings_hooks_updates_fixes_pictures_qa_and_next_runs_travel_over_the_wire() {
        use iyakki_ui_sdk::canvas::{Image, ImageFormat};
        use iyakki_ui_sdk::flows::{FixCard, NextRun, NodeUpdate, SettingKind, SettingRow, StepPicture};
        let (mut p, mem, _shared) = rig("");
        mem.set_settings(vec![
            SettingRow { id: "assist".into(), group: "Assist".into(), label: "Assistant".into(), value: "off".into(), hint: "h".into(), kind: SettingKind::Toggle },
            SettingRow { id: "daily".into(), group: "Assist".into(), label: "Per day".into(), value: "3 a day".into(), hint: String::new(), kind: SettingKind::Step },
        ]);
        let rows = p.settings().unwrap();
        assert_eq!((rows.len(), rows[1].kind, rows[0].group.as_str()), (2, SettingKind::Step, "Assist"));
        p.change_setting("assist", true).unwrap();
        p.change_setting("daily", true).unwrap();
        let rows = p.settings().unwrap();
        assert_eq!((rows[0].value.as_str(), rows[1].value.as_str()), ("on", "4 a day"));
        assert_eq!(p.change_setting("zz", true).unwrap_err().sentence(), "no such setting");
        // a webhook: the secret is in the answer of the making call only, never in a list and never in the host's record of calls
        let made = p.create_hook("f1").unwrap();
        assert_eq!((made.id.as_str(), made.flow.as_str()), ("h2", "f1"));
        assert!(made.address().ends_with(&mem.last_secret()) && !mem.last_secret().is_empty());
        assert!(format!("{made:?}").find("whsec").is_none());
        let again = p.regenerate_hook("h1").unwrap();
        assert!(again.address().ends_with(&mem.last_secret()) && again.address() != made.address());
        let listed = format!("{:?}", p.hooks(None).unwrap());
        assert!(!listed.contains("whsec"), "a list never carries a secret");
        let open = p.hook_open("h1").unwrap();
        assert!(open.iter().all(|l| !l.contains("whsec")));
        assert_eq!(p.regenerate_hook("zz").unwrap_err().sentence(), "no such webhook");
        // node updates
        mem.set_node_updates("f1", vec![
            NodeUpdate { step: "a".into(), title: "Fetch".into(), kind: "http".into(), to_version: 2, waiting: 1, going: 0, compatible: true },
            NodeUpdate { step: "b".into(), title: "Mail".into(), kind: "mail".into(), to_version: 3, waiting: 0, going: 2, compatible: false },
        ]);
        assert_eq!(p.node_updates("f1").unwrap().len(), 2);
        assert!(p.apply_node_update("f1", Some("b")).unwrap_err().sentence().contains("needs your look"));
        let said = p.apply_node_update("f1", None).unwrap();
        assert!(!said.is_empty());
        assert_eq!(p.node_updates("f1").unwrap().len(), 1);
        // fixes and the request for the assistant
        mem.set_fix_cards("run1", vec![FixCard { id: "c1".into(), step: "a".into(), diagnosis: "timeout".into(), proposal: "wait longer".into() }]);
        assert_eq!(p.fix_cards("run1").unwrap()[0].proposal, "wait longer");
        p.decide_fix("run1", "c1", true).unwrap();
        assert!(p.fix_cards("run1").unwrap().is_empty());
        assert_eq!(p.decide_fix("run1", "c1", true).unwrap_err().sentence(), "no such fix");
        assert!(p.ask_fix("run1").unwrap().contains("propose a fix"));
        // pictures (the bytes come back as they went in), the QA report, the next runs
        let img = Image { format: ImageFormat::Rgba, width: 2, height: 1, seq: 7, data: std::sync::Arc::new(vec![1, 2, 3, 255, 4, 5, 6, 255]) };
        mem.set_pictures("run1", "a", vec![StepPicture { label: "after".into(), image: img.clone() }]);
        let pics = p.pictures("run1", "a").unwrap();
        assert_eq!((pics[0].label.as_str(), pics[0].image.clone()), ("after", img));
        assert!(p.pictures("run1", "zz").unwrap().is_empty());
        mem.set_qa_report("run1", vec!["3 of 3 checks passed".into()]);
        assert_eq!(p.qa_report("run1").unwrap(), vec!["3 of 3 checks passed".to_string()]);
        assert_eq!(p.qa_report("run2").unwrap_err().sentence(), "This run has no QA report.");
        mem.set_next_runs(vec![NextRun { flow_id: "f1".into(), flow_name: "Morning".into(), trigger: "every day".into(), when: "in 3h".into() }]);
        assert_eq!(p.next_runs().unwrap()[0].when, "in 3h");
    }
}
