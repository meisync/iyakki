//! The DASH port: what an SDK app needs to show dashboards and nothing else. The app never opens a data source, never runs a query, never reads a file or the clock
//! (the core rule): it asks the port, which knows the signed-in person, which boards they own or were shared, which data sources they may use, and which answers at once.
//! A panel's query runs on the port's side; the app reads the state of each panel (`Loading`, `Failed`, `Ready`) twice a second while a board is open.
//!
//! The types are plain data of this module (the shell's port converts from the dashboard engine, `iyakki-dash`, so the app and the in-memory port need no engine crate).
//! [`MemDash`] is the in-memory port for tests and the browser preview: two boards, a handful of panels of every kind, three data sources; clones share one state, so a
//! test keeps a handle, hands the other to the app and changes what the boards "hold" while the app runs. Every ask is recorded in `asked()`.
//!
//! The read side (F-SDK-948): the list of boards, a board with its panels (line, area, bar, stacked bars, pie, donut, heatmap, stat, gauge, table, text), one panel
//! enlarged, the time range (or a window zoomed into) and the data sources with their state. The editing side (F-SDK-1241): [`BoardSpec`], a board as the editor holds
//! it (panels with their data source and query text, variables), `spec`, `save`, `create` (from a template), `delete`, `export`, `import`, the CSV of a panel; and
//! (F-SDK-1242) testing a data source and sharing a board with other accounts. Every one of these has a default that refuses in words, so a port that has no editor
//! needs no change.

use std::cell::RefCell;
use std::rc::Rc;

/// The most points of one line the app draws (the port thins longer ones).
pub const MAX_POINTS: usize = 2000;

/// How a number is written on an axis and in a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    None,
    Percent,
    /// 0 to 1 shown as 0 to 100 %.
    Percent01,
    Bytes,
    BytesPerSec,
    Seconds,
    Millis,
}

impl Unit {
    /// Every unit, in the order the editor offers them.
    pub const ALL: [Unit; 7] = [Unit::None, Unit::Percent, Unit::Percent01, Unit::Bytes, Unit::BytesPerSec, Unit::Seconds, Unit::Millis];

    /// The words the editor shows.
    pub fn label(self) -> &'static str {
        match self {
            Unit::None => "no unit",
            Unit::Percent => "percent (0 to 100)",
            Unit::Percent01 => "percent (0 to 1)",
            Unit::Bytes => "bytes",
            Unit::BytesPerSec => "bytes per second",
            Unit::Seconds => "seconds",
            Unit::Millis => "milliseconds",
        }
    }

    /// `12.5%`, `1.5 GB`, `340 ms`: one rule for the axis, the cards and the tests.
    pub fn format(self, v: f64) -> String {
        let n = |x: f64| {
            if x.abs() >= 100.0 || (x - x.round()).abs() < 0.005 {
                format!("{x:.0}")
            } else if x.abs() >= 10.0 {
                format!("{x:.1}")
            } else {
                format!("{x:.2}")
            }
        };
        match self {
            Unit::None => n(v),
            Unit::Percent => format!("{}%", n(v)),
            Unit::Percent01 => format!("{}%", n(v * 100.0)),
            Unit::Bytes | Unit::BytesPerSec => {
                let (mut x, mut i) = (v, 0);
                let names = ["B", "KB", "MB", "GB", "TB"];
                while x.abs() >= 1024.0 && i < names.len() - 1 {
                    x /= 1024.0;
                    i += 1;
                }
                format!("{} {}{}", n(x), names[i], if self == Unit::BytesPerSec { "/s" } else { "" })
            }
            Unit::Seconds => {
                if v.abs() >= 3600.0 {
                    format!("{} h", n(v / 3600.0))
                } else if v.abs() >= 60.0 {
                    format!("{} min", n(v / 60.0))
                } else {
                    format!("{} s", n(v))
                }
            }
            Unit::Millis => {
                if v.abs() >= 1000.0 {
                    format!("{} s", n(v / 1000.0))
                } else {
                    format!("{} ms", n(v))
                }
            }
        }
    }
}

/// The kind of picture a panel draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visual {
    Line,
    Area,
    Bar,
    Stat,
    Gauge,
    Table,
    /// Time buckets as columns, each stacked from the series (a body of lines).
    StackedBar,
    /// Named values as slices of a circle (a body of bars); the donut has a hole.
    Pie,
    Donut,
    /// Series as rows and time buckets as columns, coloured by value (a body of lines).
    Heatmap,
    /// Words the person wrote (the body is text).
    Text,
}

impl Visual {
    /// Every kind, in the order the editor offers them.
    pub const ALL: [Visual; 11] = [Visual::Line, Visual::Area, Visual::Bar, Visual::StackedBar, Visual::Pie, Visual::Donut, Visual::Heatmap, Visual::Stat, Visual::Gauge, Visual::Table, Visual::Text];

    pub fn label(self) -> &'static str {
        match self {
            Visual::Line => "Line",
            Visual::Area => "Area",
            Visual::Bar => "Bars",
            Visual::Stat => "Stat",
            Visual::Gauge => "Gauge",
            Visual::Table => "Table",
            Visual::StackedBar => "Stacked bars",
            Visual::Pie => "Pie",
            Visual::Donut => "Donut",
            Visual::Heatmap => "Heatmap",
            Visual::Text => "Text",
        }
    }

    /// The panel asks its data source (a text panel does not).
    pub fn needs_query(self) -> bool {
        self != Visual::Text
    }
}

/// One line of a chart: milliseconds since the epoch and a value, oldest first.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Line {
    pub name: String,
    pub points: Vec<(i64, f64)>,
    /// Drawn against the axis on the right (a series of another unit or another size).
    pub right: bool,
}

/// What a panel shows once its query has answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Lines(Vec<Line>),
    /// Named values, drawn as bars.
    Bars(Vec<(String, f64)>),
    /// One big number and its caption.
    Stat { value: f64, caption: String },
    /// A value between `min` and `max`.
    Gauge { value: f64, min: f64, max: f64 },
    Table { columns: Vec<String>, rows: Vec<Vec<String>> },
    /// The words of a text panel.
    Text(String),
    Empty,
}

/// What a value up to a step means for a stat, a gauge or a bar: from this value up the tone applies (the highest step at or below the value wins).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub value: f64,
    pub tone: DashTone,
}

/// The tones a threshold may colour with (the Look's own colours; no colour is written here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashTone {
    Ok,
    Warn,
    Err,
    Accent,
}

impl DashTone {
    pub fn word(self) -> &'static str {
        match self {
            DashTone::Ok => "green",
            DashTone::Warn => "amber",
            DashTone::Err => "red",
            DashTone::Accent => "accent",
        }
    }
    pub fn parse(w: &str) -> Option<DashTone> {
        Some(match w.trim().to_ascii_lowercase().as_str() {
            "green" | "ok" => DashTone::Ok,
            "amber" | "warn" | "yellow" => DashTone::Warn,
            "red" | "err" | "error" => DashTone::Err,
            "accent" | "blue" => DashTone::Accent,
            _ => return None,
        })
    }
}

/// The tone of a value among the steps, none when below all of them.
pub fn tone_for(steps: &[Step], v: f64) -> Option<DashTone> {
    steps.iter().filter(|s| v >= s.value).max_by(|a, b| a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal)).map(|s| s.tone)
}

/// How a panel stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelState {
    Loading,
    /// The sentence to show (the data source's own words, never a credential).
    Failed(String),
    Ready,
}

/// Where a panel sits on the board's 24-column grid (the old tile's grid; a narrow pane stacks panels in this order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// One panel of an open board.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelView {
    pub id: String,
    pub title: String,
    pub visual: Visual,
    pub unit: Unit,
    pub cell: Cell,
    pub state: PanelState,
    pub body: Body,
    /// Notices of the data source ("1 of 40 series shown").
    pub notes: Vec<String>,
    /// Thresholds: the stat and the gauge are coloured by the step the value is in, bars by the step each bar is in.
    pub steps: Vec<Step>,
}

/// One row of the list of boards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardRow {
    pub id: String,
    pub title: String,
    pub panels: usize,
    /// Shared with the person by someone else (read only for them).
    pub shared: bool,
}

/// An open board.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub id: String,
    pub title: String,
    pub description: String,
    /// The time range now (`1h`), one of [`RANGES`].
    pub range: String,
    pub panels: Vec<PanelView>,
}

/// The ranges the person can choose, shortest first.
pub const RANGES: [&str; 8] = ["5m", "15m", "1h", "6h", "24h", "7d", "30d", "90d"];

/// How a data source stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceState {
    Unknown,
    Ok,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRow {
    pub id: String,
    pub name: String,
    /// `prometheus`, `postgres`, `files` ...
    pub kind: String,
    pub shared: bool,
    pub state: SourceState,
}

/// Why the port said no.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DashError {
    /// The sentence to show (no such board, not allowed, the folder cannot be read).
    Refused(String),
    /// This program is not given dashboards (the UI over the core's socket).
    Unavailable,
}

impl DashError {
    pub fn sentence(&self) -> String {
        match self {
            DashError::Refused(s) => s.clone(),
            DashError::Unavailable => "Dashboards are not available now.".into(),
        }
    }
}

/// A panel's numbers as CSV text (what the Export CSV button and the tool give): a line series is `time,series,value` rows, bars are `name,value`, a table is its
/// own columns, a stat and a gauge one row. A value with a comma, a quote or a line break is quoted. A panel with no numbers is refused in words.
pub fn body_csv(body: &Body) -> Result<String, String> {
    let csv = |v: &str| if v.contains([',', '"', '\n']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v.to_string() };
    match body {
        Body::Lines(lines) => {
            let mut out = String::from("time,series,value\n");
            for l in lines {
                for (t, v) in &l.points {
                    out.push_str(&format!("{t},{},{v}\n", csv(&l.name)));
                }
            }
            Ok(out)
        }
        Body::Bars(bars) => Ok(std::iter::once("name,value\n".to_string()).chain(bars.iter().map(|(n, v)| format!("{},{v}\n", csv(n)))).collect()),
        Body::Table { columns, rows } => Ok(std::iter::once(format!("{}\n", columns.iter().map(|c| csv(c)).collect::<Vec<_>>().join(","))).chain(rows.iter().map(|r| format!("{}\n", r.iter().map(|c| csv(c)).collect::<Vec<_>>().join(",")))).collect()),
        Body::Stat { value, caption } => Ok(format!("value,caption\n{value},{}\n", csv(caption))),
        Body::Gauge { value, min, max } => Ok(format!("value,min,max\n{value},{min},{max}\n")),
        Body::Text(_) | Body::Empty => Err("This panel has no numbers to export.".into()),
    }
}

/// The most panels, variables, templates and shares the editor holds.
pub const MAX_PANELS: usize = 60;
pub const MAX_VARS: usize = 20;
pub const MAX_TEMPLATES: usize = 40;
pub const MAX_SHARES: usize = 50;
/// The longest text of a query and of a text panel the editor takes.
pub const MAX_QUERY: usize = 4000;
/// The most characters of an exported dashboard or of a panel's CSV.
pub const MAX_EXPORT: usize = 400_000;
/// The refresh periods of a board, in seconds (0 is off).
pub const REFRESH: [u32; 6] = [0, 5, 10, 30, 60, 300];

/// A panel as the editor holds it: what it shows and where it asks.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelSpec {
    pub id: String,
    pub title: String,
    pub visual: Visual,
    pub unit: Unit,
    /// The data source's id (empty: the board's own).
    pub source: String,
    /// The query as the person writes it (the language of the data source).
    pub query: String,
    pub cell: Cell,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub steps: Vec<Step>,
    /// The words of a text panel.
    pub text: String,
}

impl PanelSpec {
    pub fn new(id: &str, title: &str, visual: Visual) -> PanelSpec {
        PanelSpec { id: id.into(), title: title.into(), visual, unit: Unit::None, source: String::new(), query: String::new(), cell: Cell { x: 0, y: 0, w: 12, h: 6 }, min: None, max: None, steps: Vec::new(), text: String::new() }
    }
}

/// What a variable offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VarKind {
    /// Fixed choices.
    Custom(Vec<String>),
    /// Step choices (`1m`, `5m`, `1h`).
    Interval(Vec<String>),
    /// The first column of a query on a data source.
    Query { source: String, query: String },
}

/// A variable of a board: a name a query writes as `$name`, and the choice made now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarSpec {
    pub name: String,
    pub label: String,
    pub kind: VarKind,
    pub current: Vec<String>,
    pub multi: bool,
}

/// A board as the editor holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardSpec {
    pub id: String,
    pub title: String,
    pub description: String,
    /// Seconds between two runs of the panels, one of [`REFRESH`].
    pub refresh_s: u32,
    /// The data source a panel uses when it names none.
    pub default_source: String,
    pub variables: Vec<VarSpec>,
    pub panels: Vec<PanelSpec>,
}

/// A ready-made board and the kind of data source it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateRow {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub about: String,
}

/// An account a board is shared with, and whether it may run the panels' queries again (an operator) or only look (a viewer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub name: String,
    pub operator: bool,
}

/// What the app asks. Every call answers at once; a query that takes time shows as `Loading` until it is done.
pub trait DashPort {
    /// The person's boards (their own and those shared with them), the last opened first.
    fn boards(&mut self) -> Result<Vec<BoardRow>, DashError>;
    /// Open a board: its panels start to load.
    fn open(&mut self, id: &str) -> Result<(), DashError>;
    /// The open board with the state of every panel now; `None` when none is open.
    fn board(&mut self) -> Option<Board>;
    /// Change the time range of the open board (one of [`RANGES`]); the panels load again.
    fn set_range(&mut self, range: &str) -> Result<(), DashError>;
    /// Run every panel of the open board again.
    fn refresh(&mut self);
    /// Leave the open board (its queries are cancelled).
    fn close(&mut self);
    /// The person's data sources and how each stands.
    fn sources(&mut self) -> Result<Vec<SourceRow>, DashError>;

    // ---- the editing side (F-SDK-1241, F-SDK-1242): every call has a default that says the editor is not here
    /// A board as the editor holds it.
    fn spec(&mut self, _id: &str) -> Result<BoardSpec, DashError> {
        Err(DashError::Refused("The editor is not available here.".into()))
    }
    /// Write a board (a new id for a new board); the port refuses what is not valid in a sentence and the file is not touched. The id.
    fn save(&mut self, _b: &BoardSpec) -> Result<String, DashError> {
        Err(DashError::Refused("The editor is not available here.".into()))
    }
    /// Make a board with this title, empty or from a template and one of the person's data sources; its id.
    fn create(&mut self, _title: &str, _template: Option<(&str, &str)>) -> Result<String, DashError> {
        Err(DashError::Refused("Making a dashboard is not available here.".into()))
    }
    /// Delete a board of the person's own. The app asks first.
    fn delete(&mut self, _id: &str) -> Result<(), DashError> {
        Err(DashError::Refused("Deleting a dashboard is not available here.".into()))
    }
    /// The templates to start from.
    fn templates(&mut self) -> Result<Vec<TemplateRow>, DashError> {
        Ok(Vec::new())
    }
    /// A board as text a person can keep or send (never a secret).
    fn export(&mut self, _id: &str) -> Result<String, DashError> {
        Err(DashError::Refused("Export is not available here.".into()))
    }
    /// Make a board of the person's own from exported text; its id.
    fn import(&mut self, _text: &str) -> Result<String, DashError> {
        Err(DashError::Refused("Import is not available here.".into()))
    }
    /// The numbers of one panel of the open board as CSV text.
    fn panel_csv(&mut self, _panel: &str) -> Result<String, DashError> {
        Err(DashError::Refused("Export is not available here.".into()))
    }
    /// Try a data source now and say how it stands.
    fn test_source(&mut self, _id: &str) -> Result<SourceState, DashError> {
        Ok(SourceState::Unknown)
    }
    /// Who the person's own board is shared with.
    fn shares(&mut self, _board: &str) -> Result<Vec<ShareRow>, DashError> {
        Err(DashError::Refused("Sharing is not available here.".into()))
    }
    /// Share a board with these accounts (and no others). The app asks first and says who will see the board's numbers.
    fn set_shares(&mut self, _board: &str, _with: &[ShareRow]) -> Result<(), DashError> {
        Err(DashError::Refused("Sharing is not available here.".into()))
    }
    /// Show this window of time (milliseconds since the epoch) for this viewing; the panels load again. `range` of the board reads `custom` while it holds.
    fn zoom(&mut self, _from_ms: i64, _to_ms: i64) -> Result<(), DashError> {
        Err(DashError::Refused("Zooming in time is not available here.".into()))
    }
}

#[derive(Default)]
struct MemState {
    down: Option<String>,
    boards: Vec<Board>,
    shared: Vec<String>,
    sources: Vec<SourceRow>,
    open: Option<usize>,
    /// Calls of `board()` still to answer `Loading` for each panel after an open or a refresh.
    loading_left: u32,
    asked: Vec<String>,
    /// What `save` wrote: the editor's view of a board (query text and source), by id.
    specs: Vec<BoardSpec>,
    templates: Vec<TemplateRow>,
    shares: Vec<(String, Vec<ShareRow>)>,
    next: u32,
}

/// The in-memory port (clones share one state).
#[derive(Clone, Default)]
pub struct MemDash {
    s: Rc<RefCell<MemState>>,
}

fn line(name: &str, f: impl Fn(i64) -> f64) -> Line {
    Line { name: name.into(), points: (0..60).map(|i| (1_700_000_000_000 + i * 60_000, f(i))).collect(), right: false }
}

fn panel(id: &str, title: &str, visual: Visual, unit: Unit, cell: (i32, i32, i32, i32), body: Body) -> PanelView {
    PanelView { id: id.into(), title: title.into(), visual, unit, cell: Cell { x: cell.0, y: cell.1, w: cell.2, h: cell.3 }, state: PanelState::Ready, body, notes: Vec::new(), steps: Vec::new() }
}

impl MemDash {
    /// Two boards: "This computer" with every kind of panel, and "Empty board"; three sources.
    pub fn demo() -> MemDash {
        let m = MemDash::default();
        {
            let mut s = m.s.borrow_mut();
            s.boards.push(Board {
                id: "this-computer".into(),
                title: "This computer".into(),
                description: "CPU, memory and disks of this computer".into(),
                range: "1h".into(),
                panels: vec![
                    panel("cpu", "CPU", Visual::Line, Unit::Percent, (0, 0, 12, 6), Body::Lines(vec![line("user", |i| 20.0 + (i as f64 * 0.4).sin() * 10.0), line("system", |i| 8.0 + (i as f64 * 0.3).cos() * 3.0)])),
                    panel("mem", "Memory", Visual::Area, Unit::Bytes, (12, 0, 12, 6), Body::Lines(vec![line("used", |i| 4.0e9 + i as f64 * 2.0e7)])),
                    panel("disk", "Disk use", Visual::Bar, Unit::Percent, (0, 6, 8, 5), Body::Bars(vec![("/".into(), 61.0), ("/home".into(), 34.0), ("/var".into(), 12.0)])),
                    panel("up", "Uptime", Visual::Stat, Unit::Seconds, (8, 6, 4, 5), Body::Stat { value: 93_600.0, caption: "since the last start".into() }),
                    panel("temp", "Temperature", Visual::Gauge, Unit::None, (12, 6, 4, 5), Body::Gauge { value: 54.0, min: 0.0, max: 100.0 }),
                    panel(
                        "top",
                        "Busiest processes",
                        Visual::Table,
                        Unit::None,
                        (16, 6, 8, 5),
                        Body::Table { columns: vec!["Process".into(), "CPU".into()], rows: vec![vec!["iyakki-agent".into(), "12%".into()], vec!["k3s".into(), "9%".into()], vec!["firefox".into(), "4%".into()]] },
                    ),
                ],
            });
            s.templates = vec![
                TemplateRow { id: "node-exporter".into(), title: "Prometheus: node CPU, memory, disk".into(), kind: "prometheus".into(), about: "Hosts monitored by node_exporter.".into() },
                TemplateRow { id: "k3s-local".into(), title: "Local cluster (k3s)".into(), kind: "kube".into(), about: "Nodes, pods and their problems.".into() },
            ];
            s.boards.push(Board { id: "empty".into(), title: "Empty board".into(), description: String::new(), range: "6h".into(), panels: Vec::new() });
            s.shared.push("empty".into());
            s.sources = vec![
                SourceRow { id: "local".into(), name: "This computer".into(), kind: "system".into(), shared: false, state: SourceState::Ok },
                SourceRow { id: "prom".into(), name: "Prometheus (lab)".into(), kind: "prometheus".into(), shared: true, state: SourceState::Failed("Connection refused".into()) },
                SourceRow { id: "files".into(), name: "CSV files".into(), kind: "files".into(), shared: false, state: SourceState::Unknown },
            ];
        }
        m
    }

    /// Make every call fail with this sentence (`None`: work again).
    pub fn set_down(&self, why: Option<&str>) {
        self.s.borrow_mut().down = why.map(String::from);
    }

    /// Make the panel `id` of every board fail with this sentence.
    pub fn fail_panel(&self, id: &str, why: &str) {
        for b in self.s.borrow_mut().boards.iter_mut() {
            for p in b.panels.iter_mut().filter(|p| p.id == id) {
                p.state = PanelState::Failed(why.into());
                p.body = Body::Empty;
            }
        }
    }

    /// How many `board()` calls answer `Loading` after an open or a refresh (default 0).
    pub fn set_loading_calls(&self, n: u32) {
        self.s.borrow_mut().loading_left = n;
    }

    /// Replace the body of one panel of every board (a long table for the paging test).
    pub fn set_body(&self, panel: &str, body: Body) {
        for b in self.s.borrow_mut().boards.iter_mut() {
            for p in b.panels.iter_mut().filter(|p| p.id == panel) {
                p.body = body.clone();
            }
        }
    }

    /// Add `n` more panels (a tall board for the scroll test).
    pub fn add_panels(&self, n: usize) {
        let mut s = self.s.borrow_mut();
        let b = &mut s.boards[0];
        let top = b.panels.iter().map(|p| p.cell.y + p.cell.h).max().unwrap_or(0);
        for i in 0..n {
            let id = format!("extra-{i}");
            b.panels.push(panel(&id, &format!("Extra {i}"), Visual::Line, Unit::None, (0, top + i as i32 * 5, 24, 5), Body::Lines(vec![line("v", |j| (j as f64 * 0.2 + i as f64).sin() * 10.0)])));
        }
    }

    /// What the editor holds of a board now (what `spec` answers).
    pub fn saved_spec(&self, id: &str) -> Option<BoardSpec> {
        let s = self.s.borrow();
        s.specs.iter().find(|b| b.id == id).cloned().or_else(|| s.boards.iter().find(|b| b.id == id).map(spec_of))
    }

    /// Every ask so far, in words (`boards`, `open this-computer`, `range 6h`, `refresh`, `close`, `sources`).
    pub fn asked(&self) -> Vec<String> {
        self.s.borrow().asked.clone()
    }

    fn check(&self, what: &str) -> Result<(), DashError> {
        let mut s = self.s.borrow_mut();
        s.asked.push(what.into());
        match &s.down {
            Some(d) => Err(DashError::Refused(d.clone())),
            None => Ok(()),
        }
    }
}

/// The editor's view of a board that was never edited: its panels with the source `local` and a sample query.
fn spec_of(b: &Board) -> BoardSpec {
    BoardSpec {
        id: b.id.clone(),
        title: b.title.clone(),
        description: b.description.clone(),
        refresh_s: 0,
        default_source: "local".into(),
        variables: Vec::new(),
        panels: b
            .panels
            .iter()
            .map(|p| PanelSpec { id: p.id.clone(), title: p.title.clone(), visual: p.visual, unit: p.unit, source: String::new(), query: if p.visual.needs_query() { format!("{} metric", p.id) } else { String::new() }, cell: p.cell, min: None, max: None, steps: p.steps.clone(), text: String::new() })
            .collect(),
    }
}

/// A sample body for a panel the editor just made (the memory port has no data source to ask).
fn sample_body(v: Visual) -> Body {
    match v {
        Visual::Line | Visual::Area | Visual::StackedBar | Visual::Heatmap => Body::Lines(vec![line("a", |i| 10.0 + (i as f64 * 0.3).sin() * 4.0), line("b", |i| 6.0 + (i as f64 * 0.2).cos() * 2.0)]),
        Visual::Bar | Visual::Pie | Visual::Donut => Body::Bars(vec![("one".into(), 5.0), ("two".into(), 3.0), ("three".into(), 2.0)]),
        Visual::Stat => Body::Stat { value: 42.0, caption: "sample".into() },
        Visual::Gauge => Body::Gauge { value: 42.0, min: 0.0, max: 100.0 },
        Visual::Table => Body::Table { columns: vec!["name".into(), "value".into()], rows: vec![vec!["a".into(), "1".into()], vec!["b".into(), "2".into()]] },
        Visual::Text => Body::Empty,
    }
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit())
}

impl DashPort for MemDash {
    fn boards(&mut self) -> Result<Vec<BoardRow>, DashError> {
        self.check("boards")?;
        let s = self.s.borrow();
        Ok(s.boards.iter().map(|b| BoardRow { id: b.id.clone(), title: b.title.clone(), panels: b.panels.len(), shared: s.shared.contains(&b.id) }).collect())
    }

    fn open(&mut self, id: &str) -> Result<(), DashError> {
        self.check(&format!("open {id}"))?;
        let mut s = self.s.borrow_mut();
        let Some(i) = s.boards.iter().position(|b| b.id == id) else { return Err(DashError::Refused("There is no such dashboard.".into())) };
        s.open = Some(i);
        Ok(())
    }

    fn board(&mut self) -> Option<Board> {
        let mut s = self.s.borrow_mut();
        let i = s.open?;
        let mut b = s.boards[i].clone();
        if s.loading_left > 0 {
            s.loading_left -= 1;
            for p in b.panels.iter_mut() {
                p.state = PanelState::Loading;
                p.body = Body::Empty;
            }
        }
        Some(b)
    }

    fn set_range(&mut self, range: &str) -> Result<(), DashError> {
        self.check(&format!("range {range}"))?;
        let mut s = self.s.borrow_mut();
        if !RANGES.contains(&range) {
            return Err(DashError::Refused("That time range is not offered.".into()));
        }
        if let Some(i) = s.open {
            s.boards[i].range = range.into();
        }
        Ok(())
    }

    fn refresh(&mut self) {
        let _ = self.check("refresh");
    }

    fn close(&mut self) {
        let _ = self.check("close");
        self.s.borrow_mut().open = None;
    }

    fn sources(&mut self) -> Result<Vec<SourceRow>, DashError> {
        self.check("sources")?;
        Ok(self.s.borrow().sources.clone())
    }

    fn spec(&mut self, id: &str) -> Result<BoardSpec, DashError> {
        self.check(&format!("spec {id}"))?;
        self.saved_spec(id).ok_or_else(|| DashError::Refused("There is no such dashboard.".into()))
    }

    fn save(&mut self, b: &BoardSpec) -> Result<String, DashError> {
        self.check(&format!("save {}", b.id))?;
        let refuse = |t: String| Err(DashError::Refused(t));
        if b.title.trim().is_empty() {
            return refuse("A dashboard needs a title.".into());
        }
        if b.panels.len() > MAX_PANELS {
            return refuse(format!("A dashboard holds {MAX_PANELS} panels at most."));
        }
        if b.variables.len() > MAX_VARS {
            return refuse(format!("A dashboard holds {MAX_VARS} variables at most."));
        }
        if !REFRESH.contains(&b.refresh_s) {
            return refuse("That refresh period is not offered.".into());
        }
        let mut s = self.s.borrow_mut();
        let mut ids: Vec<&str> = b.panels.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return refuse("Two panels have the same id.".into());
        }
        let mut names: Vec<&str> = b.variables.iter().map(|v| v.name.as_str()).collect();
        if let Some(v) = b.variables.iter().find(|v| !valid_name(&v.name)) {
            return refuse(format!("`{}` cannot be a variable name: use letters, digits and _, not starting with a digit.", v.name));
        }
        names.sort_unstable();
        if names.windows(2).any(|w| w[0] == w[1]) {
            return refuse("Two variables have the same name.".into());
        }
        for p in &b.panels {
            if p.title.trim().is_empty() {
                return refuse("Every panel needs a title.".into());
            }
            if p.visual.needs_query() && p.query.trim().is_empty() {
                return refuse(format!("Panel {} has no query.", p.title));
            }
            if p.query.chars().count() > MAX_QUERY || p.text.chars().count() > MAX_QUERY {
                return refuse(format!("The text of panel {} is longer than {MAX_QUERY} characters.", p.title));
            }
            let src = if p.source.is_empty() { b.default_source.as_str() } else { p.source.as_str() };
            if p.visual.needs_query() && !src.is_empty() && !s.sources.iter().any(|x| x.id == src) {
                return refuse(format!("Panel {} uses a data source that is not there.", p.title));
            }
            if let (Some(lo), Some(hi)) = (p.min, p.max) {
                if lo >= hi {
                    return refuse(format!("Panel {}: the smallest value must be under the largest.", p.title));
                }
            }
        }
        let id = if b.id.is_empty() {
            s.next += 1;
            format!("board{}", s.next)
        } else {
            b.id.clone()
        };
        let mut spec = b.clone();
        spec.id = id.clone();
        let panels: Vec<PanelView> = b
            .panels
            .iter()
            .map(|p| PanelView { id: p.id.clone(), title: p.title.clone(), visual: p.visual, unit: p.unit, cell: p.cell, state: PanelState::Ready, body: if p.visual == Visual::Text { Body::Text(p.text.clone()) } else { sample_body(p.visual) }, notes: Vec::new(), steps: p.steps.clone() })
            .collect();
        let range = s.boards.iter().find(|x| x.id == id).map(|x| x.range.clone()).unwrap_or_else(|| "1h".into());
        let view = Board { id: id.clone(), title: b.title.clone(), description: b.description.clone(), range, panels };
        match s.boards.iter().position(|x| x.id == id) {
            Some(i) => {
                s.boards[i] = view;
            }
            None => s.boards.push(view),
        }
        s.specs.retain(|x| x.id != id);
        s.specs.push(spec);
        s.asked.push(format!("saved {id}"));
        Ok(id)
    }

    fn create(&mut self, title: &str, template: Option<(&str, &str)>) -> Result<String, DashError> {
        self.check(&format!("create {title}"))?;
        if title.trim().is_empty() {
            return Err(DashError::Refused("A dashboard needs a title.".into()));
        }
        let mut spec = BoardSpec { id: String::new(), title: title.trim().into(), description: String::new(), refresh_s: 0, default_source: "local".into(), variables: Vec::new(), panels: Vec::new() };
        if let Some((t, source)) = template {
            let known = self.s.borrow().templates.iter().any(|x| x.id == t);
            if !known {
                return Err(DashError::Refused(format!("There is no template `{t}`.")));
            }
            if !self.s.borrow().sources.iter().any(|x| x.id == source) {
                return Err(DashError::Refused("Choose one of your data sources for the template.".into()));
            }
            spec.default_source = source.into();
            let mut p = PanelSpec::new("p1", "From the template", Visual::Line);
            p.query = "up".into();
            spec.panels.push(p);
        }
        self.save(&spec)
    }

    fn delete(&mut self, id: &str) -> Result<(), DashError> {
        self.check(&format!("delete {id}"))?;
        let mut s = self.s.borrow_mut();
        if s.shared.iter().any(|x| x == id) {
            return Err(DashError::Refused("This dashboard was shared with you; only its owner can delete it.".into()));
        }
        let Some(i) = s.boards.iter().position(|b| b.id == id) else { return Err(DashError::Refused("There is no such dashboard.".into())) };
        s.boards.remove(i);
        s.specs.retain(|x| x.id != id);
        match s.open {
            Some(o) if o == i => s.open = None,
            Some(o) if o > i => s.open = Some(o - 1),
            _ => {}
        }
        Ok(())
    }

    fn templates(&mut self) -> Result<Vec<TemplateRow>, DashError> {
        self.check("templates")?;
        Ok(self.s.borrow().templates.clone())
    }

    fn export(&mut self, id: &str) -> Result<String, DashError> {
        self.check(&format!("export {id}"))?;
        let b = self.saved_spec(id).ok_or_else(|| DashError::Refused("There is no such dashboard.".into()))?;
        let mut t = format!("dashboard {}\n", b.title);
        for p in &b.panels {
            t.push_str(&format!("panel {} | {} | {} | {}\n", p.id, p.visual.label(), p.title, p.query));
        }
        Ok(t)
    }

    fn import(&mut self, text: &str) -> Result<String, DashError> {
        self.check(&format!("import {} chars", text.chars().count()))?;
        if text.chars().count() > MAX_EXPORT {
            return Err(DashError::Refused("That text is too long to be a dashboard.".into()));
        }
        let mut lines = text.split(['\n', ';']).map(str::trim);
        let title = lines.next().and_then(|l| l.strip_prefix("dashboard ")).map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| DashError::Refused("This is not an exported dashboard: the first line must be `dashboard TITLE`.".into()))?;
        let mut spec = BoardSpec { id: String::new(), title: title.into(), description: String::new(), refresh_s: 0, default_source: "local".into(), variables: Vec::new(), panels: Vec::new() };
        for l in lines.filter(|l| !l.is_empty()) {
            let w: Vec<&str> = l.strip_prefix("panel ").map(|r| r.split('|').map(str::trim).collect()).unwrap_or_default();
            let visual = w.get(1).and_then(|v| Visual::ALL.iter().copied().find(|x| x.label() == *v));
            match (w.first(), visual, w.get(2), w.get(3)) {
                (Some(id), Some(v), Some(t), Some(q)) => {
                    let mut p = PanelSpec::new(id, t, v);
                    p.query = (*q).into();
                    spec.panels.push(p);
                }
                _ => return Err(DashError::Refused(format!("I could not read this line: {}", l.chars().take(60).collect::<String>()))),
            }
        }
        self.save(&spec)
    }

    fn panel_csv(&mut self, panel: &str) -> Result<String, DashError> {
        self.check(&format!("csv {panel}"))?;
        let s = self.s.borrow();
        let Some(b) = s.open.and_then(|i| s.boards.get(i)) else { return Err(DashError::Refused("No dashboard is open.".into())) };
        let p = b.panels.iter().find(|p| p.id == panel).ok_or_else(|| DashError::Refused("The open dashboard has no such panel.".into()))?;
        body_csv(&p.body).map_err(DashError::Refused)
    }

    fn test_source(&mut self, id: &str) -> Result<SourceState, DashError> {
        self.check(&format!("test {id}"))?;
        let mut s = self.s.borrow_mut();
        let src = s.sources.iter_mut().find(|x| x.id == id).ok_or_else(|| DashError::Refused("There is no such data source.".into()))?;
        if src.state == SourceState::Unknown {
            src.state = SourceState::Ok;
        }
        Ok(src.state.clone())
    }

    fn shares(&mut self, board: &str) -> Result<Vec<ShareRow>, DashError> {
        self.check(&format!("shares {board}"))?;
        let s = self.s.borrow();
        if !s.boards.iter().any(|b| b.id == board) {
            return Err(DashError::Refused("There is no such dashboard.".into()));
        }
        if s.shared.iter().any(|x| x == board) {
            return Err(DashError::Refused("This dashboard was shared with you; only its owner can share it.".into()));
        }
        Ok(s.shares.iter().find(|x| x.0 == board).map(|x| x.1.clone()).unwrap_or_default())
    }

    fn set_shares(&mut self, board: &str, with: &[ShareRow]) -> Result<(), DashError> {
        self.check(&format!("set_shares {board} {}", with.iter().map(|w| format!("{}{}", w.name, if w.operator { "+" } else { "" })).collect::<Vec<_>>().join(",")))?;
        let mut s = self.s.borrow_mut();
        if s.shared.iter().any(|x| x == board) {
            return Err(DashError::Refused("This dashboard was shared with you; only its owner can share it.".into()));
        }
        if with.len() > MAX_SHARES || with.iter().any(|w| w.name.trim().is_empty()) {
            return Err(DashError::Refused(format!("Name up to {MAX_SHARES} accounts, each with a name.")));
        }
        s.shares.retain(|x| x.0 != board);
        s.shares.push((board.into(), with.to_vec()));
        Ok(())
    }

    fn zoom(&mut self, from_ms: i64, to_ms: i64) -> Result<(), DashError> {
        self.check(&format!("zoom {from_ms} {to_ms}"))?;
        if to_ms <= from_ms {
            return Err(DashError::Refused("The window must end after it begins.".into()));
        }
        let mut s = self.s.borrow_mut();
        if let Some(i) = s.open {
            s.boards[i].range = "custom".into();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_written_with_their_words() {
        assert_eq!(Unit::Percent.format(12.5), "12.5%");
        assert_eq!(Unit::Percent01.format(0.5), "50%");
        assert_eq!(Unit::Bytes.format(1536.0), "1.50 KB");
        assert_eq!(Unit::BytesPerSec.format(3.0 * 1024.0 * 1024.0), "3 MB/s");
        assert_eq!(Unit::Seconds.format(93_600.0), "26 h");
        assert_eq!(Unit::Millis.format(1500.0), "1.50 s");
        assert_eq!(Unit::None.format(7.0), "7");
    }

    #[test]
    fn the_memory_port_opens_a_board_loads_and_refuses() {
        let mut m = MemDash::demo();
        assert_eq!(m.boards().unwrap().len(), 2);
        assert!(m.board().is_none());
        m.open("this-computer").unwrap();
        assert_eq!(m.board().unwrap().panels.len(), 6);
        assert!(m.open("nope").is_err());
        m.set_range("6h").unwrap();
        assert_eq!(m.board().unwrap().range, "6h");
        assert!(m.set_range("3y").is_err());
        m.set_down(Some("The folder cannot be read."));
        assert_eq!(m.boards().unwrap_err().sentence(), "The folder cannot be read.");
        assert_eq!(m.asked()[0], "boards");
    }

    #[test]
    fn the_numbers_of_a_panel_become_csv_and_a_panel_with_none_is_refused_in_words() {
        let lines = Body::Lines(vec![Line { name: "a,b".into(), points: vec![(1, 2.5), (2, 3.0)], right: false }]);
        assert_eq!(body_csv(&lines).unwrap(), "time,series,value\n1,\"a,b\",2.5\n2,\"a,b\",3\n");
        assert_eq!(body_csv(&Body::Bars(vec![("x".into(), 1.0)])).unwrap(), "name,value\nx,1\n");
        assert_eq!(body_csv(&Body::Table { columns: vec!["A".into(), "B".into()], rows: vec![vec!["1".into(), "say \"hi\"".into()]] }).unwrap(), "A,B\n1,\"say \"\"hi\"\"\"\n");
        assert_eq!(body_csv(&Body::Stat { value: 4.0, caption: "up".into() }).unwrap(), "value,caption\n4,up\n");
        assert_eq!(body_csv(&Body::Gauge { value: 4.0, min: 0.0, max: 9.0 }).unwrap(), "value,min,max\n4,0,9\n");
        assert!(body_csv(&Body::Empty).unwrap_err().contains("no numbers") && body_csv(&Body::Text("x".into())).is_err());
    }

    #[test]
    fn a_threshold_colours_a_value_by_the_highest_step_at_or_below_it() {
        let steps = [Step { value: 90.0, tone: DashTone::Err }, Step { value: 50.0, tone: DashTone::Warn }];
        assert_eq!(tone_for(&steps, 10.0), None);
        assert_eq!(tone_for(&steps, 50.0), Some(DashTone::Warn));
        assert_eq!(tone_for(&steps, 95.0), Some(DashTone::Err));
        assert_eq!(DashTone::parse(" Amber "), Some(DashTone::Warn));
        assert_eq!(DashTone::parse("purple"), None);
        assert!(Visual::ALL.len() == 11 && Visual::Text.needs_query() == false && Visual::Pie.needs_query());
        assert!(Unit::ALL.iter().all(|u| !u.label().is_empty()));
    }

    #[test]
    fn the_memory_port_saves_a_board_checks_it_and_a_new_one_gets_an_id() {
        let mut p = MemDash::demo();
        let mut b = p.spec("this-computer").unwrap();
        assert_eq!((b.panels.len(), b.default_source.as_str()), (6, "local"));
        b.title = "  ".into();
        assert_eq!(p.save(&b).unwrap_err().sentence(), "A dashboard needs a title.");
        b.title = "Renamed".into();
        b.panels[0].query.clear();
        assert!(p.save(&b).unwrap_err().sentence().contains("has no query"));
        b.panels[0].query = "x".into();
        b.panels[1].id = b.panels[0].id.clone();
        assert_eq!(p.save(&b).unwrap_err().sentence(), "Two panels have the same id.");
        b.panels[1].id = "mem".into();
        b.panels[0].source = "nowhere".into();
        assert!(p.save(&b).unwrap_err().sentence().contains("data source that is not there"));
        b.panels[0].source = "prom".into();
        b.panels[0].min = Some(5.0);
        b.panels[0].max = Some(1.0);
        assert!(p.save(&b).unwrap_err().sentence().contains("smallest value"));
        b.panels[0].min = None;
        b.panels[0].max = None;
        b.variables.push(VarSpec { name: "9x".into(), label: String::new(), kind: VarKind::Custom(vec!["a".into()]), current: vec![], multi: false });
        assert!(p.save(&b).unwrap_err().sentence().contains("cannot be a variable name"));
        b.variables[0].name = "host".into();
        b.refresh_s = 7;
        assert!(p.save(&b).unwrap_err().sentence().contains("refresh period"));
        b.refresh_s = 30;
        assert_eq!(p.save(&b).unwrap(), "this-computer");
        assert_eq!(p.board().is_none(), true);
        p.open("this-computer").unwrap();
        assert_eq!(p.board().unwrap().title, "Renamed");
        b.id.clear();
        b.title = "A copy".into();
        let id = p.save(&b).unwrap();
        assert_eq!(id, "board1");
        assert_eq!(p.boards().unwrap().len(), 3);
        assert_eq!(p.spec(&id).unwrap().variables.len(), 1);
        assert_eq!(p.spec("zz").unwrap_err().sentence(), "There is no such dashboard.");
    }

    #[test]
    fn the_memory_port_makes_boards_from_templates_exports_imports_and_deletes() {
        let mut p = MemDash::demo();
        assert_eq!(p.templates().unwrap().len(), 2);
        assert_eq!(p.create("  ", None).unwrap_err().sentence(), "A dashboard needs a title.");
        assert!(p.create("T", Some(("nope", "local"))).unwrap_err().sentence().contains("no template"));
        assert!(p.create("T", Some(("node-exporter", "zz"))).unwrap_err().sentence().contains("data sources"));
        let id = p.create("Nodes", Some(("node-exporter", "local"))).unwrap();
        assert_eq!(p.spec(&id).unwrap().panels.len(), 1);
        let t = p.export(&id).unwrap();
        assert!(t.starts_with("dashboard Nodes\n") && t.contains("panel p1 | Line | From the template | up"), "{t}");
        let copy = p.import(&t).unwrap();
        assert_ne!(copy, id);
        assert!(p.import("nothing").unwrap_err().sentence().contains("not an exported dashboard"));
        assert!(p.import("dashboard X;what is this").unwrap_err().sentence().contains("could not read"));
        assert!(p.import(&"x".repeat(MAX_EXPORT + 1)).unwrap_err().sentence().contains("too long"));
        p.open(&id).unwrap();
        p.delete(&id).unwrap();
        assert!(p.board().is_none() && p.spec(&id).is_err());
        assert!(p.delete("empty").unwrap_err().sentence().contains("only its owner"), "the board shared with the person");
        assert_eq!(p.delete("zz").unwrap_err().sentence(), "There is no such dashboard.");
    }

    #[test]
    fn the_memory_port_gives_a_panels_csv_tests_a_source_shares_and_zooms() {
        let mut p = MemDash::demo();
        assert_eq!(p.panel_csv("cpu").unwrap_err().sentence(), "No dashboard is open.");
        p.open("this-computer").unwrap();
        assert!(p.panel_csv("disk").unwrap().starts_with("name,value\n/,61"));
        assert!(p.panel_csv("zz").unwrap_err().sentence().contains("no such panel"));
        assert_eq!(p.test_source("local").unwrap(), SourceState::Ok);
        assert_eq!(p.test_source("prom").unwrap(), SourceState::Failed("Connection refused".into()), "a failed source stays failed");
        assert_eq!(p.test_source("files").unwrap(), SourceState::Ok, "an untried one now answers");
        assert!(p.test_source("zz").is_err());
        assert!(p.shares("this-computer").unwrap().is_empty());
        p.set_shares("this-computer", &[ShareRow { name: "ann".into(), operator: true }]).unwrap();
        assert_eq!(p.shares("this-computer").unwrap(), vec![ShareRow { name: "ann".into(), operator: true }]);
        assert!(p.set_shares("empty", &[]).unwrap_err().sentence().contains("only its owner"));
        assert!(p.set_shares("this-computer", &[ShareRow { name: " ".into(), operator: false }]).is_err());
        assert_eq!(p.zoom(5, 5).unwrap_err().sentence(), "The window must end after it begins.");
        p.zoom(1_700_000_000_000, 1_700_000_600_000).unwrap();
        assert_eq!(p.board().unwrap().range, "custom");
        p.set_range("1h").unwrap();
        assert_eq!(p.board().unwrap().range, "1h");
        assert!(p.asked().iter().any(|a| a.starts_with("zoom 1700000000000")));
    }
}
