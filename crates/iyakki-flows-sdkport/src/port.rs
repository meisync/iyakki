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
use iyakki_flows_model::port::{FlowsAssistPort, FlowsChannelPort, FlowsDraftsPort, FlowsHooksPort, FlowsMetaPort, FlowsRunsPort};
use crate::text::{ago_text, dur_text};
use iyakki_flow::engine::{ApplyScope, CardDecision};
use iyakki_flows_model::hookview::HookOpts;
use iyakki_ui_sdk::flows::{FlowMeta, FlowParam, FlowTrigger, NEW_TRIGGER_KINDS, MAX_NEXT, NextRun, FixCard, HookMade, NodeUpdate, SettingKind, SettingRow, MAX_CARDS, MAX_SETTINGS, MAX_UPDATES, EditEdge, EditStep, FlowDraft, StepPicture, FlowRow, FlowsError, FlowsPort, HookRow, KindRow, Prop, PropKind, RunPage, RunRow, RunStatus, StepDetail, StepRow, StepState, TemplateRow, VersionRow, MAX_EXPORT, MAX_HOOKS, MAX_KINDS, MAX_LINES, MAX_TEMPLATES, MAX_VALUE, MAX_VERSIONS};

use crate::jobs::JobsPort;

/// A time ahead in words: `in 3 min`, `in 2 h`, `in 4 d`.
fn in_text(secs: i64) -> String {
    match secs {
        s if s < 60 => "in under a minute".to_string(),
        s if s < 3600 => format!("in {} min", s / 60),
        s if s < 86_400 => format!("in {} h", s / 3600),
        s => format!("in {} d", s / 86_400),
    }
}

/// Minutes after midnight as `HH:MM`.
fn hm(m: u32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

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
    iyakki_ui_sdk::flows::is_credential_name(key)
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
                nested_props(o, "", &mut props);
            }
            props.extend(policy_props(n));
            EditStep { id: n.id.clone(), kind: n.kind.clone(), name: n.name.clone(), props, x: n.pos.x, y: n.pos.y }
        })
        .collect();
    let edges = flow.edges.iter().map(|e| EditEdge { from: e.from.clone(), to: e.to.clone(), port: e.port.clone(), when: e.when.clone() }).collect();
    FlowDraft { id: flow.id.clone(), name: flow.name.clone(), steps, branching: !is_chain(flow), version, edges, graph_edited: false, meta: meta_of(flow) }
}

// ---- F-SDK-8404 meta: the triggers, inputs and outputs of a flow in the editor's draft. To remove: this block, `meta_of`'s use, the call in `apply_draft` and `port_meta_tests.rs`.

/// What a trigger waits for, in plain words for the list (a webhook's path is a secret and is never given; the person finds the hook on the webhooks page).
fn trigger_detail(k: &iyakki_flow::model::TriggerKind) -> String {
    use iyakki_flow::model::TriggerKind as K;
    match k {
        K::Cron { expr, .. } => expr.clone(),
        K::Interval { every_s, .. } => every_s.to_string(),
        K::Once { at_ms } => at_ms.to_string(),
        K::Calendar { matching } => matching.clone(),
        K::FileChange { path } => path.clone(),
        K::OnFailure { flow } => flow.clone(),
        K::Event { name } => name.clone(),
        K::Manual | K::Chat | K::Webhook { .. } => String::new(),
    }
}

fn param_of(p: &iyakki_flow::model::Param) -> FlowParam {
    let default = match &p.default {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    };
    FlowParam { name: p.name.clone(), ty: p.ty.clone(), required: p.required, default, description: p.description.clone() }
}

fn meta_of(flow: &Flow) -> FlowMeta {
    FlowMeta {
        held: true,
        triggers: flow.triggers.iter().map(|t| FlowTrigger { id: t.id.clone(), kind: t.kind.label().to_string(), detail: trigger_detail(&t.kind), enabled: t.enabled }).collect(),
        inputs: flow.inputs.iter().map(param_of).collect(),
        outputs: flow.outputs.iter().map(param_of).collect(),
    }
}

/// A new trigger's kind from the words the editor gives. Only the kinds in `NEW_TRIGGER_KINDS`; a webhook has a secret and is made on the webhooks page.
fn make_kind(kind: &str, detail: &str) -> Result<iyakki_flow::model::TriggerKind, String> {
    use iyakki_flow::model::TriggerKind as K;
    let d = detail.trim();
    Ok(match kind {
        "manual" => K::Manual,
        "chat" => K::Chat,
        "cron" => {
            iyakki_flow::sched::Cron::parse(d).map_err(|_| format!("`{d}` is not a cron line (minute hour day month weekday)."))?;
            K::Cron { expr: d.to_string(), tz: "local".into() }
        }
        "interval" => match d.parse::<u64>() {
            Ok(n) if n >= 1 => K::Interval { every_s: n, anchor_ms: None },
            _ => return Err("An interval is a whole number of seconds, at least 1.".into()),
        },
        "event" if !d.is_empty() && d.len() <= 80 && d.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) => K::Event { name: d.to_string() },
        "event" => return Err("An event trigger needs the name of the event (letters, digits, . _ -).".into()),
        "webhook" => return Err("A webhook trigger is made on the webhooks page, where its secret is shown once; it cannot be made here.".into()),
        other => return Err(format!("The editor cannot make a trigger of the kind {other}.")),
    })
}

/// The flow's triggers after the draft: a trigger the flow has keeps every setting of its own and only follows the draft's on/off (and, for a cron line, an interval or an event,
/// its words); a new one is made from its kind; one the draft no longer lists is gone.
fn triggers_after(flow: &Flow, want: &[FlowTrigger]) -> Result<Vec<iyakki_flow::model::Trigger>, String> {
    use iyakki_flow::model::{Trigger, TriggerKind as K};
    if want.len() > iyakki_ui_sdk::flows::MAX_META {
        return Err("A flow can have this many triggers at most.".into());
    }
    let mut out: Vec<Trigger> = Vec::new();
    for w in want {
        if w.id.is_empty() || w.id.len() > 40 || !w.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("A trigger's id is letters, digits, - and _.".into());
        }
        if out.iter().any(|t| t.id == w.id) {
            return Err("Two triggers have the same id.".into());
        }
        let t = match flow.triggers.iter().find(|t| t.id == w.id) {
            Some(old) => {
                let mut t = old.clone();
                t.enabled = w.enabled;
                if trigger_detail(&old.kind) != w.detail && old.kind.label() == w.kind {
                    // the words of a trigger the editor can make may be changed; the rest of its settings stay
                    t.kind = match (&old.kind, make_kind(&w.kind, &w.detail)?) {
                        (K::Cron { tz, .. }, K::Cron { expr, .. }) => K::Cron { expr, tz: tz.clone() },
                        (K::Interval { anchor_ms, .. }, K::Interval { every_s, .. }) => K::Interval { every_s, anchor_ms: *anchor_ms },
                        (_, k) if NEW_TRIGGER_KINDS.contains(&w.kind.as_str()) => k,
                        _ => old.kind.clone(),
                    };
                }
                t
            }
            None => {
                let mut t = Trigger::new(&w.id, make_kind(&w.kind, &w.detail)?);
                t.enabled = w.enabled;
                t
            }
        };
        out.push(t);
    }
    Ok(out)
}

/// A list of inputs or outputs after the draft: each name is checked, a default is written in the type the row names.
fn params_after(what: &str, want: &[FlowParam]) -> Result<Vec<iyakki_flow::model::Param>, String> {
    if want.len() > iyakki_ui_sdk::flows::MAX_META {
        return Err(format!("A flow can have this many {what}s at most."));
    }
    let mut out: Vec<iyakki_flow::model::Param> = Vec::new();
    for p in want {
        if !iyakki_ui_sdk::flows::param_name_ok(&p.name) {
            return Err(format!("The name of an {what} is a letter, then letters, digits and _ (at most 40)."));
        }
        if out.iter().any(|o| o.name == p.name) {
            return Err(format!("There is already an {what} called {}.", p.name));
        }
        let d = p.default.trim();
        let default = if d.is_empty() {
            None
        } else {
            Some(match p.ty.as_str() {
                "number" => match d.parse::<f64>() {
                    Ok(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => json!(n as i64),
                    Ok(n) if n.is_finite() => json!(n),
                    _ => return Err(format!("The default of {} must be a number.", p.name)),
                },
                "switch" => match d {
                    "true" => json!(true),
                    "false" => json!(false),
                    _ => return Err(format!("The default of {} must be true or false.", p.name)),
                },
                "json" => serde_json::from_str::<Value>(d).map_err(|_| format!("The default of {} is not valid JSON.", p.name))?,
                _ => Value::String(p.default.clone()),
            })
        };
        out.push(iyakki_flow::model::Param { name: p.name.clone(), ty: p.ty.clone(), required: p.required, default, description: p.description.clone() });
    }
    Ok(out)
}

/// F-SDK-8404 (nested): the settings of a step as the editor's list: text, number and switch values, a group of settings as dotted names (`headers.accept`, at most
/// three parts), a credential only when its value is a vault reference. Lists and anything deeper stay in the flow and are left as they are on save.
fn nested_props(o: &serde_json::Map<String, Value>, prefix: &str, out: &mut Vec<Prop>) {
    for (k, v) in o {
        if prefix.is_empty() && k.starts_with(POLICY_PREFIX) {
            continue;
        }
        let key = format!("{prefix}{k}");
        let (value, kind) = match v {
            Value::Object(g) => {
                if key.split('.').count() < iyakki_ui_sdk::flows::MAX_SETTING_PARTS {
                    nested_props(g, &format!("{key}."), out);
                }
                continue;
            }
            Value::String(t) if hidden_setting(&key) && !iyakki_ui_sdk::flows::is_vault_ref(t) => continue,
            Value::String(t) => (t.chars().take(MAX_VALUE).collect::<String>(), PropKind::Text),
            _ if hidden_setting(&key) => continue,
            Value::Number(x) => (x.to_string(), PropKind::Number),
            Value::Bool(b) => (b.to_string(), PropKind::Bool),
            _ => continue,
        };
        out.push(Prop { key, value, kind });
    }
}

/// F-SDK-8404 (nested): write one setting of the editor into a step's config. A dotted name goes into its group (made when it is not there; a name that goes
/// through a value that is not a group is refused); a credential is only written as a vault reference, and the refusal never repeats the value.
fn put_setting(config: &mut Value, p: &Prop) -> Result<(), String> {
    let parts: Vec<&str> = p.key.split('.').collect();
    if parts.len() > iyakki_ui_sdk::flows::MAX_SETTING_PARTS || parts.iter().any(|x| x.is_empty()) {
        return Err(format!("{} is not a setting name: up to three parts joined by dots, none empty.", p.key));
    }
    if hidden_setting(&p.key) && !(p.kind == PropKind::Text && iyakki_ui_sdk::flows::is_vault_ref(&p.value)) {
        return Err(format!("{} is a credential: give the name of a vault entry (vault:name), never the secret itself.", p.key));
    }
    let (last, groups) = parts.split_last().expect("a name has a part");
    let mut at = config;
    for (i, g) in groups.iter().enumerate() {
        let Some(map) = at.as_object_mut() else { return Err(format!("{} is not a group of settings.", parts[..i].join("."))) };
        at = map.entry(g.to_string()).or_insert_with(|| json!({}));
        if !at.is_object() {
            return Err(format!("{} is not a group of settings.", parts[..=i].join(".")));
        }
    }
    let Some(map) = at.as_object_mut() else { return Err("A group of settings is not an object.".into()) };
    let v = setting_value(map.get(*last), p)?;
    map.insert(last.to_string(), v);
    Ok(())
}

/// F-SDK-8404 (nested): take one dotted setting out of a step's config (the group stays, empty or not).
fn take_setting(config: &mut Value, key: &str) {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, groups)) = parts.split_last() else { return };
    let mut at = config;
    for g in groups {
        match at.get_mut(*g) {
            Some(next) => at = next,
            None => return,
        }
    }
    if let Some(m) = at.as_object_mut() {
        m.remove(*last);
    }
}

/// F-SDK-8404: the editor's names for a step's own policy fields start with this (a step's config never holds a key that does).
const POLICY_PREFIX: &str = "policy_";

/// A step's retry, timeout, error and heal policies as settings of the editor's step, only the ones it has (taking one away takes the policy away).
/// To remove: with `apply_policy`, `POLICY_PREFIX` and `port_policy_tests.rs`.
fn policy_props(n: &Node) -> Vec<Prop> {
    let mut v = Vec::new();
    if let Some(r) = &n.retry {
        v.push(Prop { key: "policy_retry".into(), value: r.attempts.to_string(), kind: PropKind::Number });
    }
    if let Some(t) = n.timeout_ms {
        v.push(Prop { key: "policy_timeout_ms".into(), value: t.to_string(), kind: PropKind::Number });
    }
    if n.on_error == iyakki_flow::model::OnError::Continue {
        v.push(Prop { key: "policy_on_error".into(), value: "continue".into(), kind: PropKind::Text });
    }
    if let Some(h) = &n.heal {
        let word = serde_json::to_value(h.mode).ok().and_then(|x| x.as_str().map(str::to_string)).unwrap_or_default();
        v.push(Prop { key: "policy_heal".into(), value: word, kind: PropKind::Text });
    }
    v
}

/// Write the policy settings of a step into the node's own fields: the attempts change and the backoff stays; a policy with no setting is taken away.
fn apply_policy(node: &mut Node, props: &[Prop]) -> Result<(), String> {
    let find = |k: &str| props.iter().find(|p| p.key == k);
    for p in props.iter().filter(|p| p.key.starts_with(POLICY_PREFIX)) {
        if !matches!(p.key.as_str(), "policy_retry" | "policy_timeout_ms" | "policy_on_error" | "policy_heal") {
            return Err(format!("{} is not a policy: use policy_retry, policy_timeout_ms, policy_on_error or policy_heal.", p.key));
        }
    }
    let number = |p: &Prop| -> Result<u64, String> { p.value.trim().parse::<u64>().map_err(|_| format!("{} must be a whole number.", p.key)) };
    node.retry = match find("policy_retry") {
        None => None,
        Some(p) => {
            let n = number(p)?;
            if n < 1 {
                return Err("policy_retry is the attempts in all: at least 1.".into());
            }
            let mut r = node.retry.take().unwrap_or_default();
            r.attempts = n.min(100) as u32;
            Some(r)
        }
    };
    node.timeout_ms = match find("policy_timeout_ms") {
        None => None,
        Some(p) => {
            let n = number(p)?;
            if n == 0 {
                return Err("policy_timeout_ms must be more than 0 (milliseconds).".into());
            }
            Some(n)
        }
    };
    node.on_error = match find("policy_on_error").map(|p| p.value.trim()) {
        None => iyakki_flow::model::OnError::Fail,
        Some("fail") => iyakki_flow::model::OnError::Fail,
        Some("continue") => iyakki_flow::model::OnError::Continue,
        Some(_) => return Err("policy_on_error is fail or continue.".into()),
    };
    node.heal = match find("policy_heal") {
        None => None,
        Some(p) => {
            let mode: iyakki_flow::model::HealMode = serde_json::from_value(Value::String(p.value.trim().to_string())).map_err(|_| "policy_heal is off, suggest, auto_fix_simple or always_ask.".to_string())?;
            let mut h = node.heal.take().unwrap_or_else(|| serde_json::from_value(json!({})).expect("a heal policy with every default"));
            h.mode = mode;
            Some(h)
        }
    };
    Ok(())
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
        apply_policy(&mut node, &s.props)?;
        // F-SDK-8404: a setting the editor showed and the person took away is taken out of the config (what the editor never showed stays)
        let mut shown = Vec::new();
        if let Some(o) = node.config.as_object() {
            nested_props(o, "", &mut shown);
        }
        for gone in shown.iter().filter(|x| !s.props.iter().any(|p| p.key == x.key)) {
            take_setting(&mut node.config, &gone.key);
        }
        for p in s.props.iter().filter(|p| !p.key.starts_with(POLICY_PREFIX)) {
            put_setting(&mut node.config, p)?;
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
    // F-SDK-8404 meta: worked out before anything is written, so a refusal changes nothing
    let meta = if d.meta.held { Some((triggers_after(flow, &d.meta.triggers)?, params_after("input", &d.meta.inputs)?, params_after("output", &d.meta.outputs)?)) } else { None };
    flow.nodes = nodes;
    flow.edges = edges;
    if let Some((t, i, o)) = meta {
        flow.triggers = t;
        flow.inputs = i;
        flow.outputs = o;
    }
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

    // F-SDK-3022: the account's settings, one row each, read from the assistant's book and the outside-message policy; a change goes through the environment's own
    // setters (which write the file and audit like the old tile's) and the port adds its own `flows.tile.setting` line. To remove: delete the settings methods.
    fn settings(&mut self) -> Result<Vec<SettingRow>, FlowsError> {
        let g = self.env.assist_global();
        let p = self.env.msg_policy_get();
        let row = |id: &str, group: &str, label: &str, value: String, hint: &str, kind| SettingRow { id: id.into(), group: group.into(), label: label.into(), value, hint: hint.into(), kind };
        let on = |b: bool| if b { "on".to_string() } else { "off".to_string() };
        let mut v = vec![
            row("assist_on", "Assist", "Assist for every flow", on(g.enabled), "Off: no suggestions and no autopilot anywhere, until you switch it on.", SettingKind::Toggle),
            row("assist_cap", "Assist", "Automatic publishes per day, all flows", format!("{} a day", g.max_publish_per_day), "Left lowers it, Right raises it (0 to 20). Each flow has its own limit too.", SettingKind::Step),
            row("matrix_on", "Assist", "Tell me by Matrix when autopilot publishes or asks", on(g.matrix), "Uses the saved room, or the main room.", SettingKind::Toggle),
            row("quiet_on", "Messages", "Quiet hours for outside messages", on(p.quiet.is_some()), "Messages wait until the quiet hours end; an error goes through.", SettingKind::Toggle),
        ];
        if let Some((a, b)) = p.quiet {
            v.push(row("quiet_start", "Messages", "Quiet hours start", hm(a), "Half an hour at a time.", SettingKind::Step));
            v.push(row("quiet_end", "Messages", "Quiet hours end", hm(b), "Half an hour at a time.", SettingKind::Step));
        }
        v.push(row(
            "escalate_after",
            "Messages",
            "Ask again in the second room after",
            p.escalate_after_secs.map_or("off".to_string(), |s| format!("{} min", s / 60)),
            "A message that needs you and is not answered in this time goes to the second room. Five minutes at a time; below five is off.",
            SettingKind::Step,
        ));
        v.truncate(MAX_SETTINGS);
        Ok(v)
    }

    fn change_setting(&mut self, id: &str, up: bool) -> Result<(), FlowsError> {
        let g = self.env.assist_global();
        let mut p = self.env.msg_policy_get();
        let half = |m: u32| if up { (m + 30) % 1440 } else { (m + 1440 - 30) % 1440 };
        match id {
            "assist_on" => self.env.assist_set_enabled(up).map_err(err)?,
            "assist_cap" => self.env.assist_set_global_cap(if up { (g.max_publish_per_day + 1).min(20) } else { g.max_publish_per_day.saturating_sub(1) }).map_err(err)?,
            "matrix_on" => self.env.assist_set_matrix(up, &g.matrix_room).map_err(err)?,
            "quiet_on" => {
                p.quiet = if up { Some(p.quiet.unwrap_or((22 * 60, 7 * 60))) } else { None };
                self.env.msg_policy_set(p).map_err(err)?;
            }
            "quiet_start" | "quiet_end" => {
                let (a, b) = p.quiet.ok_or_else(|| FlowsError::new("Quiet hours are off."))?;
                p.quiet = Some(if id == "quiet_start" { (half(a), b) } else { (a, half(b)) });
                self.env.msg_policy_set(p).map_err(err)?;
            }
            "escalate_after" => {
                let now = p.escalate_after_secs.unwrap_or(0);
                let next = if up { now + 300 } else { now.saturating_sub(300) };
                p.escalate_after_secs = if next < 300 { None } else { Some(next.min(iyakki_flows_model::channel::MAX_ESCALATE_SECS)) };
                self.env.msg_policy_set(p).map_err(err)?;
            }
            _ => return Err(FlowsError::new("no such setting")),
        }
        self.audit("setting", &format!("{id} {}", if up { "up" } else { "down" }));
        Ok(())
    }

    // F-SDK-3022: a webhook is made signed, with the engine's defaults for the rest; the secret in the answer is handed on and never kept or audited here.
    fn create_hook(&mut self, flow: &str) -> Result<HookMade, FlowsError> {
        let who = self.env.who();
        let c = self.env.hook_create(flow, &HookOpts { signed: true, ..Default::default() }, &who).map_err(err)?;
        self.audit("hook_new", &c.id);
        Ok(HookMade::new(&c.id, &c.flow, &c.path, c.secret.as_deref().unwrap_or("")))
    }

    fn regenerate_hook(&mut self, hook: &str) -> Result<HookMade, FlowsError> {
        let who = self.env.who();
        let c = self.env.hook_regenerate(hook, &who).map_err(err)?;
        self.audit("hook_renew", &c.id);
        Ok(HookMade::new(&c.id, &c.flow, &c.path, c.secret.as_deref().unwrap_or("")))
    }

    fn hook_open(&mut self, hook: &str) -> Result<Vec<String>, FlowsError> {
        let h = self.env.hook_views(None).into_iter().find(|h| h.id == hook).ok_or_else(|| FlowsError::new("no such webhook"))?;
        let now = now_ms() / 1000;
        Ok(vec![
            format!("Address: /hooks/{}/ (the secret part is not shown; make a new secret to see one)", h.id),
            format!("Flow: {} ({})", h.flow_name, h.flow),
            h.line(now),
            format!("Signed: {}", if h.signed { "yes" } else { "no" }),
            format!("Made {}, secret renewed {}", ago_text(now_ms() - h.created * 1000), if h.rotated == 0 { "never".to_string() } else { ago_text(now_ms() - h.rotated * 1000) }),
        ])
    }

    // F-SDK-3023: the engine's list of steps with a newer kind version; a step's name comes from the flow's draft.
    fn node_updates(&mut self, flow: &str) -> Result<Vec<NodeUpdate>, FlowsError> {
        let f = self.env.get_draft(flow).ok_or_else(|| FlowsError::new("no such flow"))?;
        Ok(self
            .env
            .node_updates(flow)
            .into_iter()
            .take(MAX_UPDATES)
            .map(|u| {
                let n = f.node(&u.node);
                NodeUpdate { title: n.map(|n| if n.name.is_empty() { n.id.clone() } else { n.name.clone() }).unwrap_or_else(|| u.node.clone()), kind: n.map(|n| n.kind.clone()).unwrap_or_default(), step: u.node, to_version: u.to_version, waiting: u.scheduled.len() as u32, going: u.running.len() as u32, compatible: u.compatible }
            })
            .collect())
    }

    fn apply_node_update(&mut self, flow: &str, step: Option<&str>) -> Result<String, FlowsError> {
        let who = self.env.who();
        let list = self.env.node_updates(flow);
        let todo: Vec<_> = match step {
            Some(s) => list.into_iter().filter(|u| u.node == s).collect(),
            None => list.into_iter().filter(|u| u.compatible).collect(),
        };
        if todo.is_empty() {
            return Err(FlowsError::new("There is no such update."));
        }
        let (mut updated, mut pending, mut skipped) = (0usize, 0usize, 0usize);
        for u in &todo {
            let r = self.env.apply_node_update(flow, &u.node, ApplyScope::Both, &who, false).map_err(err)?;
            updated += r.scheduled_updated.len();
            pending += r.running_pending.len();
            skipped += r.skipped_started.len() + r.skipped_incompatible.len();
        }
        self.audit("node_update", &format!("{flow} {}", step.unwrap_or("all")));
        Ok(format!("Updated {} step(s): {updated} waiting runs now use the new version, {pending} going runs take it at the step's next boundary, {skipped} were left as they are.", todo.len()))
    }

    // F-SDK-3024: the proposed fixes are the run's open heal cards; approving or rejecting is the engine's own card decision. `ask_fix` stays the default (a refusal in
    // words) until the failure's request can be handed to the assistant conversation: row F-SDK-8402.
    fn fix_cards(&mut self, run: &str) -> Result<Vec<FixCard>, FlowsError> {
        let r = self.env.get_run(run).ok_or_else(|| FlowsError::new("no such run"))?;
        Ok(r.open_cards()
            .into_iter()
            .take(MAX_CARDS)
            .map(|c| FixCard {
                id: c.id.clone(),
                step: c.node.clone(),
                diagnosis: c.diagnosis.chars().take(300).collect(),
                proposal: c.patch.as_ref().map_or("The assistant is still looking.".to_string(), |p| if p.reason.is_empty() { format!("change {} setting(s) of step {}", p.ops.len(), p.node) } else { p.reason.chars().take(300).collect() }),
            })
            .collect())
    }

    fn decide_fix(&mut self, run: &str, card: &str, approve: bool) -> Result<(), FlowsError> {
        let by = self.env.who();
        let d = if approve { CardDecision::Approve { by } } else { CardDecision::Reject { by, note: String::new() } };
        self.env.card_decide(run, card, d).map_err(err)?;
        self.audit("fix", &format!("{run} {card} {}", if approve { "approve" } else { "reject" }));
        Ok(())
    }

    // F-SDK-3024: the request for the assistant is the engine's own redacted summary of the failure (the step, the error, the last log lines, the names of the inputs and
    // never their values); a run that stopped on a permission only the person can give is refused in words (the assistant cannot switch that on).
    fn ask_fix(&mut self, run: &str) -> Result<String, FlowsError> {
        let r = self.env.get_run(run).ok_or_else(|| FlowsError::new("no such run"))?;
        let f = iyakki_flows_model::failfix::failure_of(&r).ok_or_else(|| FlowsError::new("That run did not fail."))?;
        if f.needs_person {
            return Err(FlowsError::new("This needs a permission or a choice only you can give: open the flow's settings. The assistant cannot switch it on."));
        }
        self.audit("ask_fix", run);
        Ok(f.request(1))
    }

    // F-SDK-7601: the next run of each published flow's schedules, soonest first.
    fn next_runs(&mut self) -> Result<Vec<NextRun>, FlowsError> {
        let now = now_ms() / 1000;
        let mut v: Vec<(i64, NextRun)> = Vec::new();
        for f in self.env.summaries() {
            let Some(flow) = self.env.published(&f.id) else { continue };
            for (trigger, at) in self.env.next_runs(&flow, 1) {
                v.push((at, NextRun { flow_id: f.id.clone(), flow_name: f.name.clone(), trigger, when: in_text(at - now) }));
            }
        }
        v.sort_by_key(|x| x.0);
        Ok(v.into_iter().map(|x| x.1).take(MAX_NEXT).collect())
    }

    // F-SDK-8401: the pictures of a step, read and made small by the core (`step_pictures`); the page draws them under their file names.
    fn pictures(&mut self, run: &str, step: &str) -> Result<Vec<StepPicture>, FlowsError> {
        Ok(self.env.step_pictures(run, step).iter().filter_map(picture_of).take(iyakki_ui_sdk::flows::MAX_PICTURES).collect())
    }

    // F-SDK-3025: the QA report as lines, from the engine's own report builder (its picture lines name the files; `pictures` draws them).
    fn qa_report(&mut self, run: &str) -> Result<Vec<String>, FlowsError> {
        let r = self.env.get_run(run).ok_or_else(|| FlowsError::new("no such run"))?;
        let rep = iyakki_flow::report::build(&r);
        if rep.nodes.is_empty() {
            return Err(FlowsError::new("This run has no QA report."));
        }
        let mut out = vec![format!("QA report: {} · run {} · {}", if rep.passed { "PASSED" } else if rep.status == "failed" { "FAILED" } else { "NOT FINISHED" }, rep.run_id, dur_text(rep.duration_ms))];
        let s = &rep.summary;
        out.push(format!("{} steps: {} done, {} failed, {} skipped · {} checks, {} failed ({} soft) · {} pictures · {} console errors", s.nodes, s.succeeded, s.failed, s.skipped, s.checks, s.checks_failed, s.soft_failed, s.screenshots, s.console_errors));
        for n in &rep.nodes {
            out.push(format!("[{}] {} ({}) {}", n.state, n.title, n.kind, dur_text(n.duration_ms)));
            if let Some(a) = &n.assertion {
                out.push(format!("    check {}: {}", if a["passed"].as_bool() == Some(true) { "passed" } else { "FAILED" }, a["message"].as_str().unwrap_or("")));
            }
            if !n.error.is_empty() {
                out.push(format!("    {}", n.error));
            }
            for e in &n.console_errors {
                out.push(format!("    console {e}"));
            }
            for p in &n.screenshots {
                out.push(format!("    picture {}", p.rsplit('/').next().unwrap_or(p)));
            }
        }
        out.push(rep.note.clone());
        out.truncate(MAX_LINES);
        Ok(out)
    }
}

/// F-SDK-8401: one picture of the core's answer as the SDK's image (plain RGBA); `None` for a picture that is not well formed or over the SDK's limits.
/// To remove: with `pictures` of `CoreFlowsPort`.
fn picture_of(s: &iyakki_flow::report::StepShot) -> Option<StepPicture> {
    let image = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: s.width, height: s.height, seq: 1, data: Arc::new(s.rgba.clone()) };
    image.check().ok()?;
    Some(StepPicture { label: s.name.clone(), image })
}

#[cfg(test)]
#[path = "port_policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
#[path = "port_nested_tests.rs"]
mod nested_tests;

#[cfg(test)]
#[path = "port_meta_tests.rs"]
mod meta_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_flow::model::{Attempt, NodeRun};
    use iyakki_flow::report::StepShot;

    #[test]
    fn a_picture_of_the_core_becomes_an_sdk_image_under_its_file_name_and_a_damaged_one_is_dropped() {
        let ok = StepShot { name: "login.png".into(), width: 2, height: 1, rgba: vec![1, 2, 3, 255, 4, 5, 6, 255] };
        let p = picture_of(&ok).expect("a well formed picture");
        assert_eq!((p.label.as_str(), p.image.width, p.image.height, p.image.data.len()), ("login.png", 2, 1, 8));
        assert!(picture_of(&StepShot { rgba: vec![1, 2, 3], ..ok.clone() }).is_none(), "the bytes do not fit the size");
        assert!(picture_of(&StepShot { width: 0, ..ok }).is_none());
    }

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

    // F-SDK-1542 (added 2026-12-02): the assistant's `move_step` op (flow_edit) and the editor's Up and Down end in the same flow. To remove: delete this test and the op in
    // iyakki-flows-model/src/spec.rs.
    #[test]
    fn the_assistants_move_step_op_and_the_editors_up_and_down_give_the_same_flow_and_a_branching_flow_is_refused_in_the_editors_words() {
        let three = || {
            let mut f = two_step_flow();
            f.nodes.push(Node::new("c", "log", json!({})));
            f.edges.push(Edge { from: "b".into(), port: "out".into(), to: "c".into(), when: String::new() });
            f
        };
        // the screen: swap the two steps in the draft and save it (what Up on step b does)
        let mut by_screen = three();
        let mut d = draft_of(&by_screen, 0);
        d.steps.swap(0, 1);
        apply_draft(&mut by_screen, &d, &Registry::builtin()).unwrap();
        // the tool: the same move as an op
        let mut by_tool = three();
        let done = iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "b", "by": -1})]).unwrap();
        assert_eq!(done, vec!["moved step b earlier".to_string()]);
        let order = |f: &Flow| f.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        let chain = |f: &Flow| f.edges.iter().map(|e| (e.from.clone(), e.to.clone())).collect::<Vec<_>>();
        assert_eq!(order(&by_tool), vec!["b", "a", "c"]);
        assert_eq!(order(&by_tool), order(&by_screen));
        assert_eq!(chain(&by_tool).len(), chain(&by_screen).len());
        for e in chain(&by_screen) {
            assert!(chain(&by_tool).contains(&e), "{e:?} in {:?}", chain(&by_tool));
        }
        // and later, down by one again
        iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "b", "by": 1})]).unwrap();
        assert_eq!(order(&by_tool), vec!["a", "b", "c"]);
        // the ends have nowhere to go, an unknown step and a step that goes nowhere are refused in words
        let e = iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "a", "by": -1})]).unwrap_err();
        assert!(e.contains("already the first"), "{e}");
        let e = iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "c", "by": 1})]).unwrap_err();
        assert!(e.contains("already the last"), "{e}");
        assert!(iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "zz", "by": 1})]).unwrap_err().contains("no node"));
        assert!(iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "move_step", "id": "a", "by": 0})]).unwrap_err().contains("`by`"));
        // a flow that branches keeps its order with its arrows, as the editor says
        let mut branching = three();
        branching.edges.push(Edge { from: "a".into(), port: "out".into(), to: "c".into(), when: String::new() });
        let e = iyakki_flows_model::spec::apply_ops(&mut branching, &[json!({"op": "move_step", "id": "b", "by": 1})]).unwrap_err();
        assert!(e.contains("branches"), "{e}");
    }

    // F-SDK-1542 (added 2026-12-02): the screen's Rename, Change a setting and Delete step against the assistant's update_node and remove_node ops: the same flow comes out.
    // To remove: delete this test.
    #[test]
    fn rename_change_a_setting_and_delete_give_the_same_flow_from_the_screen_and_from_the_assistants_ops() {
        let nodes = |f: &Flow| f.nodes.iter().map(|n| (n.id.clone(), n.name.clone(), n.config.clone())).collect::<Vec<_>>();
        // screen: rename step a, change its url, then delete step b (an editor save of the changed draft)
        let mut by_screen = two_step_flow();
        let mut d = draft_of(&by_screen, 0);
        d.steps[0].name = "Read".into();
        d.steps[0].props.iter_mut().find(|p| p.key == "url").unwrap().value = "https://y.test/".into();
        d.steps.remove(1);
        apply_draft(&mut by_screen, &d, &Registry::builtin()).unwrap();
        // assistant: the same three changes as ops
        let mut by_tool = two_step_flow();
        iyakki_flows_model::spec::apply_ops(&mut by_tool, &[json!({"op": "update_node", "id": "a", "name": "Read", "config": {"url": "https://y.test/"}}), json!({"op": "remove_node", "id": "b"})]).unwrap();
        assert_eq!(nodes(&by_tool), nodes(&by_screen));
        assert_eq!(by_tool.edges.len(), by_screen.edges.len());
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
