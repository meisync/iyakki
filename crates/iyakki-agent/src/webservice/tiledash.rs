//! The `dash` domain of the browser tile host (F-SDK-2107): what the DASH tile (`iyakki-app-dash`, the wire is written in its `core_port.rs`) asks of the core, answered over the
//! SDK's `DashPort`: the person's boards, opening one, the open board with the state of every panel, the time range, a refresh, closing and the data sources. The answers are the
//! plain data of `iyakki_ui_sdk::dash` (a panel's `Body` is what the chart widget draws), so the host side is the same trait the shell's port implements and a made-up port
//! (`MemDash`) can stand in for the machine in a test. A query's refusal is the data source's own sentence. The data source form and the editing of boards (spec, save, create, delete, templates, import, export, panel CSV, shares; F-SDK-9903) are served: the person's yes is the app's own card, the host writes an audit line by call and id and never what the person typed.
//!
//! A machine that has no real dashboard port (the default of [`super::deps::Extras::tile_domain`]) refuses each call in words and the tile says so on its page.

use super::tiledomain::{args, lock, text, TileDomain};
use iyakki_ui_sdk::dash::{Body, BoardSpec, Cell, DashError, DashPort, DashTone, PanelSpec, PanelState, ShareRow, SourceDraft, SourceFieldKind, SourceRepair, SourceState, Step, Unit, VarKind, VarSpec, Visual, MAX_PANELS, MAX_SHARES, MAX_VARS};
use serde_json::{json, Value};
use std::sync::Mutex;

const VISUALS: [(Visual, &str); 11] = [
    (Visual::Line, "line"),
    (Visual::Area, "area"),
    (Visual::Bar, "bar"),
    (Visual::Stat, "stat"),
    (Visual::Gauge, "gauge"),
    (Visual::Table, "table"),
    (Visual::StackedBar, "stacked_bar"),
    (Visual::Pie, "pie"),
    (Visual::Donut, "donut"),
    (Visual::Heatmap, "heatmap"),
    (Visual::Text, "text"),
];

const UNITS: [(Unit, &str); 7] = [
    (Unit::None, "none"),
    (Unit::Percent, "percent"),
    (Unit::Percent01, "percent01"),
    (Unit::Bytes, "bytes"),
    (Unit::BytesPerSec, "bytes_per_sec"),
    (Unit::Seconds, "seconds"),
    (Unit::Millis, "millis"),
];

fn word<T: Copy + PartialEq>(table: &[(T, &'static str)], v: T) -> &'static str {
    table.iter().find(|(x, _)| *x == v).map_or("", |(_, w)| w)
}

/// A number on the wire: `null` when it is not finite (JSON has no NaN).
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        Value::Null
    }
}

fn body_json(b: &Body) -> Value {
    match b {
        Body::Lines(lines) => json!({ "k": "lines", "lines": lines.iter().map(|l| json!({ "name": l.name, "points": l.points.iter().map(|(t, v)| json!([t, num(*v)])).collect::<Vec<_>>(), "right": l.right })).collect::<Vec<_>>() }),
        Body::Bars(bars) => json!({ "k": "bars", "bars": bars.iter().map(|(n, v)| json!([n, num(*v)])).collect::<Vec<_>>() }),
        Body::Stat { value, caption } => json!({ "k": "stat", "value": num(*value), "caption": caption }),
        Body::Gauge { value, min, max } => json!({ "k": "gauge", "value": num(*value), "min": num(*min), "max": num(*max) }),
        Body::Table { columns, rows } => json!({ "k": "table", "columns": columns, "rows": rows }),
        Body::Text(t) => json!({ "k": "text", "text": t }),
        Body::Empty => json!({ "k": "empty" }),
    }
}

fn tone_word(t: DashTone) -> &'static str {
    t.word()
}

fn failed(e: DashError) -> String {
    match e {
        DashError::Refused(s) => json!({ "error": s }).to_string(),
        DashError::Unavailable => json!({ "error": "Dashboards are not available here.", "unavailable": true }).to_string(),
    }
}

fn done(r: Result<(), DashError>) -> String {
    match r {
        Ok(()) => json!({}).to_string(),
        Err(e) => failed(e),
    }
}

/// The wire form of a board as the editor holds it (F-SDK-9903): one JSON object, the words of the visuals and units as in `board`, a cell as `[x, y, w, h]`.
fn spec_json(b: &BoardSpec) -> Value {
    json!({
        "id": b.id, "title": b.title, "description": b.description, "refresh_s": b.refresh_s, "default_source": b.default_source,
        "variables": b.variables.iter().map(|v| json!({
            "name": v.name, "label": v.label, "current": v.current, "multi": v.multi,
            "kind": match &v.kind {
                VarKind::Custom(c) => json!({ "k": "custom", "choices": c }),
                VarKind::Interval(c) => json!({ "k": "interval", "choices": c }),
                VarKind::Query { source, query } => json!({ "k": "query", "source": source, "query": query }),
            },
        })).collect::<Vec<_>>(),
        "panels": b.panels.iter().map(|p| json!({
            "id": p.id, "title": p.title, "visual": word(&VISUALS, p.visual), "unit": word(&UNITS, p.unit), "source": p.source, "query": p.query,
            "cell": [p.cell.x, p.cell.y, p.cell.w, p.cell.h],
            "min": p.min.map_or(Value::Null, num), "max": p.max.map_or(Value::Null, num),
            "steps": p.steps.iter().map(|s| json!({ "value": num(s.value), "tone": tone_word(s.tone) })).collect::<Vec<_>>(),
            "text": p.text,
        })).collect::<Vec<_>>(),
    })
}

fn strs(v: Option<&Value>, max: usize) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(max).collect()).unwrap_or_default()
}

/// A board as the tile sent it. Every list is cut a little over its limit so the port can refuse it in a sentence and a huge body costs nothing; an unknown word of a
/// visual or a unit is the plain one (the port's own checks decide what is valid).
fn spec_of(a: &Value) -> BoardSpec {
    let panel = |p: &Value| {
        let g = |i: usize| p.get("cell").and_then(Value::as_array).and_then(|c| c.get(i)).and_then(Value::as_i64).unwrap_or(0).clamp(-10_000, 10_000) as i32;
        let visual = VISUALS.iter().find(|(_, w)| *w == text(p, "visual")).map_or(Visual::Text, |(v, _)| *v);
        let mut s = PanelSpec::new(text(p, "id"), text(p, "title"), visual);
        s.unit = UNITS.iter().find(|(_, w)| *w == text(p, "unit")).map_or(Unit::None, |(u, _)| *u);
        s.source = text(p, "source").into();
        s.query = text(p, "query").into();
        s.cell = Cell { x: g(0), y: g(1), w: g(2), h: g(3) };
        s.min = p.get("min").and_then(Value::as_f64);
        s.max = p.get("max").and_then(Value::as_f64);
        s.steps = p.get("steps").and_then(Value::as_array).map(|a| a.iter().take(16).map(|st| Step { value: st.get("value").and_then(Value::as_f64).unwrap_or(f64::NAN), tone: DashTone::parse(text(st, "tone")).unwrap_or(DashTone::Accent) }).collect()).unwrap_or_default();
        s.text = text(p, "text").into();
        s
    };
    let var = |v: &Value| {
        let k = v.get("kind").cloned().unwrap_or(Value::Null);
        let kind = match text(&k, "k") {
            "interval" => VarKind::Interval(strs(k.get("choices"), 64)),
            "query" => VarKind::Query { source: text(&k, "source").into(), query: text(&k, "query").into() },
            _ => VarKind::Custom(strs(k.get("choices"), 64)),
        };
        VarSpec { name: text(v, "name").into(), label: text(v, "label").into(), kind, current: strs(v.get("current"), 64), multi: v.get("multi").and_then(Value::as_bool).unwrap_or(false) }
    };
    BoardSpec {
        id: text(a, "id").into(),
        title: text(a, "title").into(),
        description: text(a, "description").into(),
        refresh_s: a.get("refresh_s").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32,
        default_source: text(a, "default_source").into(),
        variables: a.get("variables").and_then(Value::as_array).map(|v| v.iter().take(MAX_VARS + 1).map(var).collect()).unwrap_or_default(),
        panels: a.get("panels").and_then(Value::as_array).map(|v| v.iter().take(MAX_PANELS + 1).map(panel).collect()).unwrap_or_default(),
    }
}

/// Run one call of the tile on a port; the text is the JSON `CoreDash` decodes.
pub fn call_on(port: &mut dyn DashPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "boards" => match port.boards() {
            Ok(rows) => json!({ "boards": rows.iter().map(|b| json!({ "id": b.id, "title": b.title, "panels": b.panels, "shared": b.shared })).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "open" => {
            let r = port.open(text(&a, "id"));
            if r.is_ok() {
                // the name of the board is the person's own; the audit line names the call only
                audit("dash.open", "board");
            }
            done(r)
        }
        "board" => match port.board() {
            None => json!({ "board": Value::Null }).to_string(),
            Some(b) => json!({ "board": {
                "id": b.id, "title": b.title, "description": b.description, "range": b.range,
                "panels": b.panels.iter().map(|p| json!({
                    "id": p.id, "title": p.title, "visual": word(&VISUALS, p.visual), "unit": word(&UNITS, p.unit),
                    "cell": [p.cell.x, p.cell.y, p.cell.w, p.cell.h],
                    "state": match &p.state { PanelState::Loading => json!({ "k": "loading" }), PanelState::Ready => json!({ "k": "ready" }), PanelState::Failed(w) => json!({ "k": "failed", "why": w }) },
                    "body": body_json(&p.body), "notes": p.notes,
                    "steps": p.steps.iter().map(|s| json!({ "value": num(s.value), "tone": tone_word(s.tone) })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            } })
            .to_string(),
        },
        "set_range" => done(port.set_range(text(&a, "range"))),
        "refresh" => {
            port.refresh();
            json!({}).to_string()
        }
        "close" => {
            port.close();
            json!({}).to_string()
        }
        "sources" => match port.sources() {
            Ok(rows) => json!({ "sources": rows.iter().map(|r| json!({
                "id": r.id, "name": r.name, "kind": r.kind, "shared": r.shared,
                "state": match &r.state { SourceState::Unknown => json!({ "k": "unknown" }), SourceState::Ok => json!({ "k": "ok" }), SourceState::Failed(w) => json!({ "k": "failed", "why": w }) },
            })).collect::<Vec<_>>() })
            .to_string(),
            Err(e) => failed(e),
        },
        // F-SDK-8403: the calls added by lane A2 (F-SDK-2107 zone, F-SDK-3030 completion, F-SDK-7600 new secret)
        "zone" => json!({ "minutes": port.zone_offset_min() }).to_string(),
        "complete" => match port.complete(text(&a, "source"), text(&a, "word")) {
            Ok(names) => json!({ "names": names.iter().take(6).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "new_secret" => {
            // the audit line names the call only: the name of the source is the person's own and the secret is used for this call alone
            audit("dash.secret", "new");
            match port.new_secret(text(&a, "name"), text(&a, "secret")) {
                Ok(reference) => json!({ "reference": reference }).to_string(),
                Err(e) => failed(e),
            }
        }
        // F-SDK-9903 (lane S3): the data source form and the calls beside it. The person's yes is the app's own card (Remove and Use this address ask first in the
        // app, the form is the person's own act); the audit line names the call and the id (or the kind of a new source), never a name the person typed, a value or a
        // secret (a secret is a vault reference only, and a refusal never says it back). Without a real port each answers the port's own sentence.
        "source_kinds" => match port.source_kinds() {
            Ok(kinds) => json!({ "kinds": kinds.iter().map(|k| json!({
                "kind": k.kind, "label": k.label, "about": k.about,
                "fields": k.fields.iter().map(|f| {
                    let (t, choices) = match &f.kind {
                        SourceFieldKind::Text => ("text", Vec::new()),
                        SourceFieldKind::Url => ("url", Vec::new()),
                        SourceFieldKind::Path => ("path", Vec::new()),
                        SourceFieldKind::Bool => ("bool", Vec::new()),
                        SourceFieldKind::Number => ("number", Vec::new()),
                        SourceFieldKind::Secret => ("secret", Vec::new()),
                        SourceFieldKind::Choice(c) => ("choice", c.clone()),
                    };
                    json!({ "key": f.key, "label": f.label, "type": t, "choices": choices, "required": f.required, "help": f.help, "default": f.default })
                }).collect::<Vec<_>>(),
            })).collect::<Vec<_>>() })
            .to_string(),
            Err(e) => failed(e),
        },
        "source_draft" => match port.source_draft(text(&a, "id")) {
            Ok(d) => json!({ "draft": { "id": d.id, "kind": d.kind, "name": d.name, "values": d.values, "secrets": d.secrets } }).to_string(),
            Err(e) => failed(e),
        },
        "save_source" => {
            let pairs = |k: &str| -> Vec<(String, String)> {
                a.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).take(64).collect()).unwrap_or_default()
            };
            let d = SourceDraft { id: text(&a, "id").to_string(), kind: text(&a, "kind").to_string(), name: text(&a, "name").to_string(), values: pairs("values"), secrets: pairs("secrets") };
            let r = port.save_source(&d);
            if r.is_ok() {
                audit("dash.source.save", &if d.id.is_empty() { format!("new {}", d.kind) } else { d.id.clone() });
            }
            match r {
                Ok(id) => json!({ "id": id }).to_string(),
                Err(e) => failed(e),
            }
        }
        "remove_source" => {
            let id = text(&a, "id").to_string();
            let r = port.remove_source(&id);
            if r.is_ok() {
                audit("dash.source.remove", &id);
            }
            done(r)
        }
        "test_source" => match port.test_source(text(&a, "id")) {
            Ok(st) => json!({ "state": match &st { SourceState::Unknown => json!({ "k": "unknown" }), SourceState::Ok => json!({ "k": "ok" }), SourceState::Failed(w) => json!({ "k": "failed", "why": w }) } }).to_string(),
            Err(e) => failed(e),
        },
        "repair_plan" => match port.repair_plan(text(&a, "id")) {
            Ok(SourceRepair::None) => json!({ "repair": { "k": "none" } }).to_string(),
            Ok(SourceRepair::UseCluster { from, to }) => json!({ "repair": { "k": "use_cluster", "from": from, "to": to } }).to_string(),
            Ok(SourceRepair::NotInstalled { label, item }) => json!({ "repair": { "k": "not_installed", "label": label, "item": item } }).to_string(),
            Ok(SourceRepair::NoCluster(why)) => json!({ "repair": { "k": "no_cluster", "why": why } }).to_string(),
            Err(e) => failed(e),
        },
        "use_cluster_address" => {
            let id = text(&a, "id").to_string();
            match port.use_cluster_address(&id) {
                Ok(addr) => {
                    audit("dash.source.address", &id);
                    json!({ "address": addr }).to_string()
                }
                Err(e) => failed(e),
            }
        }
        "zone_name" => json!({ "name": port.zone_name() }).to_string(),
        "set_zone_name" => {
            let r = port.set_zone_name(text(&a, "name"));
            if r.is_ok() {
                audit("dash.zone", "set");
            }
            done(r)
        }
        // F-SDK-9903 (lane N3): the editing of boards. The person's yes is the app's own card (Delete and Share ask first in the app; an import, a save and a new board
        // are the person's own act in the editor). The audit line names the call and the board id (`new` for a board that has none yet, the template id for a board made
        // from one), never a title, a pasted text, an account name or a query. Without a real port each answers the port's own sentence.
        "templates" => match port.templates() {
            Ok(rows) => json!({ "templates": rows.iter().map(|t| json!({ "id": t.id, "title": t.title, "kind": t.kind, "about": t.about })).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "spec" => match port.spec(text(&a, "id")) {
            Ok(b) => json!({ "spec": spec_json(&b) }).to_string(),
            Err(e) => failed(e),
        },
        "save" => {
            let b = spec_of(a.get("spec").unwrap_or(&Value::Null));
            match port.save(&b) {
                Ok(id) => {
                    audit("dash.board.save", if b.id.is_empty() { "new" } else { &id });
                    json!({ "id": id }).to_string()
                }
                Err(e) => failed(e),
            }
        }
        "create" => {
            let (t, src) = (text(&a, "template"), text(&a, "source"));
            match port.create(text(&a, "title"), if t.is_empty() { None } else { Some((t, src)) }) {
                Ok(id) => {
                    audit("dash.board.create", &if t.is_empty() { "new".to_string() } else { format!("template {}", t.chars().take(64).collect::<String>()) });
                    json!({ "id": id }).to_string()
                }
                Err(e) => failed(e),
            }
        }
        "delete" => {
            let id = text(&a, "id").to_string();
            let r = port.delete(&id);
            if r.is_ok() {
                audit("dash.board.delete", &id);
            }
            done(r)
        }
        "export" => {
            let id = text(&a, "id").to_string();
            match port.export(&id) {
                Ok(t) => {
                    audit("dash.board.export", &id);
                    json!({ "text": t }).to_string()
                }
                Err(e) => failed(e),
            }
        }
        "import" => match port.import(text(&a, "text")) {
            Ok(id) => {
                audit("dash.board.import", "new");
                json!({ "id": id }).to_string()
            }
            Err(e) => failed(e),
        },
        "panel_csv" => match port.panel_csv(text(&a, "panel")) {
            Ok(t) => json!({ "text": t }).to_string(),
            Err(e) => failed(e),
        },
        "shares" => match port.shares(text(&a, "board")) {
            Ok(rows) => json!({ "shares": rows.iter().map(|r| json!({ "name": r.name, "operator": r.operator })).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "set_shares" => {
            let board = text(&a, "board").to_string();
            let with: Vec<ShareRow> = a.get("with").and_then(Value::as_array).map(|v| v.iter().take(MAX_SHARES + 1).map(|r| ShareRow { name: text(r, "name").into(), operator: r.get("operator").and_then(Value::as_bool).unwrap_or(false) }).collect()).unwrap_or_default();
            let r = port.set_shares(&board, &with);
            if r.is_ok() {
                // who it is shared with is the person's own business: the line names the board and the call
                audit("dash.board.share", &board);
            }
            done(r)
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's DASH domain over a port.
pub struct DashDomain(Mutex<Box<dyn DashPort + Send>>);

impl DashDomain {
    pub fn new(port: Box<dyn DashPort + Send>) -> DashDomain {
        DashDomain(Mutex::new(port))
    }
}

impl TileDomain for DashDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::dash::MemDash;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_boards_the_open_board_with_every_kind_of_panel_and_the_sources_leave_in_the_wire_the_tile_reads() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemDash::demo();
        let b = j(call_on(&mut m, &audit, "boards", "{}"));
        assert!(b["boards"].as_array().unwrap().len() >= 2 && b["boards"][0]["id"].is_string(), "{b}");
        assert_eq!(j(call_on(&mut m, &audit, "board", "{}"))["board"], Value::Null, "none is open yet");
        let id = b["boards"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(j(call_on(&mut m, &audit, "open", &json!({ "id": id }).to_string())), json!({}));
        let board = j(call_on(&mut m, &audit, "board", "{}"));
        let panels = board["board"]["panels"].as_array().unwrap();
        assert!(panels.len() >= 5, "{board}");
        for p in panels {
            for k in ["id", "title", "visual", "unit", "cell", "state", "body", "notes", "steps"] {
                assert!(p.get(k).is_some(), "{k} in {p}");
            }
            assert_eq!(p["cell"].as_array().unwrap().len(), 4);
        }
        let kinds: Vec<&str> = panels.iter().filter_map(|p| p["body"]["k"].as_str()).collect();
        for want in ["lines", "stat", "gauge"] {
            assert!(kinds.contains(&want), "{want} in {kinds:?}");
        }
        assert_eq!(j(call_on(&mut m, &audit, "set_range", r#"{"range":"24h"}"#)), json!({}));
        assert_eq!(j(call_on(&mut m, &audit, "board", "{}"))["board"]["range"], "24h");
        assert!(j(call_on(&mut m, &audit, "set_range", r#"{"range":"3 fortnights"}"#)).get("error").is_some(), "a range that is not one of the eight is refused in words");
        assert!(j(call_on(&mut m, &audit, "sources", "{}"))["sources"].as_array().unwrap().iter().all(|s| s["state"]["k"].is_string()));
        call_on(&mut m, &audit, "refresh", "{}").unwrap();
        call_on(&mut m, &audit, "close", "{}").unwrap();
        assert_eq!(j(call_on(&mut m, &audit, "board", "{}"))["board"], Value::Null);
        assert!(j(call_on(&mut m, &audit, "open", r#"{"id":"no-such-board"}"#))["error"].is_string());
        // the editing of boards is served (F-SDK-9903): a board that is not there is the port's sentence; a call the host does not know is an error
        assert!(j(call_on(&mut m, &audit, "export", r#"{"id":"no-such-board"}"#))["error"].is_string());
        assert!(call_on(&mut m, &audit, "drop_all_boards", "{}").is_err());
        assert!(call_on(&mut m, &audit, "boards", "not json").is_err());
    }

    #[test]
    fn a_number_that_is_not_finite_is_null_on_the_wire_and_an_unavailable_port_says_so() {
        assert_eq!(num(f64::NAN), Value::Null);
        assert_eq!(num(f64::INFINITY), Value::Null);
        assert_eq!(num(1.5), json!(1.5));
        let v: Value = serde_json::from_str(&failed(DashError::Unavailable)).unwrap();
        assert_eq!(v["unavailable"], true);
        let v: Value = serde_json::from_str(&failed(DashError::Refused("No such board.".into()))).unwrap();
        assert_eq!(v, json!({ "error": "No such board." }));
        for (v, w) in VISUALS {
            assert_eq!(word(&VISUALS, v), w);
        }
        for (u, w) in UNITS {
            assert_eq!(word(&UNITS, u), w);
        }
    }

    /// F-SDK-8403 (test first): the three calls of lane A2 that the DASH tile asks over the wire (the time zone of the axis, the completion of the query box and a new
    /// secret kept in the vault) run both ends against each other: the tile's `CoreDash` over the host's `call_on` over the in-memory port. The secret is used for the one
    /// call: the audit line names the call and the name, never the secret, and the answer is the reference only. To remove: delete this test, the three arms in `call_on`
    /// and the three methods in `iyakki-app-dash::core_port` (the port's defaults then say "not available here").
    #[test]
    fn the_zone_the_completion_and_a_new_secret_travel_over_the_wire_and_the_secret_is_never_audited() {
        use iyakki_app_dash::core_port::CoreDash;
        use iyakki_sdk_tile::ports::Shared;
        use std::sync::{Arc, Mutex};
        struct Door {
            port: MemDash,
            audit: Arc<Mutex<Vec<String>>>,
        }
        impl iyakki_sdk_tile::kit::Source for Door {
            fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
                assert_eq!(domain, "dash");
                let log = self.audit.clone();
                call_on(&mut self.port, &move |a: &str, d: &str| log.lock().unwrap().push(format!("{a} {d}")), method, json)
            }
        }
        let mem = MemDash::demo();
        let audit = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut p = CoreDash::new(Shared::new(Door { port: mem.clone(), audit: audit.clone() }));
        mem.set_zone(330);
        assert_eq!(p.zone_offset_min(), 330, "the zone of the person's computer reaches the tile");
        assert_eq!(p.complete("local", "cpu_").unwrap(), vec!["cpu_user", "cpu_system", "cpu_idle"]);
        assert!(p.complete("local", "").unwrap().is_empty(), "no word, no names");
        let r = p.new_secret("My source", "s3cr3t-value").unwrap();
        assert!(r.starts_with("uvault:"), "{r}");
        assert_eq!(mem.vault_value(&r).as_deref(), Some("s3cr3t-value"), "the secret reached the vault");
        assert!(audit.lock().unwrap().iter().all(|l| !l.contains("s3cr3t-value")), "{:?}", audit.lock().unwrap());
        mem.deny_vault("The vault is locked.");
        assert_eq!(format!("{:?}", p.new_secret("x", "y").unwrap_err()), format!("{:?}", DashError::Refused("The vault is locked.".into())));
    }

    /// F-SDK-9300: the browser tile reads and sets the account's own zone through the same two calls (`zone_name`, `set_zone`); an unknown zone is refused in words by the port,
    /// an empty name takes the choice away. To remove: delete this test, the two arms in `call_on` and the two methods in `iyakki-app-dash::core_port`.
    #[test]
    fn the_account_zone_is_read_and_set_over_the_wire_and_a_zone_the_computer_does_not_know_is_refused() {
        use iyakki_app_dash::core_port::CoreDash;
        use iyakki_sdk_tile::ports::Shared;
        struct Door(MemDash);
        impl iyakki_sdk_tile::kit::Source for Door {
            fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
                assert_eq!(domain, "dash");
                call_on(&mut self.0, &|_: &str, _: &str| {}, method, json)
            }
        }
        let mem = MemDash::demo();
        let mut p = CoreDash::new(Shared::new(Door(mem.clone())));
        assert_eq!(p.zone_name(), None, "nothing kept yet");
        p.set_zone_name("Europe/Paris").unwrap();
        assert_eq!(p.zone_name().as_deref(), Some("Europe/Paris"));
        assert_eq!(mem.clone().zone_name().as_deref(), Some("Europe/Paris"), "the port behind the wire kept it");
        assert!(format!("{:?}", p.set_zone_name("Mars/Olympus").unwrap_err()).contains("not a time zone"));
        assert_eq!(p.zone_name().as_deref(), Some("Europe/Paris"), "a refused name changes nothing");
        p.set_zone_name("").unwrap();
        assert_eq!(p.zone_name(), None, "an empty name goes back to the machine's zone");
    }

    /// A door that runs the host's `call_on` over a made-up port and writes the audit lines down (shared by the two board-editing tests, F-SDK-9903).
    struct EditDoor {
        port: MemDash,
        audit: std::sync::Arc<Mutex<Vec<String>>>,
    }
    impl iyakki_sdk_tile::kit::Source for EditDoor {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "dash");
            let log = self.audit.clone();
            call_on(&mut self.port, &move |a: &str, d: &str| log.lock().unwrap().push(format!("{a} {d}")), method, json)
        }
    }

    /// F-SDK-9903 (lane N3, test first): the string-only editing calls travel over the wire: templates, make a board (empty and from a template), export, import, one
    /// panel as CSV, who a board is shared with, and delete. Both ends against each other (`CoreDash` over `call_on` over `MemDash`). The audit line names the call and
    /// the board id (or `new`, the template id, `import`), never a title, a pasted text, an account name or a number of the panel. To remove: this test, the arms
    /// `create` to `set_shares` in `call_on` and the same methods in `iyakki-app-dash::core_port`.
    #[test]
    fn the_board_calls_that_are_only_words_travel_over_the_wire_and_every_write_is_audited_by_id_only() {
        use iyakki_app_dash::core_port::CoreDash;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_ui_sdk::dash::ShareRow;
        use std::sync::Arc;
        let mem = MemDash::demo();
        let audit = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut p = CoreDash::new(Shared::new(EditDoor { port: mem.clone(), audit: audit.clone() }));
        // the templates to start from
        let t = p.templates().unwrap();
        assert!(t.iter().any(|x| x.id == "node-exporter" && x.kind == "prometheus" && !x.about.is_empty()), "{t:?}");
        // an empty board and one from a template; the list has both; the audit does not name the title
        let id = p.create("Zed's secret board", None).unwrap();
        assert!(p.boards().unwrap().iter().any(|b| b.id == id && b.title == "Zed's secret board"));
        let from_t = p.create("Nodes", Some(("node-exporter", "prom"))).unwrap();
        assert_eq!(p.boards().unwrap().iter().find(|b| b.id == from_t).unwrap().panels, 1);
        assert!(p.create("", None).is_err(), "a board needs a title: the port's sentence");
        assert!(p.create("X", Some(("no-such-template", "prom"))).is_err());
        // export and import: the text comes back whole and a pasted text becomes a board of the person's own
        let text = p.export(&from_t).unwrap();
        assert!(text.starts_with("dashboard Nodes"), "{text}");
        let imported = p.import(&text).unwrap();
        assert!(p.boards().unwrap().iter().any(|b| b.id == imported));
        assert!(p.import("not a dashboard").is_err());
        // the numbers of one panel of the open board as CSV
        p.open("this-computer").unwrap();
        let csv = p.panel_csv("disk").unwrap();
        assert!(csv.contains("/home") && csv.contains("34"), "{csv}");
        assert!(p.panel_csv("no-such").is_err());
        // who a board is shared with
        assert!(p.shares(&id).unwrap().is_empty());
        p.set_shares(&id, &[ShareRow { name: "amina".into(), operator: true }, ShareRow { name: "joe".into(), operator: false }]).unwrap();
        assert_eq!(p.shares(&id).unwrap(), vec![ShareRow { name: "amina".into(), operator: true }, ShareRow { name: "joe".into(), operator: false }]);
        assert!(p.set_shares("empty", &[]).is_err(), "a board shared with the person is not theirs to share");
        // delete: a board of their own goes, one shared with them is refused in words
        p.delete(&id).unwrap();
        assert!(!p.boards().unwrap().iter().any(|b| b.id == id));
        assert!(format!("{:?}", p.delete("empty").unwrap_err()).contains("only its owner"));
        // the audit lines: the call and the id, nothing the person typed
        let lines = audit.lock().unwrap().clone();
        for want in ["dash.board.create new".to_string(), "dash.board.create template node-exporter".to_string(), format!("dash.board.export {from_t}"), "dash.board.import new".to_string(), format!("dash.board.share {id}"), format!("dash.board.delete {id}")] {
            assert!(lines.iter().any(|l| *l == want), "missing `{want}` in {lines:?}");
        }
        for l in &lines {
            assert!(!l.contains("Zed") && !l.contains("amina") && !l.contains("joe") && !l.contains("Nodes"), "nothing typed in the audit: {l}");
        }
    }

    /// F-SDK-9903 (lane N3, test first): a board as the editor holds it (`spec`) and saving it (`save`) travel over the wire: the panels with their source, query, cell,
    /// bounds, steps and text, and the variables of each kind. A board that is not valid is the port's sentence and nothing is written. The audit names the id (or `new`).
    /// To remove: this test, the arms `spec` and `save` in `call_on` and the same methods in `iyakki-app-dash::core_port`.
    #[test]
    fn a_board_as_the_editor_holds_it_travels_over_the_wire_and_saving_it_is_audited_by_id() {
        use iyakki_app_dash::core_port::CoreDash;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_ui_sdk::dash::{BoardSpec, Cell, DashTone, PanelSpec, Step, Unit, VarKind, VarSpec, Visual};
        use std::sync::Arc;
        let mem = MemDash::demo();
        let audit = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut p = CoreDash::new(Shared::new(EditDoor { port: mem.clone(), audit: audit.clone() }));
        let mut spec = BoardSpec {
            id: String::new(),
            title: "Mine".into(),
            description: "words".into(),
            refresh_s: 30,
            default_source: "local".into(),
            variables: vec![
                VarSpec { name: "host".into(), label: "Host".into(), kind: VarKind::Custom(vec!["a".into(), "b".into()]), current: vec!["a".into()], multi: false },
                VarSpec { name: "step".into(), label: "Step".into(), kind: VarKind::Interval(vec!["1m".into(), "5m".into()]), current: vec!["1m".into()], multi: false },
                VarSpec { name: "inst".into(), label: "Instance".into(), kind: VarKind::Query { source: "prom".into(), query: "up".into() }, current: vec![], multi: true },
            ],
            panels: Vec::new(),
        };
        let mut a = PanelSpec::new("a", "Load", Visual::Gauge);
        a.unit = Unit::Percent;
        a.source = "local".into();
        a.query = "cpu".into();
        a.cell = Cell { x: 1, y: 2, w: 6, h: 4 };
        a.min = Some(0.0);
        a.max = Some(100.0);
        a.steps = vec![Step { value: 80.0, tone: DashTone::Accent }];
        let mut b = PanelSpec::new("b", "Note", Visual::Text);
        b.text = "keep an eye".into();
        spec.panels = vec![a, b];
        // saving a new board: the id comes back and the editor reads the same thing again
        let id = p.save(&spec).unwrap();
        assert!(!id.is_empty());
        let back = p.spec(&id).unwrap();
        assert_eq!(back, BoardSpec { id: id.clone(), ..spec.clone() });
        // changing it keeps the id
        let mut again = back.clone();
        again.title = "Renamed".into();
        assert_eq!(p.save(&again).unwrap(), id);
        assert_eq!(p.spec(&id).unwrap().title, "Renamed");
        // not valid: the port's sentence, and the board is as it was
        let mut bad = again.clone();
        bad.refresh_s = 7;
        let e = format!("{:?}", p.save(&bad).unwrap_err());
        assert!(e.contains("refresh"), "{e}");
        assert_eq!(p.spec(&id).unwrap().refresh_s, 30);
        assert!(p.spec("no-such").is_err());
        let lines = audit.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "dash.board.save new") && lines.iter().any(|l| *l == format!("dash.board.save {id}")), "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains("Mine") && !l.contains("Renamed") && !l.contains("keep an eye")), "no title or text in the audit: {lines:?}");
    }

    /// F-SDK-9903 (lane S3, test first): the data source form travels over the wire: the kinds and their fields, one source as the form holds it, saving it and removing
    /// one, trying it, the repair plan and the zone name. Both ends against each other: the tile's `CoreDash` over the host's `call_on` over the in-memory port. The audit
    /// line names the call and the id or the kind, never a name the person typed, a value or a secret (a secret is a vault reference only). To remove: this test, the
    /// arms `source_kinds` to `set_zone_name` in `call_on` and the same methods in `iyakki-app-dash::core_port`.
    #[test]
    fn the_source_form_travels_over_the_wire_and_every_write_is_audited_by_name_only() {
        use iyakki_app_dash::core_port::CoreDash;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_ui_sdk::dash::{SourceDraft, SourceFieldKind, SourceRepair};
        use std::sync::{Arc, Mutex};
        struct Door {
            port: MemDash,
            audit: Arc<Mutex<Vec<String>>>,
        }
        impl iyakki_sdk_tile::kit::Source for Door {
            fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
                assert_eq!(domain, "dash");
                let log = self.audit.clone();
                call_on(&mut self.port, &move |a: &str, d: &str| log.lock().unwrap().push(format!("{a} {d}")), method, json)
            }
        }
        let mem = MemDash::demo();
        let audit = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut p = CoreDash::new(Shared::new(Door { port: mem.clone(), audit: audit.clone() }));
        // the kinds and the fields of each (every kind of field comes back as itself)
        let kinds = p.source_kinds().unwrap();
        assert!(kinds.len() >= 2 && kinds.iter().any(|k| k.kind == "prometheus"), "{kinds:?}");
        let prom = kinds.iter().find(|k| k.kind == "prometheus").unwrap();
        assert_eq!(prom.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), ["url", "token", "timeout"]);
        assert!(prom.fields[0].required && prom.fields[0].kind == SourceFieldKind::Url && !prom.fields[0].help.is_empty());
        assert_eq!(prom.fields[1].kind, SourceFieldKind::Secret);
        assert_eq!(prom.fields[2].kind, SourceFieldKind::Number);
        // a source as the form holds it
        let d = p.source_draft("prom").unwrap();
        assert_eq!((d.id.as_str(), d.kind.as_str(), d.name.as_str()), ("prom", "prometheus", "Prometheus (lab)"));
        assert!(p.source_draft("nope").is_err(), "the port's sentence comes back");
        // a new source is saved: the id comes back, the list has it, the audit names the kind and not the name or the values
        let new = SourceDraft { id: String::new(), kind: "prometheus".into(), name: "Zed's private box".into(), values: vec![("url".into(), "http://secret-host:9090".into())], secrets: vec![("token".into(), "uvault:svc.token".into())] };
        let id = p.save_source(&new).unwrap();
        assert!(!id.is_empty() && p.sources().unwrap().iter().any(|s| s.id == id && s.name == "Zed's private box"));
        let lines = audit.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "dash.source.save new prometheus"), "{lines:?}");
        for l in &lines {
            assert!(!l.contains("Zed") && !l.contains("secret-host") && !l.contains("uvault"), "no name, value or reference in the audit: {l}");
        }
        // a secret that is not a vault reference is the port's refusal, in words, and nothing is kept
        let bad = SourceDraft { secrets: vec![("token".into(), "plain-text-secret".into())], ..new.clone() };
        let e = format!("{:?}", p.save_source(&bad).unwrap_err());
        assert!(e.contains("vault reference") && !e.contains("plain-text-secret"), "{e}");
        assert!(audit.lock().unwrap().iter().all(|l| !l.contains("plain-text-secret")));
        // changing a source names its id
        let mut again = p.source_draft(&id).unwrap();
        again.name = "Renamed".into();
        assert_eq!(p.save_source(&again).unwrap(), id);
        assert!(audit.lock().unwrap().iter().any(|l| *l == format!("dash.source.save {id}")));
        // trying a source, its repair plan and the zone name
        assert_eq!(p.test_source("local").unwrap(), SourceState::Ok);
        mem.set_repair("prom", "http://localhost:9090", "http://prom.cluster:9090");
        assert_eq!(p.repair_plan("prom").unwrap(), SourceRepair::UseCluster { from: "http://localhost:9090".into(), to: "http://prom.cluster:9090".into() });
        assert_eq!(p.use_cluster_address("prom").unwrap(), "http://prom.cluster:9090");
        assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source.address prom"));
        p.set_zone_name("Asia/Kolkata").unwrap();
        assert_eq!(p.zone_name().as_deref(), Some("Asia/Kolkata"));
        assert!(p.set_zone_name("Mars/Olympus").is_err());
        // removing one: the audit names the id; one that is not there is a sentence
        p.remove_source(&id).unwrap();
        assert!(!p.sources().unwrap().iter().any(|s| s.id == id));
        assert!(audit.lock().unwrap().iter().any(|l| *l == format!("dash.source.remove {id}")));
        assert!(p.remove_source(&id).is_err());
        // a machine that has no real port answers the editing calls in words (the default of the port)
        struct Bare;
        impl DashPort for Bare {
            fn boards(&mut self) -> Result<Vec<iyakki_ui_sdk::dash::BoardRow>, DashError> { Ok(Vec::new()) }
            fn open(&mut self, _: &str) -> Result<(), DashError> { Ok(()) }
            fn board(&mut self) -> Option<iyakki_ui_sdk::dash::Board> { None }
            fn set_range(&mut self, _: &str) -> Result<(), DashError> { Ok(()) }
            fn refresh(&mut self) {}
            fn close(&mut self) {}
            fn sources(&mut self) -> Result<Vec<iyakki_ui_sdk::dash::SourceRow>, DashError> { Ok(Vec::new()) }
        }
        let mut b = Bare;
        let w = j(call_on(&mut b, &|_: &str, _: &str| {}, "source_kinds", "{}"));
        assert!(w["kinds"].as_array().unwrap().is_empty(), "no kinds offered: the page has no Add button");
        assert!(j(call_on(&mut b, &|_: &str, _: &str| {}, "remove_source", r#"{"id":"x"}"#))["error"].is_string());
    }
}
