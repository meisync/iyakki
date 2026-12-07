//! DASH on the UI SDK, the shell's side: the app's `DashPort` over the person's dashboards and data sources (the engine `iyakki-dash`, through the same environment the
//! usual tile builds, `dash::env_for`), one thread per panel for its query. The app is the crate `iyakki-app-dash` (moved from the native tile `iyakki-tile-dash`, read
//! slice); the tile that carries it is `sdk_apps::DashSdkTile`, the person's choice under the id `dash` (`display_sdk_apps_set` with app `dash`); the usual screen
//! (`dash.rs`) stays the default.
//!
//! The port only reads: it opens a dashboard file, runs its panels' queries and turns each answer (`Frame`) into the plain `Body` the chart widget draws. A query's error is
//! the data source's own sentence (the engine never puts a credential in one). Opening another board or leaving cancels the queries of the one that was open.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use iyakki_dash::connector::Cancel;
use iyakki_dash::engine::RunCtx;
use iyakki_dash::frame::{ColType, Frame};
use iyakki_dash::model::{Dashboard, Grid, Panel, Threshold, Unit as EUnit, VarKind as EVarKind, Variable, Visual as EVisual};
use iyakki_dash::share::{Grant, Role};
use iyakki_dash::templates::{AMBER, GREEN, RED};
use iyakki_dash::tools::Env;
use iyakki_ui_sdk::dash::{self as sdk, Board, BoardRow, BoardSpec, Body, Cell, DashError, DashPort, DashTone, Line, PanelSpec, PanelState, PanelView, ShareRow, SourceRepair, SourceRow, SourceState, Step, TemplateRow, Unit, VarKind, VarSpec, Visual};

use super::AppCx;

#[cfg(test)]
#[path = "dash_sdk_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dash_parity_tests.rs"]
mod parity_tests;

/// The width a panel's query is asked to fit (one point per pixel at most).
const QUERY_WIDTH: usize = 600;

/// What a panel's thread leaves behind.
type Answer = Result<(Body, Vec<String>), String>;

struct Open {
    dash: Dashboard,
    cancel: Cancel,
    /// Bumped on every run, so a thread of an older run drops its answer.
    run: u64,
    answers: Arc<Mutex<HashMap<String, (u64, Answer)>>>,
}

pub struct CoreDashPort {
    env: Arc<Env>,
    open: Option<Open>,
    /// F-SDK-8402: the zone the board's time axis is drawn in: the machine's own, the one the person chose in Settings (`iyakki_clock::Zone::system`);
    /// read when the port is made. A test gives one (`with_zone`). To remove: delete this field, `with_zone` and `zone_offset_min`.
    zone: iyakki_clock::Zone,
}

impl CoreDashPort {
    pub fn new(cx: &AppCx) -> CoreDashPort {
        CoreDashPort::over(Arc::new(super::dash::env_for(cx)))
    }

    /// Over an engine environment (the tests give one with fake connectors).
    pub fn over(env: Arc<Env>) -> CoreDashPort {
        // F-SDK-9300: the zone kept for the account beats the machine's own
        let zone = kept_zone(&env).and_then(|n| iyakki_clock::Zone::named(&n)).unwrap_or_else(iyakki_clock::Zone::system);
        CoreDashPort { env, open: None, zone }
    }

    /// F-SDK-8402: the same port with a zone given (the tests; a later account setting would give one here too).
    pub fn with_zone(mut self, zone: iyakki_clock::Zone) -> CoreDashPort {
        self.zone = zone;
        self
    }

    fn start(&mut self) {
        let Some(o) = self.open.as_mut() else { return };
        o.cancel.cancel();
        o.cancel = Cancel::new();
        o.run += 1;
        o.answers.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let ctx = self.env.ctx_for(&o.dash, QUERY_WIDTH);
        for p in o.dash.panels.iter().filter(|p| p.visual.needs_query()) {
            let (env, panel, default, ctx, cancel, run, answers) = (self.env.clone(), p.clone(), o.dash.default_source.clone(), ctx.clone(), o.cancel.clone(), o.run, o.answers.clone());
            crate::tab::spawn(move || {
                let a = answer(&env, &panel, &default, &ctx, &cancel);
                if !cancel.is_cancelled() {
                    answers.lock().unwrap_or_else(|e| e.into_inner()).insert(panel.id.clone(), (run, a));
                }
            });
        }
    }
}

fn answer(env: &Env, panel: &Panel, default: &str, ctx: &RunCtx, cancel: &Cancel) -> Answer {
    let out = env.run_panel(panel, default, ctx, cancel);
    if out.failed() {
        let why = out.errors.iter().map(|e| e.error.to_string()).collect::<Vec<_>>().join(" ");
        return Err(if why.is_empty() { "The query did not answer.".into() } else { why });
    }
    let mut notes = out.frame.meta.notices.clone();
    notes.extend(out.errors.iter().map(|e| format!("Query {}: {}", e.letter, e.error)));
    Ok((body_of(&out.frame, panel.visual, &panel.options), notes))
}

fn unit_to_engine(u: Unit) -> EUnit {
    match u {
        Unit::None => EUnit::None,
        Unit::Percent => EUnit::Percent,
        Unit::Percent01 => EUnit::Percent01,
        Unit::Bytes => EUnit::Bytes,
        Unit::BytesPerSec => EUnit::BytesPerSec,
        Unit::Seconds => EUnit::Seconds,
        Unit::Millis => EUnit::Millis,
    }
}

fn visual_to_engine(v: Visual) -> EVisual {
    match v {
        Visual::Line => EVisual::Line,
        Visual::Area => EVisual::Area,
        Visual::Bar => EVisual::Bar,
        Visual::StackedBar => EVisual::StackedBar,
        Visual::Pie => EVisual::Pie,
        Visual::Donut => EVisual::Donut,
        Visual::Heatmap => EVisual::Heatmap,
        Visual::Stat => EVisual::Stat,
        Visual::Gauge => EVisual::Gauge,
        Visual::Table => EVisual::Table,
        Visual::Text => EVisual::Text,
    }
}

/// The accent of the Look stands for a colour the engine file has as blue.
const ACCENT_RGB: [u8; 3] = [100, 170, 255];

fn steps_of(th: &[Threshold]) -> Vec<Step> {
    th.iter()
        .map(|t| Step {
            value: t.value,
            tone: if t.color == GREEN {
                DashTone::Ok
            } else if t.color == AMBER {
                DashTone::Warn
            } else if t.color == RED {
                DashTone::Err
            } else {
                DashTone::Accent
            },
        })
        .collect()
}

fn thresholds_of(steps: &[Step]) -> Vec<Threshold> {
    steps.iter().map(|s| Threshold { value: s.value, color: match s.tone { DashTone::Ok => GREEN, DashTone::Warn => AMBER, DashTone::Err => RED, DashTone::Accent => ACCENT_RGB } }).collect()
}

/// A dashboard of the engine as the editor holds it: every panel's own source, query text, kind, unit, range, thresholds and words, its place; the variables.
pub fn spec_of(d: &Dashboard) -> BoardSpec {
    BoardSpec {
        id: d.id.clone(),
        title: d.title.clone(),
        description: d.description.clone(),
        refresh_s: d.refresh_s,
        default_source: d.default_source.clone(),
        variables: d
            .variables
            .iter()
            .map(|v| VarSpec {
                name: v.name.clone(),
                label: v.label.clone(),
                kind: match &v.kind {
                    EVarKind::Custom { options } => VarKind::Custom(options.clone()),
                    EVarKind::Interval { options } => VarKind::Interval(options.clone()),
                    EVarKind::Query { source, query, .. } => VarKind::Query { source: source.clone(), query: query.clone() },
                },
                current: v.current.clone(),
                multi: v.multi,
            })
            .collect(),
        panels: d
            .panels
            .iter()
            .map(|p| PanelSpec {
                id: p.id.clone(),
                title: p.title.clone(),
                visual: visual_of(p.visual),
                unit: unit_of(p.options.unit),
                source: p.source.clone(),
                query: p.query.text.clone(),
                cell: Cell { x: p.grid.x, y: p.grid.y, w: p.grid.w, h: p.grid.h },
                min: p.options.min,
                max: p.options.max,
                steps: steps_of(&p.options.thresholds),
                text: p.options.text.clone(),
            })
            .collect(),
    }
}

/// Write the editor's board into the engine's dashboard: what the editor holds replaces it, what it does not hold (a panel's other queries, expressions, legend
/// format, a variable's mapping) stays as it was. A panel that is not in the list is gone.
pub fn apply_spec(d: &mut Dashboard, b: &BoardSpec) -> Result<(), String> {
    d.title = b.title.trim().to_string();
    d.description = b.description.clone();
    d.refresh_s = b.refresh_s;
    d.default_source = b.default_source.clone();
    let mut panels: Vec<Panel> = Vec::new();
    for p in &b.panels {
        if panels.iter().any(|x| x.id == p.id) {
            return Err("Two panels have the same id.".into());
        }
        let grid = Grid::new(p.cell.x, p.cell.y, p.cell.w, p.cell.h);
        let mut panel = d.panels.iter().find(|x| x.id == p.id).cloned().unwrap_or_else(|| Panel::new(&p.id, &p.title, &p.source, visual_to_engine(p.visual), &p.query, grid));
        panel.title = p.title.clone();
        panel.source = p.source.clone();
        panel.visual = visual_to_engine(p.visual);
        panel.query.text = p.query.clone();
        panel.grid = grid;
        panel.options.unit = unit_to_engine(p.unit);
        panel.options.min = p.min;
        panel.options.max = p.max;
        panel.options.thresholds = thresholds_of(&p.steps);
        panel.options.text = p.text.clone();
        panels.push(panel);
    }
    d.panels = panels;
    d.variables = b
        .variables
        .iter()
        .map(|v| {
            let old = d.variables.iter().find(|o| o.name == v.name);
            Variable {
                name: v.name.clone(),
                label: v.label.clone(),
                kind: match &v.kind {
                    VarKind::Custom(o) => EVarKind::Custom { options: o.clone() },
                    VarKind::Interval(o) => EVarKind::Interval { options: o.clone() },
                    VarKind::Query { source, query } => EVarKind::Query { source: source.clone(), query: query.clone(), target: None },
                },
                current: v.current.clone(),
                multi: v.multi,
                include_all: old.is_some_and(|o| o.include_all),
                mapping: old.map(|o| o.mapping.clone()).unwrap_or_default(),
            }
        })
        .collect();
    let notes = d.sanitize();
    if d.panels.len() != b.panels.len() {
        return Err(format!("A panel was dropped while checking the dashboard: {}", notes.join(" ")));
    }
    Ok(())
}

fn unit_of(u: EUnit) -> Unit {
    match u {
        EUnit::Percent => Unit::Percent,
        EUnit::Percent01 => Unit::Percent01,
        EUnit::Bytes => Unit::Bytes,
        EUnit::BytesPerSec => Unit::BytesPerSec,
        EUnit::Seconds => Unit::Seconds,
        EUnit::Millis => Unit::Millis,
        EUnit::None | EUnit::Number | EUnit::Date => Unit::None,
    }
}

fn visual_of(v: EVisual) -> Visual {
    match v {
        EVisual::Line => Visual::Line,
        EVisual::Area => Visual::Area,
        EVisual::Stat => Visual::Stat,
        EVisual::Gauge => Visual::Gauge,
        EVisual::Table => Visual::Table,
        EVisual::Bar => Visual::Bar,
        EVisual::StackedBar => Visual::StackedBar,
        EVisual::Pie => Visual::Pie,
        EVisual::Donut => Visual::Donut,
        EVisual::Heatmap => Visual::Heatmap,
        EVisual::Text => Visual::Text,
    }
}

/// The plain body of a panel from the engine's frame (the rules the old tile's chart model used: a pie's slices are the last value of each series, or the first text and
/// number columns of a table).
pub fn body_of(f: &Frame, visual: EVisual, o: &iyakki_dash::model::Options) -> Body {
    if f.is_empty() {
        return Body::Empty;
    }
    let headline = || {
        if let Some(s) = f.series.iter().find(|s| !s.points.is_empty()) {
            return s.points.last().map(|p| (p.1, s.name.clone()));
        }
        let c = f.columns.iter().position(|c| matches!(c.ty, ColType::Int | ColType::Float))?;
        Some((f.number(0, c)?, f.columns[c].name.clone()))
    };
    match visual {
        EVisual::Line | EVisual::Area | EVisual::StackedBar | EVisual::Heatmap => Body::Lines(
            f.series.iter().filter(|s| !o.hidden.contains(&s.name) && !s.points.is_empty()).map(|s| Line { name: s.name.clone(), points: sdk_thin(&s.points), right: s.axis == 1 }).collect(),
        ),
        EVisual::Stat => headline().map_or(Body::Empty, |(value, caption)| Body::Stat { value, caption }),
        EVisual::Gauge => headline().map_or(Body::Empty, |(value, _)| Body::Gauge { value, min: o.min.unwrap_or(0.0), max: o.max.unwrap_or(100.0) }),
        EVisual::Table => Body::Table { columns: f.columns.iter().map(|c| c.name.clone()).collect(), rows: (0..f.rows.len().min(200)).map(|r| (0..f.columns.len()).map(|c| f.cell(r, c)).collect()).collect() },
        EVisual::Text => Body::Text(o.text.clone()),
        _ => {
            let bars: Vec<(String, f64)> = if !f.series.is_empty() {
                f.series.iter().filter(|s| !o.hidden.contains(&s.name)).filter_map(|s| s.points.last().map(|p| (s.name.clone(), p.1))).collect()
            } else if let (Some(lc), Some(vc)) =
                (f.columns.iter().position(|c| c.ty == ColType::Str || c.ty == ColType::Time), f.columns.iter().position(|c| matches!(c.ty, ColType::Int | ColType::Float)))
            {
                (0..f.rows.len()).filter_map(|r| Some((f.cell(r, lc), f.number(r, vc)?))).collect()
            } else {
                Vec::new()
            };
            if bars.is_empty() {
                Body::Empty
            } else {
                Body::Bars(bars.into_iter().take(40).collect())
            }
        }
    }
}

fn sdk_thin(points: &[(i64, f64)]) -> Vec<(i64, f64)> {
    if points.len() <= sdk::MAX_POINTS {
        return points.to_vec();
    }
    (0..sdk::MAX_POINTS).map(|i| points[i * (points.len() - 1) / (sdk::MAX_POINTS - 1)]).collect()
}

/// F-SDK-9300: the file that keeps the account's time zone: a hidden file in the folder of the person's dashboards, under the account's home root, holding one zone
/// name. To remove: delete this function, `kept_zone`, `zone_name`, `set_zone_name` and the call in `over`.
fn zone_file(env: &Env) -> std::path::PathBuf {
    iyakki_dash::store::dashboards_dir(&env.home).join(".zone")
}

/// The zone name kept for the account, if the file holds one that is still a zone.
fn kept_zone(env: &Env) -> Option<String> {
    let n = std::fs::read_to_string(zone_file(env)).ok()?.trim().to_string();
    (!n.is_empty() && iyakki_clock::Zone::named(&n).is_some()).then_some(n)
}

impl DashPort for CoreDashPort {
    /// F-SDK-8402: minutes east of UTC in the port's zone at the engine's clock (so summer time follows the date).
    fn zone_offset_min(&mut self) -> i32 {
        self.zone.local((self.env.now_ms)().div_euclid(1000)).offset / 60
    }

    // F-SDK-9300: the zone kept per account. The name is checked against the zones this computer knows (so a path or a stray line is never written), the file is the
    // account's own, and the change is one audit line with the name.
    fn zone_name(&mut self) -> Option<String> {
        kept_zone(&self.env)
    }

    fn set_zone_name(&mut self, name: &str) -> Result<(), DashError> {
        let name = name.trim();
        let file = zone_file(&self.env);
        if name.is_empty() {
            let _ = std::fs::remove_file(&file);
            self.zone = iyakki_clock::Zone::system();
            (self.env.audit)("dash.zone", "machine");
            return Ok(());
        }
        let Some(z) = name.lines().count().eq(&1).then(|| iyakki_clock::Zone::named(name)).flatten() else {
            return Err(DashError::Refused(format!("{} is not a time zone this computer knows.", name.chars().take(40).collect::<String>().replace('\n', " "))));
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|_| DashError::Refused("The time zone could not be kept.".into()))?;
        }
        std::fs::write(&file, format!("{name}\n")).map_err(|_| DashError::Refused("The time zone could not be kept.".into()))?;
        self.zone = z;
        (self.env.audit)("dash.zone", name);
        Ok(())
    }

    fn boards(&mut self) -> Result<Vec<BoardRow>, DashError> {
        Ok(self.env.list_dashboards().into_iter().map(|e| BoardRow { shared: e.id.starts_with("share:"), id: e.id, title: e.title, panels: e.panels }).collect())
    }

    fn open(&mut self, id: &str) -> Result<(), DashError> {
        let dash = self.env.load_dashboard(id).map_err(DashError::Refused)?;
        if let Some(o) = &self.open {
            o.cancel.cancel();
        }
        self.open = Some(Open { dash, cancel: Cancel::new(), run: 0, answers: Arc::new(Mutex::new(HashMap::new())) });
        (self.env.audit)("dash.open", id);
        self.start();
        Ok(())
    }

    fn board(&mut self) -> Option<Board> {
        let o = self.open.as_ref()?;
        let answers = o.answers.lock().unwrap_or_else(|e| e.into_inner());
        let panels = o
            .dash
            .panels
            .iter()
            .map(|p| {
                let (state, body, notes) = match answers.get(&p.id) {
                    Some((run, Ok((b, n)))) if *run == o.run => (PanelState::Ready, b.clone(), n.clone()),
                    Some((run, Err(e))) if *run == o.run => (PanelState::Failed(e.clone()), Body::Empty, Vec::new()),
                    _ if !p.visual.needs_query() => (PanelState::Ready, if p.visual == EVisual::Text { Body::Text(p.options.text.clone()) } else { Body::Empty }, Vec::new()),
                    _ => (PanelState::Loading, Body::Empty, Vec::new()),
                };
                PanelView { id: p.id.clone(), title: p.title.clone(), visual: visual_of(p.visual), unit: unit_of(p.options.unit), cell: Cell { x: p.grid.x, y: p.grid.y, w: p.grid.w, h: p.grid.h }, state, body, notes, steps: steps_of(&p.options.thresholds) }
            })
            .collect();
        Some(Board { id: o.dash.id.clone(), title: o.dash.title.clone(), description: o.dash.description.clone(), range: if o.dash.time.from.starts_with("now-") { o.dash.time.from.trim_start_matches("now-").to_string() } else { "custom".to_string() }, panels })
    }

    fn set_range(&mut self, range: &str) -> Result<(), DashError> {
        if !sdk::RANGES.contains(&range) {
            return Err(DashError::Refused("That time range is not offered.".into()));
        }
        let Some(o) = self.open.as_mut() else { return Ok(()) };
        // the range is the person's choice for this viewing; the dashboard file is not changed
        o.dash.time.from = format!("now-{range}");
        o.dash.time.to = "now".into();
        self.start();
        Ok(())
    }

    fn refresh(&mut self) {
        self.start();
    }

    fn close(&mut self) {
        if let Some(o) = self.open.take() {
            o.cancel.cancel();
        }
    }

    fn sources(&mut self) -> Result<Vec<SourceRow>, DashError> {
        let sources = self.env.sources();
        Ok(sources.list().into_iter().map(|s| SourceRow { shared: sources.is_shared(&s.id), id: s.id, name: s.name, kind: s.kind, state: SourceState::Unknown }).collect())
    }

    fn spec(&mut self, id: &str) -> Result<BoardSpec, DashError> {
        let d = self.env.load_dashboard(id).map_err(DashError::Refused)?;
        Ok(spec_of(&d))
    }

    fn save(&mut self, b: &BoardSpec) -> Result<String, DashError> {
        if b.title.trim().is_empty() {
            return Err(DashError::Refused("A dashboard needs a title.".into()));
        }
        let mut d = if b.id.is_empty() {
            let id = self.env.dashboards().new_id(&b.title);
            Dashboard::new(&id, &b.title)
        } else {
            self.env.load_dashboard(&b.id).map_err(DashError::Refused)?
        };
        apply_spec(&mut d, b).map_err(DashError::Refused)?;
        if let Some(w) = self.env.overwrite_warning(&d) {
            return Err(DashError::Refused(w));
        }
        self.env.save_dashboard(&d).map_err(DashError::Refused)?;
        (self.env.audit)("dash.save", &d.id);
        // an open board of this id shows the new panels
        if self.open.as_ref().is_some_and(|o| o.dash.id == d.id) {
            let (range, fresh) = (self.open.as_ref().map(|o| o.dash.time.clone()), d.clone());
            if let Some(o) = self.open.as_mut() {
                o.dash = fresh;
                if let Some(t) = range {
                    o.dash.time = t;
                }
            }
            self.start();
        }
        Ok(d.id)
    }

    fn create(&mut self, title: &str, template: Option<(&str, &str)>) -> Result<String, DashError> {
        let title = title.trim();
        let store = self.env.dashboards();
        let id = store.new_id(if title.is_empty() { "dashboard" } else { title });
        let mut d = match template {
            None => {
                if title.is_empty() {
                    return Err(DashError::Refused("A dashboard needs a title.".into()));
                }
                Dashboard::new(&id, title)
            }
            Some((t, src)) => {
                let tpl = iyakki_dash::templates::find(t).ok_or_else(|| DashError::Refused(format!("There is no template `{t}`.")))?;
                let cfg = self.env.sources().get(src).ok_or_else(|| DashError::Refused("Choose one of your data sources for the template.".into()))?;
                if cfg.kind != tpl.kind {
                    return Err(DashError::Refused(format!("This template needs a data source of the kind {}.", tpl.kind)));
                }
                let mut d = tpl.instantiate(src, &id);
                if !title.is_empty() {
                    d.title = title.to_string();
                }
                d
            }
        };
        d.id = id.clone();
        store.save(&d).map_err(DashError::Refused)?;
        (self.env.audit)("dash.create", &id);
        Ok(id)
    }

    fn delete(&mut self, id: &str) -> Result<(), DashError> {
        let had = self.env.delete_dashboard(id).map_err(DashError::Refused)?;
        if !had {
            return Err(DashError::Refused("There is no such dashboard.".into()));
        }
        if self.open.as_ref().is_some_and(|o| o.dash.id == id) {
            self.close();
        }
        (self.env.audit)("dash.delete", id);
        Ok(())
    }

    fn templates(&mut self) -> Result<Vec<TemplateRow>, DashError> {
        Ok(iyakki_dash::templates::all().into_iter().take(sdk::MAX_TEMPLATES).map(|t| TemplateRow { id: t.id.to_string(), title: t.title.to_string(), kind: t.kind.to_string(), about: t.about.to_string() }).collect())
    }

    fn export(&mut self, id: &str) -> Result<String, DashError> {
        let d = self.env.load_dashboard(id).map_err(DashError::Refused)?;
        let t = iyakki_dash::store::Dashboards::export_text(&d);
        if t.chars().count() > sdk::MAX_EXPORT {
            return Err(DashError::Refused("This dashboard is too long to show as text here.".into()));
        }
        Ok(t)
    }

    fn import(&mut self, text: &str) -> Result<String, DashError> {
        if text.chars().count() > sdk::MAX_EXPORT {
            return Err(DashError::Refused("That text is too long to be a dashboard.".into()));
        }
        let store = self.env.dashboards();
        let (d, _notes) = store.import(text).map_err(DashError::Refused)?;
        store.save(&d).map_err(DashError::Refused)?;
        (self.env.audit)("dash.import", &d.id);
        Ok(d.id)
    }

    fn panel_csv(&mut self, panel: &str) -> Result<String, DashError> {
        let Some(b) = self.board() else { return Err(DashError::Refused("No dashboard is open.".into())) };
        let p = b.panels.iter().find(|p| p.id == panel).ok_or_else(|| DashError::Refused("The open dashboard has no such panel.".into()))?;
        if !matches!(p.state, PanelState::Ready) {
            return Err(DashError::Refused("This panel has not answered yet.".into()));
        }
        sdk::body_csv(&p.body).map_err(DashError::Refused)
    }

    fn test_source(&mut self, id: &str) -> Result<SourceState, DashError> {
        if self.env.sources().get(id).is_none() {
            return Err(DashError::Refused("There is no such data source.".into()));
        }
        // a source that cannot even be set up (its address is not one, the network is closed) is a source that does not answer
        let src = match self.env.source(id) {
            Ok((_, src)) => src,
            Err(e) => {
                (self.env.audit)("dash.source_test", id);
                return Ok(SourceState::Failed(e.to_string()));
            }
        };
        let cancel = Cancel::new();
        // a source is tried for at most as long as its own timeout; its error is its own sentence, never a credential
        let out = match src.test(&cancel) {
            Ok(info) if info.ok => SourceState::Ok,
            Ok(info) => SourceState::Failed(if info.detail.is_empty() { "It did not answer.".to_string() } else { info.detail }),
            Err(e) => SourceState::Failed(e.to_string()),
        };
        (self.env.audit)("dash.source_test", id);
        Ok(out)
    }

    // F-SDK-3033 (2026-12-02): the engine's repair plan for a source that points at this computer. Reading it asks the cluster and changes nothing. To remove: delete these two methods.
    fn repair_plan(&mut self, id: &str) -> Result<SourceRepair, DashError> {
        Ok(match self.env.repair_plan(id) {
            iyakki_dash::cluster::RepairPlan::UseCluster(to) => {
                let from = self.env.sources().get(id).map(|c| c.value("url").to_string()).unwrap_or_default();
                SourceRepair::UseCluster { from, to }
            }
            // F-SDK-7497: the other outcomes of the plan are carried too, so the page can offer Install and Remove or say why the cluster cannot be asked
            iyakki_dash::cluster::RepairPlan::NotInstalled { label, item } => SourceRepair::NotInstalled { label: label.to_string(), item: item.map(str::to_string) },
            iyakki_dash::cluster::RepairPlan::NoCluster(why) => SourceRepair::NoCluster(why),
            iyakki_dash::cluster::RepairPlan::NotLocal => SourceRepair::None,
        })
    }

    // F-SDK-3032 (2026-12-02): the engine's kinds of source as the form's fields. To remove: delete these three methods.
    fn source_kinds(&mut self) -> Result<Vec<sdk::SourceKind>, DashError> {
        use iyakki_dash::connector::FieldKind as K;
        Ok(iyakki_dash::registry::kinds()
            .into_iter()
            .map(|k| sdk::SourceKind {
                kind: k.kind,
                label: k.label,
                about: k.about,
                fields: k
                    .fields
                    .into_iter()
                    .map(|f| sdk::SourceField {
                        key: f.key,
                        label: f.label,
                        kind: match f.kind {
                            K::Text => sdk::SourceFieldKind::Text,
                            K::Url => sdk::SourceFieldKind::Url,
                            K::Path => sdk::SourceFieldKind::Path,
                            K::Bool => sdk::SourceFieldKind::Bool,
                            K::Number => sdk::SourceFieldKind::Number,
                            K::Choice(o) => sdk::SourceFieldKind::Choice(o),
                            K::Secret => sdk::SourceFieldKind::Secret,
                        },
                        required: f.required,
                        help: f.help,
                        default: f.default,
                    })
                    .collect(),
            })
            .collect())
    }

    // F-SDK-3032: a source of the person's own account as the form holds it; a source shared with them is not theirs to change. The secrets are the vault references stored.
    fn source_draft(&mut self, id: &str) -> Result<sdk::SourceDraft, DashError> {
        let store = self.env.sources();
        let c = match store.own().into_iter().find(|s| s.id == id) {
            Some(c) => c,
            None if store.get(id).is_some() => return Err(DashError::Refused("This data source is shared with you; only its owner changes it.".into())),
            None => return Err(DashError::Refused("There is no such data source.".into())),
        };
        Ok(sdk::SourceDraft { id: c.id, kind: c.kind, name: c.name, values: c.values.into_iter().collect(), secrets: c.secrets.into_iter().collect() })
    }

    // F-SDK-3032: the same save the old tile made: the engine checks the kind's fields and that a secret is a vault reference, the entry goes into the account's file and the save is audited.
    fn save_source(&mut self, d: &sdk::SourceDraft) -> Result<String, DashError> {
        use iyakki_dash::connector::{FieldKind as K, SourceConfig};
        let refuse = |e: String| {
            let e = e.trim().to_string();
            DashError::Refused(if e.is_empty() { "The data source could not be saved.".to_string() } else { format!("{}{}", e[..1].to_uppercase(), &e[1..]) })
        };
        let info = iyakki_dash::registry::kind(&d.kind).ok_or_else(|| refuse(format!("there is no kind of data source called {}", d.kind)))?;
        let store = self.env.sources();
        let mut cfg = if d.id.is_empty() {
            SourceConfig { id: store.new_id(&d.kind), kind: d.kind.clone(), ..Default::default() }
        } else {
            let mut own = store.own().into_iter().find(|s| s.id == d.id).ok_or_else(|| refuse("there is no such data source of yours to change".into()))?;
            if own.kind != d.kind {
                return Err(refuse("a data source keeps its kind".into()));
            }
            own.name = String::new();
            own
        };
        cfg.name = d.name.trim().to_string();
        for f in &info.fields {
            let given = |list: &[(String, String)]| list.iter().find(|x| x.0 == f.key).map(|x| x.1.trim().to_string()).filter(|v| !v.is_empty());
            match f.kind {
                K::Secret => match given(&d.secrets) {
                    // a reference as typed: the engine's check says whether it is one, in words that do not repeat the secret
                    Some(r) => {
                        cfg.secrets.insert(f.key.clone(), r);
                    }
                    None => {
                        cfg.secrets.remove(&f.key);
                    }
                },
                _ => match given(&d.values) {
                    Some(v) => {
                        cfg.values.insert(f.key.clone(), v);
                    }
                    None => {
                        cfg.values.remove(&f.key);
                    }
                },
            }
        }
        let id = cfg.id.clone();
        store.save(cfg).map_err(refuse)?;
        (self.env.audit)("dash.source_saved", &id);
        Ok(id)
    }

    // F-SDK-3030: the data source's own schema (the top level of `browse`: its metrics, tables or indices) narrowed to the names that begin with the word, six at most.
    // Only the schema is asked, never the query; a source that cannot be set up or does not answer is no completion (the app does not show that as an error).
    // To remove: delete this method.
    fn complete(&mut self, source: &str, word: &str) -> Result<Vec<String>, DashError> {
        let w = word.to_lowercase();
        if w.is_empty() || source.is_empty() {
            return Ok(Vec::new());
        }
        let (_, src) = self.env.source(source).map_err(|e| DashError::Refused(e.to_string()))?;
        let nodes = src.browse(&[], &Cancel::new()).map_err(|e| DashError::Refused(e.to_string()))?;
        Ok(nodes.into_iter().map(|n| n.name).filter(|n| n.to_lowercase().starts_with(&w)).take(6).collect())
    }

    // F-SDK-7600: a new secret typed in the form goes to the person's vault through the engine's `create_vault_entry` (the same call the old tile made); the name is made
    // from the kind and the field and the time, so two sources of one kind never share an entry. The secret is not kept, logged or audited here: the engine audits
    // only the name. To remove: delete this method.
    fn new_secret(&mut self, name: &str, secret: &str) -> Result<String, DashError> {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let entry = format!("dash-{slug}-{}", (self.env.now_ms)());
        self.env.create_vault_entry(&entry, secret).map_err(|e| {
            let e = e.trim().to_string();
            DashError::Refused(if e.is_empty() { "The vault did not take the secret.".to_string() } else { format!("{}{}", e[..1].to_uppercase(), &e[1..]) })
        })
    }

    // F-SDK-7497: removing a source goes through the engine (administrator only, audited as `dash.source_removed`). To remove: delete this method.
    fn remove_source(&mut self, id: &str) -> Result<(), DashError> {
        self.env.remove_source(id).map_err(|e| {
            let e = e.trim().to_string();
            DashError::Refused(if e.is_empty() { "The source could not be removed.".to_string() } else { format!("{}{}", e[..1].to_uppercase(), &e[1..]) })
        })
    }

    // F-SDK-3033: the only place an address changes; the engine checks the person is an administrator and the network policy, keeps the rest of the source and audits it.
    fn use_cluster_address(&mut self, id: &str) -> Result<String, DashError> {
        self.env.use_cluster_address(id).map_err(|e| {
            let e = e.trim().to_string();
            DashError::Refused(if e.is_empty() { "The address could not be changed.".to_string() } else { format!("{}{}", e[..1].to_uppercase(), &e[1..]) })
        })
    }

    fn shares(&mut self, board: &str) -> Result<Vec<ShareRow>, DashError> {
        if board.starts_with("share:") {
            return Err(DashError::Refused("This dashboard was shared with you; only its owner can share it.".into()));
        }
        Ok(self.env.shared_with(board).into_iter().map(|g| ShareRow { name: g.name, operator: g.role == Role::Operator }).collect())
    }

    fn set_shares(&mut self, board: &str, with: &[ShareRow]) -> Result<(), DashError> {
        let grants: Vec<Grant> = with.iter().filter(|w| !w.name.trim().is_empty()).map(|w| Grant { name: w.name.trim().to_string(), role: if w.operator { Role::Operator } else { Role::Viewer } }).collect();
        self.env.set_shares(board, &grants).map(|_| ()).map_err(DashError::Refused)
    }

    fn zoom(&mut self, from_ms: i64, to_ms: i64) -> Result<(), DashError> {
        if to_ms <= from_ms {
            return Err(DashError::Refused("The window must end after it begins.".into()));
        }
        let Some(o) = self.open.as_mut() else { return Ok(()) };
        // the window is the person's choice for this viewing; the dashboard file is not changed
        o.dash.time.from = from_ms.to_string();
        o.dash.time.to = to_ms.to_string();
        self.start();
        Ok(())
    }
}
