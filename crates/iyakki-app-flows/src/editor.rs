//! The flow editor of the FLOWS app (slice 2, F-SDK-1540 and F-SDK-1160): one flow's draft as a list of steps, as a graph (boxes and arrows, F-SDK-3000)
//! or as text, with the settings of the chosen step beside. A person can choose a step, change its name and its settings, add a step of any kind
//! the engine knows (after the chosen one on a straight flow), delete, move up and down (a straight flow only), copy and paste a step, join two
//! steps by an arrow, take an arrow away, give it a condition, drag a box, tidy the layout, zoom, undo and redo, save the draft and publish it.
//! Publishing asks in the Material dialog first (and lists what the assistant changed since the last version) and so does leaving with changes
//! not saved; nothing the person changes is written until Save (or Publish, which saves first). Everything goes through the [`FlowsPort`]; the
//! app holds the draft and the undo stacks.
//!
//! The same operations are open to the assistant through the chat tools `flow_get` (free), `flow_edit` (asks) and `flow_publish` (asks): the
//! screen has no switch that has no tool.

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::flows::{EditEdge, EditStep, FlowDraft, FlowsPort, KindRow, Prop, PropKind, MAX_EDIT_STEPS, MAX_KINDS, MAX_PROPS, MAX_VALUE};
use iyakki_ui_sdk::graph::{GEdge, GNode, MAX_EDGES};
use iyakki_ui_sdk::graphview::{GraphEvent, GraphView};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, SizeClass, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use crate::{bar, block, btn, cut, Btn, BUTTON_SHARE, ERROR_CHARS, ERROR_ROWS, ROW_EM, STEPS_SHARE, STEPS_STACK_SHARE};

const A_BACK: u32 = 21;
const A_ADD: u32 = 22;
const A_CHANGE: u32 = 23;
const A_DELETE: u32 = 24;
const A_UP: u32 = 25;
const A_DOWN: u32 = 26;
const A_UNDO: u32 = 27;
const A_REDO: u32 = 28;
const A_SAVE: u32 = 29;
const A_PUBLISH: u32 = 30;
const A_GRAPH: u32 = 31;
const A_TEXT: u32 = 32;
const A_STEPS: u32 = 33;
const A_CONNECT: u32 = 34;
const A_UNLINK: u32 = 35;
const A_WHEN: u32 = 36;
const A_TIDY: u32 = 37;
const A_ZIN: u32 = 38;
const A_ZOUT: u32 = 39;
const A_FIT: u32 = 40;
const A_COPY: u32 = 41;
const A_PASTE: u32 = 42;
const GRAPH_BASE: u32 = 3000;
const TEXT_BASE: u32 = 2000;
/// The share of the width the graph takes when the page has two columns.
const GRAPH_SHARE: f32 = 0.62;
/// A pasted step is put this far from the one it was copied from, in graph units.
const PASTE_SHIFT: f32 = 30.0;
/// A step added below the others is put this far under the lowest, in graph units.
const NEXT_ROW: f32 = 104.0;
/// How many of the assistant's changes the publish question lists, and how long each line is.
const AGENT_LINES: usize = 4;
const NOTE_CHARS: usize = 90;
const FORM_BASE: u32 = 600;
const DLG_BASE: u32 = 320;
const STEPS_BASE: u32 = 1300;
const PROPS_BASE: u32 = 1400;
const REGION_STEPS: u8 = 2;
const REGION_PROPS: u8 = 3;
/// How many changes can be taken back.
const UNDO_LIMIT: usize = 50;
/// The id of the row of a step's name in the settings list; a setting is `p:<key>`.
const NAME_ROW: &str = "name";
/// How many characters a list row shows of a value.
const SHOW_CHARS: usize = 60;
/// A name can be this long.
const NAME_CHARS: usize = 80;
/// The lists need room for this many smallest targets.
const LIST_TARGETS: f32 = 3.0;

/// What the editor wants the app to do after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Stay,
    /// Leave the editor (the app reads its lists again).
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Steps,
    Props,
}

enum FormFor {
    Add,
    Name,
    Prop(String),
    When(usize),
}

/// How the flow is shown at the left: a list of steps, a graph of boxes and arrows, or the draft as text lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Steps,
    Graph,
    Text,
}

/// What the undo stacks keep: the steps, the arrows and whether the arrows are the person's own.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    steps: Vec<EditStep>,
    edges: Vec<EditEdge>,
    edited: bool,
}

/// The arrows of a straight flow, one from each step to the next (a condition already on a pair stays).
fn chain_of(steps: &[EditStep], old: &[EditEdge]) -> Vec<EditEdge> {
    steps
        .windows(2)
        .map(|w| {
            let mut e = EditEdge::new(&w[0].id, &w[1].id);
            if let Some(o) = old.iter().find(|o| o.from == w[0].id && o.to == w[1].id) {
                e.when = o.when.clone();
                e.port = o.port.clone();
            }
            e
        })
        .collect()
}

/// The arrows are exactly a straight chain in the order of the list.
fn is_chain(steps: &[EditStep], edges: &[EditEdge]) -> bool {
    let want = chain_of(steps, &[]);
    edges.len() == want.len() && edges.iter().all(|e| e.port == "out" && want.iter().any(|w| w.from == e.from && w.to == e.to))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Publish,
    Discard,
}

pub(crate) struct Editor {
    flow: String,
    draft: FlowDraft,
    saved: FlowDraft,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    kinds: Vec<KindRow>,
    mode: Mode,
    graph: GraphView,
    text: ListView,
    clip: Option<EditStep>,
    /// What an agent changed in the draft since it was published, read when Publish asks.
    notes: Vec<String>,
    steps: ListView,
    props: ListView,
    props_for: String,
    focus: Focus,
    form: Option<(ModalForm, FormFor)>,
    dialog: Option<(Dialog, Ask)>,
    error: String,
    notice: String,
    route: ScrollRoute,
}

fn lists() -> (ListView, ListView) {
    let mut a = ListView::new(STEPS_BASE, Select::Single);
    let mut b = ListView::new(PROPS_BASE, Select::Single);
    a.pick.searchable = false;
    b.pick.searchable = false;
    (a, b)
}

fn text_list() -> ListView {
    let mut t = ListView::new(TEXT_BASE, Select::Single);
    t.pick.searchable = false;
    t
}

fn value_shown(p: &Prop) -> String {
    match p.kind {
        PropKind::Bool => (if p.value == "true" { "on" } else { "off" }).to_string(),
        _ => cut(&p.value, SHOW_CHARS),
    }
}

impl Editor {
    /// Open the draft of a flow; the sentence of the port's refusal when it cannot.
    pub(crate) fn open(port: &mut dyn FlowsPort, flow: &str) -> Result<Editor, String> {
        let draft = port.draft(flow).map_err(|e| e.sentence().to_string())?;
        if draft.steps.len() > MAX_EDIT_STEPS {
            return Err(format!("This flow has {} steps, more than the editor handles ({MAX_EDIT_STEPS}). Use the older FLOWS screen.", draft.steps.len()));
        }
        if let Some(s) = draft.steps.iter().find(|s| s.props.len() > MAX_PROPS) {
            return Err(format!("Step {} has {} settings, more than the editor handles ({MAX_PROPS}). Use the older FLOWS screen.", s.title(), s.props.len()));
        }
        if draft.edges.len() > MAX_EDGES {
            return Err(format!("This flow has {} arrows, more than the editor handles ({MAX_EDGES}). Use the older FLOWS screen.", draft.edges.len()));
        }
        let mut kinds = port.kinds().unwrap_or_default();
        kinds.truncate(MAX_KINDS);
        let (steps, props) = lists();
        let mut e = Editor { flow: flow.into(), saved: draft.clone(), draft, undo: Vec::new(), redo: Vec::new(), kinds, mode: Mode::Steps, graph: GraphView::new(GRAPH_BASE), text: text_list(), clip: None, notes: Vec::new(), steps, props, props_for: String::new(), focus: Focus::Steps, form: None, dialog: None, error: String::new(), notice: String::new(), route: ScrollRoute::new() };
        e.sync();
        Ok(e)
    }

    pub(crate) fn dirty(&self) -> bool {
        self.draft.steps != self.saved.steps || self.draft.edges != self.saved.edges
    }
    pub(crate) fn mode(&self) -> Mode {
        self.mode
    }
    /// The graph is on screen: the app asks the host for finger gestures (drag a box, pinch).
    pub(crate) fn graph_mode(&self) -> bool {
        self.mode == Mode::Graph
    }
    pub(crate) fn draft(&self) -> &FlowDraft {
        &self.draft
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
    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// The chosen step's id.
    pub(crate) fn chosen(&self) -> Option<&str> {
        self.steps.cursor_id()
    }

    fn idx(&self) -> Option<usize> {
        let id = self.steps.cursor_id()?;
        self.draft.steps.iter().position(|s| s.id == id)
    }

    fn fail(&mut self, s: &str) {
        self.error = cut(s, ERROR_CHARS);
        self.notice.clear();
    }

    fn sync(&mut self) {
        let items: Vec<Item> = self.draft.steps.iter().map(|s| Item::new(&s.id, s.title()).with_detail(&format!("{} · {} setting{}", s.kind, s.props.len(), if s.props.len() == 1 { "" } else { "s" }))).collect();
        self.steps.set_items(items);
        if let Some(id) = self.steps.cursor_id().map(str::to_string) {
            self.steps.select(&id);
        }
        let cur = self.steps.cursor_id().map(str::to_string).unwrap_or_default();
        if cur != self.props_for {
            self.props = lists().1;
            self.props_for = cur;
        }
        let mut rows: Vec<Item> = Vec::new();
        if let Some(i) = self.idx() {
            let s = &self.draft.steps[i];
            rows.push(Item::new(NAME_ROW, "Name").with_detail(&cut(s.title(), SHOW_CHARS)));
            for p in &s.props {
                rows.push(Item::new(&format!("p:{}", p.key), &p.key).with_detail(&value_shown(p)));
            }
        }
        self.props.set_items(rows);
        self.sync_graph();
        self.sync_text();
    }

    fn sync_graph(&mut self) {
        let nodes: Vec<GNode> = self.draft.steps.iter().map(|s| GNode { tone: Tone::Neutral, ..GNode::new(&s.id, s.title(), &s.kind, s.x, s.y) }).collect();
        let edges: Vec<GEdge> = self.draft.edges.iter().map(|e| GEdge { label: e.when.clone(), ..GEdge::new(&e.from, &e.to) }).collect();
        if let Err(e) = self.graph.set(nodes, edges) {
            self.fail(&e);
            return;
        }
        let cur = self.steps.cursor_id().map(str::to_string);
        if self.graph.selected_edge().is_none() {
            self.graph.select(cur.as_deref());
        }
    }

    fn sync_text(&mut self) {
        let mut items: Vec<Item> = self.draft.steps.iter().map(|s| Item::new(&format!("s:{}", s.id), s.title()).with_detail(&format!("{} · {}", s.id, s.kind))).collect();
        for (i, e) in self.draft.edges.iter().enumerate() {
            let name = |id: &str| self.draft.steps.iter().find(|s| s.id == id).map(|s| s.title().to_string()).unwrap_or_else(|| id.to_string());
            let when = if e.when.is_empty() { String::new() } else { format!(" · when {}", e.when) };
            items.push(Item::new(&format!("e:{i}"), &format!("{} -> {}", name(&e.from), name(&e.to))).with_detail(&format!("arrow{when}")));
        }
        self.text.set_items(items);
    }

    fn snap(&self) -> Snap {
        Snap { steps: self.draft.steps.clone(), edges: self.draft.edges.clone(), edited: self.draft.graph_edited }
    }

    fn restore(&mut self, s: Snap) {
        self.draft.steps = s.steps;
        self.draft.edges = s.edges;
        self.draft.graph_edited = s.edited;
        self.draft.branching = if s.edited { !is_chain(&self.draft.steps, &self.draft.edges) } else { self.saved.branching };
    }

    /// Keep the arrows true to the steps after a change: arrows of a deleted step go, a straight flow gets its chain again in the order of the
    /// list, and on a flow that branches a new step is joined to the one before it (as the engine's port does when it saves).
    fn fix_edges(&mut self) {
        let ids: Vec<String> = self.draft.steps.iter().map(|s| s.id.clone()).collect();
        self.draft.edges.retain(|e| ids.contains(&e.from) && ids.contains(&e.to));
        if self.draft.graph_edited {
            self.draft.branching = !is_chain(&self.draft.steps, &self.draft.edges);
        }
        if !self.draft.branching {
            self.draft.edges = chain_of(&self.draft.steps, &self.draft.edges);
        } else if !self.draft.graph_edited {
            for i in 1..self.draft.steps.len() {
                let id = self.draft.steps[i].id.clone();
                if !self.saved.steps.iter().any(|o| o.id == id) && !self.draft.edges.iter().any(|e| e.to == id) {
                    let prev = self.draft.steps[i - 1].id.clone();
                    self.draft.edges.push(EditEdge::new(&prev, &id));
                }
            }
        }
    }

    /// Make a change to the draft: the old state goes on the undo stack, the redo stack is forgotten.
    fn change_all(&mut self, f: impl FnOnce(&mut FlowDraft) -> Result<(), String>) -> bool {
        let before = self.snap();
        match f(&mut self.draft) {
            Ok(()) => {
                self.fix_edges();
                if self.snap() == before {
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
                self.restore(before);
                self.fail(&e);
                false
            }
        }
    }

    /// A change to the steps only.
    fn change(&mut self, f: impl FnOnce(&mut Vec<EditStep>) -> Result<(), String>) -> bool {
        self.change_all(|d| f(&mut d.steps))
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let now = self.snap();
            self.redo.push(now);
            self.restore(prev);
            self.graph.select_edge(None);
            self.error.clear();
            self.sync();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let now = self.snap();
            self.undo.push(now);
            self.restore(next);
            self.graph.select_edge(None);
            self.error.clear();
            self.sync();
        }
    }

    fn select_id(&mut self, id: &str) {
        if let Some(n) = self.draft.steps.iter().position(|s| s.id == id) {
            self.steps.pick.cursor = n;
        }
        self.sync();
    }

    fn unique_id(&self, kind: &str) -> String {
        let base: String = kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let base = if base.is_empty() { "step".to_string() } else { base };
        (1..).map(|n| format!("{base}{n}")).find(|id| !self.draft.steps.iter().any(|s| &s.id == id)).unwrap_or(base)
    }

    // ------------------------------------------------------------------ the changes

    fn add_step(&mut self, kind: &str, name: &str) {
        if self.draft.steps.len() >= MAX_EDIT_STEPS {
            self.fail("A flow can have this many steps at most.");
            return;
        }
        let id = self.unique_id(kind);
        let name = cut(name.trim(), NAME_CHARS);
        let after = if self.draft.branching { None } else { self.idx() };
        let (px, py) = self.draft.steps.iter().fold((0.0f32, 0.0f32), |a, s| (s.x, a.1.max(s.y)));
        let step = EditStep::new(&id, kind, &name, Vec::new()).at(px, if self.draft.steps.is_empty() { 0.0 } else { py + NEXT_ROW });
        self.change(|v| {
            match after {
                Some(i) => v.insert(i + 1, step),
                None => v.push(step),
            }
            Ok(())
        });
        self.select_id(&id);
    }

    fn delete_step(&mut self) {
        let Some(i) = self.idx() else { return };
        self.change(|v| {
            v.remove(i);
            Ok(())
        });
        self.sync();
    }

    fn move_step(&mut self, down: bool) {
        let Some(i) = self.idx() else { return };
        if self.draft.branching {
            self.fail("This flow branches, so its order is its arrows': join and unjoin steps in the Graph view instead of moving them.");
            return;
        }
        let j = if down { i + 1 } else { i.wrapping_sub(1) };
        if j >= self.draft.steps.len() {
            return;
        }
        let id = self.draft.steps[i].id.clone();
        self.change(|v| {
            v.swap(i, j);
            Ok(())
        });
        self.select_id(&id);
    }

    fn set_name(&mut self, name: &str) {
        let Some(i) = self.idx() else { return };
        let name = cut(name.trim(), NAME_CHARS);
        self.change(|v| {
            v[i].name = name;
            Ok(())
        });
    }

    fn set_prop(&mut self, key: &str, value: &str) {
        let Some(i) = self.idx() else { return };
        let value = cut(value, MAX_VALUE);
        self.change(|v| {
            let p = v[i].props.iter_mut().find(|p| p.key == key).ok_or_else(|| "That setting is gone.".to_string())?;
            if p.kind == PropKind::Number && value.trim().parse::<f64>().is_err() {
                return Err(format!("{key} must be a number."));
            }
            p.value = value;
            Ok(())
        });
    }

    /// Join two steps by an arrow (from the chosen to another). From now on the arrows are the person's own.
    fn add_edge(&mut self, from: &str, to: &str) {
        let (f, t) = (from.to_string(), to.to_string());
        if self.draft.edges.iter().any(|e| e.from == f && e.to == t) {
            self.fail("These two steps are joined already.");
            return;
        }
        if f == t {
            self.fail("A step cannot point to itself.");
            return;
        }
        if self.draft.edges.len() >= MAX_EDGES {
            self.fail("A flow can have this many arrows at most.");
            return;
        }
        self.change_all(|d| {
            d.edges.push(EditEdge::new(&f, &t));
            d.graph_edited = true;
            Ok(())
        });
        self.graph.select_edge(self.draft.edges.iter().position(|e| e.from == from && e.to == to));
    }

    fn remove_edge(&mut self) {
        let Some(i) = self.graph.selected_edge() else {
            self.fail("Choose an arrow first (tap its middle).");
            return;
        };
        self.graph.select_edge(None);
        self.change_all(|d| {
            if i < d.edges.len() {
                d.edges.remove(i);
            }
            d.graph_edited = true;
            Ok(())
        });
    }

    fn set_when(&mut self, i: usize, when: &str) {
        let when = cut(when.trim(), NAME_CHARS);
        self.change_all(|d| {
            let e = d.edges.get_mut(i).ok_or_else(|| "That arrow is gone.".to_string())?;
            e.when = when;
            d.graph_edited = true;
            Ok(())
        });
    }

    fn move_box(&mut self, id: &str, x: f32, y: f32) {
        self.change_all(|d| {
            let s = d.steps.iter_mut().find(|s| s.id == id).ok_or_else(|| "That step is gone.".to_string())?;
            s.x = x;
            s.y = y;
            Ok(())
        });
    }

    /// Put the boxes in a tidy layout (one row for each layer of the flow).
    fn tidy(&mut self) {
        let spots = self.graph.graph.tidy();
        self.change_all(|d| {
            for (id, x, y) in &spots {
                if let Some(s) = d.steps.iter_mut().find(|s| &s.id == id) {
                    s.x = *x;
                    s.y = *y;
                }
            }
            Ok(())
        });
        self.graph.fit();
    }

    fn copy_step(&mut self) {
        match self.idx() {
            Some(i) => {
                self.clip = Some(self.draft.steps[i].clone());
                self.error.clear();
                self.notice = format!("Copied {}.", self.draft.steps[i].title());
            }
            None => self.fail("Choose a step to copy."),
        }
    }

    fn paste_step(&mut self) {
        let Some(mut step) = self.clip.clone() else {
            self.fail("Nothing is copied yet.");
            return;
        };
        if self.draft.steps.len() >= MAX_EDIT_STEPS {
            self.fail("A flow can have this many steps at most.");
            return;
        }
        let id = self.unique_id(&step.kind);
        step.id = id.clone();
        step.name = cut(&format!("{} copy", step.title()), NAME_CHARS);
        step.x += PASTE_SHIFT;
        step.y += PASTE_SHIFT;
        let after = if self.draft.branching { None } else { self.idx() };
        self.change(|v| {
            match after {
                Some(i) => v.insert(i + 1, step),
                None => v.push(step),
            }
            Ok(())
        });
        self.select_id(&id);
    }

    fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.graph.cancel_connect();
        if m == Mode::Graph {
            self.graph.fit();
            if self.graph.graph.stacked() {
                self.tidy();
            }
        }
    }

    fn save(&mut self, port: &mut dyn FlowsPort) -> bool {
        match port.save_draft(&self.draft) {
            Ok(()) => {
                self.saved = self.draft.clone();
                self.error.clear();
                self.notice = "Saved.".into();
                true
            }
            Err(e) => {
                self.fail(e.sentence());
                false
            }
        }
    }

    fn publish(&mut self, port: &mut dyn FlowsPort) {
        if self.dirty() && !self.save(port) {
            return;
        }
        match port.publish(&self.flow) {
            Ok(v) => {
                self.draft.version = v;
                self.saved.version = v;
                self.error.clear();
                self.notice = format!("Published as version {v}.");
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    // ------------------------------------------------------------------ forms and questions

    fn open_add(&mut self) {
        if self.kinds.is_empty() {
            self.fail("No kinds of step are available now.");
            return;
        }
        let labels: Vec<String> = self.kinds.iter().map(|k| format!("{} ({})", k.label, k.id)).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let form = ModalForm::new(FORM_BASE, "Add a step").with_submit("Add").choice("Kind", &refs, 0, "what the step does").text("Name", "", "optional, shown in the list");
        self.form = Some((form, FormFor::Add));
    }

    fn open_change(&mut self) {
        let Some(row) = self.props.cursor_id().map(str::to_string) else { return };
        let Some(i) = self.idx() else { return };
        if row == NAME_ROW {
            let form = ModalForm::new(FORM_BASE, "Name of the step").with_submit("Save").text("Name", &self.draft.steps[i].name, "shown in the list and in runs");
            self.form = Some((form, FormFor::Name));
            return;
        }
        let key = row.trim_start_matches("p:").to_string();
        let Some(p) = self.draft.steps[i].props.iter().find(|p| p.key == key).cloned() else { return };
        match p.kind {
            PropKind::Bool => {
                let now = if p.value == "true" { "false" } else { "true" };
                self.set_prop(&key, now);
            }
            PropKind::Number => {
                self.form = Some((ModalForm::new(FORM_BASE, "Change a setting").with_submit("Save").number(&key, &p.value, None, None, "a number"), FormFor::Prop(key)));
            }
            PropKind::Text => {
                self.form = Some((ModalForm::new(FORM_BASE, "Change a setting").with_submit("Save").text(&key, &p.value, "text"), FormFor::Prop(key)));
            }
        }
    }

    fn open_when(&mut self) {
        let Some(i) = self.graph.selected_edge() else {
            self.fail("Choose an arrow first (tap its middle).");
            return;
        };
        let Some(e) = self.draft.edges.get(i) else { return };
        let form = ModalForm::new(FORM_BASE, "Condition of the arrow").with_submit("Save").text("When", &e.when, "empty: always; a word the step says (ok, no, yes)");
        self.form = Some((form, FormFor::When(i)));
    }

    fn submit_form(&mut self) {
        let Some((form, what)) = self.form.take() else { return };
        match what {
            FormFor::When(i) => self.set_when(i, &form.value(0)),
            FormFor::Add => {
                let n = form.choice_of(0);
                let Some(k) = self.kinds.get(n).map(|k| k.id.clone()) else { return };
                self.add_step(&k, &form.value(1));
            }
            FormFor::Name => self.set_name(&form.value(0)),
            FormFor::Prop(key) => self.set_prop(&key, &form.value(0)),
        }
    }

    fn ask(&mut self, what: Ask) {
        let (title, text, label, danger) = match what {
            Ask::Publish => {
                let next = self.draft.version + 1;
                let extra = if self.dirty() { " Your changes that are not saved are saved first." } else { "" };
                let agent = if self.notes.is_empty() {
                    String::new()
                } else {
                    let shown: Vec<String> = self.notes.iter().take(AGENT_LINES).map(|n| cut(n, NOTE_CHARS)).collect();
                    let more = if self.notes.len() > AGENT_LINES { format!(" and {} more", self.notes.len() - AGENT_LINES) } else { String::new() };
                    format!(" The assistant changed this draft since the last version: {}{more}.", shown.join("; "))
                };
                ("Publish this flow?", format!("Version {next} of {} becomes what runs from now on.{agent}{extra}", self.draft.name), "Publish", false)
            }
            Ask::Discard => ("Leave without saving?", "The changes you made to this draft are lost.".to_string(), "Leave", true),
        };
        self.dialog = Some((Dialog::ask(DLG_BASE, title, &text, label, danger), what));
    }

    fn back(&mut self) -> Out {
        if self.dirty() {
            self.ask(Ask::Discard);
            Out::Stay
        } else {
            Out::Leave
        }
    }

    // ------------------------------------------------------------------ events

    fn form_event(&mut self, ev: &UiEvent) {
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
            FormEvent::Submit => self.submit_form(),
            FormEvent::Cancel => self.form = None,
            _ => {}
        }
    }

    fn dialog_event(&mut self, ev: &UiEvent, port: &mut dyn FlowsPort) -> Out {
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
        let Some((_, what)) = self.dialog.take() else { return Out::Stay };
        if !sure {
            return Out::Stay;
        }
        match what {
            Ask::Publish => {
                self.publish(port);
                Out::Stay
            }
            Ask::Discard => Out::Leave,
        }
    }

    fn active(&mut self) -> &mut ListView {
        match self.focus {
            Focus::Steps => &mut self.steps,
            Focus::Props => &mut self.props,
        }
    }

    fn command(&mut self, a: u32, port: &mut dyn FlowsPort) -> Out {
        match a {
            A_BACK => return self.back(),
            A_ADD => self.open_add(),
            A_CHANGE => self.open_change(),
            A_DELETE if self.idx().is_some() => self.delete_step(),
            A_UP => self.move_step(false),
            A_DOWN => self.move_step(true),
            A_UNDO => self.undo(),
            A_REDO => self.redo(),
            A_SAVE if self.dirty() => {
                self.save(port);
            }
            A_PUBLISH => {
                if self.draft.steps.is_empty() {
                    self.fail("Add a step before publishing.");
                } else {
                    self.notes = port.agent_changes(&self.flow).unwrap_or_default();
                    self.ask(Ask::Publish);
                }
            }
            A_GRAPH => self.set_mode(Mode::Graph),
            A_TEXT => self.set_mode(Mode::Text),
            A_STEPS => self.set_mode(Mode::Steps),
            A_CONNECT if self.mode == Mode::Graph => match self.idx().map(|i| self.draft.steps[i].id.clone()) {
                Some(id) => {
                    self.graph.start_connect(&id);
                    self.error.clear();
                    self.notice = "Choose the step this one leads to (Esc cancels).".into();
                }
                None => self.fail("Choose a step to join from first."),
            },
            A_UNLINK => self.remove_edge(),
            A_WHEN => self.open_when(),
            A_TIDY => self.tidy(),
            A_ZIN => self.graph.zoom_in(),
            A_ZOUT => self.graph.zoom_out(),
            A_FIT => self.graph.fit(),
            A_COPY => self.copy_step(),
            A_PASTE => self.paste_step(),
            _ => {}
        }
        Out::Stay
    }

    /// What the graph told: choose the step, join two, drop a box.
    fn graph_event(&mut self, ev: GraphEvent) {
        match ev {
            GraphEvent::None => {}
            GraphEvent::Select(id) => {
                self.focus = Focus::Steps;
                self.select_id(&id);
            }
            GraphEvent::SelectEdge(i) => {
                self.error.clear();
                if let Some(e) = self.draft.edges.get(i) {
                    self.notice = format!("Arrow {} to {} chosen: Unlink takes it away, Condition names when it is taken.", e.from, e.to);
                }
            }
            GraphEvent::Connect { from, to } => self.add_edge(&from, &to),
            GraphEvent::Moved { id, x, y } => self.move_box(&id, x, y),
            GraphEvent::Refused(e) => self.fail(&e),
        }
    }

    fn key(&mut self, k: UiKey, port: &mut dyn FlowsPort) -> Out {
        match k {
            UiKey::Esc if self.graph.connecting().is_some() => {
                self.graph.cancel_connect();
                self.notice.clear();
            }
            UiKey::Esc => return self.back(),
            UiKey::Char('g') => return self.command(A_GRAPH, port),
            UiKey::Char('t') => return self.command(A_TEXT, port),
            UiKey::Char('l') => return self.command(A_STEPS, port),
            UiKey::Char('o') => return self.command(A_CONNECT, port),
            UiKey::Char('x') => return self.command(A_UNLINK, port),
            UiKey::Char('w') => return self.command(A_WHEN, port),
            UiKey::Char('T') => return self.command(A_TIDY, port),
            UiKey::Char('C') => return self.command(A_COPY, port),
            UiKey::Char('V') => return self.command(A_PASTE, port),
            UiKey::Char(c) if self.mode == Mode::Graph && matches!(c, '+' | '=' | '-' | '0') => {
                let ev = self.graph.key(k);
                self.graph_event(ev);
            }
            UiKey::Tab | UiKey::PageUp | UiKey::PageDown if self.mode == Mode::Graph => {
                let ev = self.graph.key(k);
                self.graph_event(ev);
            }
            UiKey::Up | UiKey::Down | UiKey::Left | UiKey::Right if self.mode == Mode::Graph && self.focus == Focus::Steps => {
                let ev = self.graph.key(k);
                self.graph_event(ev);
            }
            UiKey::Char('a') => return self.command(A_ADD, port),
            UiKey::Char('d') => return self.command(A_DELETE, port),
            UiKey::Char('k') => return self.command(A_UP, port),
            UiKey::Char('j') => return self.command(A_DOWN, port),
            UiKey::Char('u') => return self.command(A_UNDO, port),
            UiKey::Char('r') => return self.command(A_REDO, port),
            UiKey::Char('s') => return self.command(A_SAVE, port),
            UiKey::Char('p') => return self.command(A_PUBLISH, port),
            UiKey::Char('c') => return self.command(A_CHANGE, port),
            UiKey::Left => self.focus = Focus::Steps,
            UiKey::Right => self.focus = Focus::Props,
            UiKey::Up | UiKey::Down => {
                self.active().key(k);
                self.sync();
            }
            UiKey::Enter => match self.focus {
                Focus::Steps => self.focus = Focus::Props,
                Focus::Props => self.open_change(),
            },
            _ => {}
        }
        Out::Stay
    }

    fn action(&mut self, a: u32, port: &mut dyn FlowsPort) -> Out {
        if self.graph.owns(a) {
            let ev = self.graph.action(a);
            self.graph_event(ev);
            return Out::Stay;
        }
        if self.text.owns(a) {
            self.text.action(a);
            self.text.take_activated();
            return Out::Stay;
        }
        if self.steps.owns(a) {
            self.focus = Focus::Steps;
            self.steps.action(a);
            self.steps.take_activated();
            self.sync();
            return Out::Stay;
        }
        if self.props.owns(a) {
            self.focus = Focus::Props;
            self.props.action(a);
            if self.props.take_activated().is_some() {
                self.open_change();
            }
            return Out::Stay;
        }
        self.command(a, port)
    }

    pub(crate) fn event(&mut self, ev: &UiEvent, cx: &UiCx, port: &mut dyn FlowsPort) -> Out {
        self.route.track(ev, cx.hover.at);
        if self.dialog.is_some() {
            return self.dialog_event(ev, port);
        }
        if self.form.is_some() {
            self.form_event(ev);
            return Out::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k, port),
            UiEvent::Action(a) => return self.action(*a, port),
            UiEvent::Wheel(n) => {
                if self.route.wheel_target() == Some(REGION_PROPS) {
                    self.props.wheel(*n);
                } else if self.mode == Mode::Graph {
                    self.graph.wheel(*n);
                } else if self.mode == Mode::Text {
                    self.text.wheel(*n);
                } else {
                    self.steps.wheel(*n);
                }
            }
            UiEvent::Gesture(g) if self.mode == Mode::Graph => {
                let ev = self.graph.gesture(*g);
                self.graph_event(ev);
            }
            UiEvent::Tick => self.graph.tick(cx.now_ms),
            _ => {}
        }
        Out::Stay
    }

    // ------------------------------------------------------------------ drawing

    fn buttons(&self) -> Vec<Btn> {
        let mut v = vec![btn("Back", A_BACK, 0)];
        if self.dirty() {
            v.push(Btn { primary: true, ..btn("Save", A_SAVE, 1) });
        }
        v.push(btn("Publish", A_PUBLISH, 2));
        v.push(btn("Add step", A_ADD, 2));
        if self.mode != Mode::Graph {
            v.push(btn("Graph", A_GRAPH, 3));
        }
        if self.mode != Mode::Text {
            v.push(btn("Text", A_TEXT, 5));
        }
        if self.mode != Mode::Steps {
            v.push(btn("Steps", A_STEPS, 3));
        }
        if let Some(i) = self.idx() {
            v.push(btn("Change", A_CHANGE, 3));
            v.push(Btn { danger: true, ..btn("Delete step", A_DELETE, 4) });
            if !self.draft.branching && self.mode == Mode::Steps {
                if i > 0 {
                    v.push(btn("Move up", A_UP, 5));
                }
                if i + 1 < self.draft.steps.len() {
                    v.push(btn("Move down", A_DOWN, 5));
                }
            }
            v.push(btn("Copy", A_COPY, 6));
            if self.mode == Mode::Graph {
                v.push(btn("Connect", A_CONNECT, 3));
            }
        }
        if self.clip.is_some() {
            v.push(btn("Paste", A_PASTE, 6));
        }
        if self.mode == Mode::Graph {
            if self.graph.selected_edge().is_some() {
                v.push(btn("Unlink", A_UNLINK, 3));
                v.push(btn("Condition", A_WHEN, 4));
            }
            v.push(btn("Tidy", A_TIDY, 6));
            v.push(btn("Zoom in", A_ZIN, 7));
            v.push(btn("Zoom out", A_ZOUT, 7));
            v.push(btn("Fit", A_FIT, 7));
        }
        if self.can_undo() {
            v.push(btn("Undo", A_UNDO, 6));
        }
        if self.can_redo() {
            v.push(btn("Redo", A_REDO, 6));
        }
        v
    }

    /// The left pane: the steps as a list, as a graph or as text lines.
    fn draw_left(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, a: Rect) {
        match self.mode {
            Mode::Steps => {
                self.steps.pick.filter_ring = false;
                self.steps.draw(c, th, m, a);
            }
            Mode::Text => {
                self.text.pick.filter_ring = false;
                self.text.draw(c, th, m, a);
            }
            Mode::Graph => self.graph.draw(c, th, m, a),
        }
    }

    pub(crate) fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx, th: &Theme, m: &Metrics, w: f32, h: f32) {
        if let Some((form, _)) = &self.form {
            form.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
            return;
        }
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let cap = m.size(TypeRole::Caption);
        let tsize = m.size(TypeRole::Large);
        let mut y = gap;
        let head = fit(c, tsize, &format!("Edit · {}", self.draft.name), TextStyle::Bold, width);
        c.text(x, y, tsize, th.text, &head, TextStyle::Bold);
        y += tsize * ROW_EM + m.gap(Space::Xs);
        let version = if self.draft.version > 0 { format!("published v{}", self.draft.version) } else { "not published".to_string() };
        let line = format!("{} · {} step{} · {}", version, self.draft.steps.len(), if self.draft.steps.len() == 1 { "" } else { "s" }, if self.dirty() { "changes not saved" } else { "saved" });
        let t = fit(c, cap, &line, TextStyle::Regular, width);
        c.text(x, y, cap, th.muted, &t, TextStyle::Regular);
        y += cap * ROW_EM + gap;
        let room = (h * BUTTON_SHARE).max(m.min_target());
        let buttons = self.buttons();
        y = bar(c, th, m, x, y, width, room, &buttons, true) + gap;
        if !self.error.is_empty() {
            for r in block(c, cap, &self.error, width, ERROR_ROWS) {
                c.text(x, y, cap, th.err, &r, TextStyle::Regular);
                y += cap * ROW_EM;
            }
        } else if !self.notice.is_empty() {
            let t = fit(c, cap, &self.notice, TextStyle::Regular, width);
            c.text(x, y, cap, th.ok, &t, TextStyle::Regular);
            y += cap * ROW_EM;
        }
        let avail = (h - y - g).max(0.0);
        let min_list = m.control_h().max(m.min_target()) * LIST_TARGETS + 2.0 * m.gap(Space::Md) + cap;
        let share = if self.mode == Mode::Graph { GRAPH_SHARE } else { STEPS_SHARE };
        if self.draft.steps.is_empty() {
            c.text(x, y, m.size(TypeRole::Body), th.muted, "No steps yet. Add step puts the first one in.", TextStyle::Regular);
        } else if cx.size_class() == SizeClass::Compact {
            let list_h = (avail * STEPS_STACK_SHARE).max(min_list).min(avail);
            let a = Rect::new(x, y, width, list_h);
            self.route.region(REGION_STEPS, a);
            if avail >= min_list {
                self.draw_left(c, th, m, a);
            }
            let rest = avail - list_h - gap;
            if rest >= min_list {
                let b = Rect::new(x, y + list_h + gap, width, rest);
                self.route.region(REGION_PROPS, b);
                self.props.pick.filter_ring = false;
                self.props.draw(c, th, m, b);
            }
        } else {
            let list_w = width * share;
            let a = Rect::new(x, y, list_w, avail);
            self.route.region(REGION_STEPS, a);
            if avail >= min_list {
                self.draw_left(c, th, m, a);
                let b = Rect::new(x + list_w + gap, y, (width - list_w - gap).max(0.0), avail);
                self.route.region(REGION_PROPS, b);
                self.props.pick.filter_ring = false;
                self.props.draw(c, th, m, b);
            }
        }
        if let Some((d, _)) = &self.dialog {
            d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
