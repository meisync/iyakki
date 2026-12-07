//! The core-backed DASH port of the WASM tile (row F-SDK-2107): the app's [`DashPort`] over the tile's one door, `call("dash", method, json)`. The host checks the manifest's
//! capability (`dash`) before a call reaches the core; the core opens the person's own boards and the ones shared with them, runs each panel's query against the data source
//! with the person's own rights, and turns every answer into the plain [`Body`] the chart widget draws. A query's refusal is the data source's own sentence, never a
//! credential. The tile reads: the data source form (F-SDK-9903: `source_kinds`, `source_draft`, `save_source`, `remove_source`, `test_source`, `repair_plan`, `use_cluster_address`, `zone_name`, `set_zone_name`) is on this wire, and so is the editing of boards (`templates`, `spec`, `save`, `create`, `delete`, `export`, `import`, `panel_csv`, `shares`, `set_shares`; the form of a board is `spec_json` below). A host that
//! does not know the domain refuses each call and the app shows the sentence.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "...", "unavailable": bool}`):
//!
//! * `boards` → `{"boards": [{"id", "title", "panels", "shared"}]}`; `open` `{"id"}`; `set_range` `{"range"}`; `refresh`; `close`; `sources` →
//!   `{"sources": [{"id", "name", "kind", "shared", "state": {"k": "unknown" | "ok" | "failed", "why"}}]}`;
//! * `board` → `{"board": null | {"id", "title", "description", "range", "panels": [Panel]}}` with a panel `{"id", "title", "visual", "unit", "cell": [x, y, w, h],
//!   "state": {"k": "loading" | "ready" | "failed", "why"}, "body": Body, "notes": [..], "steps": [{"value", "tone"}]}`;
//! * a body is `{"k": "lines", "lines": [{"name", "points": [[ms, value]], "right"}]}`, `{"k": "bars", "bars": [[name, value]]}`, `{"k": "stat", "value", "caption"}`,
//!   `{"k": "gauge", "value", "min", "max"}`, `{"k": "table", "columns", "rows"}`, `{"k": "text", "text"}` or `{"k": "empty"}`; a number that is not finite is `null`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::dash::{Board, BoardRow, BoardSpec, Body, Cell, DashError, DashPort, DashTone, Line, PanelSpec, PanelState, PanelView, ShareRow, SourceDraft, SourceField, SourceFieldKind, SourceKind, SourceRepair, SourceRow, SourceState, Step, TemplateRow, Unit, VarKind, VarSpec, Visual};
use serde_json::{json, Value};

/// What a call that no core answered says.
const GONE: &str = "Dashboards are not available here.";

/// The words of the visuals on the wire.
pub const VISUALS: [(Visual, &str); 11] = [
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

/// The words of the units on the wire.
pub const UNITS: [(Unit, &str); 7] = [
    (Unit::None, "none"),
    (Unit::Percent, "percent"),
    (Unit::Percent01, "percent01"),
    (Unit::Bytes, "bytes"),
    (Unit::BytesPerSec, "bytes_per_sec"),
    (Unit::Seconds, "seconds"),
    (Unit::Millis, "millis"),
];

pub struct CoreDash<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreDash<S> {
    pub fn new(door: Shared<S>) -> CoreDash<S> {
        CoreDash { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, DashError> {
        let v = self.door.call("dash", method, &args).map_err(|e| if e.trim().is_empty() { DashError::Refused(GONE.into()) } else { DashError::Refused(e) })?;
        match v.get("error").and_then(Value::as_str) {
            Some(_) if v.get("unavailable").and_then(Value::as_bool) == Some(true) => Err(DashError::Unavailable),
            Some(e) => Err(DashError::Refused(e.to_string())),
            None => Ok(v),
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// A number from the wire: `null` (a value that was not finite) is NaN.
fn n(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

pub fn visual_of(w: &str) -> Visual {
    VISUALS.iter().find(|(_, x)| *x == w).map_or(Visual::Text, |(v, _)| *v)
}

pub fn unit_of(w: &str) -> Unit {
    UNITS.iter().find(|(_, x)| *x == w).map_or(Unit::None, |(v, _)| *v)
}

fn tone_of(w: &str) -> DashTone {
    DashTone::parse(w).unwrap_or(DashTone::Accent)
}

fn body_of(v: &Value) -> Body {
    match v.get("k").and_then(Value::as_str).unwrap_or("") {
        "lines" => Body::Lines(
            v.get("lines")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|l| Line {
                            name: s(l, "name"),
                            points: l.get("points").and_then(Value::as_array).map(|p| p.iter().filter_map(|pt| Some((pt.get(0)?.as_i64()?, n(pt.get(1))))).collect()).unwrap_or_default(),
                            right: l.get("right").and_then(Value::as_bool).unwrap_or(false),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        "bars" => Body::Bars(v.get("bars").and_then(Value::as_array).map(|a| a.iter().map(|b| (b.get(0).and_then(Value::as_str).unwrap_or("").to_string(), n(b.get(1)))).collect()).unwrap_or_default()),
        "stat" => Body::Stat { value: n(v.get("value")), caption: s(v, "caption") },
        "gauge" => Body::Gauge { value: n(v.get("value")), min: n(v.get("min")), max: n(v.get("max")) },
        "table" => Body::Table {
            columns: strings(v.get("columns")),
            rows: v.get("rows").and_then(Value::as_array).map(|r| r.iter().map(|row| strings(Some(row))).collect()).unwrap_or_default(),
        },
        "text" => Body::Text(s(v, "text")),
        _ => Body::Empty,
    }
}

fn panel_of(v: &Value) -> PanelView {
    let cell = v.get("cell").and_then(Value::as_array).map(|c| {
        let g = |i: usize| c.get(i).and_then(Value::as_i64).unwrap_or(0) as i32;
        Cell { x: g(0), y: g(1), w: g(2), h: g(3) }
    });
    let st = v.get("state");
    PanelView {
        id: s(v, "id"),
        title: s(v, "title"),
        visual: visual_of(&s(v, "visual")),
        unit: unit_of(&s(v, "unit")),
        cell: cell.unwrap_or_default(),
        state: match st.and_then(|x| x.get("k")).and_then(Value::as_str).unwrap_or("") {
            "ready" => PanelState::Ready,
            "failed" => PanelState::Failed(st.map(|x| s(x, "why")).unwrap_or_default()),
            _ => PanelState::Loading,
        },
        body: v.get("body").map(body_of).unwrap_or(Body::Empty),
        notes: strings(v.get("notes")),
        steps: v.get("steps").and_then(Value::as_array).map(|a| a.iter().map(|x| Step { value: n(x.get("value")), tone: tone_of(&s(x, "tone")) }).collect()).unwrap_or_default(),
    }
}

/// F-SDK-9903: a board as the editor holds it, on the wire: `{"id", "title", "description", "refresh_s", "default_source", "variables": [{"name", "label", "current",
/// "multi", "kind": {"k": "custom" | "interval", "choices"} | {"k": "query", "source", "query"}}], "panels": [{"id", "title", "visual", "unit", "source", "query",
/// "cell": [x, y, w, h], "min", "max", "steps": [{"value", "tone"}], "text"}]}`. The host's `spec_json` and `spec_of` are the other half.
fn spec_json(b: &BoardSpec) -> Value {
    let num = |v: f64| if v.is_finite() { json!(v) } else { Value::Null };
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
            "id": p.id, "title": p.title, "visual": VISUALS.iter().find(|(x, _)| *x == p.visual).map_or("text", |(_, w)| *w), "unit": UNITS.iter().find(|(x, _)| *x == p.unit).map_or("none", |(_, w)| *w), "source": p.source, "query": p.query,
            "cell": [p.cell.x, p.cell.y, p.cell.w, p.cell.h],
            "min": p.min.map_or(Value::Null, num), "max": p.max.map_or(Value::Null, num),
            "steps": p.steps.iter().map(|st| json!({ "value": num(st.value), "tone": st.tone.word() })).collect::<Vec<_>>(),
            "text": p.text,
        })).collect::<Vec<_>>(),
    })
}

fn spec_of(v: &Value) -> BoardSpec {
    let panel = |p: &Value| {
        let g = |i: usize| p.get("cell").and_then(Value::as_array).and_then(|c| c.get(i)).and_then(Value::as_i64).unwrap_or(0) as i32;
        let mut ps = PanelSpec::new(&s(p, "id"), &s(p, "title"), visual_of(&s(p, "visual")));
        ps.unit = unit_of(&s(p, "unit"));
        ps.source = s(p, "source");
        ps.query = s(p, "query");
        ps.cell = Cell { x: g(0), y: g(1), w: g(2), h: g(3) };
        ps.min = p.get("min").and_then(Value::as_f64);
        ps.max = p.get("max").and_then(Value::as_f64);
        ps.steps = p.get("steps").and_then(Value::as_array).map(|a| a.iter().map(|x| Step { value: n(x.get("value")), tone: tone_of(&s(x, "tone")) }).collect()).unwrap_or_default();
        ps.text = s(p, "text");
        ps
    };
    let var = |x: &Value| {
        let k = x.get("kind").cloned().unwrap_or(Value::Null);
        let kind = match s(&k, "k").as_str() {
            "interval" => VarKind::Interval(strings(k.get("choices"))),
            "query" => VarKind::Query { source: s(&k, "source"), query: s(&k, "query") },
            _ => VarKind::Custom(strings(k.get("choices"))),
        };
        VarSpec { name: s(x, "name"), label: s(x, "label"), kind, current: strings(x.get("current")), multi: x.get("multi").and_then(Value::as_bool).unwrap_or(false) }
    };
    BoardSpec {
        id: s(v, "id"),
        title: s(v, "title"),
        description: s(v, "description"),
        refresh_s: v.get("refresh_s").and_then(Value::as_u64).unwrap_or(0) as u32,
        default_source: s(v, "default_source"),
        variables: v.get("variables").and_then(Value::as_array).map(|a| a.iter().map(var).collect()).unwrap_or_default(),
        panels: v.get("panels").and_then(Value::as_array).map(|a| a.iter().map(panel).collect()).unwrap_or_default(),
    }
}

impl<S: Source> DashPort for CoreDash<S> {
    fn boards(&mut self) -> Result<Vec<BoardRow>, DashError> {
        let v = self.call("boards", json!({}))?;
        Ok(v.get("boards")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|b| BoardRow { id: s(b, "id"), title: s(b, "title"), panels: b.get("panels").and_then(Value::as_u64).unwrap_or(0) as usize, shared: b.get("shared").and_then(Value::as_bool).unwrap_or(false) }).collect())
            .unwrap_or_default())
    }

    fn open(&mut self, id: &str) -> Result<(), DashError> {
        self.call("open", json!({ "id": id })).map(|_| ())
    }

    fn board(&mut self) -> Option<Board> {
        let v = self.call("board", json!({})).ok()?;
        let b = v.get("board")?;
        if b.is_null() {
            return None;
        }
        Some(Board {
            id: s(b, "id"),
            title: s(b, "title"),
            description: s(b, "description"),
            range: s(b, "range"),
            panels: b.get("panels").and_then(Value::as_array).map(|a| a.iter().map(panel_of).collect()).unwrap_or_default(),
        })
    }

    fn set_range(&mut self, range: &str) -> Result<(), DashError> {
        self.call("set_range", json!({ "range": range })).map(|_| ())
    }

    fn refresh(&mut self) {
        let _ = self.call("refresh", json!({}));
    }

    fn close(&mut self) {
        let _ = self.call("close", json!({}));
    }

    // F-SDK-8403: the calls added by lane A2. To remove: delete these three methods and the arms of the same names in `tiledash.rs`; the port's defaults then say not available.
    fn zone_offset_min(&mut self) -> i32 {
        // the axis shows UTC when the host does not say; a zone beyond a day either way is not a zone
        self.call("zone", json!({})).ok().and_then(|v| v.get("minutes").and_then(Value::as_i64)).filter(|m| m.abs() <= 24 * 60).map_or(0, |m| m as i32)
    }

    // F-SDK-9300: the zone kept for the account, over the host's `zone_name` and `set_zone`. To remove: delete these two methods and the two arms in `tiledash.rs`.
    fn zone_name(&mut self) -> Option<String> {
        self.call("zone_name", json!({})).ok().and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_owned)).filter(|n| !n.is_empty())
    }

    fn set_zone_name(&mut self, name: &str) -> Result<(), DashError> {
        self.call("set_zone_name", json!({ "name": name })).map(|_| ())
    }

    fn source_kinds(&mut self) -> Result<Vec<SourceKind>, DashError> {
        let v = self.call("source_kinds", json!({}))?;
        Ok(v.get("kinds")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|k| SourceKind {
                        kind: s(k, "kind"),
                        label: s(k, "label"),
                        about: s(k, "about"),
                        fields: k
                            .get("fields")
                            .and_then(Value::as_array)
                            .map(|fs| {
                                fs.iter()
                                    .map(|f| SourceField {
                                        key: s(f, "key"),
                                        label: s(f, "label"),
                                        kind: match s(f, "type").as_str() {
                                            "url" => SourceFieldKind::Url,
                                            "path" => SourceFieldKind::Path,
                                            "bool" => SourceFieldKind::Bool,
                                            "number" => SourceFieldKind::Number,
                                            "secret" => SourceFieldKind::Secret,
                                            "choice" => SourceFieldKind::Choice(strings(f.get("choices"))),
                                            _ => SourceFieldKind::Text,
                                        },
                                        required: f.get("required").and_then(Value::as_bool).unwrap_or(false),
                                        help: s(f, "help"),
                                        default: s(f, "default"),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn source_draft(&mut self, id: &str) -> Result<SourceDraft, DashError> {
        let v = self.call("source_draft", json!({ "id": id }))?;
        let d = v.get("draft").cloned().unwrap_or(Value::Null);
        let pairs = |k: &str| -> Vec<(String, String)> {
            d.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).collect()).unwrap_or_default()
        };
        Ok(SourceDraft { id: s(&d, "id"), kind: s(&d, "kind"), name: s(&d, "name"), values: pairs("values"), secrets: pairs("secrets") })
    }

    fn save_source(&mut self, d: &SourceDraft) -> Result<String, DashError> {
        let v = self.call("save_source", json!({ "id": d.id, "kind": d.kind, "name": d.name, "values": d.values, "secrets": d.secrets }))?;
        Ok(s(&v, "id"))
    }

    fn remove_source(&mut self, id: &str) -> Result<(), DashError> {
        self.call("remove_source", json!({ "id": id })).map(|_| ())
    }

    fn test_source(&mut self, id: &str) -> Result<SourceState, DashError> {
        let v = self.call("test_source", json!({ "id": id }))?;
        let st = v.get("state").cloned().unwrap_or(Value::Null);
        Ok(match s(&st, "k").as_str() {
            "ok" => SourceState::Ok,
            "failed" => SourceState::Failed(s(&st, "why")),
            _ => SourceState::Unknown,
        })
    }

    fn repair_plan(&mut self, id: &str) -> Result<SourceRepair, DashError> {
        let v = self.call("repair_plan", json!({ "id": id }))?;
        let r = v.get("repair").cloned().unwrap_or(Value::Null);
        Ok(match s(&r, "k").as_str() {
            "use_cluster" => SourceRepair::UseCluster { from: s(&r, "from"), to: s(&r, "to") },
            "not_installed" => SourceRepair::NotInstalled { label: s(&r, "label"), item: r.get("item").and_then(Value::as_str).map(String::from) },
            "no_cluster" => SourceRepair::NoCluster(s(&r, "why")),
            _ => SourceRepair::None,
        })
    }

    fn use_cluster_address(&mut self, id: &str) -> Result<String, DashError> {
        let v = self.call("use_cluster_address", json!({ "id": id }))?;
        Ok(s(&v, "address"))
    }

    // ---- F-SDK-9903 (lane N3): the editing of boards. Each is one call; the host's own checks and the port's sentences come back as refusals.
    fn templates(&mut self) -> Result<Vec<TemplateRow>, DashError> {
        let v = self.call("templates", json!({}))?;
        Ok(v.get("templates").and_then(Value::as_array).map(|a| a.iter().map(|t| TemplateRow { id: s(t, "id"), title: s(t, "title"), kind: s(t, "kind"), about: s(t, "about") }).collect()).unwrap_or_default())
    }

    fn spec(&mut self, id: &str) -> Result<BoardSpec, DashError> {
        let v = self.call("spec", json!({ "id": id }))?;
        Ok(spec_of(&v.get("spec").cloned().unwrap_or(Value::Null)))
    }

    fn save(&mut self, b: &BoardSpec) -> Result<String, DashError> {
        let v = self.call("save", json!({ "spec": spec_json(b) }))?;
        Ok(s(&v, "id"))
    }

    fn create(&mut self, title: &str, template: Option<(&str, &str)>) -> Result<String, DashError> {
        let (t, src) = template.unwrap_or(("", ""));
        let v = self.call("create", json!({ "title": title, "template": t, "source": src }))?;
        Ok(s(&v, "id"))
    }

    fn delete(&mut self, id: &str) -> Result<(), DashError> {
        self.call("delete", json!({ "id": id })).map(|_| ())
    }

    fn export(&mut self, id: &str) -> Result<String, DashError> {
        let v = self.call("export", json!({ "id": id }))?;
        Ok(s(&v, "text"))
    }

    fn import(&mut self, text: &str) -> Result<String, DashError> {
        let v = self.call("import", json!({ "text": text }))?;
        Ok(s(&v, "id"))
    }

    fn panel_csv(&mut self, panel: &str) -> Result<String, DashError> {
        let v = self.call("panel_csv", json!({ "panel": panel }))?;
        Ok(s(&v, "text"))
    }

    fn shares(&mut self, board: &str) -> Result<Vec<ShareRow>, DashError> {
        let v = self.call("shares", json!({ "board": board }))?;
        Ok(v.get("shares").and_then(Value::as_array).map(|a| a.iter().map(|r| ShareRow { name: s(r, "name"), operator: r.get("operator").and_then(Value::as_bool).unwrap_or(false) }).collect()).unwrap_or_default())
    }

    fn set_shares(&mut self, board: &str, with: &[ShareRow]) -> Result<(), DashError> {
        let with: Vec<Value> = with.iter().map(|r| json!({ "name": r.name, "operator": r.operator })).collect();
        self.call("set_shares", json!({ "board": board, "with": with })).map(|_| ())
    }

    fn complete(&mut self, source: &str, word: &str) -> Result<Vec<String>, DashError> {
        let v = self.call("complete", json!({ "source": source, "word": word }))?;
        Ok(strings(v.get("names")).into_iter().take(6).collect())
    }

    fn new_secret(&mut self, name: &str, secret: &str) -> Result<String, DashError> {
        let v = self.call("new_secret", json!({ "name": name, "secret": secret }))?;
        Ok(s(&v, "reference"))
    }

    fn sources(&mut self) -> Result<Vec<SourceRow>, DashError> {
        let v = self.call("sources", json!({}))?;
        Ok(v.get("sources")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|r| SourceRow {
                        id: s(r, "id"),
                        name: s(r, "name"),
                        kind: s(r, "kind"),
                        shared: r.get("shared").and_then(Value::as_bool).unwrap_or(false),
                        state: match r.get("state").and_then(|x| x.get("k")).and_then(Value::as_str).unwrap_or("") {
                            "ok" => SourceState::Ok,
                            "failed" => SourceState::Failed(r.get("state").map(|x| s(x, "why")).unwrap_or_default()),
                            _ => SourceState::Unknown,
                        },
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}
