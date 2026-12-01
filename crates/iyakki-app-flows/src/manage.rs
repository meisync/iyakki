//! The pages around a flow that are not the editor (slice 3, F-SDK-1161): the history of its versions with Roll back, the templates to start from, the
//! webhooks with their switch, and the exported text of a flow. Making a flow, importing one and deleting one are forms and questions of the home screen
//! (see `lib.rs`); this file holds the four pages. Every change asks first in the Material dialog and goes through the [`FlowsPort`]; the port writes the
//! audit line. A page reads again after each change and says a refusal in words.

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::flows::{FlowsPort, HookRow, TemplateRow, VersionRow, MAX_EXPORT};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use crate::{bar, block, btn, cut, Btn, BUTTON_SHARE, ERROR_CHARS, ERROR_ROWS, ROW_EM};

const A_BACK: u32 = 61;
const A_DO: u32 = 62;
const A_OFF: u32 = 63;
const LIST_BASE: u32 = 2600;
const DLG_BASE: u32 = 360;
/// The lines of an exported text the page shows (the rest is said, never cut silently).
const MAX_LINES: usize = 2000;
/// The longest line of an exported text shown on one row.
const LINE_CHARS: usize = 200;
/// The list needs room for this many smallest targets.
const LIST_TARGETS: f32 = 3.0;

/// Which page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The versions of one flow (its id and name).
    History(String, String),
    Templates,
    Hooks,
    /// The exported text of one flow (its name).
    Export(String),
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
}

pub(crate) struct Manage {
    kind: Kind,
    versions: Vec<VersionRow>,
    templates: Vec<TemplateRow>,
    hooks: Vec<HookRow>,
    lines: Vec<String>,
    list: ListView,
    dialog: Option<(Dialog, Ask)>,
    error: String,
    notice: String,
    route: ScrollRoute,
}

impl Manage {
    /// Open a page; the port's refusal as a sentence.
    pub(crate) fn open(port: &mut dyn FlowsPort, kind: Kind) -> Result<Manage, String> {
        let mut list = ListView::new(LIST_BASE, Select::Single);
        list.pick.searchable = false;
        let mut m = Manage { kind, versions: Vec::new(), templates: Vec::new(), hooks: Vec::new(), lines: Vec::new(), list, dialog: None, error: String::new(), notice: String::new(), route: ScrollRoute::new() };
        m.read(port).map_err(|e| e.sentence().to_string())?;
        Ok(m)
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
            Kind::Export(_) => {}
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
        if sure {
            self.confirmed(what, port)
        } else {
            Out::Stay
        }
    }

    pub(crate) fn event(&mut self, ev: &UiEvent, cx: &iyakki_ui_sdk::cx::UiCx, port: &mut dyn FlowsPort) -> Out {
        self.route.track(ev, cx.hover.at);
        if self.dialog.is_some() {
            return self.dialog_event(ev, port);
        }
        match ev {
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
        }
    }

    fn buttons(&self) -> Vec<Btn> {
        let mut v = vec![btn("Back", A_BACK, 0)];
        let on = self.chosen().is_some();
        match &self.kind {
            Kind::History(..) if on => v.push(Btn { primary: true, ..btn("Go back to this version", A_DO, 1) }),
            Kind::Templates if on => v.push(Btn { primary: true, ..btn("Make a flow", A_DO, 1) }),
            Kind::Hooks if on => {
                let enabled = self.chosen().and_then(|id| self.hooks.iter().find(|h| h.id == id).map(|h| h.enabled)).unwrap_or(false);
                v.push(Btn { primary: !enabled, ..btn(if enabled { "Turn off" } else { "Turn on" }, A_OFF, 1) });
            }
            _ => {}
        }
        v
    }

    pub(crate) fn view(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, h: f32) {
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
        };
        if let Some(t) = empty {
            c.text(x, y, body, th.muted, t, TextStyle::Regular);
        } else if avail >= min_list {
            let a = Rect::new(x, y, width, avail);
            self.route.region(0, a);
            self.list.pick.filter_ring = false;
            self.list.draw(c, th, m, a);
        }
        if let Some((d, _)) = &self.dialog {
            d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
