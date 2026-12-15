//! WIDGETS: a component test bench written on the UI SDK, so a person can try every shared widget and every embedded view by hand on a device, in
//! QEMU or in the browser preview, and report what is wrong in a structured way.
//!
//! * The left list (a searchable `TreeView`) holds the components in groups; the right pane shows the chosen one live with sample data, in the state
//!   the tester picks (empty, one item, many items, long text, disabled, error, busy) and with the bench's own text size, look and width of the sample.
//! * Each component has a checklist of manual steps ("What to try"); the tester marks every step Works, Broken or Skip with one tap, and a strip shows
//!   the raw events the component was given (pointer, gesture, key, text, action).
//! * Report issue is always visible: a form (component, what you did, what you expected, what happened, severity) that attaches the environment and the
//!   last 30 events and saves one JSON and one Markdown file through a [`ReportPort`]. The Reports page lists them and copies them all as Markdown. The
//!   Summary page counts Works, Broken and Skip per component. Nothing is sent anywhere.
//!
//! Written only against `iyakki-ui-sdk`: the reports go through the port ([`MemReports`] in tests and the browser preview, the shell's over the core's
//! app data), the sample widgets run over the SDK's own in-memory fakes. What a person types into a sample (a secret field) never reaches the event
//! log (see [`log`]), so it is never in a report.
//!
//! Keys: Up and Down choose a component, Enter opens it, typing searches the list, Tab moves the keys between the list and the page, Esc goes back
//! (page to list, list out of the app).

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::refresh::Refresh;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::ThemeId;
use iyakki_ui_sdk::treeview::{Node, TreeView};
use iyakki_ui_sdk::UI_SDK_VERSION;

#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// The capabilities the tile asks for: the per-person `storage` (the marks, the reports) and the dock.
pub const TILE_CAPS: [&str; 2] = ["storage", "dock"];

pub mod demos;
pub mod log;
pub mod model;
pub mod port;
pub mod report;
mod view;

pub use port::{MemReports, ReportPort};

use demos::Demo;
use log::Log;
use model::{Component, Marks, COMPONENTS, GROUPS, REPORTS, SUMMARY};
use report::{Environment, Report, EVENTS_IN_REPORT, SEVERITIES};

/// The app id of the bench (the shell's id for it is `widgets`).
pub const ID: &str = "widgets";

/// The colour of the tile.
pub const ACCENT: [u8; 4] = [0x5E, 0xC4, 0xA0, 0xFF];

/// One line of key help for the header.
pub const HINT: &str = "SDK version · choose a component · Try it, What to try (mark Works, Broken, Skip), Event log · Report issue · Tab list or page · Esc back";

/// The lines of the help popup.
pub const HELP: [&str; 8] = [
    "Up, Down · choose a component in the list; Enter or a tap opens it. Type to search the list.",
    "Try it · the component live with sample data. Options changes its state, the text size, the look and the width of the sample.",
    "What to try · steps to do by hand; mark each one Works, Broken or Skip (the same mark again takes it away).",
    "Event log · the raw events the bench was given (pointer, gesture, key, text, action).",
    "Report issue · always there: what you did, expected and saw; the environment and the last 30 events are attached.",
    "Reports and Summary are in the list under Results.",
    "Tab · moves the keys between the list and the page. Esc · a page goes back to the list, the list leaves the app.",
    "Nothing is sent anywhere: reports stay in the app's own data folder.",
];

// ---- action numbers: everything the bench draws has one below `demos::BASE` ----------------------------------------------------------------
const A_BACK: u32 = 1;
const A_REPORT: u32 = 2;
const A_OPTIONS: u32 = 3;
const A_COPY_LOG: u32 = 4;
const A_CLEAR_LOG: u32 = 5;
const A_COPY_SUMMARY: u32 = 6;
const A_SAVE_SUMMARY: u32 = 7;
const A_COPY_ALL: u32 = 8;
const A_DELETE: u32 = 9;
const A_RELOAD: u32 = 10;
const A_CLEAR_MARKS: u32 = 11;
const TREE: u32 = 1000;
const TABS: u32 = 2200;
const OPTIONS_FORM: u32 = 2000;
const REPORT_FORM: u32 = 2100;
const CONFIRM: u32 = 2300;
/// The first action number of the card of a pressed link (F-SDK-3904).
const OPEN_CARD: u32 = 2400;
const LIST: u32 = 3200;
const MARK0: u32 = 3000;
const SCROLL_STEPS: u32 = 5000;
const SCROLL_LOG: u32 = 5010;
const SCROLL_SUM: u32 = 5020;
const SCROLL_REP: u32 = 5030;
const SUM_ROW0: u32 = 6000;

const TEXT_SCALES: [Option<f32>; 5] = [None, Some(1.0), Some(1.5), Some(2.0), Some(3.0)];
const PANE_WIDTHS: [Option<f32>; 4] = [None, Some(960.0), Some(560.0), Some(320.0)];
const LOOK_NAMES: [&str; 5] = ["Host", "Dark", "Light", "High contrast", "Dusk (custom, from data)"];
/// The skins of the sample: the host's own, the three chromes, then the flavours of the Material family (a flavour is a shipped Look file: colours and `chrome = material`).
const SKIN_NAMES: [&str; 8] = ["Host", "Classic", "Compact", "Futuristic", "Material light", "Material dark", "Material green", "Material gold"];
/// The first of the Material flavours in [`SKIN_NAMES`].
pub(crate) const FIRST_FLAVOUR: usize = 4;
const TEXT_NAMES: [&str; 5] = ["Host", "1x", "1.5x", "2x", "3x"];
const PANE_NAMES: [&str; 4] = ["Full width", "Large (960)", "Medium (560)", "Small (320)"];

/// The bench's own switches for the sample (not the host's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Switches {
    pub text: usize,
    pub look: usize,
    pub pane: usize,
}

impl Switches {
    fn text_scale(self) -> Option<f32> {
        TEXT_SCALES.get(self.text).copied().flatten()
    }
    fn theme(self) -> Option<ThemeId> {
        [None, Some(ThemeId::Dark), Some(ThemeId::Light), Some(ThemeId::HighContrast)].get(self.look).copied().flatten()
    }
    /// The custom theme read from data (the last name of the theme list).
    fn custom_theme(self) -> bool {
        self.look == LOOK_NAMES.len() - 1
    }
    fn width(self) -> Option<f32> {
        PANE_WIDTHS.get(self.pane).copied().flatten()
    }
    fn words(self, state: &str) -> String {
        format!("state {state}, text {}, look {}, sample width {}", TEXT_NAMES[self.text], LOOK_NAMES[self.look], PANE_NAMES[self.pane])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Tree,
    Page,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Try,
    Steps,
    Log,
}

enum Overlay {
    Options(ModalForm),
    Report(ModalForm),
    Delete(Dialog, String),
    /// The card of a pressed link, asked of the core (F-SDK-3904).
    Open(iyakki_ui_sdk::openaddress::LinkOpener),
}

/// What a drag that began on the page or on the list belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DragOwner {
    Tree,
    Page,
}

/// The pane as the last frame saw it (what a report attaches).
#[derive(Clone, Debug, Default)]
struct Seen {
    pane: (u32, u32),
    text_scale: f32,
    look: String,
    touch: bool,
}

pub struct WidgetsApp {
    port: Box<dyn ReportPort>,
    tree: TreeView,
    searching: bool,
    page: String,
    demo: Option<Box<dyn Demo>>,
    state: usize,
    switches: Switches,
    /// The skin of the sample: 0 follows the host's Look, then Classic, Compact, Futuristic, then the four Material flavours (`SKIN_NAMES`).
    skin: usize,
    tab: TabStrip,
    marks: Marks,
    log: Log,
    focus: Focus,
    /// A narrow pane shows the list or the page, not both.
    narrow_page: bool,
    wide: bool,
    overlay: Option<Overlay>,
    status: Option<(String, bool)>,
    steps: ScrollArea,
    log_view: ScrollArea,
    sum_view: ScrollArea,
    rep_view: ScrollArea,
    reports: Vec<Report>,
    rlist: ListView,
    rep_text: String,
    tree_rect: Rect,
    sample_rect: Rect,
    list_rect: Rect,
    drag: Option<DragOwner>,
    seen: Seen,
}

fn tree_nodes(marks: &Marks) -> Vec<Node> {
    let mut roots = Vec::new();
    for (g, name) in GROUPS.iter().enumerate() {
        let mut kids: Vec<Node> = model::of_group(g).map(|c| {
            let n = marks.counts(c);
            let d = if n.broken > 0 { format!("{} broken", n.broken) } else if n.works > 0 { format!("{}/{}", n.works, n.steps) } else { String::new() };
            Node::leaf(c.id, c.title).with_detail(&d)
        }).collect();
        if g == GROUPS.len() - 1 {
            let t = marks.totals();
            kids = vec![Node::leaf(SUMMARY, "Summary").with_detail(&format!("{} of {}", t.works, t.steps)), Node::leaf(REPORTS, "Reports")];
        }
        roots.push(Node::branch(&format!("g:{g}"), name, kids));
    }
    roots
}

impl WidgetsApp {
    /// The bench over a port; it reads the marks of the earlier sessions and opens the first component.
    pub fn new(port: Box<dyn ReportPort>) -> WidgetsApp {
        let mut app = WidgetsApp {
            port,
            tree: TreeView::new(TREE, Select::Single),
            searching: false,
            page: String::new(),
            demo: None,
            state: 0,
            switches: Switches::default(),
            skin: 0,
            tab: TabStrip::segmented(TABS, &["Try it", "Steps", "Log"]),
            marks: Marks::default(),
            log: Log::default(),
            focus: Focus::Tree,
            narrow_page: false,
            wide: true,
            overlay: None,
            status: None,
            steps: ScrollArea::new(SCROLL_STEPS),
            log_view: ScrollArea::new(SCROLL_LOG),
            sum_view: ScrollArea::new(SCROLL_SUM),
            rep_view: ScrollArea::new(SCROLL_REP),
            reports: Vec::new(),
            rlist: ListView::new(LIST, Select::Single),
            rep_text: String::new(),
            tree_rect: Rect::default(),
            sample_rect: Rect::default(),
            list_rect: Rect::default(),
            drag: None,
            seen: Seen { text_scale: 1.0, ..Seen::default() },
        };
        match app.port.read(port::MARKS_FILE) {
            Ok(Some(t)) => app.marks = Marks::from_text(&t),
            Ok(None) => {}
            Err(e) => app.status = Some((format!("The marks of earlier sessions could not be read: {e}"), false)),
        }
        app.tree.set_roots(tree_nodes(&app.marks));
        app.tree.expand("g:0");
        app.open_page(COMPONENTS[0].id);
        app
    }

    /// An app over a port that does not answer: what a host shows before it has the core.
    pub fn empty() -> WidgetsApp {
        let p = MemReports::new();
        p.fail_next("The bench's data folder is not available now.");
        WidgetsApp::new(Box::new(p))
    }

    // ---- what a test or the shell may read
    /// The id of the page shown (a component id, `summary` or `reports`).
    pub fn page(&self) -> &str {
        &self.page
    }
    pub fn marks(&self) -> &Marks {
        &self.marks
    }
    pub fn log_lines(&self) -> &[String] {
        self.log.lines()
    }
    pub fn switches(&self) -> Switches {
        self.switches
    }
    pub fn tab(&self) -> Tab {
        [Tab::Try, Tab::Steps, Tab::Log][self.tab.selected().min(2)]
    }
    /// The last thing said under the buttons (what was saved, what failed).
    pub fn status(&self) -> Option<&str> {
        self.status.as_ref().map(|(s, _)| s.as_str())
    }
    pub fn reports_shown(&self) -> Vec<String> {
        self.reports.iter().map(|r| r.id.clone()).collect()
    }
    pub fn overlay_open(&self) -> bool {
        self.overlay.is_some()
    }
    pub fn state_name(&self) -> &'static str {
        self.component().map_or("", |c| c.states[self.state.min(c.states.len() - 1)])
    }
    /// A dialog, an open menu or a field of the shown sample owns every key, whatever had the focus when it opened.
    fn page_owns_keys(&self) -> bool {
        self.demo_uses_esc() && (self.wide || self.narrow_page)
    }

    /// The sample uses Esc itself now (a dialog is open): Esc does not go back to the list.
    pub fn demo_uses_esc(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.uses_esc())
    }

    pub fn demo_note(&self) -> String {
        self.demo.as_ref().map(|d| d.note()).unwrap_or_default()
    }

    fn component(&self) -> Option<&'static Component> {
        model::find(&self.page)
    }

    fn title_of_page(&self) -> String {
        if !self.wide && !self.narrow_page {
            return "Component list".into();
        }
        match self.page.as_str() {
            SUMMARY => "Summary".into(),
            REPORTS => "Reports".into(),
            _ => self.component().map_or(String::new(), |c| c.title.to_string()),
        }
    }

    // ---- pages
    fn open_page(&mut self, id: &str) {
        self.page = id.to_string();
        self.state = 0;
        self.drag = None;
        self.log.clear();
        self.steps.to_top();
        self.log_view.to_top();
        self.tab.set_selected(0);
        match id {
            SUMMARY => self.demo = None,
            REPORTS => {
                self.demo = None;
                self.load_reports();
            }
            _ => self.rebuild_demo(),
        }
        self.tree.select(id);
    }

    fn rebuild_demo(&mut self) {
        self.demo = self.component().and_then(|c| demos::make(c.id, c.states[self.state.min(c.states.len() - 1)]));
    }

    fn env(&mut self) -> Environment {
        let sample = self.switches.words(self.state_name());
        Environment {
            pane_w: self.seen.pane.0,
            pane_h: self.seen.pane.1,
            text_scale: self.seen.text_scale,
            look: self.seen.look.clone(),
            input: if self.seen.touch { "touch".into() } else { "mouse".into() },
            app_version: env!("CARGO_PKG_VERSION").into(),
            sdk_version: UI_SDK_VERSION,
            host: self.port.host(),
            sample,
        }
    }

    fn say(&mut self, text: impl Into<String>, good: bool) {
        self.status = Some((text.into(), good));
    }

    // ---- marks
    fn mark(&mut self, step: usize, m: model::Mark) {
        let Some(c) = self.component() else { return };
        if step >= c.steps.len() {
            return;
        }
        self.marks.set(c.id, step, m);
        self.keep_marks();
        self.tree.set_roots(tree_nodes(&self.marks));
    }

    fn keep_marks(&mut self) {
        let t = self.marks.to_text();
        match self.port.write(port::MARKS_FILE, &t) {
            Ok(()) => {}
            Err(e) => self.say(format!("The marks are kept for now but could not be saved: {e}"), false),
        }
    }

    // ---- reports
    fn load_reports(&mut self) {
        self.reports.clear();
        let names = match self.port.list() {
            Ok(n) => n,
            Err(e) => {
                self.say(format!("The reports could not be listed: {e}"), false);
                self.rlist.set_items(Vec::new());
                return;
            }
        };
        for id in report::report_ids(&names).into_iter().take(200) {
            let name = format!("{}{id}.json", port::REPORTS_DIR);
            match self.port.read(&name) {
                Ok(Some(t)) => match Report::from_json(&t) {
                    Ok(mut r) => {
                        r.id = id;
                        self.reports.push(r)
                    }
                    Err(e) => self.reports.push(Report { id: id.clone(), component: "(unreadable report)".into(), happened: e, ..Report::default() }),
                },
                _ => self.reports.push(Report { id: id.clone(), component: "(unreadable report)".into(), ..Report::default() }),
            }
        }
        let items: Vec<Item> = self.reports.iter().map(|r| Item::new(&r.id, &format!("{}  {}", r.id, r.component)).with_detail(&r.severity)).collect();
        self.rlist.set_items(items);
        self.show_selected_report();
    }

    fn markdown_of(&mut self, r: &Report) -> String {
        match self.port.read(&format!("{}{}.md", port::REPORTS_DIR, r.id)) {
            Ok(Some(t)) => t,
            _ => r.to_markdown(),
        }
    }

    fn show_selected_report(&mut self) {
        let id = self.rlist.selection().into_iter().next().or_else(|| self.reports.first().map(|r| r.id.clone()));
        self.rep_text = match id.and_then(|i| self.reports.iter().find(|r| r.id == i).cloned()) {
            Some(r) => self.markdown_of(&r),
            None => String::new(),
        };
        self.rep_view.to_top();
    }

    fn all_markdown(&mut self) -> String {
        let reports = self.reports.clone();
        reports.iter().map(|r| self.markdown_of(r)).collect::<Vec<_>>().join("\n---\n\n")
    }

    fn save_summary(&mut self) -> Result<(), String> {
        let md = self.marks.summary_markdown();
        self.port.write(port::SUMMARY_FILE, &md)
    }

    /// Save one report as a JSON and a Markdown file; both or neither.
    pub fn save_report(&mut self, mut r: Report) -> Result<String, String> {
        let date = self.port.today();
        let kept = self.port.list()?;
        let id = report::next_id(&date, &kept);
        r.id = id.clone();
        r.date = date;
        let (json, md) = (format!("{}{id}.json", port::REPORTS_DIR), format!("{}{id}.md", port::REPORTS_DIR));
        self.port.write(&md, &r.to_markdown())?;
        if let Err(e) = self.port.write(&json, &r.to_json()) {
            let _ = self.port.remove(&md);
            return Err(e);
        }
        // the summary lies beside the reports; a failure to write it does not lose the report
        let _ = self.save_summary();
        Ok(id)
    }

    fn open_report_form(&mut self) {
        let title = self.title_of_page();
        let f = ModalForm::new(REPORT_FORM, "Report an issue")
            .with_note("The environment and the last 30 events are attached. Nothing is sent anywhere: the report is saved in this app's data folder.")
            .text("Component", &title, "Which component or page")
            .required()
            .text("What I did", "", "The steps you took")
            .text("What I expected", "", "What should have happened")
            .text("What happened", "", "What you saw instead")
            .required()
            .choice("Severity", &SEVERITIES, 1, "Use the arrows");
        self.overlay = Some(Overlay::Report(f));
    }

    fn open_options_form(&mut self) {
        let Some(c) = self.component() else { return };
        let f = ModalForm::new(OPTIONS_FORM, "Bench options")
            .with_note("These switch the sample only, not the app around it.")
            .choice("State", c.states, self.state, "What the component holds")
            .choice("Text size of the sample", &TEXT_NAMES, self.switches.text, "Host follows the screen's own")
            .choice("Theme of the sample", &LOOK_NAMES, self.switches.look, "Colours: Dark, Light, High contrast or a custom theme read from data")
            .choice("Width of the sample", &PANE_NAMES, self.switches.pane, "Where the host allows")
            .choice("Skin of the sample", &SKIN_NAMES, self.skin, "Chrome: corners, borders, glass, glow; any theme with any skin");
        self.overlay = Some(Overlay::Options(f));
    }

    fn submit_report(&mut self, f: &ModalForm) {
        let events: Vec<String> = self.log.last(EVENTS_IN_REPORT);
        let r = Report {
            component: report::clean(&f.value(0)),
            did: report::clean(&f.value(1)),
            expected: report::clean(&f.value(2)),
            happened: report::clean(&f.value(3)),
            severity: SEVERITIES.get(f.choice_of(4)).copied().unwrap_or("Major").to_string(),
            env: self.env(),
            events,
            ..Report::default()
        };
        match self.save_report(r) {
            Ok(id) => {
                self.say(format!("Saved report {id} (one JSON and one Markdown file)."), true);
                if self.page == REPORTS {
                    self.load_reports();
                }
            }
            Err(e) => self.say(format!("The report could not be saved: {e}"), false),
        }
    }

    fn apply_options(&mut self, f: &ModalForm) {
        self.switches = Switches { text: f.choice_of(1), look: f.choice_of(2), pane: f.choice_of(3) };
        self.skin = f.choice_of(4).min(SKIN_NAMES.len() - 1);
        let st = f.choice_of(0);
        if st != self.state {
            self.state = st;
            self.rebuild_demo();
        }
    }

    // ---- events
    /// A link of a rich dialog body was pressed (F-SDK-3904): with a port that opens addresses through the core the core is asked and its card is shown;
    /// a host without one keeps the link for itself and opens nothing (the old line).
    fn link_pressed(&mut self, l: iyakki_ui_sdk::modal::DialogLink) {
        let Some(p) = self.port.open_address() else {
            self.log.said(&format!("link {} kept for the app, not opened{}", l.url, if l.web { "" } else { " (not a web address: refused)" }));
            return;
        };
        let mut o = iyakki_ui_sdk::openaddress::LinkOpener::new(ID, OPEN_CARD);
        match o.link(p, &l) {
            None => self.overlay = Some(Overlay::Open(o)),
            Some(why) => self.say(why, false),
        }
    }

    fn route_overlay(&mut self, ev: &UiEvent) {
        let Some(o) = self.overlay.take() else { return };
        match o {
            Overlay::Open(mut o) => {
                let r = match (o.dialog(), ev) {
                    (Some(d), UiEvent::Action(a)) => d.action(*a),
                    (Some(d), UiEvent::Key(k)) => d.key(*k),
                    (Some(d), UiEvent::KeyMod(k, m)) => d.key_mod(*k, m.shift),
                    _ => DialogEvent::None,
                };
                let said = match self.port.open_address() {
                    Some(p) => o.answered(p, r),
                    None => None,
                };
                if o.dialog().is_some() {
                    self.overlay = Some(Overlay::Open(o));
                }
                if let Some(s) = said {
                    self.say(s, true);
                }
            }
            Overlay::Options(mut f) | Overlay::Report(mut f) if matches!(f_kind(&f), 0 | 1) => {
                let is_report = f_kind(&f) == 1;
                let r = match ev {
                    UiEvent::Action(a) => f.action(*a),
                    UiEvent::Text(t) => f.text_in(t),
                    UiEvent::Wheel(n) => {
                        f.wheel(*n);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    UiEvent::Key(k) => f.key(*k),
                    UiEvent::KeyMod(k, m) => f.key_mod(*k, m.shift),
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => {
                        if is_report {
                            self.submit_report(&f);
                        } else {
                            self.apply_options(&f);
                        }
                    }
                    FormEvent::Cancel => {}
                    _ => {
                        self.overlay = Some(if is_report { Overlay::Report(f) } else { Overlay::Options(f) });
                    }
                }
            }
            Overlay::Delete(mut d, id) => {
                let r = match ev {
                    UiEvent::Action(a) => d.action(*a),
                    UiEvent::Key(k) => d.key(*k),
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(ans) if ans == "confirm" => {
                        let res = self.port.remove(&format!("{}{id}.json", port::REPORTS_DIR)).and_then(|_| self.port.remove(&format!("{}{id}.md", port::REPORTS_DIR)));
                        match res {
                            Ok(()) => self.say(format!("Deleted report {id}."), true),
                            Err(e) => self.say(format!("Could not delete report {id}: {e}"), false),
                        }
                        self.load_reports();
                    }
                    DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                    DialogEvent::None | DialogEvent::Button(_) => self.overlay = Some(Overlay::Delete(d, id)),
                }
            }
            other => self.overlay = Some(other),
        }
    }

    fn in_tree(&self, x: f32, y: f32) -> bool {
        self.tree_rect.contains(x, y)
    }

    fn open_tree_choice(&mut self) {
        if let Some(id) = self.tree.take_activated() {
            if id.starts_with("g:") {
                return;
            }
            self.open_page(&id);
            self.narrow_page = true;
            self.focus = Focus::Page;
            if self.wide {
                self.focus = Focus::Tree;
            }
        }
    }

    fn page_event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        let mut dc = demos::Ctx { now_ms: cx.now_ms, hover: cx.hover, ..Default::default() };
        let used = match self.demo.as_mut() {
            Some(d) if self.tab.selected() == 0 => d.event(ev, &mut dc),
            _ => false,
        };
        for s in dc.said.drain(..) {
            self.log.said(&s);
        }
        if let Some(t) = dc.copy.take() {
            self.port.copy(&t);
        }
        if let Some(l) = dc.link.take() {
            self.link_pressed(l);
        }
        if used {
            return Flow::Stay;
        }
        // what the sample did not use: the scroll areas of this page
        match (self.page.as_str(), self.tab.selected()) {
            (SUMMARY, _) => {
                self.sum_view.event(ev);
            }
            (REPORTS, _) => {
                self.rep_view.event(ev);
            }
            (_, 1) => {
                self.steps.event(ev);
            }
            (_, 2) => {
                self.log_view.event(ev);
            }
            _ => {}
        }
        Flow::Stay
    }

    fn reports_event(&mut self, ev: &UiEvent) -> bool {
        let used = match ev {
            UiEvent::Action(a) if self.rlist.owns(*a) => self.rlist.action(*a),
            UiEvent::Key(k) => self.rlist.key(*k),
            UiEvent::Text(t) => {
                self.rlist.text(t);
                true
            }
            UiEvent::Wheel(n) => {
                self.rlist.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.rlist.gesture(g),
            _ => false,
        };
        if self.rlist.take_activated().is_some() || self.rlist.take_changed() {
            self.show_selected_report();
        }
        used
    }

    fn chrome_action(&mut self, a: u32) -> bool {
        match a {
            A_BACK => {
                self.narrow_page = false;
                self.focus = Focus::Tree;
            }
            A_REPORT => self.open_report_form(),
            A_OPTIONS => self.open_options_form(),
            A_COPY_LOG => {
                let t = self.log.lines().join("\n");
                self.port.copy(&t);
                self.say(format!("Copied {} log lines.", self.log.lines().len()), true);
            }
            A_CLEAR_LOG => self.log.clear(),
            A_COPY_SUMMARY => {
                let t = self.marks.summary_markdown();
                self.port.copy(&t);
                self.say("Copied the summary as Markdown.", true);
            }
            A_SAVE_SUMMARY => match self.save_summary() {
                Ok(()) => self.say("Saved the summary beside the reports.", true),
                Err(e) => self.say(format!("The summary could not be saved: {e}"), false),
            },
            A_COPY_ALL => {
                let t = self.all_markdown();
                let n = self.reports.len();
                self.port.copy(&t);
                self.say(format!("Copied {n} reports as Markdown."), true);
            }
            A_RELOAD => self.load_reports(),
            A_DELETE => {
                if let Some(id) = self.rlist.selection().into_iter().next().or_else(|| self.reports.first().map(|r| r.id.clone())) {
                    self.overlay = Some(Overlay::Delete(Dialog::ask(CONFIRM, "Delete this report?", &format!("Report {id} (its JSON and Markdown files) is deleted. This cannot be undone."), "Delete", true), id));
                }
            }
            A_CLEAR_MARKS => {
                self.marks = Marks::default();
                self.keep_marks();
                self.tree.set_roots(tree_nodes(&self.marks));
                self.say("All marks were cleared.", true);
            }
            a if (MARK0..MARK0 + 8 * 4).contains(&a) => {
                let (step, k) = (((a - MARK0) / 4) as usize, (a - MARK0) % 4);
                let m = [model::Mark::Works, model::Mark::Broken, model::Mark::Skip].get(k as usize).copied();
                if let Some(m) = m {
                    self.mark(step, m);
                }
            }
            a if a >= SUM_ROW0 && ((a - SUM_ROW0) as usize) < COMPONENTS.len() => {
                let id = COMPONENTS[(a - SUM_ROW0) as usize].id;
                self.open_page(id);
                self.narrow_page = true;
            }
            _ => return false,
        }
        true
    }
}

/// 0 for the options form, 1 for the report form (the forms are told apart by their first action number).
fn f_kind(f: &ModalForm) -> u8 {
    if f.owns(REPORT_FORM) {
        1
    } else {
        0
    }
}

impl UiApp for WidgetsApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Widgets".into()
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        match &self.overlay {
            Some(Overlay::Options(_) | Overlay::Report(_)) => true,
            Some(Overlay::Delete(..) | Overlay::Open(_)) => false,
            None => (self.focus == Focus::Tree && self.searching) || (self.focus == Focus::Page && self.demo.as_ref().is_some_and(|d| d.wants_keyboard())),
        }
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_hover(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.wants_hover())
    }

    fn wants_touch(&self) -> bool {
        true
    }
    /// F-SDK-740 (lane W6-1): a fast lift of a finger's drag over the page or the list goes on for a while.
    fn wants_fling(&self) -> bool {
        true
    }
    fn wants_all_keys(&self) -> bool {
        self.overlay.is_none() && self.focus == Focus::Page && self.demo.as_ref().is_some_and(|d| d.wants_all_keys())
    }

    fn refresh_plan(&self) -> Vec<Refresh> {
        match self.demo.as_ref().and_then(|d| d.refresh_every()) {
            Some(ms) if self.tab.selected() == 0 => vec![Refresh::every("bench", ms)],
            _ => Vec::new(),
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.seen = Seen { pane: (cx.pane.w as u32, cx.pane.h as u32), text_scale: cx.text_scale, look: cx.look().name.clone(), touch: cx.touch };
        // the log: every event but the heartbeat; characters are hidden unless the page is a diagnostic one
        let show = self.demo.as_ref().is_some_and(|d| d.shows_text());
        if let Some(l) = log::describe(ev, show) {
            self.log.push(l);
        }
        if self.overlay.is_some() {
            self.route_overlay(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Tick => {
                let mut dc = demos::Ctx { now_ms: cx.now_ms, hover: cx.hover, ..Default::default() };
                if let Some(d) = self.demo.as_mut() {
                    d.tick(&mut dc);
                    d.event(ev, &mut dc);
                }
                for s in dc.said.drain(..) {
                    self.log.said(&s);
                }
                return Flow::Stay;
            }
            UiEvent::Refresh(_) => {
                let mut dc = demos::Ctx { now_ms: cx.now_ms, hover: cx.hover, ..Default::default() };
                if let Some(d) = self.demo.as_mut() {
                    d.refresh(&mut dc);
                }
                for s in dc.said.drain(..) {
                    self.log.said(&s);
                }
                return Flow::Stay;
            }
            UiEvent::Resized => return Flow::Stay,
            UiEvent::Pointer(p) => {
                if p.phase == Phase::Down {
                    self.focus = if self.wide && self.in_tree(p.x, p.y) || !self.wide && !self.narrow_page { Focus::Tree } else { Focus::Page };
                }
                // the sample sees every pointer (a slider drag, the monitors); the list sees nothing of it
                if self.tab.selected() == 0 && self.page != SUMMARY && self.page != REPORTS {
                    let mut dc = demos::Ctx { now_ms: cx.now_ms, hover: cx.hover, ..Default::default() };
                    if let Some(d) = self.demo.as_mut() {
                        d.event(ev, &mut dc);
                    }
                    for s in dc.said.drain(..) {
                        self.log.said(&s);
                    }
                }
                if self.page == SUMMARY {
                    self.sum_view.event(ev);
                } else if self.page == REPORTS {
                    self.rep_view.event(ev);
                } else if self.tab.selected() == 1 {
                    self.steps.event(ev);
                } else if self.tab.selected() == 2 {
                    self.log_view.event(ev);
                }
                return Flow::Stay;
            }
            UiEvent::Action(a) => {
                let a = *a;
                if self.chrome_action(a) {
                    return Flow::Stay;
                }
                if self.tree.owns(a) {
                    self.searching = a == TREE;
                    self.tree.action(a);
                    self.open_tree_choice();
                    return Flow::Stay;
                }
                if self.tab.owns(a) {
                    self.tab.action(a);
                    self.tab.take_changed();
                    if self.tab.selected() == 2 {
                        self.log_view.to_end();
                    }
                    return Flow::Stay;
                }
                if a >= demos::BASE {
                    // a control of the page was pressed: the page has the keys now, also when the press came as a touch with no pointer press before it (KI-9962)
                    if self.wide || self.narrow_page {
                        self.focus = Focus::Page;
                    }
                    return self.page_event(ev, cx);
                }
                if self.page == REPORTS && self.reports_event(ev) {
                    return Flow::Stay;
                }
                // a hit with no action of its own (a label for a screen reader) does nothing
                return Flow::Stay;
            }
            UiEvent::Gesture(g) => {
                let at = match g {
                    Gesture::Tap { x, y } | Gesture::LongPress { x, y } | Gesture::DragStart { x, y } | Gesture::Pinch { x, y, .. } => Some((*x, *y)),
                    _ => None,
                };
                if matches!(g, Gesture::DragStart { .. }) {
                    self.drag = at.map(|(x, y)| if self.in_tree(x, y) { DragOwner::Tree } else { DragOwner::Page });
                }
                let owner = match (at, self.drag) {
                    (Some((x, y)), _) if !matches!(g, Gesture::DragStart { .. }) => {
                        if self.in_tree(x, y) {
                            DragOwner::Tree
                        } else {
                            DragOwner::Page
                        }
                    }
                    (_, Some(o)) => o,
                    _ => DragOwner::Page,
                };
                if matches!(g, Gesture::DragEnd { .. }) {
                    self.drag = None;
                }
                if owner == DragOwner::Tree && self.wide || (!self.wide && !self.narrow_page) {
                    self.tree.gesture(g);
                    return Flow::Stay;
                }
                if self.page == REPORTS {
                    if !self.reports_event(ev) {
                        self.rep_view.event(ev);
                    }
                    return Flow::Stay;
                }
                return self.page_event(ev, cx);
            }
            UiEvent::Wheel(n) => {
                let over_tree = cx.hover.at.map(|(x, y)| self.in_tree(x, y)).unwrap_or(self.focus == Focus::Tree);
                if (self.wide && over_tree) || (!self.wide && !self.narrow_page) {
                    self.tree.wheel(*n);
                    return Flow::Stay;
                }
                if self.page == REPORTS && cx.hover.at.is_some_and(|(x, y)| self.list_rect.contains(x, y)) {
                    self.reports_event(ev);
                    return Flow::Stay;
                }
                return self.page_event(ev, cx);
            }
            // the sideways wheel (F-KBD-9985): only a page that scrolls sideways uses it
            UiEvent::WheelX(_) => return self.page_event(ev, cx),
            UiEvent::Text(t) => {
                if !self.page_owns_keys() && (self.focus == Focus::Tree || (!self.wide && !self.narrow_page)) {
                    self.tree.text(t);
                    return Flow::Stay;
                }
                if self.page == REPORTS {
                    self.reports_event(ev);
                    return Flow::Stay;
                }
                return self.page_event(ev, cx);
            }
            UiEvent::Key(_) | UiEvent::KeyMod(..) => {
                let k = ev.key_parts().map(|(k, _)| k);
                // a dialog, an open menu or a field of the sample owns every key whatever had the focus when it opened (KI-1070)
                let tree_keys = !self.page_owns_keys() && (self.focus == Focus::Tree || (!self.wide && !self.narrow_page));
                if tree_keys {
                    match k {
                        Some(UiKey::Esc) if self.tree.pick.filter().is_empty() => return Flow::Back,
                        Some(UiKey::Tab) if self.wide => {
                            self.focus = Focus::Page;
                            return Flow::Stay;
                        }
                        _ => {}
                    }
                    if let UiEvent::Key(k) = ev {
                        if *k == UiKey::Esc {
                            self.searching = false;
                        }
                        self.tree.key(*k);
                        self.open_tree_choice();
                    }
                    return Flow::Stay;
                }
                // the page has the keys
                let before = self.demo.as_ref().map(|d| d.uses_esc());
                let flow = if self.page == REPORTS && !matches!(k, Some(UiKey::Esc | UiKey::Tab)) {
                    if !self.reports_event(ev) {
                        self.rep_view.event(ev);
                    }
                    Flow::Stay
                } else {
                    self.page_event(ev, cx)
                };
                if matches!(k, Some(UiKey::Esc)) && before != Some(true) {
                    if self.wide {
                        self.focus = Focus::Tree;
                    } else {
                        self.narrow_page = false;
                        self.focus = Focus::Tree;
                    }
                }
                if matches!(k, Some(UiKey::Tab)) && self.wide && self.demo.as_ref().is_none_or(|d| !d.uses_esc()) {
                    self.focus = Focus::Tree;
                }
                return flow;
            }
            UiEvent::Drop { .. } => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.seen = Seen { pane: (cx.pane.w as u32, cx.pane.h as u32), text_scale: cx.text_scale, look: cx.look().name.clone(), touch: cx.touch };
        self.draw_all(c, cx);
    }
}

#[cfg(test)]
mod tests;
