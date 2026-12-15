//! The dashboard editor of the DASH app (F-SDK-1241): one board as a list of panels (and a list of variables) with the buttons to change it. A person can add a
//! panel, edit it in a form (kind, title, data source, the query as text, unit, smallest and largest value, thresholds, the words of a text panel), duplicate it,
//! remove it (asks), move it and make it wider, narrower, taller or shorter on the 24-column grid (never over another panel), add, change and remove variables,
//! change the title, description, refresh period and default data source, undo and redo, and save. Nothing is written before Save; leaving with changes not saved
//! asks. Everything goes through the [`DashPort`]; the app holds the board's [`BoardSpec`] and the undo stacks. Every switch has a chat tool (`chat_tools.rs`).

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::dash::{BoardSpec, Cell, DashPort, DashTone, PanelSpec, SourceRow, Step, Unit, VarKind, VarSpec, Visual, MAX_PANELS, MAX_QUERY, MAX_VARS, REFRESH};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// F-SDK-3030: the place of the Data source and the Query fields in the panel form, and how many lines the query box shows.
const SOURCE_AT: usize = 2;
const QUERY_AT: usize = 3;
const QUERY_ROWS: u8 = 4;
const A_BACK: u32 = 100;
const A_SAVE: u32 = 101;
const A_ADD: u32 = 102;
const A_EDIT: u32 = 103;
const A_DUP: u32 = 104;
const A_REMOVE: u32 = 105;
const A_LEFT: u32 = 106;
const A_RIGHT: u32 = 107;
const A_UP: u32 = 108;
const A_DOWN: u32 = 109;
const A_WIDER: u32 = 110;
const A_NARROWER: u32 = 111;
const A_TALLER: u32 = 112;
const A_SHORTER: u32 = 113;
const A_DETAILS: u32 = 114;
const A_UNDO: u32 = 115;
const A_REDO: u32 = 116;
const A_VARS: u32 = 117;
const A_PANELS: u32 = 118;
const A_VAR_ADD: u32 = 119;
const A_VAR_EDIT: u32 = 120;
const A_VAR_REMOVE: u32 = 121;
const FORM_BASE: u32 = 500;
const DLG_BASE: u32 = 530;
const PANELS_BASE: u32 = 600;
const VARS_BASE: u32 = 700;
/// The grid has this many columns (the engine's), a panel is at least this wide and tall and at most this tall.
pub(crate) const COLS: i32 = 24;
const MIN_SIDE: i32 = 2;
const MAX_HIGH: i32 = 40;
/// How many changes can be taken back.
const UNDO_LIMIT: usize = 50;
/// A new panel is this wide and tall.
const NEW_W: i32 = 12;
const NEW_H: i32 = 6;
/// The longest title, description and variable option text the editor takes.
const TITLE_CHARS: usize = 80;
const DESC_CHARS: usize = 300;
const OPTIONS_CHARS: usize = 400;
/// The buttons of the editor may take this share of the pane's height.
const BUTTON_ROOM: f32 = 0.3;
/// The shortest the lists may be, in smallest targets.
const LIST_TARGETS: f32 = 3.0;
/// How many characters a list row shows of a query.
const SHOW_CHARS: usize = 60;

/// What the editor wants the app to do after an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Stay,
    /// Leave the editor (the app reads its boards again).
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Panels,
    Variables,
}

enum FormFor {
    Panel(Option<usize>),
    Details,
    Var(Option<usize>),
}

enum Ask {
    Discard,
    Remove(usize),
    RemoveVar(usize),
}

pub(crate) struct Editor {
    spec: BoardSpec,
    saved: BoardSpec,
    sources: Vec<SourceRow>,
    panels: ListView,
    vars: ListView,
    tab: Tab,
    undo: Vec<BoardSpec>,
    redo: Vec<BoardSpec>,
    form: Option<(ModalForm, FormFor)>,
    dialog: Option<(Dialog, Ask)>,
    /// F-SDK-811b: the card after its answer, drawn until its exit is over (`now_ms` is the host clock).
    fading: Option<Dialog>,
    /// The host clock of the last frame (set by the app before it draws), for the form's and the dialog's transition.
    pub(crate) now_ms: u64,
    error: String,
    notice: String,
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `80:amber, 95:red` as steps; a sentence when a part is not `number:colour` with a colour of green, amber, red or accent.
pub(crate) fn parse_steps(text: &str) -> Result<Vec<Step>, String> {
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (v, t) = part.split_once(':').ok_or_else(|| format!("`{part}` is not a threshold: write a number, a colon and a colour, like 80:amber."))?;
        let value: f64 = v.trim().parse().ok().filter(|n: &f64| n.is_finite()).ok_or_else(|| format!("`{}` in `{part}` is not a number.", v.trim()))?;
        let tone = DashTone::parse(t).ok_or_else(|| format!("`{}` is not a colour: use green, amber, red or accent.", t.trim()))?;
        out.push(Step { value, tone });
    }
    out.sort_by(|a, b| a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

pub(crate) fn steps_text(steps: &[Step]) -> String {
    steps.iter().map(|s| format!("{}:{}", s.value, s.tone.word())).collect::<Vec<_>>().join(", ")
}

/// A kind of panel by its words (`line`, `stacked bars`, `StackedBar`).
pub(crate) fn parse_visual(w: &str) -> Option<Visual> {
    let key: String = w.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    Visual::ALL.iter().copied().find(|v| {
        let l: String = v.label().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        l == key || (key == "bar" && *v == Visual::Bar) || (key == "stackedbar" && *v == Visual::StackedBar)
    })
}

/// A unit by its words (`percent`, `bytes per second`, `ms`).
pub(crate) fn parse_unit(w: &str) -> Option<Unit> {
    let key: String = w.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    Some(match key.as_str() {
        "none" | "nounit" | "number" => Unit::None,
        "percent" | "percent0to100" | "percentage" | "percent0100" => Unit::Percent,
        "percent01" | "percent0to1" | "fraction" => Unit::Percent01,
        "bytes" | "b" => Unit::Bytes,
        "bytespersecond" | "bytespersec" | "bps" => Unit::BytesPerSec,
        "seconds" | "s" | "sec" => Unit::Seconds,
        "milliseconds" | "ms" | "millis" => Unit::Millis,
        _ => return None,
    })
}

fn opt_number(text: &str, what: &str) -> Result<Option<f64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite()).map(Some).ok_or_else(|| format!("{what} must be a number, or empty for automatic."))
}

/// Put a list's cursor on the row with this id (choosing is another thing: a row is chosen by a tap).
fn cursor_to(list: &mut ListView, id: &str) {
    if let Some(n) = list.items().iter().position(|i| i.id == id) {
        list.pick.cursor = n;
    }
}

fn lists() -> (ListView, ListView) {
    let mut a = ListView::new(PANELS_BASE, Select::Single);
    let mut b = ListView::new(VARS_BASE, Select::Single);
    a.pick.searchable = false;
    b.pick.searchable = false;
    (a, b)
}

impl Editor {
    /// Open a board's spec; the port's sentence when it cannot.
    pub(crate) fn open(port: &mut dyn DashPort, id: &str) -> Result<Editor, String> {
        let spec = port.spec(id).map_err(|e| e.sentence())?;
        if spec.panels.len() > MAX_PANELS {
            return Err(format!("This dashboard has {} panels, more than the editor handles ({MAX_PANELS}).", spec.panels.len()));
        }
        let sources = port.sources().unwrap_or_default();
        let (panels, vars) = lists();
        let mut e = Editor { saved: spec.clone(), spec, sources, panels, vars, tab: Tab::Panels, undo: Vec::new(), redo: Vec::new(), form: None, dialog: None, fading: None, now_ms: 0, error: String::new(), notice: String::new() };
        e.sync();
        Ok(e)
    }

    pub(crate) fn spec(&self) -> &BoardSpec {
        &self.spec
    }
    pub(crate) fn dirty(&self) -> bool {
        self.spec != self.saved
    }
    pub(crate) fn error(&self) -> &str {
        &self.error
    }
    pub(crate) fn notice(&self) -> &str {
        &self.notice
    }
    pub(crate) fn asking(&self) -> bool {
        self.dialog.is_some()
    }
    pub(crate) fn in_form(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn tab(&self) -> Tab {
        self.tab
    }
    /// The chosen panel's id.
    pub(crate) fn chosen(&self) -> Option<&str> {
        self.panels.cursor_id()
    }

    fn idx(&self) -> Option<usize> {
        let id = self.panels.cursor_id()?;
        self.spec.panels.iter().position(|p| p.id == id)
    }
    fn var_idx(&self) -> Option<usize> {
        let id = self.vars.cursor_id()?;
        self.spec.variables.iter().position(|v| v.name == id)
    }

    fn fail(&mut self, s: &str) {
        self.error = cut(s, 300);
        self.notice.clear();
    }

    fn sync(&mut self) {
        let items: Vec<Item> = self
            .spec
            .panels
            .iter()
            .map(|p| {
                let q = if p.visual.needs_query() { cut(&p.query, SHOW_CHARS) } else { cut(&p.text, SHOW_CHARS) };
                Item::new(&p.id, &p.title).with_detail(&format!("{} · column {}, row {}, {} wide, {} high{}", p.visual.label(), p.cell.x + 1, p.cell.y + 1, p.cell.w, p.cell.h, if q.is_empty() { String::new() } else { format!(" · {q}") }))
            })
            .collect();
        let keep = self.panels.cursor_id().map(str::to_string);
        self.panels.set_items(items);
        if let Some(k) = keep {
            cursor_to(&mut self.panels, &k);
        }
        let vitems: Vec<Item> = self
            .spec
            .variables
            .iter()
            .map(|v| {
                let kind = match &v.kind {
                    VarKind::Custom(o) => format!("choices: {}", cut(&o.join(", "), SHOW_CHARS)),
                    VarKind::Interval(o) => format!("steps: {}", cut(&o.join(", "), SHOW_CHARS)),
                    VarKind::Query { source, query } => format!("query on {source}: {}", cut(query, SHOW_CHARS)),
                };
                Item::new(&v.name, &format!("${}", v.name)).with_detail(&kind)
            })
            .collect();
        let keep = self.vars.cursor_id().map(str::to_string);
        self.vars.set_items(vitems);
        if let Some(k) = keep {
            cursor_to(&mut self.vars, &k);
        }
    }

    /// Make a change: the old board goes on the undo stack, the redo stack is forgotten. A refusal puts everything back.
    fn change(&mut self, f: impl FnOnce(&mut BoardSpec) -> Result<(), String>) -> bool {
        let before = self.spec.clone();
        match f(&mut self.spec) {
            Ok(()) => {
                if self.spec == before {
                    return false;
                }
                self.undo.push(before);
                if self.undo.len() > UNDO_LIMIT {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.error.clear();
                self.notice.clear();
                self.sync();
                true
            }
            Err(e) => {
                self.spec = before;
                self.fail(&e);
                false
            }
        }
    }

    fn unique_panel_id(&self) -> String {
        (1..).map(|n| format!("p{n}")).find(|id| !self.spec.panels.iter().any(|p| &p.id == id)).unwrap_or_else(|| "p".into())
    }

    /// The first row below every panel, for a panel that is added or copied.
    fn free_row(&self) -> i32 {
        self.spec.panels.iter().map(|p| p.cell.y + p.cell.h).max().unwrap_or(0)
    }

    pub(crate) fn overlap(spec: &BoardSpec, i: usize) -> Option<String> {
        let a = spec.panels[i].cell;
        spec.panels.iter().enumerate().find(|(j, p)| *j != i && a.x < p.cell.x + p.cell.w && p.cell.x < a.x + a.w && a.y < p.cell.y + p.cell.h && p.cell.y < a.y + a.h).map(|(_, p)| p.title.clone())
    }

    // ------------------------------------------------------------------ the changes

    fn move_by(&mut self, dx: i32, dy: i32) {
        let Some(i) = self.idx() else { return };
        self.change(|s| {
            let c = &mut s.panels[i].cell;
            let (nx, ny) = ((c.x + dx).clamp(0, COLS - c.w), (c.y + dy).max(0));
            if (nx, ny) == (c.x, c.y) {
                return Ok(());
            }
            c.x = nx;
            c.y = ny;
            match Editor::overlap(s, i) {
                Some(other) => Err(format!("That would cover the panel {other}.")),
                None => Ok(()),
            }
        });
    }

    fn resize_by(&mut self, dw: i32, dh: i32) {
        let Some(i) = self.idx() else { return };
        self.change(|s| {
            let c = &mut s.panels[i].cell;
            let (nw, nh) = ((c.w + dw).clamp(MIN_SIDE, COLS - c.x), (c.h + dh).clamp(MIN_SIDE, MAX_HIGH));
            if (nw, nh) == (c.w, c.h) {
                return Ok(());
            }
            c.w = nw;
            c.h = nh;
            match Editor::overlap(s, i) {
                Some(other) => Err(format!("That would cover the panel {other}.")),
                None => Ok(()),
            }
        });
    }

    fn duplicate(&mut self) {
        let Some(i) = self.idx() else { return };
        if self.spec.panels.len() >= MAX_PANELS {
            self.fail(&format!("A dashboard holds {MAX_PANELS} panels at most."));
            return;
        }
        let id = self.unique_panel_id();
        let row = self.free_row();
        let mut copy = self.spec.panels[i].clone();
        copy.id = id.clone();
        copy.title = cut(&format!("{} copy", copy.title), TITLE_CHARS);
        copy.cell = Cell { x: 0, y: row, ..copy.cell };
        self.change(|s| {
            s.panels.push(copy);
            Ok(())
        });
        cursor_to(&mut self.panels, &id);
    }

    fn remove_panel(&mut self, i: usize) {
        self.change(|s| {
            if i < s.panels.len() {
                s.panels.remove(i);
            }
            Ok(())
        });
    }

    fn remove_var(&mut self, i: usize) {
        self.change(|s| {
            if i < s.variables.len() {
                s.variables.remove(i);
            }
            Ok(())
        });
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.spec, prev));
            self.error.clear();
            self.sync();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.spec, next));
            self.error.clear();
            self.sync();
        }
    }

    fn save(&mut self, port: &mut dyn DashPort) -> bool {
        match port.save(&self.spec) {
            Ok(id) => {
                self.spec.id = id;
                self.saved = self.spec.clone();
                self.error.clear();
                self.notice = "Saved.".into();
                true
            }
            Err(e) => {
                self.fail(&e.sentence());
                false
            }
        }
    }

    // ------------------------------------------------------------------ forms

    fn source_labels(&self) -> Vec<String> {
        let mut v = vec!["(the dashboard's own)".to_string()];
        v.extend(self.sources.iter().map(|s| format!("{} ({})", s.name, s.kind)));
        v
    }

    fn source_index(&self, id: &str) -> usize {
        self.sources.iter().position(|s| s.id == id).map_or(0, |i| i + 1)
    }

    fn open_panel_form(&mut self, at: Option<usize>) {
        let kinds: Vec<&str> = Visual::ALL.iter().map(|v| v.label()).collect();
        let units: Vec<&str> = Unit::ALL.iter().map(|u| u.label()).collect();
        let labels = self.source_labels();
        let srcs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let p = at.and_then(|i| self.spec.panels.get(i).cloned()).unwrap_or_else(|| PanelSpec::new("", "", Visual::Line));
        let kind = Visual::ALL.iter().position(|v| *v == p.visual).unwrap_or(0);
        let unit = Unit::ALL.iter().position(|u| *u == p.unit).unwrap_or(0);
        let f = ModalForm::new(FORM_BASE, if at.is_some() { "Edit the panel" } else { "Add a panel" })
            .with_submit(if at.is_some() { "Save" } else { "Add" })
            .choice("Kind", &kinds, kind, "how the numbers are drawn")
            .text("Title", &p.title, "shown over the panel")
            .choice("Data source", &srcs, self.source_index(&p.source), "where the query runs")
            // F-SDK-3030: the query is a field of several lines (Enter makes a line, Shift+Enter saves) and the data source completes the word being typed
            .multiline("Query", &p.query, QUERY_ROWS, "in the language of the data source; Enter makes a new line, Shift+Enter saves")
            .choice("Unit", &units, unit, "how a number is written")
            .text("Smallest value", &p.min.map(|v| v.to_string()).unwrap_or_default(), "empty: automatic")
            .text("Largest value", &p.max.map(|v| v.to_string()).unwrap_or_default(), "empty: automatic")
            .text("Thresholds", &steps_text(&p.steps), "like 80:amber, 95:red")
            .text("Words", &p.text, "for a Text panel");
        self.form = Some((f, FormFor::Panel(at)));
    }

    fn open_details_form(&mut self) {
        let labels = self.source_labels();
        let srcs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let secs: Vec<String> = REFRESH.iter().map(|s| if *s == 0 { "never".to_string() } else { format!("every {s} s") }).collect();
        let secs: Vec<&str> = secs.iter().map(String::as_str).collect();
        let r = REFRESH.iter().position(|s| *s == self.spec.refresh_s).unwrap_or(0);
        let f = ModalForm::new(FORM_BASE, "About the dashboard")
            .with_submit("Save")
            .text("Title", &self.spec.title, "shown in the list")
            .text("Description", &self.spec.description, "optional")
            .choice("Refresh", &secs, r, "how often the panels run again")
            .choice("Data source", &srcs, self.source_index(&self.spec.default_source), "used by a panel that names none");
        self.form = Some((f, FormFor::Details));
    }

    fn open_var_form(&mut self, at: Option<usize>) {
        let kinds = ["Choices", "Steps (an interval)", "Query"];
        let labels = self.source_labels();
        let srcs: Vec<&str> = labels.iter().map(String::as_str).skip(1).collect();
        let v = at.and_then(|i| self.spec.variables.get(i).cloned());
        let (kind, options, source, query) = match v.as_ref().map(|v| &v.kind) {
            Some(VarKind::Custom(o)) => (0, o.join(", "), String::new(), String::new()),
            Some(VarKind::Interval(o)) => (1, o.join(", "), String::new(), String::new()),
            Some(VarKind::Query { source, query }) => (2, String::new(), source.clone(), query.clone()),
            None => (0, String::new(), String::new(), String::new()),
        };
        let mut f = ModalForm::new(FORM_BASE, if at.is_some() { "Change the variable" } else { "Add a variable" })
            .with_submit(if at.is_some() { "Save" } else { "Add" })
            .text("Name", v.as_ref().map_or("", |v| v.name.as_str()), "a query writes it as $name")
            .choice("Kind", &kinds, kind, "choices, steps or a query")
            .text("Options", &options, "for choices and steps: separated by commas")
            .text("Query", &query, "for a query variable");
        if !srcs.is_empty() {
            let at_src = self.sources.iter().position(|s| s.id == source).unwrap_or(0);
            f = f.choice("Data source", &srcs, at_src, "for a query variable");
        }
        self.form = Some((f, FormFor::Var(at)));
    }

    /// Take what a form says; the sentence of what is wrong, with the form kept open.
    fn take_form(&mut self, form: &ModalForm, what: &FormFor) -> Result<(), String> {
        match what {
            FormFor::Panel(at) => {
                let visual = Visual::ALL[form.choice_of(0).min(Visual::ALL.len() - 1)];
                let src = form.choice_of(2);
                let source = if src == 0 { String::new() } else { self.sources.get(src - 1).map(|s| s.id.clone()).unwrap_or_default() };
                let (min, max) = (opt_number(&form.value(5), "The smallest value")?, opt_number(&form.value(6), "The largest value")?);
                if let (Some(a), Some(b)) = (min, max) {
                    if a >= b {
                        return Err("The smallest value must be under the largest.".into());
                    }
                }
                let steps = parse_steps(&form.value(7))?;
                let title = cut(form.value(1).trim(), TITLE_CHARS);
                if title.is_empty() {
                    return Err("A panel needs a title.".into());
                }
                let query = cut(form.value(3).trim(), MAX_QUERY);
                if visual.needs_query() && query.is_empty() {
                    return Err("A panel needs a query (a Text panel does not).".into());
                }
                let (unit, text) = (Unit::ALL[form.choice_of(4).min(Unit::ALL.len() - 1)], cut(form.value(8).trim(), MAX_QUERY));
                match at {
                    Some(i) => self.change(|s| {
                        let p = s.panels.get_mut(*i).ok_or("That panel is gone.")?;
                        (p.visual, p.title, p.source, p.query, p.unit, p.min, p.max, p.steps, p.text) = (visual, title, source, query, unit, min, max, steps, text);
                        Ok(())
                    }),
                    None => {
                        if self.spec.panels.len() >= MAX_PANELS {
                            return Err(format!("A dashboard holds {MAX_PANELS} panels at most."));
                        }
                        let id = self.unique_panel_id();
                        let row = self.free_row();
                        let mut p = PanelSpec::new(&id, &title, visual);
                        (p.source, p.query, p.unit, p.min, p.max, p.steps, p.text, p.cell) = (source, query, unit, min, max, steps, text, Cell { x: 0, y: row, w: NEW_W, h: NEW_H });
                        let done = self.change(|s| {
                            s.panels.push(p);
                            Ok(())
                        });
                        cursor_to(&mut self.panels, &id);
                        done
                    }
                };
                Ok(())
            }
            FormFor::Details => {
                let title = cut(form.value(0).trim(), TITLE_CHARS);
                if title.is_empty() {
                    return Err("A dashboard needs a title.".into());
                }
                let (desc, refresh) = (cut(form.value(1).trim(), DESC_CHARS), REFRESH[form.choice_of(2).min(REFRESH.len() - 1)]);
                let src = form.choice_of(3);
                let source = if src == 0 { String::new() } else { self.sources.get(src - 1).map(|s| s.id.clone()).unwrap_or_default() };
                self.change(|s| {
                    (s.title, s.description, s.refresh_s, s.default_source) = (title, desc, refresh, source);
                    Ok(())
                });
                Ok(())
            }
            FormFor::Var(at) => {
                let name = form.value(0).trim().to_string();
                let opts: Vec<String> = form.value(2).split(',').map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
                let kind = match form.choice_of(1) {
                    0 | 1 if opts.is_empty() => return Err("Write the options, separated by commas.".into()),
                    0 => VarKind::Custom(cut(&opts.join(","), OPTIONS_CHARS).split(',').map(str::to_string).collect()),
                    1 => VarKind::Interval(cut(&opts.join(","), OPTIONS_CHARS).split(',').map(str::to_string).collect()),
                    _ => {
                        let query = cut(form.value(3).trim(), MAX_QUERY);
                        if query.is_empty() {
                            return Err("A query variable needs a query.".into());
                        }
                        let source = if form.len() > 4 { self.sources.get(form.choice_of(4)).map(|s| s.id.clone()).unwrap_or_default() } else { String::new() };
                        VarKind::Query { source, query }
                    }
                };
                let current = match &kind {
                    VarKind::Custom(o) | VarKind::Interval(o) => o.iter().take(1).cloned().collect(),
                    VarKind::Query { .. } => Vec::new(),
                };
                match at {
                    Some(i) => {
                        let old = self.spec.variables.get(*i).cloned();
                        self.change(|s| {
                            let v = s.variables.get_mut(*i).ok_or("That variable is gone.")?;
                            v.name = name;
                            if old.as_ref().map(|o| &o.kind) != Some(&kind) {
                                v.current = current;
                            }
                            v.kind = kind;
                            Ok(())
                        });
                    }
                    None => {
                        if self.spec.variables.len() >= MAX_VARS {
                            return Err(format!("A dashboard holds {MAX_VARS} variables at most."));
                        }
                        self.change(|s| {
                            s.variables.push(VarSpec { name: name.clone(), label: String::new(), kind, current, multi: false });
                            Ok(())
                        });
                    }
                }
                Ok(())
            }
        }
    }

    fn form_event(&mut self, ev: &UiEvent, port: &mut dyn DashPort) {
        let Some((form, _)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Submit => {
                let Some((mut form, what)) = self.form.take() else { return };
                match self.take_form(&form, &what) {
                    Ok(()) => {}
                    Err(e) => {
                        form.set_error(Some(&e));
                        self.form = Some((form, what));
                    }
                }
            }
            FormEvent::Cancel => self.form = None,
            // F-SDK-3030: the query of a panel changed: ask the data source what the word being typed could be. A refusal is no completion, not an error.
            FormEvent::Changed(QUERY_AT) => self.complete_query(port),
            _ => {}
        }
    }

    /// F-SDK-3030: offer the completions of the word at the end of the panel form's query (none when it ends in a space or a sign, or when the source says nothing).
    fn complete_query(&mut self, port: &mut dyn DashPort) {
        let Some((form, FormFor::Panel(_))) = self.form.as_ref() else { return };
        let word = form.word_at_end(QUERY_AT);
        let src = form.choice_of(SOURCE_AT);
        let source = if src == 0 { self.spec.default_source.clone() } else { self.sources.get(src - 1).map(|s| s.id.clone()).unwrap_or_default() };
        let names = if word.is_empty() { Vec::new() } else { port.complete(&source, &word).unwrap_or_default() };
        if let Some((form, _)) = self.form.as_mut() {
            form.set_suggestions(QUERY_AT, names.into_iter().filter(|n| *n != word).collect());
        }
    }

    fn ask(&mut self, what: Ask) {
        let (title, text, label, danger) = match &what {
            Ask::Discard => ("Leave without saving?".to_string(), "The changes you made to this dashboard are lost.".to_string(), "Leave", true),
            Ask::Remove(i) => {
                let t = self.spec.panels.get(*i).map(|p| p.title.clone()).unwrap_or_default();
                ("Remove this panel?".to_string(), format!("{t} goes from the dashboard. Undo brings it back until you save."), "Remove", true)
            }
            Ask::RemoveVar(i) => {
                let n = self.spec.variables.get(*i).map(|v| v.name.clone()).unwrap_or_default();
                ("Remove this variable?".to_string(), format!("${n} goes from the dashboard; a query that writes it will fail."), "Remove", true)
            }
        };
        self.dialog = Some((Dialog::ask(DLG_BASE, &title, &text, label, danger), what));
    }

    fn back(&mut self) -> Out {
        if self.dirty() {
            self.ask(Ask::Discard);
            Out::Stay
        } else {
            Out::Leave
        }
    }

    fn dialog_event(&mut self, ev: &UiEvent) -> Out {
        let Some((dlg, _)) = self.dialog.as_mut() else { return Out::Stay };
        let r = match ev {
            UiEvent::Action(a) if dlg.owns(*a) => dlg.action(*a),
            UiEvent::Key(k) => dlg.key(*k),
            UiEvent::Wheel(n) => {
                dlg.wheel(*n);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        let sure = match r {
            DialogEvent::None => return Out::Stay,
            DialogEvent::Answer(a) => a == "confirm",
            _ => false,
        };
        let Some((dlg, what)) = self.dialog.take() else { return Out::Stay };
        // the card is answered: its exit is seen until `draw` finds it closed (no running clock, 0: dropped at once)
        if self.now_ms > 0 {
            dlg.dismiss(self.now_ms);
            self.fading = Some(dlg);
        }
        if !sure {
            return Out::Stay;
        }
        match what {
            Ask::Discard => return Out::Leave,
            Ask::Remove(i) => self.remove_panel(i),
            Ask::RemoveVar(i) => self.remove_var(i),
        }
        Out::Stay
    }

    fn command(&mut self, a: u32, port: &mut dyn DashPort) -> Out {
        match a {
            A_BACK => return self.back(),
            A_SAVE if self.dirty() => {
                self.save(port);
            }
            A_ADD => {
                if self.spec.panels.len() >= MAX_PANELS {
                    self.fail(&format!("A dashboard holds {MAX_PANELS} panels at most."));
                } else {
                    self.open_panel_form(None);
                }
            }
            A_EDIT => match self.idx() {
                Some(i) => self.open_panel_form(Some(i)),
                None => self.fail("Choose a panel first."),
            },
            A_DUP => self.duplicate(),
            A_REMOVE => match self.idx() {
                Some(i) => self.ask(Ask::Remove(i)),
                None => self.fail("Choose a panel first."),
            },
            A_LEFT => self.move_by(-1, 0),
            A_RIGHT => self.move_by(1, 0),
            A_UP => self.move_by(0, -1),
            A_DOWN => self.move_by(0, 1),
            A_WIDER => self.resize_by(1, 0),
            A_NARROWER => self.resize_by(-1, 0),
            A_TALLER => self.resize_by(0, 1),
            A_SHORTER => self.resize_by(0, -1),
            A_DETAILS => self.open_details_form(),
            A_UNDO => self.undo(),
            A_REDO => self.redo(),
            A_VARS => self.tab = Tab::Variables,
            A_PANELS => self.tab = Tab::Panels,
            A_VAR_ADD => {
                if self.spec.variables.len() >= MAX_VARS {
                    self.fail(&format!("A dashboard holds {MAX_VARS} variables at most."));
                } else {
                    self.open_var_form(None);
                }
            }
            A_VAR_EDIT => match self.var_idx() {
                Some(i) => self.open_var_form(Some(i)),
                None => self.fail("Choose a variable first."),
            },
            A_VAR_REMOVE => match self.var_idx() {
                Some(i) => self.ask(Ask::RemoveVar(i)),
                None => self.fail("Choose a variable first."),
            },
            _ => {}
        }
        Out::Stay
    }

    fn key(&mut self, k: UiKey, port: &mut dyn DashPort) -> Out {
        match k {
            UiKey::Esc => return self.back(),
            UiKey::Char('a') if self.tab == Tab::Panels => return self.command(A_ADD, port),
            UiKey::Char('e') | UiKey::Enter if self.tab == Tab::Panels => return self.command(A_EDIT, port),
            UiKey::Char('d') if self.tab == Tab::Panels => return self.command(A_DUP, port),
            UiKey::Char('x') | UiKey::Delete if self.tab == Tab::Panels => return self.command(A_REMOVE, port),
            UiKey::Char('h') if self.tab == Tab::Panels => return self.command(A_LEFT, port),
            UiKey::Char('l') if self.tab == Tab::Panels => return self.command(A_RIGHT, port),
            UiKey::Char('k') if self.tab == Tab::Panels => return self.command(A_UP, port),
            UiKey::Char('j') if self.tab == Tab::Panels => return self.command(A_DOWN, port),
            UiKey::Char('+') if self.tab == Tab::Panels => return self.command(A_WIDER, port),
            UiKey::Char('-') if self.tab == Tab::Panels => return self.command(A_NARROWER, port),
            UiKey::Char('a') => return self.command(A_VAR_ADD, port),
            UiKey::Char('e') | UiKey::Enter => return self.command(A_VAR_EDIT, port),
            UiKey::Char('x') | UiKey::Delete => return self.command(A_VAR_REMOVE, port),
            UiKey::Char('u') => return self.command(A_UNDO, port),
            UiKey::Char('r') => return self.command(A_REDO, port),
            UiKey::Char('s') => return self.command(A_SAVE, port),
            UiKey::Char('t') => return self.command(A_DETAILS, port),
            UiKey::Char('v') => return self.command(if self.tab == Tab::Panels { A_VARS } else { A_PANELS }, port),
            UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End => {
                match self.tab {
                    Tab::Panels => self.panels.key(k),
                    Tab::Variables => self.vars.key(k),
                };
            }
            _ => {}
        }
        Out::Stay
    }

    pub(crate) fn event(&mut self, ev: &UiEvent, port: &mut dyn DashPort) -> Out {
        if self.dialog.is_some() {
            return self.dialog_event(ev);
        }
        if self.form.is_some() {
            self.form_event(ev, port);
            return Out::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k, port),
            UiEvent::Action(a) => {
                if self.panels.owns(*a) {
                    self.tab = Tab::Panels;
                    self.panels.action(*a);
                    self.panels.take_activated();
                    return Out::Stay;
                }
                if self.vars.owns(*a) {
                    self.vars.action(*a);
                    self.vars.take_activated();
                    return Out::Stay;
                }
                return self.command(*a, port);
            }
            UiEvent::Wheel(n) => match self.tab {
                Tab::Panels => self.panels.wheel(*n),
                Tab::Variables => self.vars.wheel(*n),
            },
            UiEvent::Gesture(g) => {
                match self.tab {
                    Tab::Panels => self.panels.gesture(g),
                    Tab::Variables => self.vars.gesture(g),
                };
            }
            _ => {}
        }
        Out::Stay
    }

    // ------------------------------------------------------------------ drawing

    fn buttons(&self) -> Vec<(&'static str, u32, bool, Option<&'static str>)> {
        // in order of need: the last are left out first when the pane is small (the keys and the chat tools still reach them)
        let mut v = vec![("Back", A_BACK, false, Some("Esc"))];
        if self.dirty() {
            v.push(("Save", A_SAVE, true, Some("s")));
        }
        match self.tab {
            Tab::Panels => {
                v.push(("Add panel", A_ADD, false, Some("a")));
                if self.idx().is_some() {
                    v.push(("Edit panel", A_EDIT, false, Some("e")));
                    v.push(("Duplicate", A_DUP, false, Some("d")));
                    v.push(("Remove panel", A_REMOVE, false, Some("x")));
                }
                if !self.undo.is_empty() {
                    v.push(("Undo", A_UNDO, false, Some("u")));
                }
                if !self.redo.is_empty() {
                    v.push(("Redo", A_REDO, false, Some("r")));
                }
                v.push(("About", A_DETAILS, false, Some("t")));
                v.push(("Variables", A_VARS, false, Some("v")));
                if let Some(i) = self.idx() {
                    let c = self.spec.panels[i].cell;
                    if c.x > 0 {
                        v.push(("Move left", A_LEFT, false, Some("h")));
                    }
                    if c.x + c.w < COLS {
                        v.push(("Move right", A_RIGHT, false, Some("l")));
                    }
                    if c.y > 0 {
                        v.push(("Move up", A_UP, false, Some("k")));
                    }
                    v.push(("Move down", A_DOWN, false, Some("j")));
                    if c.x + c.w < COLS {
                        v.push(("Wider", A_WIDER, false, Some("+")));
                    }
                    if c.w > MIN_SIDE {
                        v.push(("Narrower", A_NARROWER, false, Some("-")));
                    }
                    if c.h < MAX_HIGH {
                        v.push(("Taller", A_TALLER, false, None));
                    }
                    if c.h > MIN_SIDE {
                        v.push(("Shorter", A_SHORTER, false, None));
                    }
                }
            }
            Tab::Variables => {
                v.push(("Add variable", A_VAR_ADD, false, Some("a")));
                if self.var_idx().is_some() {
                    v.push(("Change variable", A_VAR_EDIT, false, Some("e")));
                    v.push(("Remove variable", A_VAR_REMOVE, false, Some("x")));
                }
                if !self.undo.is_empty() {
                    v.push(("Undo", A_UNDO, false, Some("u")));
                }
                if !self.redo.is_empty() {
                    v.push(("Redo", A_REDO, false, Some("r")));
                }
                v.push(("About", A_DETAILS, false, Some("t")));
                v.push(("Panels", A_PANELS, false, Some("v")));
            }
        }
        v
    }

    pub(crate) fn view(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, h: f32, w_all: f32) {
        if let Some((form, _)) = &self.form {
            form.run(self.now_ms);
            form.draw(c, th, m, Rect::new(0.0, 0.0, w_all, h));
            return;
        }
        let body = m.size(TypeRole::Body);
        let small = m.size(TypeRole::Small);
        let mut y = y;
        let head = fit(c, body, &format!("Edit · {}", self.spec.title), TextStyle::Bold, width);
        c.text(x, y, body, th.text, &head, TextStyle::Bold);
        y += m.leading(body);
        let line = format!("{} panel{} · {}", self.spec.panels.len(), if self.spec.panels.len() == 1 { "" } else { "s" }, if self.dirty() { "changes not saved" } else { "saved" });
        let line = fit(c, small, &line, TextStyle::Regular, width);
        c.text(x, y, small, th.muted, &line, TextStyle::Regular);
        y += m.leading(small) + m.gap(Space::Sm);
        let specs: Vec<ButtonSpec> = self.buttons().into_iter().map(|(l, a, p, k)| ButtonSpec { key_hint: k, ..ButtonSpec::new(l, a, p) }).collect();
        let specs = super::fit_buttons(c, m, width, specs, h * BUTTON_ROOM);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Sm);
        if !self.error.is_empty() {
            let t = fit(c, small, &self.error, TextStyle::Regular, width);
            c.text(x, y, small, th.err, &t, TextStyle::Regular);
            y += m.leading(small);
        } else if !self.notice.is_empty() {
            let t = fit(c, small, &self.notice, TextStyle::Regular, width);
            c.text(x, y, small, th.ok, &t, TextStyle::Regular);
            y += m.leading(small);
        }
        let avail = (h - y - m.gutter()).max(0.0);
        let min_list = m.control_h().max(m.min_target()) * LIST_TARGETS + 2.0 * m.gap(Space::Md);
        let area = Rect::new(x, y, width, avail);
        match self.tab {
            Tab::Panels if self.spec.panels.is_empty() => {
                c.text(x, y, body, th.muted, "No panels yet. Add panel puts the first one in.", TextStyle::Regular);
            }
            Tab::Variables if self.spec.variables.is_empty() => {
                c.text(x, y, body, th.muted, "No variables yet. A variable lets one query serve many values.", TextStyle::Regular);
            }
            Tab::Panels if avail >= min_list => {
                self.panels.pick.filter_ring = false;
                self.panels.draw(c, th, m, area);
            }
            Tab::Variables if avail >= min_list => {
                self.vars.pick.filter_ring = false;
                self.vars.draw(c, th, m, area);
            }
            _ => {}
        }
        if let Some((d, _)) = &self.dialog {
            d.run(self.now_ms);
            d.draw(c, th, m, Rect::new(0.0, 0.0, w_all, h));
        }
        if let Some(d) = &self.fading {
            d.run(self.now_ms);
            if d.is_closed(m) {
                self.fading = None;
            } else {
                d.draw_closing(c, th, m, Rect::new(0.0, 0.0, w_all, h));
            }
        }
    }
}
