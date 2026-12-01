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
use iyakki_ui_sdk::flows::{EditEdge, EditStep, FlowDraft, FlowRow, FlowsError, FlowsPort, HookRow, KindRow, Prop, PropKind, RunPage, RunRow, RunStatus, StepDetail, StepRow, StepState, TemplateRow, VersionRow};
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
    })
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
        _ => return Err("unknown method".into()),
    };
    Ok(match out {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e.sentence()}).to_string(),
    })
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
}
