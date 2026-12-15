//! The pages around a flow that are not the editor (slice 3, F-SDK-1161): the history of its versions with Roll back, the templates to start from, the
//! webhooks with their switch, and the exported text of a flow. Making a flow, importing one and deleting one are forms and questions of the home screen
//! (see `lib.rs`); this file holds the four pages. Every change asks first in the Material dialog and goes through the [`FlowsPort`]; the port writes the
//! audit line. A page reads again after each change and says a refusal in words.

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::flows::{FlowsPort, HookMade, HookRow, NextRun, NodeUpdate, RunRow, SettingKind, SettingRow, StepPicture, TemplateRow, VersionRow, MAX_EXPORT};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::table::{Column, Row as TRow, Table};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use crate::{bar, block, btn, cut, Btn, BUTTON_SHARE, ERROR_CHARS, ERROR_ROWS, ROW_EM};

const A_BACK: u32 = 61;
const A_DO: u32 = 62;
const A_OFF: u32 = 63;
/// F-SDK-3022 .. 3023: New webhook, New secret, Details, "I have kept it", Apply to all.
const A_NEW_HOOK: u32 = 64;
const A_SECRET: u32 = 65;
const A_DETAILS: u32 = 66;
const A_KEPT: u32 = 67;
const A_ALL: u32 = 68;
/// F-SDK-7601: the history table's own action numbers (the table takes a block from here).
const TABLE_BASE: u32 = 10_000;
/// F-SDK-7601: the widths of the history table's columns, in text sizes (the Flow column takes a share of what is left).
const EM_RUN: f32 = 6.0;
const EM_STATUS: f32 = 8.0;
const WEIGHT_FLOW: f32 = 3.0;
const LIST_BASE: u32 = 2600;
const DLG_BASE: u32 = 360;
/// The lines of an exported text the page shows (the rest is said, never cut silently).
const MAX_LINES: usize = 2000;
/// The longest line of an exported text shown on one row.
const LINE_CHARS: usize = 200;
/// The list needs room for this many smallest targets.
const LIST_TARGETS: f32 = 3.0;
/// F-SDK-3025: a picture takes at most this share of the page's height.
const PICTURE_SHARE: f32 = 0.3;

/// Which page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The versions of one flow (its id and name).
    History(String, String),
    Templates,
    Hooks,
    /// The exported text of one flow (its name).
    Export(String),
    /// F-SDK-3022: the account's settings (the assistant's switch and limit, the messages policy).
    Settings,
    /// F-SDK-3023: the steps of one flow (id, name) that have an update.
    Updates(String, String),
    /// F-SDK-3022: one webhook's lines (its id), without its secret.
    HookLines(String),
    /// F-SDK-3025: the pictures of one step of a run (run, step).
    Pictures(String, String),
    /// F-SDK-3025: the QA report of a run.
    Report(String),
    /// F-SDK-7601: the runs the schedules will start next.
    Next,
    /// F-SDK-7601: every run as a table, with a search and a many-row choice.
    RunTable,
}

/// What the page wants the app to do after an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Stay,
    Leave,
    /// A flow was made: open it in the editor.
    Made(String),
}

enum Ask {
    Rollback(u32),
    Make(String),
    HookOn(String),
    /// F-SDK-3022: make a webhook for this flow (id, name); make a new secret for this webhook.
    NewHook(String, String),
    NewSecret(String),
    /// F-SDK-3023: apply the update of this step, or of every compatible step.
    ApplyOne(String),
    ApplyAll,
    /// F-SDK-7601: run these runs again (ids), stop these runs (ids of those that go on).
    BulkAgain(Vec<String>),
    BulkStop(Vec<String>),
}

pub(crate) struct Manage {
    kind: Kind,
    versions: Vec<VersionRow>,
    templates: Vec<TemplateRow>,
    hooks: Vec<HookRow>,
    lines: Vec<String>,
    /// F-SDK-3022 .. 3025: the settings, the updates and the pictures of the page, the flow a new webhook is for, and the webhook secret on screen (shown once).
    settings: Vec<SettingRow>,
    updates: Vec<NodeUpdate>,
    pictures: Vec<StepPicture>,
    hook_flow: Option<(String, String)>,
    once: Option<HookMade>,
    /// F-SDK-7601: the next runs, every run, the table of them, the search text and whether the keys go to it.
    next: Vec<NextRun>,
    all_runs: Vec<RunRow>,
    table: Table,
    search: String,
    searching: bool,
    list: ListView,
    dialog: Option<(Dialog, Ask)>,
    /// F-SDK-811b: the answered card, drawn until its exit is over.
    fading: Option<Dialog>,
    /// The host clock of the last frame (set by the app before it draws), for the dialog's transition.
    pub(crate) now_ms: u64,
    error: String,
    notice: String,
    route: ScrollRoute,
}

impl Manage {
    /// Open a page; the port's refusal as a sentence.
    pub(crate) fn open(port: &mut dyn FlowsPort, kind: Kind) -> Result<Manage, String> {
        let mut list = ListView::new(LIST_BASE, Select::Single);
        list.pick.searchable = false;
        let mut m = Manage { kind, versions: Vec::new(), templates: Vec::new(), hooks: Vec::new(), lines: Vec::new(), settings: Vec::new(), updates: Vec::new(), pictures: Vec::new(), hook_flow: None, once: None, next: Vec::new(), all_runs: Vec::new(), table: Table::new(TABLE_BASE, Select::Multi, vec![Column::fixed("id", "Run", EM_RUN).priority(0), Column::weight("flow", "Flow", WEIGHT_FLOW).priority(1), Column::fixed("status", "Status", EM_STATUS).priority(2), Column::fixed("when", "When", EM_STATUS).priority(3)]), search: String::new(), searching: false, list, dialog: None, fading: None, now_ms: 0, error: String::new(), notice: String::new(), route: ScrollRoute::new() };
        m.read(port).map_err(|e| e.sentence().to_string())?;
        Ok(m)
    }

    /// F-SDK-3022: the flow a New webhook is made for (the one chosen on the home screen).
    pub(crate) fn set_hook_flow(&mut self, f: Option<(String, String)>) {
        self.hook_flow = f;
    }

    pub(crate) fn kind(&self) -> &Kind {
        &self.kind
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
    pub(crate) fn versions(&self) -> &[VersionRow] {
        &self.versions
    }
    pub(crate) fn lines(&self) -> &[String] {
        &self.lines
    }

    fn read(&mut self, port: &mut dyn FlowsPort) -> Result<(), iyakki_ui_sdk::flows::FlowsError> {
        let items: Vec<Item> = match self.kind.clone() {
            Kind::History(flow, _) => {
                self.versions = port.history(&flow)?;
                self.versions.iter().map(|v| Item::new(&format!("v{}", v.version), &format!("Version {}{}", v.version, if v.current { " (running now)" } else { "" })).with_detail(&cut(&format!("{} · {}{}", v.by, v.when, if v.summary.is_empty() { String::new() } else { format!(" · {}", v.summary) }), 160))).collect()
            }
            Kind::Templates => {
                self.templates = port.templates()?;
                self.templates.iter().map(|t| Item::new(&t.id, &t.name).with_detail(&cut(&format!("{}{}", t.summary, if t.needs.is_empty() { String::new() } else { format!(" · needs {}", t.needs.join(", ")) }), 160))).collect()
            }
            Kind::Hooks => {
                self.hooks = port.hooks(None)?;
                self.hooks
                    .iter()
                    .map(|h| {
                        let state = if h.enabled { "on" } else { "off" };
                        let more = [if h.published { "" } else { "not in a published version" }, h.public.as_str(), h.last.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
                        Item::new(&h.id, &format!("{} · {state}", h.flow_name)).with_detail(&cut(&more, 160))
                    })
                    .collect()
            }
            // the text of an export comes with `set_text`; a re-read keeps it
            Kind::Export(_) => return Ok(()),
            // F-SDK-3022: the label and value of a setting on one row, its group and hint under it
            Kind::Settings => {
                self.settings = port.settings()?;
                self.settings.iter().map(|r| Item::new(&r.id, &format!("{} · {}", r.label, r.value)).with_detail(&cut(&format!("{} · {}", r.group, r.hint), 160))).collect()
            }
            // F-SDK-3023: what the step is, what it goes to, and who it touches
            Kind::Updates(flow, _) => {
                self.updates = port.node_updates(&flow)?;
                self.updates
                    .iter()
                    .map(|u| {
                        let who = if u.compatible { format!("{} waiting, {} going", u.waiting, u.going) } else { "needs your look: its settings changed in the new version".to_string() };
                        Item::new(&u.step, &format!("{} · {} to version {}", u.title, u.kind, u.to_version)).with_detail(&who)
                    })
                    .collect()
            }
            // F-SDK-3022 and F-SDK-3025: lines the port wrote (a webhook without its secret, the QA report)
            Kind::HookLines(id) => {
                let t = port.hook_open(&id)?.join("\n");
                self.set_text(&t);
                return Ok(());
            }
            // F-SDK-7601: what the schedules will start, soonest first
            Kind::Next => {
                self.next = port.next_runs()?;
                self.next.iter().map(|n| Item::new(&format!("{}:{}", n.flow_id, n.trigger), &format!("{} · {}", n.flow_name, n.trigger)).with_detail(&n.when)).collect()
            }
            // F-SDK-7601: every run, narrowed by the search text
            Kind::RunTable => {
                self.all_runs = port.runs(None)?;
                self.fill_table();
                return Ok(());
            }
            Kind::Report(run) => {
                let t = port.qa_report(&run)?.join("\n");
                self.set_text(&t);
                return Ok(());
            }
            // F-SDK-3025: the pictures are drawn by the page itself, not listed
            Kind::Pictures(run, step) => {
                self.pictures = port.pictures(&run, &step)?;
                return Ok(());
            }
        };
        self.list.set_items(items);
        Ok(())
    }

    /// Put the exported text on the page (long lines are cut for the row; more than the limit says how many were left out).
    pub(crate) fn set_text(&mut self, text: &str) {
        let total = text.lines().count();
        self.lines = text.lines().take(MAX_LINES).map(|l| cut(l, LINE_CHARS)).collect();
        if total > MAX_LINES {
            self.lines.push(format!("... and {} more lines (the whole text is {} characters; the limit of the page is {MAX_EXPORT})", total - MAX_LINES, text.chars().count()));
        }
        let items: Vec<Item> = self.lines.iter().enumerate().map(|(i, l)| Item::new(&format!("l{i}"), if l.trim().is_empty() { "(blank line)" } else { l })).collect();
        self.list.set_items(items);
    }

    fn fail(&mut self, s: &str) {
        self.error = cut(s, ERROR_CHARS);
        self.notice.clear();
    }

    fn chosen(&self) -> Option<String> {
        self.list.cursor_id().map(str::to_string)
    }

    fn ask(&mut self, what: Ask) {
        let (title, text, label, danger) = match &what {
            Ask::NewHook(..) | Ask::NewSecret(_) | Ask::ApplyOne(_) | Ask::ApplyAll | Ask::BulkAgain(_) | Ask::BulkStop(_) => return self.ask_more(what),
            Ask::Rollback(v) => {
                let (_, name) = match &self.kind {
                    Kind::History(f, n) => (f.clone(), n.clone()),
                    _ => (String::new(), String::new()),
                };
                let next = self.versions.first().map(|x| x.version).unwrap_or(0) + 1;
                ("Go back to this version?".to_string(), format!("Version {v} of {name} becomes the draft and is published again as version {next}. The versions in between stay in the history."), "Go back", false)
            }
            Ask::Make(id) => {
                let t = self.templates.iter().find(|t| &t.id == id);
                let needs = t.filter(|t| !t.needs.is_empty()).map(|t| format!(" It needs {} before it works.", t.needs.join(", "))).unwrap_or_default();
                ("Make a flow from this template?".to_string(), format!("A draft of {} is made. Its schedule stays off until you turn it on.{needs}", t.map(|t| t.name.as_str()).unwrap_or(id.as_str())), "Make the flow", false)
            }
            Ask::HookOn(id) => {
                let name = self.hooks.iter().find(|h| &h.id == id).map(|h| h.flow_name.clone()).unwrap_or_default();
                ("Turn this webhook on?".to_string(), format!("A program outside this computer that knows the secret of the webhook can then start {name}."), "Turn on", false)
            }
        };
        self.dialog = Some((Dialog::ask(DLG_BASE, &title, &text, label, danger), what));
    }

    /// F-SDK-3022 and F-SDK-3023: the questions of the new pages.
    fn ask_more(&mut self, what: Ask) {
        let (title, text, label) = match &what {
            Ask::NewHook(_, name) => ("Make a webhook?", format!("A webhook is an address outside programs call to start {name}. Its secret is shown once, right after; keep it then. It stays off until you turn it on."), "Make the webhook"),
            Ask::NewSecret(id) => {
                let name = self.hooks.iter().find(|h| &h.id == id).map(|h| h.flow_name.clone()).unwrap_or_default();
                ("Make a new secret?", format!("The old address stops working at once, so every program that calls {name} through it must be given the new one. The new secret is shown once."), "Make a new secret")
            }
            Ask::ApplyOne(step) => {
                let u = self.updates.iter().find(|u| &u.step == step);
                let (w, g, t) = u.map(|u| (u.waiting, u.going, u.title.clone())).unwrap_or((0, 0, step.clone()));
                ("Apply this update?", format!("{t} takes its new version in {w} runs that wait and {g} that is going (a going run takes it at the step's next boundary). Runs that already started the step are not changed."), "Apply the update")
            }
            Ask::ApplyAll => {
                let ok = self.updates.iter().filter(|u| u.compatible).count();
                let look = self.updates.len() - ok;
                let rest = if look > 0 { format!(" {look} step{} needs your look and is left.", if look == 1 { "" } else { "s" }) } else { String::new() };
                ("Apply the updates?", format!("The update of {ok} step{} is applied.{rest}", if ok == 1 { "" } else { "s" }), "Apply the update")
            }
            Ask::BulkAgain(ids) => {
                let n = ids.len();
                ("Run these runs again?", format!("Run {n} run{} again. Each starts a new run of its flow's published version; the old runs stay as they are.", if n == 1 { "" } else { "s" }), "Run them again")
            }
            Ask::BulkStop(ids) => {
                let going = ids.iter().filter(|i| self.all_runs.iter().any(|r| &r.id == *i && !r.status.is_terminal())).count();
                let over = ids.len() - going;
                let rest = match over {
                    0 => String::new(),
                    1 => " 1 is over and is left alone.".to_string(),
                    n => format!(" {n} are over and are left alone."),
                };
                ("Stop these runs?", format!("Stop {going} run{} that {} going.{rest}", if going == 1 { "" } else { "s" }, if going == 1 { "is" } else { "are" }), "Stop them")
            }
            _ => return,
        };
        self.dialog = Some((Dialog::ask(DLG_BASE, title, &text, label, false), what));
    }

    fn confirmed(&mut self, what: Ask, port: &mut dyn FlowsPort) -> Out {
        match what {
            Ask::Rollback(v) => {
                let Kind::History(flow, _) = self.kind.clone() else { return Out::Stay };
                match port.rollback(&flow, v) {
                    Ok(n) => {
                        self.error.clear();
                        self.notice = format!("Published again as version {n}.");
                        if let Err(e) = self.read(port) {
                            self.fail(e.sentence());
                        }
                    }
                    Err(e) => self.fail(e.sentence()),
                }
                Out::Stay
            }
            Ask::Make(id) => match port.from_template(&id, "") {
                Ok(flow) => Out::Made(flow),
                Err(e) => {
                    self.fail(e.sentence());
                    Out::Stay
                }
            },
            Ask::HookOn(id) => {
                self.set_hook(&id, true, port);
                Out::Stay
            }
            // F-SDK-3022: the secret comes back in the answer and is kept only in `once`, which the page draws until the person says they kept it
            Ask::NewHook(flow, _) => {
                let made = port.create_hook(&flow);
                self.show_once(made, "The webhook is made. It stays off until you turn it on.", port);
                Out::Stay
            }
            Ask::NewSecret(id) => {
                let made = port.regenerate_hook(&id);
                self.show_once(made, "A new secret is made. The old address does not work any more.", port);
                Out::Stay
            }
            // F-SDK-3023
            Ask::ApplyOne(step) => {
                self.apply(Some(&step), port);
                Out::Stay
            }
            Ask::ApplyAll => {
                self.apply(None, port);
                Out::Stay
            }
            Ask::BulkAgain(ids) => {
                self.bulk(true, &ids, port);
                Out::Stay
            }
            Ask::BulkStop(ids) => {
                self.bulk(false, &ids, port);
                Out::Stay
            }
        }
    }

    /// F-SDK-3022: a made or renewed webhook: its secret is put on the page, once; a refusal is a sentence and nothing is kept.
    fn show_once(&mut self, made: Result<HookMade, iyakki_ui_sdk::flows::FlowsError>, said: &str, port: &mut dyn FlowsPort) {
        match made {
            Ok(m) => {
                self.error.clear();
                self.notice = said.to_string();
                self.once = Some(m);
                if let Err(e) = self.read(port) {
                    self.fail(e.sentence());
                }
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    /// F-SDK-7601: the table's rows: the runs whose cells hold the search text (without regard to case), the choice kept for the rows still there.
    fn fill_table(&mut self) {
        let q = self.search.to_lowercase();
        let rows: Vec<TRow> = self
            .all_runs
            .iter()
            .filter(|r| q.is_empty() || [r.id.as_str(), r.flow_name.as_str(), r.status.label(), r.when.as_str()].iter().any(|c| c.to_lowercase().contains(&q)))
            .map(|r| TRow::new(&r.id, &[r.id.as_str(), r.flow_name.as_str(), r.status.label(), r.when.as_str()]))
            .collect();
        self.table.set_rows(rows);
    }

    /// F-SDK-7601: the events of the history table page: `/` starts the search, then letters make the text (Backspace takes one off, Esc ends and clears it),
    /// the rest goes to the table. A click on Run again or Stop runs asks first, naming how many.
    fn table_event(&mut self, ev: &UiEvent, port: &mut dyn FlowsPort) -> Out {
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.searching || !self.search.is_empty() {
                    self.searching = false;
                    self.search.clear();
                    self.fill_table();
                    return Out::Stay;
                }
                return Out::Leave;
            }
            UiEvent::Key(UiKey::Char('/')) if !self.searching => self.searching = true,
            UiEvent::Key(UiKey::Backspace) if self.searching => {
                self.search.pop();
                self.fill_table();
            }
            UiEvent::Text(t) if self.searching => {
                self.search.extend(t.chars().filter(|c| !c.is_control()).take(40));
                self.fill_table();
            }
            // KI-20301: a real keyboard sends each letter as a key press (a text event is a paste), so the search takes those too (KI-20101 is the same fault found on lenovo-105)
            UiEvent::Key(UiKey::Char(c)) if self.searching && !c.is_control() => {
                if self.search.chars().count() < 40 {
                    self.search.push(*c);
                }
                self.fill_table();
            }
            UiEvent::Key(k) if !self.searching => {
                self.table.key(*k);
            }
            UiEvent::Action(A_BACK) => return Out::Leave,
            UiEvent::Action(A_DO) => {
                let ids = self.table.selection();
                self.ask(Ask::BulkAgain(ids));
            }
            UiEvent::Action(A_OFF) => {
                let ids = self.table.selection();
                let going: Vec<String> = ids.iter().filter(|i| self.all_runs.iter().any(|r| &r.id == *i && !r.status.is_terminal())).cloned().collect();
                if going.is_empty() {
                    self.fail("None of the chosen runs is going, so there is nothing to stop.");
                } else {
                    self.ask(Ask::BulkStop(ids));
                }
            }
            UiEvent::Action(a) if self.table.owns(*a) => {
                self.table.action(*a);
            }
            UiEvent::Wheel(n) => self.table.wheel(*n),
            UiEvent::Gesture(g) => {
                self.table.gesture(g);
            }
            _ => {}
        }
        let _ = port;
        Out::Stay
    }

    /// F-SDK-7601: run the chosen runs again (each starts a new run of its flow's published version) and stop the chosen runs that go on.
    fn bulk(&mut self, again: bool, ids: &[String], port: &mut dyn FlowsPort) {
        let (mut done, mut failed) = (0usize, String::new());
        for id in ids {
            let Some(r) = self.all_runs.iter().find(|r| &r.id == id).cloned() else { continue };
            let res = if again {
                port.start(&r.flow_id, false).map(|_| ())
            } else if r.status.is_terminal() {
                continue;
            } else {
                port.cancel(&r.id)
            };
            match res {
                Ok(()) => done += 1,
                Err(e) => {
                    failed = e.sentence().to_string();
                    break;
                }
            }
        }
        if !failed.is_empty() {
            self.fail(&failed);
        } else {
            self.error.clear();
            self.notice = if again { format!("Started {done} run{} again.", if done == 1 { "" } else { "s" }) } else { format!("Stopped {done} run{}.", if done == 1 { "" } else { "s" }) };
        }
        self.table = Table::new(TABLE_BASE, Select::Multi, self.table.columns().to_vec());
        if let Err(e) = self.read(port) {
            self.fail(e.sentence());
        }
    }

    /// F-SDK-3022: the person has kept the secret (or leaves): overwrite it.
    fn forget_once(&mut self) {
        if let Some(mut m) = self.once.take() {
            m.wipe();
        }
    }

    /// F-SDK-3023: apply one update or all the compatible ones and say what the port said.
    fn apply(&mut self, step: Option<&str>, port: &mut dyn FlowsPort) {
        let Kind::Updates(flow, _) = self.kind.clone() else { return };
        match port.apply_node_update(&flow, step) {
            Ok(said) => {
                self.error.clear();
                self.notice = said;
                if let Err(e) = self.read(port) {
                    self.fail(e.sentence());
                }
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    /// F-SDK-3022: change the setting under the cursor by one step. `up` is None for the main button of a switch (it goes to the other state).
    fn change(&mut self, up: Option<bool>, port: &mut dyn FlowsPort) {
        let Some(id) = self.chosen() else {
            self.fail("Choose a row first.");
            return;
        };
        let Some(row) = self.settings.iter().find(|r| r.id == id) else { return };
        let up = match (up, row.kind) {
            (Some(u), _) => u,
            (None, SettingKind::Toggle) => row.value != "on",
            (None, SettingKind::Step) => true,
        };
        match port.change_setting(&id, up) {
            Ok(()) => {
                self.error.clear();
                self.notice.clear();
                if let Err(e) = self.read(port) {
                    self.fail(e.sentence());
                }
                // the cursor stays on the row that changed
                self.list.select(&id);
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    fn set_hook(&mut self, id: &str, on: bool, port: &mut dyn FlowsPort) {
        match port.set_hook(id, on) {
            Ok(()) => {
                self.error.clear();
                self.notice = format!("The webhook is {}.", if on { "on" } else { "off" });
                if let Err(e) = self.read(port) {
                    self.fail(e.sentence());
                }
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    /// The page's main button or key.
    fn act(&mut self, port: &mut dyn FlowsPort) {
        let Some(id) = self.chosen() else {
            self.fail("Choose a row first.");
            return;
        };
        match self.kind.clone() {
            Kind::History(..) => {
                let Some(v) = self.versions.iter().find(|v| format!("v{}", v.version) == id) else { return };
                if v.current {
                    self.fail("That version is the one running now.");
                } else {
                    let n = v.version;
                    self.ask(Ask::Rollback(n));
                }
            }
            Kind::Templates => self.ask(Ask::Make(id)),
            Kind::Hooks => {
                let Some(h) = self.hooks.iter().find(|h| h.id == id) else { return };
                if h.enabled {
                    self.set_hook(&id, false, port);
                } else {
                    self.ask(Ask::HookOn(id));
                }
            }
            Kind::Export(_) | Kind::HookLines(_) | Kind::Pictures(..) | Kind::Report(_) | Kind::Next | Kind::RunTable => {}
            Kind::Settings => self.change(None, port),
            Kind::Updates(..) => {
                let Some(u) = self.updates.iter().find(|u| u.step == id) else { return };
                if u.compatible {
                    self.ask_more(Ask::ApplyOne(id));
                } else {
                    self.fail("That update needs your look: open the step in the editor first.");
                }
            }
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
        let Some((d, what)) = self.dialog.take() else { return Out::Stay };
        // a host with no running clock (0) has no exit to show: the card is dropped at once
        if self.now_ms > 0 {
            d.dismiss(self.now_ms);
            self.fading = Some(d);
        }
        if sure {
            self.confirmed(what, port)
        } else {
            Out::Stay
        }
    }

    pub(crate) fn event(&mut self, ev: &UiEvent, cx: &iyakki_ui_sdk::cx::UiCx, port: &mut dyn FlowsPort) -> Out {
        self.now_ms = cx.now_ms;
        self.route.track(ev, cx.hover.at);
        if self.dialog.is_some() {
            return self.dialog_event(ev, port);
        }
        // F-SDK-3022: while a webhook's secret is on screen the page does one thing, and leaving or answering overwrites the secret
        if self.once.is_some() {
            match ev {
                UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => {
                    self.forget_once();
                    return Out::Leave;
                }
                UiEvent::Key(UiKey::Enter) | UiEvent::Action(A_KEPT) => {
                    self.forget_once();
                    self.notice.clear();
                }
                _ => {}
            }
            return Out::Stay;
        }
        if self.kind == Kind::RunTable {
            return self.table_event(ev, port);
        }
        match ev {
            UiEvent::Key(UiKey::Left) if self.kind == Kind::Settings => self.change(Some(false), port),
            UiEvent::Key(UiKey::Right) if self.kind == Kind::Settings => self.change(Some(true), port),
            UiEvent::Action(A_NEW_HOOK) => match self.hook_flow.clone() {
                Some((id, name)) => self.ask(Ask::NewHook(id, name)),
                None => self.fail("Choose a flow on the first page, then open Webhooks."),
            },
            UiEvent::Action(A_SECRET) => match self.chosen() {
                Some(id) => self.ask(Ask::NewSecret(id)),
                None => self.fail("Choose a webhook first."),
            },
            UiEvent::Action(A_DETAILS) => match self.chosen() {
                Some(id) => match Manage::open(port, Kind::HookLines(id)) {
                    Ok(m) => *self = m,
                    Err(e) => self.fail(&e),
                },
                None => self.fail("Choose a webhook first."),
            },
            UiEvent::Action(A_ALL) => self.ask(Ask::ApplyAll),
            UiEvent::Key(k) => match k {
                UiKey::Esc => return Out::Leave,
                UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End => {
                    self.list.key(*k);
                }
                UiKey::Enter | UiKey::Char('b') | UiKey::Char('m') | UiKey::Char('t') => self.act(port),
                _ => {}
            },
            UiEvent::Action(a) if *a == A_BACK => return Out::Leave,
            UiEvent::Action(a) if *a == A_DO || *a == A_OFF => self.act(port),
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
                self.list.take_activated();
            }
            UiEvent::Wheel(n) => self.list.wheel(*n),
            _ => {}
        }
        Out::Stay
    }

    fn title(&self) -> String {
        match &self.kind {
            Kind::History(_, n) => format!("History · {n}"),
            Kind::Templates => "Templates".into(),
            Kind::Hooks => "Webhooks".into(),
            Kind::Export(n) => format!("Exported · {n}"),
            Kind::Settings => "FLOWS settings".into(),
            Kind::Updates(_, n) => format!("Step updates · {n}"),
            Kind::HookLines(_) => "Webhook".into(),
            Kind::Pictures(..) => "Pictures of the step".into(),
            Kind::Report(r) => format!("QA report · {r}"),
            Kind::Next => "Next runs".into(),
            Kind::RunTable => "All runs".into(),
        }
    }

    fn buttons(&self) -> Vec<Btn> {
        let mut v = vec![btn("Back", A_BACK, 0)];
        let on = self.chosen().is_some();
        match &self.kind {
            Kind::History(..) if on => v.push(Btn { primary: true, ..btn("Go back to this version", A_DO, 1) }),
            Kind::Templates if on => v.push(Btn { primary: true, ..btn("Make a flow", A_DO, 1) }),
            Kind::Hooks if self.once.is_some() => {
                v.clear();
                v.push(btn("Back", A_BACK, 0));
                v.push(Btn { primary: true, ..btn("I have kept it", A_KEPT, 1) });
            }
            Kind::Hooks if on => {
                if self.hook_flow.is_some() {
                    v.push(btn("New webhook", A_NEW_HOOK, 2));
                }
                v.push(btn("New secret", A_SECRET, 4));
                v.push(btn("Details", A_DETAILS, 5));
                let enabled = self.chosen().and_then(|id| self.hooks.iter().find(|h| h.id == id).map(|h| h.enabled)).unwrap_or(false);
                v.push(Btn { primary: !enabled, ..btn(if enabled { "Turn off" } else { "Turn on" }, A_OFF, 1) });
            }
            Kind::Hooks if self.hook_flow.is_some() => v.push(btn("New webhook", A_NEW_HOOK, 2)),
            Kind::Settings if on => {
                let row = self.chosen().and_then(|id| self.settings.iter().find(|r| r.id == id));
                match row.map(|r| (r.kind, r.value == "on")) {
                    Some((SettingKind::Toggle, is_on)) => v.push(Btn { primary: true, ..btn(if is_on { "Switch off" } else { "Switch on" }, A_DO, 1) }),
                    Some((SettingKind::Step, _)) => {
                        v.push(Btn { primary: true, ..btn("Raise", A_DO, 1) });
                        v.push(btn("Lower", A_OFF, 2));
                    }
                    None => {}
                }
            }
            Kind::RunTable => {
                if !self.table.selection().is_empty() {
                    v.push(Btn { primary: true, ..btn("Run again", A_DO, 1) });
                    v.push(btn("Stop runs", A_OFF, 2));
                }
            }
            Kind::Updates(..) => {
                if on {
                    v.push(Btn { primary: true, ..btn("Apply to this step", A_DO, 1) });
                }
                if self.updates.iter().any(|u| u.compatible) {
                    v.push(btn("Apply to all", A_ALL, 2));
                }
            }
            _ => {}
        }
        v
    }

    pub(crate) fn view(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, h: f32) {
        self.view_page(c, th, m, w, h);
        if let Some(d) = &self.fading {
            d.run(self.now_ms);
            if d.is_closed(m) {
                self.fading = None;
            } else {
                d.draw_closing(c, th, m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }

    fn view_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, h: f32) {
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let cap = m.size(TypeRole::Caption);
        let body = m.size(TypeRole::Body);
        let tsize = m.size(TypeRole::Large);
        let mut y = gap;
        let t = fit(c, tsize, &self.title(), TextStyle::Bold, width);
        c.text(x, y, tsize, th.text, &t, TextStyle::Bold);
        y += tsize * ROW_EM + gap;
        let room = (h * BUTTON_SHARE).max(m.min_target());
        y = bar(c, th, m, x, y, width, room, &self.buttons(), true) + gap;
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
        let empty = match &self.kind {
            Kind::History(..) => self.versions.is_empty().then_some("This flow has no published version yet."),
            Kind::Templates => self.templates.is_empty().then_some("There are no templates."),
            Kind::Hooks => self.hooks.is_empty().then_some("No flow has a webhook."),
            Kind::Export(_) => self.lines.is_empty().then_some("The flow has no text."),
            Kind::Settings => self.settings.is_empty().then_some("There are no settings here."),
            Kind::Updates(..) => self.updates.is_empty().then_some("Every step is up to date."),
            Kind::HookLines(_) | Kind::Report(_) => self.lines.is_empty().then_some("There is nothing to show."),
            Kind::Pictures(..) => self.pictures.is_empty().then_some("This step made no pictures."),
            Kind::Next => self.next.is_empty().then_some("No schedule will start a run."),
            Kind::RunTable => None,
        };
        // F-SDK-3022: a webhook's secret, drawn while `once` holds it: shown once, then overwritten (see `forget_once`)
        if let Some(made) = self.once.as_ref() {
            let t = fit(c, body, "Keep this now: it is shown once and never again.", TextStyle::Bold, width);
            c.text(x, y, body, th.text, &t, TextStyle::Bold);
            y += body * ROW_EM;
            for text in [made.address(), made.signing()].into_iter().filter(|t| !t.is_empty()) {
                for r in block(c, body, text, width, ERROR_ROWS) {
                    c.text(x, y, body, th.ok, &r, TextStyle::Regular);
                    y += body * ROW_EM;
                }
            }
            if let Some((d, _)) = &self.dialog {
                d.run(self.now_ms);
                d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
            }
            return;
        }
        // F-SDK-7601: the search line, the counts and the table
        if self.kind == Kind::RunTable {
            let chosen = self.table.selection().len();
            let shown = self.table.rows().len();
            let line = format!("{}{} of {}{}", if self.searching || !self.search.is_empty() { format!("Search: {} · ", self.search) } else { "/ searches · ".to_string() }, shown, self.all_runs.len(), if chosen > 0 { format!(" · {chosen} chosen") } else { String::new() });
            let shown = fit(c, cap, &line, TextStyle::Regular, width);
            c.text(x, y, cap, th.muted, &shown, TextStyle::Regular);
            y += cap * ROW_EM + m.gap(Space::Xs);
            let area = Rect::new(x, y, width, (h - y - g).max(0.0));
            self.route.region(0, area);
            self.table.draw(c, th, m, area);
            if let Some((d, _)) = &self.dialog {
                d.run(self.now_ms);
                d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
            }
            return;
        }
        if let Kind::Pictures(..) = self.kind {
            // F-SDK-3025: each picture under its label, as many as fit; they keep their shape and take at most a third of the page's height
            let mut at = y;
            for p in &self.pictures {
                let cap_h = cap * ROW_EM;
                let side_h = (h * PICTURE_SHARE).min((h - at - cap_h - g).max(0.0));
                if side_h < m.min_target() {
                    break;
                }
                let t = fit(c, cap, &p.label, TextStyle::Bold, width);
                c.text(x, at, cap, th.text, &t, TextStyle::Bold);
                let ratio = p.image.width as f32 / p.image.height.max(1) as f32;
                let (iw, ih) = if side_h * ratio <= width { (side_h * ratio, side_h) } else { (width, width / ratio.max(f32::EPSILON)) };
                c.image(Rect::new(x, at + cap_h, iw, ih), &p.image);
                at += cap_h + ih + gap;
            }
            if self.pictures.is_empty() {
                if let Some(t) = empty {
                    c.text(x, y, body, th.muted, t, TextStyle::Regular);
                }
            }
            if let Some((d, _)) = &self.dialog {
                d.run(self.now_ms);
                d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
            }
            return;
        }
        if let Some(t) = empty {
            c.text(x, y, body, th.muted, t, TextStyle::Regular);
        } else if avail >= min_list {
            let a = Rect::new(x, y, width, avail);
            self.route.region(0, a);
            self.list.pick.filter_ring = false;
            self.list.draw(c, th, m, a);
        }
        if let Some((d, _)) = &self.dialog {
            d.run(self.now_ms);
            d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
