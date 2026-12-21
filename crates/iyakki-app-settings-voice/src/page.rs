//! The frame every panel of the area shares. A panel is a [`Body`] (its state, its port, what it draws and what it does with a tap) inside one [`Pg`], which
//! is the `SettingsPanel`: it gives the body a scrolling page whose buttons are registered while it is drawn (one action number each), the one modal over
//! it (a form with masked fields, a yes/no question, or a chooser), the heartbeat for polled jobs and the Esc key. Nothing here reads the machine.
//!
//! The SDK has no select widget, so a choice among many (a model, a voice, a strategy) is a [`ListView`] with a search field inside a modal chooser
//! ([`Modals::pick`]): Up and Down move, Enter or a tap chooses, Esc or Cancel turns it down.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::{ButtonRow, FooterButton, FooterRole, Panel};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};

const A_SCROLL: u32 = 100;
/// The base of the forms and questions the bodies open.
pub const A_MODAL: u32 = 2000;
const A_CANCEL: u32 = 2190;
const A_LIST: u32 = 2200;
const A_DYN: u32 = 3000;
/// The base of the action numbers of the model chooser (it owns `base ..= base + ACTIONS`).
const A_MODEL: u32 = 5000;

/// The buttons of the frame being drawn: each gets the next action number.
pub struct Acts<A: Copy>(Vec<A>);

impl<A: Copy> Acts<A> {
    pub fn reg(&mut self, a: A) -> u32 {
        self.0.push(a);
        A_DYN + (self.0.len() as u32 - 1)
    }
}

/// A scrolling page and the buttons registered on it.
pub struct Shell<A: Copy> {
    scroll: Option<ScrollArea>,
    acts: Acts<A>,
}

impl<A: Copy> Default for Shell<A> {
    fn default() -> Self {
        Shell { scroll: Some(ScrollArea::new(A_SCROLL)), acts: Acts(Vec::new()) }
    }
}

impl<A: Copy> Shell<A> {
    /// An event for the page (not for the modal): scrolling is taken here, a tap on a registered button comes back.
    pub fn event(&mut self, ev: &UiEvent) -> Option<A> {
        let s = self.scroll.as_mut()?;
        match ev {
            UiEvent::Key(k) => {
                s.key(*k);
            }
            UiEvent::Action(a) => {
                if s.owns(*a) {
                    s.action(*a);
                } else if *a >= A_DYN {
                    return self.acts.0.get((*a - A_DYN) as usize).copied();
                }
            }
            other => {
                s.event(other);
            }
        }
        None
    }

    /// Draw the page; the closure draws the content (`ink`, the width, the buttons) and returns its height.
    pub fn draw(&mut self, canvas: &mut dyn Canvas, cx: &UiCx, f: &mut dyn FnMut(&mut dyn Canvas, Ink, f32, &mut Acts<A>) -> f32) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.acts.0.clear();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.scroll.take().unwrap_or_else(|| ScrollArea::new(A_SCROLL));
        let acts = &mut self.acts;
        sc.draw(canvas, &th, &m, area, &mut |c, v| f(c, ink, v.w, acts));
        self.scroll = Some(sc);
    }
}

/// What the modal answered.
pub enum Out<K> {
    None,
    /// A form was saved: read its values, then call `clear_secrets` on it (or hand it back with [`Modals::reopen`] and an error).
    Submit(K, ModalForm),
    /// The yes button of a question.
    Yes(K),
    /// A form, a question or a chooser was turned down.
    No(K),
    /// A row of a chooser (its id).
    Picked(K, String),
}

struct Chooser {
    title: String,
    list: ListView,
}

enum Modal {
    /// The SDK's model chooser (the widget Chat and Settings -> Agents use), for a choice among models; its pick comes back as [`Out::Picked`].
    Model(Box<iyakki_ui_sdk::modelpicker::ModelPicker>),
    Form(ModalForm),
    Ask(Dialog),
    Pick(Chooser),
}

/// The one modal over the page.
pub struct Modals<K: Copy> {
    cur: Option<(K, Modal)>,
}

impl<K: Copy> Default for Modals<K> {
    fn default() -> Self {
        Modals { cur: None }
    }
}

impl<K: Copy> Modals<K> {
    pub fn is_open(&self) -> bool {
        self.cur.is_some()
    }
    /// The chooser is the open modal.
    pub fn is_pick(&self) -> bool {
        matches!(self.cur, Some((_, Modal::Pick(_))))
    }
    /// The ids of the rows the open chooser shows now.
    pub fn pick_rows(&self) -> Vec<String> {
        match &self.cur {
            Some((_, Modal::Pick(c))) => c.list.items().iter().map(|i| i.id.clone()).collect(),
            _ => Vec::new(),
        }
    }
    /// The SDK's model chooser is the open modal.
    pub fn is_model_pick(&self) -> bool {
        matches!(self.cur, Some((_, Modal::Model(_))))
    }
    /// Open the SDK's model chooser over `choices` with the group `group` open; a pick comes back as [`Out::Picked`] with the choice id, closing it without a
    /// pick as [`Out::No`]. The first row of the core's default is left out: only the rows given are offered.
    pub fn model_pick(&mut self, k: K, title: &str, choices: &[iyakki_ui_sdk::assistant::Choice], group: &str) -> bool {
        use iyakki_ui_sdk::modelpicker::ModelPicker;
        use iyakki_ui_sdk::modelpickercfg::ModelPickerConfig;
        let mut p = ModelPicker::new(A_MODEL);
        p.set_caller("settings-voice", "this_session");
        p.configure(ModelPickerConfig { title: title.into(), default_row: false, keyless: false, ..ModelPickerConfig::default() });
        if !p.open_at_group(choices, 0, title, false, group) {
            return false;
        }
        self.cur = Some((k, Modal::Model(Box::new(p))));
        true
    }
    pub fn open_form(&mut self, k: K, f: ModalForm) {
        self.cur = Some((k, Modal::Form(f)));
    }
    pub fn ask(&mut self, k: K, title: &str, message: &str, yes: &str, danger: bool) {
        self.cur = Some((k, Modal::Ask(Dialog::ask(A_MODAL, title, message, yes, danger))));
    }
    /// A chooser: `(id, label, detail)` rows.
    pub fn pick(&mut self, k: K, title: &str, rows: &[(String, String, String)]) {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.set_items(rows.iter().map(|(id, l, d)| Item::new(id, l).with_detail(d)).collect());
        self.cur = Some((k, Modal::Pick(Chooser { title: title.to_string(), list })));
    }
    /// Replace the rows of the open chooser (a download moved on); the cursor stays where it was.
    pub fn refresh_pick(&mut self, rows: &[(String, String, String)]) {
        if let Some((_, Modal::Pick(c))) = &mut self.cur {
            c.list.set_items(rows.iter().map(|(id, l, d)| Item::new(id, l).with_detail(d)).collect());
        }
    }
    /// Show a form again (a refused answer: the form carries the reason).
    pub fn reopen(&mut self, k: K, mut f: ModalForm, error: &str) {
        f.set_error(Some(error));
        self.cur = Some((k, Modal::Form(f)));
    }
    /// Give the event to the open modal: what it answered, if it did.
    pub fn feed(&mut self, ev: &UiEvent) -> Out<K> {
        let Some((k, m)) = self.cur.take() else { return Out::None };
        match m {
            Modal::Model(mut p) => {
                // the chooser has the keys, the typing, the wheel and its own taps while it is open
                match ev {
                    UiEvent::Key(key) => {
                        p.key(*key);
                    }
                    UiEvent::KeyMod(key, mods) => {
                        p.key_mod(*key, *mods);
                    }
                    UiEvent::Text(t) => p.text(t),
                    UiEvent::Wheel(n) => p.wheel(*n),
                    UiEvent::Action(a) => {
                        p.action(*a);
                    }
                    _ => {}
                }
                use iyakki_ui_sdk::modelpicker::Pick;
                match p.take_pick() {
                    Some(Pick::Model(id) | Pick::Choice(id) | Pick::Custom(id)) => Out::Picked(k, id),
                    Some(_) => Out::No(k),
                    None if !p.is_open() => Out::No(k),
                    None => {
                        self.cur = Some((k, Modal::Model(p)));
                        Out::None
                    }
                }
            }
            Modal::Form(mut f) => {
                let r = match ev {
                    UiEvent::Key(key) => f.key(*key),
                    UiEvent::Text(t) => f.text_in(t),
                    UiEvent::Wheel(n) => {
                        f.wheel(*n);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    UiEvent::Action(x) if f.owns(*x) => f.action(*x),
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => Out::Submit(k, f),
                    FormEvent::Cancel => {
                        f.clear_secrets();
                        Out::No(k)
                    }
                    _ => {
                        self.cur = Some((k, Modal::Form(f)));
                        Out::None
                    }
                }
            }
            Modal::Ask(mut d) => {
                let r = match ev {
                    UiEvent::Key(key) => d.key(*key),
                    UiEvent::Action(x) if d.owns(*x) => d.action(*x),
                    // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                    UiEvent::Wheel(n) => {
                        d.wheel(*n);
                        DialogEvent::None
                    }
                    UiEvent::Gesture(g) => {
                        d.gesture(g);
                        DialogEvent::None
                    }
                    UiEvent::Pointer(p) => {
                        d.pointer(p);
                        DialogEvent::None
                    }
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(ans) if ans == "confirm" => Out::Yes(k),
                    DialogEvent::Answer(_) | DialogEvent::Cancel => Out::No(k),
                    DialogEvent::None | DialogEvent::Button(_) => {
                        self.cur = Some((k, Modal::Ask(d)));
                        Out::None
                    }
                }
            }
            Modal::Pick(mut c) => {
                match ev {
                    UiEvent::Key(UiKey::Esc) => return Out::No(k),
                    UiEvent::Key(key) => {
                        c.list.key(*key);
                    }
                    UiEvent::Text(t) => c.list.text(t),
                    UiEvent::Wheel(n) => c.list.wheel(*n),
                    UiEvent::Gesture(g) => {
                        c.list.gesture(g);
                    }
                    UiEvent::Action(A_CANCEL) => return Out::No(k),
                    UiEvent::Action(x) if c.list.owns(*x) => {
                        c.list.action(*x);
                    }
                    _ => {}
                }
                match c.list.take_activated() {
                    Some(id) => Out::Picked(k, id),
                    None => {
                        self.cur = Some((k, Modal::Pick(c)));
                        Out::None
                    }
                }
            }
        }
    }
    pub fn draw(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let area = Rect::new(0.0, 0.0, w, h);
        match &mut self.cur {
            Some((_, Modal::Model(p))) => {
                let g = m.gutter();
                p.draw(canvas, &th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0)));
            }
            Some((_, Modal::Form(f))) => f.draw(canvas, &th, &m, area),
            Some((_, Modal::Ask(d))) => d.draw(canvas, &th, &m, area),
            Some((_, Modal::Pick(c))) => {
                // the scrim is the skin's, the panel the one of a dialog, Cancel a button of the footer row: the chooser looks like every other dialog
                iyakki_ui_sdk::modal::scrim_alpha(canvas, &th, area, A_CANCEL + 1, m.skin.dialog.scrim_alpha);
                let (md, lg) = (m.gap(Space::Md), m.gap(Space::Lg));
                let pw = m.em(30.0).min(w - 2.0 * md).max(0.0);
                let ph = (h - 2.0 * md).max(0.0);
                let panel = Rect::new((w - pw) / 2.0, (h - ph) / 2.0, pw, ph);
                Panel { outer: panel, inner: panel }.paint(canvas, &th, &m);
                let ink = Ink { th: &th, m: &m };
                let inner = Rect::new(panel.x + lg, panel.y + lg, (pw - 2.0 * lg).max(0.0), (ph - 2.0 * lg).max(0.0));
                let y = ink.para(canvas, inner.x, inner.y, inner.w, &c.title, TypeRole::Title, Tone::Text, TextStyle::Bold);
                let footer = [FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc")];
                let row = ButtonRow::layout(canvas, &m, inner.w, &footer);
                let list_area = Rect::new(inner.x, y, inner.w, (inner.bottom() - row.h - m.gap(Space::Sm) - y).max(0.0));
                c.list.draw(canvas, &th, &m, list_area);
                row.draw(canvas, &th, &m, inner.x, inner.bottom() - row.h, &footer, A_CANCEL, None, false);
            }
            None => {}
        }
    }
}

/// What every panel of the area says on its page: the last answer (good or bad).
pub type Status = Option<(bool, String)>;

/// A page of the area: its state, its port and what it draws and does. The frame ([`Pg`]) does the rest.
pub trait Body {
    /// One registered button of the page.
    type Act: Copy;
    /// What a modal of this page is for.
    type Kind: Copy;
    /// The answer line the page shows (the frame writes into it).
    fn status_mut(&mut self) -> &mut Status;
    /// The heartbeat: read the jobs the port runs.
    fn tick(&mut self, _m: &mut Modals<Self::Kind>) {}
    /// A key typed on the page itself (a letter): the button it stands for.
    fn key(&mut self, _c: char) -> Option<Self::Act> {
        None
    }
    /// A button was used.
    fn act(&mut self, a: Self::Act, m: &mut Modals<Self::Kind>);
    /// A form was saved: the sentence to say, or the reason it is refused (the form stays open with it). An empty sentence says nothing.
    fn submit(&mut self, _k: Self::Kind, _f: &ModalForm, _m: &mut Modals<Self::Kind>) -> Result<String, String> {
        Ok(String::new())
    }
    /// The yes of a question.
    fn yes(&mut self, _k: Self::Kind, _m: &mut Modals<Self::Kind>) {}
    /// A form, a question or a chooser was turned down.
    fn no(&mut self, _k: Self::Kind, _m: &mut Modals<Self::Kind>) {}
    /// A row of a chooser.
    fn picked(&mut self, _k: Self::Kind, _id: &str, _m: &mut Modals<Self::Kind>) {}
    /// Draw the content; returns its height.
    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Self::Act>) -> f32;
    /// The line the Overview shows.
    fn summary(&self) -> Option<String> {
        None
    }
    /// F-SDK-2900: whether this page runs its own tools through [`Body::run_tool`] (the default: it does not).
    fn runs_tools(&self) -> bool {
        false
    }
    /// F-SDK-2900: run one of the page's tools; `None` is "this page has no such tool". A page keeps the rights, the words and the audit lines of its buttons.
    fn run_tool(&mut self, _tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        None
    }
    /// A deep link item arrived.
    fn open_item(&mut self, _item: &str, _m: &mut Modals<Self::Kind>) {}
    /// The page wants the host to show another page.
    fn take_open(&mut self) -> Option<Open> {
        None
    }
    /// Say something on the page.
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        *self.status_mut() = Some((ok, t.into()));
    }
}

/// What a panel is called and who sees it.
pub struct Meta {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub title: &'static str,
    pub keywords: &'static str,
    pub gate: Gate,
    pub port: &'static str,
    pub deep_links: &'static [&'static str],
    pub tools: fn() -> Vec<ToolSpec>,
}

/// A panel: the frame around a body.
pub struct Pg<B: Body> {
    meta: Meta,
    area: &'static str,
    group: &'static str,
    shell: Shell<B::Act>,
    modals: Modals<B::Kind>,
    pub b: B,
}

impl<B: Body> Pg<B> {
    pub fn new(meta: Meta, area: &'static str, group: &'static str, b: B) -> Pg<B> {
        Pg { meta, area, group, shell: Shell::default(), modals: Modals::default(), b }
    }
    /// The last answer the page gave.
    pub fn status(&mut self) -> Option<(bool, String)> {
        self.b.status_mut().clone()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
    pub fn modals(&self) -> &Modals<B::Kind> {
        &self.modals
    }
}

impl<B: Body> SettingsPanel for Pg<B> {
    fn id(&self) -> &'static str {
        self.meta.id
    }
    fn aliases(&self) -> &'static [&'static str] {
        self.meta.aliases
    }
    fn title(&self) -> String {
        self.meta.title.to_string()
    }
    fn area(&self) -> &'static str {
        self.area
    }
    fn group(&self) -> &'static str {
        self.group
    }
    fn keywords(&self) -> &'static str {
        self.meta.keywords
    }
    fn gate(&self) -> Gate {
        self.meta.gate
    }
    fn port(&self) -> &'static str {
        self.meta.port
    }
    fn summary(&self) -> Option<String> {
        self.b.summary()
    }
    fn deep_links(&self) -> &'static [&'static str] {
        self.meta.deep_links
    }
    fn open_item(&mut self, item: &str) {
        self.b.open_item(item, &mut self.modals);
    }
    fn take_open(&mut self) -> Option<Open> {
        self.b.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        (self.meta.tools)()
    }
    fn runs_tools(&self) -> bool {
        self.b.runs_tools()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        self.b.run_tool(tool, args_json).unwrap_or_else(|| Err(format!("this page has no tool {tool}")))
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.b.tick(&mut self.modals);
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.b.submit(k, &f, &mut self.modals) {
                    Ok(m) => {
                        f.clear_secrets();
                        if !m.is_empty() {
                            self.b.say(true, m);
                        }
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(k) => self.b.yes(k, &mut self.modals),
                Out::Picked(k, id) => self.b.picked(k, &id, &mut self.modals),
                Out::No(k) => self.b.no(k, &mut self.modals),
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(c)) => {
                if let Some(a) = self.b.key(*c) {
                    self.b.act(a, &mut self.modals);
                }
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.b.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let b = &mut self.b;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| b.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}

/// The refusal for a change only an administrator makes: audited (`settings.denied`), said on the page; false when the person may not.
pub fn admin_only(port: &dyn crate::ports::AreaPort, status: &mut Status, page: &str) -> bool {
    if port.is_admin() {
        return true;
    }
    port.audit("settings.denied", page);
    *status = Some((false, "Only an administrator changes this.".to_string()));
    false
}

/// The wrapped lines under a heading: a muted paragraph.
pub fn note(c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, t: &str) -> f32 {
    ink.para(c, 0.0, y, w, t, TypeRole::Small, Tone::Muted, TextStyle::Regular)
}

/// A line of the page: `label  value`, the value in the tone given.
pub fn line(c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, label: &str, value: &str, tone: Tone) -> f32 {
    ink.para(c, 0.0, y, w, &format!("{label}: {value}"), TypeRole::Body, tone, TextStyle::Regular)
}

/// The job line: what is running now, in words (nothing when idle).
pub fn working(c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, busy: Option<String>) -> f32 {
    match busy {
        Some(words) => ink.para(c, 0.0, y, w, &format!("Working: {words}\u{2026}"), TypeRole::Body, Tone::Warn, TextStyle::Bold),
        None => y,
    }
}
