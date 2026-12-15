//! `Dialog`: the one modal dialog of the SDK, in the Material design language (F-SDK-361, F-SDK-811; the look is the language, every line of it is
//! written here, nothing is taken from Material's code). A scrim over the page that swallows every tap, a rounded raised surface (radius, shadow and
//! glass from the skin's tokens, colours from the theme), a headline (an icon above it for an alert), supporting text that scrolls when it is long
//! (with a rule above and below it while it does), and an actions row at the right: cancel on the left of the confirm, text, tonal and filled
//! buttons, a destructive confirm in the error colour. [`crate::modalform::ModalForm`] is the same panel with fields.
//!
//! ```text
//! let mut d = Dialog::ask(700, "Delete backup?", "This cannot be undone.", "Delete", true);       // confirm; Answer("confirm") or Answer("cancel")
//! let mut a = Dialog::alert(710, "warning", "Disk full", "Free some space first.");                 // icon on top, one OK
//! let mut c = Dialog::choose(720, "Sound card", &["Built-in", "USB", "HDMI"]);                      // simple list: Answer("choice:1")
//! let mut f = Dialog::with_footer(730, "Rename", Footer::SaveCancel).form(form);                  // form dialog
//! let mut s = Dialog::with_footer(740, "Edit", Footer::SaveCancel).full_screen();                  // fills a pane narrower than the skin's token
//! event(Action): if d.owns(a) { match d.action(a) { DialogEvent::Answer(id) => .., DialogEvent::Cancel | DialogEvent::None => {} .. } }
//! event(Key):    match d.key(k) { .. }            // a dialog swallows every key: Esc cancels, Enter confirms, Tab cycles inside it
//! event(Tick):   d.tick(now_ms)                   // the clock of the entry and exit transition (a dialog never ticked is shown whole)
//! view:          d.draw(c, th, &metrics, area)    // the whole pane: the scrim is the size of `area`
//! ```
//!
//! **Keys**: Esc cancels (the cancel button's answer); Enter presses the focused button, which starts on the main one (on the safe one when the main
//! one destroys something); Tab, Right and Down move to the next button and Shift+Tab, Left and Up to the one before, and they wrap, so the focus
//! never leaves the dialog (every other key is swallowed). A choice dialog adds the list to the ring: Up and Down move in it, Enter chooses.
//! **Scrim**: a tap on it cancels, unless the dialog is [`Dialog::modal_strict`] (a form with typed text, a question that needs an answer); the
//! old constructors (`new`, `notice`, `confirm`) are strict.
//!
//! **Motion**: [`Dialog::tick`] gives the dialog the host's clock; the first tick starts the entry (the surface grows from the skin's `scale_from`
//! while it fades in), [`Dialog::dismiss`] starts the exit and [`Dialog::is_closed`] says when to drop it. Reduced motion and the High contrast
//! theme have no transition at all.
//!
//! **The old API** (`Dialog::new`, `notice`, `confirm`, answers as `Button(i)`) is a thin wrapper of this same dialog: the same panel, header and
//! footer. What differs from before: a long message scrolls in the body instead of being cut with an ellipsis, the buttons are Material weights
//! (text for the cancel, filled for the main one), the header and footer follow the skin, and the panel is as wide as `Medium`.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::dialogparts::{self, ButtonRow, Footer, FooterButton, FooterRole, Header};
use crate::event::{Gesture, Pointer, UiKey};
use crate::geom::Rect;
use crate::modalform::{FormEvent, ModalForm};
use crate::richtext::RichText;
use crate::scrollarea::ScrollArea;
use crate::size::{Metrics, SizeClass, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space, Speed};

/// The width of a panel in text sizes, the strength of the backdrop, the narrowest button in text sizes, the most buttons.
const PANEL_EM: f32 = 26.0;
/// The narrowest and the widest dialog in dp (Material: 280 to 560), times the scale of the screen.
const DIALOG_MIN_DP: f32 = 280.0;
const DIALOG_MAX_DP: f32 = 560.0;
/// A page lighter than this (WCAG luminance) is dimmed with the dark ink.
const SCRIM_LIGHT_ABOVE: f32 = 0.3;
const EM_BUTTON: f32 = 6.0;
pub const MAX_BUTTONS: usize = 4;
/// The most rows a choice dialog gives action numbers to (the rest are reached with the keyboard only).
pub const MAX_CHOICES: usize = 64;
/// How many action numbers a dialog uses from its base: the backdrop, then one per button.
pub const ACTIONS: u32 = 8;
const A_BACKDROP: u32 = 0;
const A_BTN0: u32 = 1;

/// What a key or a tap on a dialog meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogEvent {
    None,
    /// The button with this number (in the order they were given) was pressed.
    Button(usize),
    /// Esc: the person turned the dialog down.
    Cancel,
    /// A dialog built with [`Dialog::with_footer`]: the button (or Esc, or the close button) with this id was pressed.
    Answer(String),
}

/// The widths a dialog comes in. On a compact pane `Sheet` fills the whole pane (a full-height sheet); elsewhere it is as wide as `Large`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogSize {
    Small,
    Medium,
    Large,
    Sheet,
    /// The whole pane when it is narrower than the skin's `fullscreen_below` token (a full-screen dialog with a close button), as wide as `Large` elsewhere.
    Full,
}

/// What a tap on the dim backdrop does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScrimTap {
    /// Nothing: the dialog is strict (a stray tap does not throw away what was typed).
    Ignore,
    /// The same as Esc (the default of a Material dialog).
    #[default]
    Dismiss,
}

/// What an app draws in the body of a dialog: it gets the canvas, the colours, the metrics and the body rectangle (the top left is (0, 0), the
/// width is what is free, the height is the window), draws in it and returns the height it used. Hit regions it registers are moved with the scroll.
pub type BodyFn = dyn Fn(&mut dyn Canvas, &Theme, &Metrics, Rect) -> f32;

/// The content region of a dialog.
#[derive(Clone)]
pub enum Body {
    None,
    /// Plain words, wrapped.
    Text(String),
    /// Words with the markup of [`RichText`] (bold, links shown; a pressed link is kept for the app, [`Dialog::take_link`], and never opened here).
    Rich(String),
    /// Fields of a [`ModalForm`]; its title and buttons are not used, the dialog's are.
    Form(Box<ModalForm>),
    /// One line per item.
    List(Vec<String>),
    /// Anything the app draws.
    Custom(Rc<BodyFn>),
    /// A simple list-choice dialog: one tappable row per item; a tap (or Enter on the row) answers `choice:N`.
    Choice(Vec<String>),
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Body::None => write!(f, "None"),
            Body::Text(t) => write!(f, "Text({t:?})"),
            Body::Rich(t) => write!(f, "Rich({t:?})"),
            Body::Form(x) => write!(f, "Form({x:?})"),
            Body::List(l) => write!(f, "List({l:?})"),
            Body::Custom(_) => write!(f, "Custom(..)"),
            Body::Choice(l) => write!(f, "Choice({l:?})"),
        }
    }
}

/// The scroll state shared by the clones of a dialog (a clone is the same dialog, not another one).
#[derive(Clone)]
struct Scroller(Rc<RefCell<ScrollArea>>);

impl fmt::Debug for Scroller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Scroller")
    }
}

/// The scroll state of the body of a dialog that an app builds afresh each frame (a form drawn on its own, a body of the app's own): the first dialog
/// made with [`Dialog::remember`] keeps its scroll area in it and every later one takes it over, so the body keeps its place; the keyboard's field is
/// brought into view once when it changes ([`DialogMemory::reveal`]). A clone shares the state.
#[derive(Clone, Debug)]
pub struct DialogMemory {
    scroll: Rc<RefCell<Option<Scroller>>>,
    followed: Rc<Cell<usize>>,
    reveal: Rc<Cell<Option<(usize, f32, f32)>>>,
    custom_h: Rc<Cell<f32>>,
    /// F-SDK-811: the clock of the entry and exit transition, kept here so a dialog made again each frame goes on from where the last one was.
    clock: Rc<Clock>,
}

impl Default for DialogMemory {
    fn default() -> DialogMemory {
        DialogMemory::new()
    }
}

impl DialogMemory {
    pub fn new() -> DialogMemory {
        DialogMemory { scroll: Rc::default(), followed: Rc::new(Cell::new(usize::MAX)), reveal: Rc::default(), custom_h: Rc::default(), clock: Rc::default() }
    }

    /// F-SDK-811: give the dialogs made from this memory the host's clock (`UiCx::now_ms`), so they grow and fade in. The first call with a running clock starts
    /// the entry; call it each frame while the dialog is open. **0 is no clock** (a host that has not ticked, a test): nothing starts and the dialog is drawn whole,
    /// as a dialog that was never ticked always was. A dialog that is not made from a memory is ticked with [`Dialog::tick`].
    pub fn tick(&self, now_ms: u64) {
        if now_ms > 0 {
            let c = &self.clock;
            c.now.set(now_ms);
            if c.opened.get().is_none() {
                c.opened.set(Some(now_ms));
            }
        }
    }

    /// The host's clock as last given by [`DialogMemory::tick`] (0: none ran).
    pub(crate) fn now_ms(&self) -> u64 {
        self.clock.now.get()
    }

    /// Start the exit at `now_ms` (see [`Dialog::dismiss`]); the app keeps drawing the dialog until [`DialogMemory::is_closed`]. With no running clock (0) there is no
    /// exit: the dialog is closed at once.
    pub fn dismiss(&self, now_ms: u64) {
        let c = &self.clock;
        c.now.set(now_ms);
        if c.closing.get().is_none() {
            c.closing.set(Some(now_ms));
        }
    }

    /// The exit has begun.
    pub fn is_closing(&self) -> bool {
        self.clock.closing.get().is_some()
    }

    /// The exit is over (at once with reduced motion, in High contrast, or when the clock never ran): the app may drop the dialog.
    pub fn is_closed(&self, m: &Metrics) -> bool {
        // a dialog that never saw a running clock never showed a transition: it has nothing to fade out
        self.clock.closing.get().is_some() && (self.clock.opened.get().is_none() || self.clock.visible(m) <= 0.0)
    }

    /// The wheel over the body (positive is up, as [`crate::event::UiEvent::Wheel`]). True when the body moved.
    pub fn wheel(&self, n: i32) -> bool {
        self.scroll.borrow().as_ref().is_some_and(|s| s.0.borrow_mut().wheel(n))
    }

    /// A pointer on the scroll bar of the body.
    pub fn pointer(&self, p: &Pointer) -> bool {
        self.scroll.borrow().as_ref().is_some_and(|s| s.0.borrow_mut().pointer(p))
    }

    /// A drag of a finger on the body (F-SDK-870: a long form moves under the finger, as the dialog body does). True when the body moved.
    pub fn gesture(&self, g: &Gesture) -> bool {
        self.scroll.borrow().as_ref().is_some_and(|s| s.0.borrow_mut().gesture(g))
    }

    /// Whether the body was taller than its window at the last draw.
    pub fn scrolls(&self) -> bool {
        self.scroll.borrow().as_ref().is_some_and(|s| s.0.borrow().overflows())
    }

    /// The size a body of the app's own is taken to have until it has been drawn once and has told its own (the first frame). Without it a body is
    /// taken to be four lines tall.
    pub fn body_size_hint(&self, h: f32) {
        if self.custom_h.get() <= 0.0 {
            self.custom_h.set(h);
        }
    }

    /// Ask for the span `top` and `h` (in the body's own coordinates) to be brought into view at the next draw, once for each `key`: the field that
    /// has the keyboard, say. A body of the app's own calls it each frame with the index of its focused field.
    pub fn reveal(&self, key: usize, top: f32, h: f32) {
        if self.followed.get() != key {
            self.reveal.set(Some((key, top, h)));
        }
    }
}

/// The host's clock as the dialog saw it, shared by the clones of a dialog: the time of the last tick, of the first one (the entry begins) and of
/// the call of [`Dialog::dismiss`] (the exit begins).
#[derive(Debug, Default)]
struct Clock {
    now: Cell<u64>,
    opened: Cell<Option<u64>>,
    closing: Cell<Option<u64>>,
    /// True while the content of the dialog is drawn over its growing surface (F-SDK-811, content transition): `visible` then says 1.
    content_pass: Cell<bool>,
}

impl Clock {
    /// How much of the dialog shows, 0 to 1 (see [`Dialog::visible`]).
    fn visible(&self, m: &Metrics) -> f32 {
        if self.content_pass.get() {
            return 1.0;
        }
        let Some(t0) = self.opened.get() else { return 1.0 };
        let still = high_contrast(m);
        let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
        if let Some(t1) = self.closing.get() {
            let d = if still { 0 } else { m.tokens.duration_ms(Speed::Fast) };
            if d == 0 {
                return 0.0;
            }
            return 1.0 - ease(self.now.get().saturating_sub(t1) as f32 / d as f32);
        }
        let d = if still { 0 } else { m.tokens.duration_ms(Speed::Normal) };
        if d == 0 {
            return 1.0;
        }
        ease(self.now.get().saturating_sub(t0) as f32 / d as f32)
    }
}

thread_local! {
    /// F-SDK-811: set by a dialog drawn while it grows or fades, cleared by the host at the start of each frame: the host then says `wants_frames`, so an app
    /// does not have to know that its dialog is moving.
    static MOVING: Cell<bool> = const { Cell::new(false) };
}

/// Whether a dialog drawn since the last [`clear_moving`] was still growing or fading (the SDK host asks, see `Host::wants_frames`).
pub fn dialog_moving() -> bool {
    MOVING.with(Cell::get)
}

/// The host starts a frame.
pub(crate) fn clear_moving() {
    MOVING.with(|m| m.set(false));
}

/// What a dialog made with [`Dialog::with_footer`] has beyond the old title, message and buttons.
#[derive(Clone, Debug)]
struct Anatomy {
    header: Header,
    size: DialogSize,
    body: Body,
    footer: Vec<FooterButton>,
    busy: Option<String>,
    error: Option<String>,
    scrim: ScrimTap,
    scroll: Scroller,
    /// A choice body: the row the keyboard is on, whether the keyboard is in the list (else on the footer), and the row last chosen.
    cursor: usize,
    in_list: bool,
    chosen: Option<usize>,
    clock: Rc<Clock>,
    /// The height the custom body used the last frame, and the field of the form the scroll last followed.
    custom_h: Rc<Cell<f32>>,
    followed: Rc<Cell<usize>>,
    reveal: Rc<Cell<Option<(usize, f32, f32)>>>,
    /// No focus ring on the footer: the keyboard is in the body (a form drawn by [`ModalForm::draw`]).
    no_ring: bool,
    /// A rich body: the links drawn in the last frame, and the link the person pressed that the app has not taken yet.
    links: Rc<RefCell<Vec<(u32, DialogLink)>>>,
    pressed: Option<DialogLink>,
    /// A rich body: the link the keyboard is on (an index of the text's links), or none when it is on the footer (F-SDK-3904, 2026-12-02).
    link_focus: Option<usize>,
    /// A rich body: the top and height of each link in the body's own coordinates, as drawn last (None for one not drawn), so the walk can scroll to it.
    link_places: Rc<RefCell<Vec<Option<(f32, f32)>>>>,
}

/// A link of a rich body the person pressed. The dialog opens nothing: the app takes it with [`Dialog::take_link`] and opens it through the core,
/// which asks the person first (an address that is not `web` is refused by the app).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogLink {
    pub url: String,
    pub text: String,
    pub web: bool,
    pub deceptive: bool,
}

/// A modal dialog (see the module text).
///
/// **Anatomy** (F-SDK-801): `Dialog::with_footer(base, title, Footer::SaveCancel)` makes a dialog of three named regions. The header holds the title,
/// an optional subtitle and icon and an optional close button; the body holds text, rich text, form fields, a list, a choice or anything the app
/// draws, and scrolls when it is taller than the room (the header and the footer stay); the footer holds the buttons of a [`Footer`] preset. The
/// convention for order, Enter, Esc and Tab is in [`crate::dialogparts`]. Answers come back as [`DialogEvent::Answer`] with the id of the button.
/// The old constructors (`new`, `notice`, `confirm`) build the same dialog and answer with [`DialogEvent::Button`] as before.
#[derive(Clone, Debug)]
pub struct Dialog {
    base: u32,
    pub title: String,
    pub message: String,
    buttons: Vec<String>,
    focus: usize,
    /// Made by the old constructors: answers are `Button(i)` and Esc is `Cancel`.
    legacy: bool,
    anatomy: Option<Box<Anatomy>>,
}

#[path = "modal_draw.rs"]
mod draw;

const A_CLOSE: u32 = 5;
const A_SCROLL: u32 = 6;
const A_NOTE: u32 = 7;

impl Dialog {
    /// A dialog with these buttons (at most [`MAX_BUTTONS`]; none gives an OK). The last one is the main one and starts with the keyboard. The
    /// answer is `Button(i)` (the old API); a tap on the scrim does nothing.
    pub fn new(action_base: u32, title: &str, message: &str, buttons: &[&str]) -> Dialog {
        let mut b: Vec<&str> = buttons.iter().take(MAX_BUTTONS).copied().collect();
        if b.is_empty() {
            b.push("OK");
        }
        let n = b.len();
        let fb = b.iter().enumerate().map(|(i, l)| FooterButton::new(l, &i.to_string(), if i + 1 == n { FooterRole::Primary } else { FooterRole::Secondary })).collect();
        Dialog::old(action_base, title, message, fb)
    }

    fn old(action_base: u32, title: &str, message: &str, fb: Vec<FooterButton>) -> Dialog {
        let mut d = Dialog::build(action_base, title, fb, ScrimTap::Ignore);
        d.legacy = true;
        d.message = message.into();
        if !message.is_empty() {
            d.an().body = Body::Text(message.into());
        }
        d
    }

    /// A dialog of three regions with the buttons of a footer preset (see the type's text). Fill the body with `text`, `rich`, `form`, `list`,
    /// `choices` or `custom`; the header with `subtitle`, `icon` and `closable`; choose the width with `size`. A tap on the scrim cancels
    /// unless the dialog is [`Dialog::modal_strict`].
    pub fn with_footer(action_base: u32, title: &str, footer: Footer) -> Dialog {
        Dialog::build(action_base, title, footer.buttons(), ScrimTap::Dismiss)
    }

    fn build(action_base: u32, title: &str, fb: Vec<FooterButton>, scrim: ScrimTap) -> Dialog {
        let focus = dialogparts::default_focus(&fb);
        let labels = fb.iter().map(|b| b.label.clone()).collect();
        let an = Anatomy {
            header: Header::new(title),
            size: DialogSize::Medium,
            body: Body::None,
            footer: fb,
            busy: None,
            error: None,
            scrim,
            scroll: Scroller(Rc::new(RefCell::new(ScrollArea::new(action_base + A_SCROLL).without_drag()))),
            cursor: 0,
            in_list: false,
            chosen: None,
            clock: Rc::new(Clock::default()),
            custom_h: Rc::new(Cell::new(0.0)),
            followed: Rc::new(Cell::new(usize::MAX)),
            reveal: Rc::default(),
            no_ring: false,
            links: Rc::default(),
            pressed: None,
            link_focus: None,
            link_places: Rc::default(),
        };
        Dialog { base: action_base, title: title.into(), message: String::new(), buttons: labels, focus, legacy: false, anatomy: Some(Box::new(an)) }
    }

    /// A message with one OK and an icon above the headline (an alert). The icon is a name of [`crate::icons`]; Enter and Esc both answer `ok`.
    pub fn alert(action_base: u32, icon: &str, title: &str, text: &str) -> Dialog {
        Dialog::with_footer(action_base, title, Footer::Ok).icon(icon).icon_top().text(text)
    }

    /// A question with Cancel on the left of the confirm button. Answers `cancel` or `confirm`. With `danger` the confirm button is destructive
    /// (the error colour) and the keyboard starts on Cancel.
    pub fn ask(action_base: u32, title: &str, text: &str, confirm_label: &str, danger: bool) -> Dialog {
        Dialog::ask_labeled(action_base, title, text, "Cancel", confirm_label, danger)
    }

    /// [`Dialog::ask`] with the words of the left button chosen too ("Keep it off"). Same answers (`cancel`, `confirm`).
    pub fn ask_labeled(action_base: u32, title: &str, text: &str, cancel_label: &str, confirm_label: &str, danger: bool) -> Dialog {
        let role = if danger { FooterRole::Danger } else { FooterRole::Primary };
        let fb = vec![FooterButton::new(cancel_label, "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(confirm_label, "confirm", role)];
        let mut d = Dialog::build(action_base, title, fb, ScrimTap::Dismiss);
        d.message = text.into();
        d.with_body(Body::Text(text.into()))
    }

    /// A simple list-choice dialog: a row for each item, and a Cancel. A tap on a row answers `choice:N` (see [`Dialog::choice_of`]); the keyboard
    /// starts in the list (Up and Down move, Enter chooses, Tab goes to Cancel).
    pub fn choose(action_base: u32, title: &str, items: &[&str]) -> Dialog {
        let mut d = Dialog::with_footer(action_base, title, Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc")])).choices(items);
        d.an().in_list = !items.is_empty();
        d
    }

    /// The row an answer `choice:N` names.
    pub fn choice_of(answer: &str) -> Option<usize> {
        answer.strip_prefix("choice:").and_then(|n| n.parse().ok())
    }

    fn an(&mut self) -> &mut Anatomy {
        self.anatomy.as_deref_mut().expect("a dialog always has its anatomy")
    }

    /// How many action numbers a dialog with this body uses from its base: [`ACTIONS`] and the form's own when it has one.
    pub fn actions(&self) -> u32 {
        ACTIONS
            + match self.anatomy.as_deref().map(|a| &a.body) {
                Some(Body::Form(_)) => crate::modalform::ACTIONS,
                Some(Body::Choice(l)) => l.len().min(MAX_CHOICES) as u32,
                Some(Body::Rich(_)) => crate::richtext::ACTIONS,
                _ => 0,
            }
    }

    // ---- the builders of the anatomy (they do nothing on a dialog made with `new`)

    pub fn subtitle(mut self, s: &str) -> Dialog {
        if self.anatomy.is_some() {
            self.an().header.subtitle = s.into();
        }
        self
    }

    /// An icon by its name in [`crate::icons`], at the left of the title.
    pub fn icon(mut self, name: &str) -> Dialog {
        if self.anatomy.is_some() {
            self.an().header.icon = Some(name.into());
        }
        self
    }

    /// A close button at the right of the header (it answers like Esc).
    pub fn closable(mut self) -> Dialog {
        if self.anatomy.is_some() {
            self.an().header.closable = true;
        }
        self
    }

    pub fn size(mut self, s: DialogSize) -> Dialog {
        if self.anatomy.is_some() {
            self.an().size = s;
        }
        self
    }

    /// A tap on the dim backdrop does what Esc does (the default of a dialog made with `with_footer`).
    pub fn scrim_dismisses(mut self) -> Dialog {
        self.an().scrim = ScrimTap::Dismiss;
        self
    }

    /// The dialog is strict: a tap on the scrim does nothing (use it when a stray tap would throw away typed text or an answer is needed).
    pub fn modal_strict(mut self) -> Dialog {
        self.an().scrim = ScrimTap::Ignore;
        self
    }

    pub fn is_modal_strict(&self) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.scrim == ScrimTap::Ignore)
    }

    /// The footer shows no focus ring: the keyboard is in the body (the form of a [`ModalForm`] drawn on its own).
    pub(crate) fn no_footer_ring(mut self) -> Dialog {
        self.an().no_ring = true;
        self
    }

    /// Let a finger's drag move the body (F-SDK-870). A dialog's body does not take drags by default (its content may use them); a long form's
    /// body is only fields and text, so the Settings forms turn the drag on. Call it before [`Dialog::remember`], which keeps the first area.
    pub fn drag_body(self) -> Dialog {
        if let Some(a) = self.anatomy.as_deref() {
            a.scroll.0.borrow_mut().set_drag(true);
        }
        self
    }

    /// Keep the scroll state of the body in `v` (see [`DialogMemory`]): a dialog the app builds each frame keeps its place.
    pub fn remember(mut self, v: &DialogMemory) -> Dialog {
        let a = self.an();
        let mut slot = v.scroll.borrow_mut();
        match &*slot {
            Some(sc) => a.scroll = sc.clone(),
            None => *slot = Some(a.scroll.clone()),
        }
        drop(slot);
        a.followed = v.followed.clone();
        a.reveal = v.reveal.clone();
        a.custom_h = v.custom_h.clone();
        a.clock = v.clock.clone();
        self
    }

    /// The icon sits centred above the headline and the headline is centred (an alert); set an [`Dialog::icon`] too.
    pub fn icon_top(mut self) -> Dialog {
        self.an().header.icon_top = true;
        self
    }

    /// A full-screen dialog on a pane narrower than the skin's `fullscreen_below` token: the whole pane, with a close button in the header.
    /// On a phone-size window (compact class) with the Material skin it is the top app bar instead (F-SDK-811): the close button at the left,
    /// the title, the main action at the right, the body below, the other footer buttons at the bottom. Other skins keep the header frame.
    pub fn full_screen(mut self) -> Dialog {
        self.an().size = DialogSize::Full;
        self.an().header.closable = true;
        self
    }

    /// A choice body (see [`Dialog::choose`]).
    pub fn choices(self, items: &[&str]) -> Dialog {
        self.with_body(Body::Choice(items.iter().map(|s| s.to_string()).collect()))
    }

    // ---- the transition

    /// The host's clock in milliseconds. The first call starts the entry transition; a dialog that is never ticked is drawn whole.
    pub fn tick(&self, now_ms: u64) {
        let c = &self.an_ref().clock;
        c.now.set(now_ms);
        if c.opened.get().is_none() {
            c.opened.set(Some(now_ms));
        }
    }

    /// [`Dialog::tick`] for an app that draws a dialog it keeps (not one it makes again each frame): call it in `view` with `UiCx::now_ms`. **0 is no clock** (a host
    /// that has not ticked, a test): nothing starts and the dialog is drawn whole.
    pub fn run(&self, now_ms: u64) {
        if now_ms > 0 {
            self.tick(now_ms);
        }
    }

    /// Start the exit transition at `now_ms`; draw until [`Dialog::is_closed`], then drop the dialog. Events are ignored from now on.
    pub fn dismiss(&self, now_ms: u64) {
        let c = &self.an_ref().clock;
        c.now.set(now_ms);
        if c.opened.get().is_none() {
            c.opened.set(Some(now_ms));
        }
        if c.closing.get().is_none() {
            c.closing.set(Some(now_ms));
        }
    }

    /// The exit has begun.
    pub fn is_closing(&self) -> bool {
        self.an_ref().clock.closing.get().is_some()
    }

    /// The exit is over (immediately with reduced motion or High contrast): the app may drop the dialog.
    pub fn is_closed(&self, m: &Metrics) -> bool {
        self.is_closing() && self.visible(m) <= 0.0
    }

    /// How much of the dialog shows, 0 to 1: the entry and exit eased, 1 when never ticked and when motion is off.
    pub fn visible(&self, m: &Metrics) -> f32 {
        self.an_ref().clock.visible(m)
    }

    fn an_ref(&self) -> &Anatomy {
        self.anatomy.as_deref().expect("a dialog always has its anatomy")
    }

    /// The row a choice dialog's keyboard is on, and the row last chosen.
    pub fn cursor(&self) -> usize {
        self.an_ref().cursor
    }

    pub fn chosen(&self) -> Option<usize> {
        self.an_ref().chosen
    }

    pub fn text(mut self, t: &str) -> Dialog {
        self.message = t.into();
        self.with_body(Body::Text(t.into()))
    }

    pub fn rich(self, t: &str) -> Dialog {
        self.with_body(Body::Rich(t.into()))
    }

    pub fn list(self, items: &[&str]) -> Dialog {
        self.with_body(Body::List(items.iter().map(|s| s.to_string()).collect()))
    }

    /// A form in the body (a [`ModalForm`]; its own title and buttons are not used). Its action numbers sit behind the dialog's: give the dialog
    /// room for [`Dialog::actions`].
    pub fn form(self, f: ModalForm) -> Dialog {
        let base = self.base + ACTIONS;
        self.with_body(Body::Form(Box::new(f.with_base(base))))
    }

    /// Whatever the app draws (see [`BodyFn`]).
    pub fn custom(self, f: impl Fn(&mut dyn Canvas, &Theme, &Metrics, Rect) -> f32 + 'static) -> Dialog {
        self.with_body(Body::Custom(Rc::new(f)))
    }

    pub fn with_body(mut self, b: Body) -> Dialog {
        if self.anatomy.is_some() {
            // F-SDK-870 (lane sdk-text): words, a rich text, a list of lines and a choice have nothing of their own that a drag means (a press on a
            // link or a row is a tap, not a drag), so a finger's drag moves them; a form or a body of the app's own keeps the drag (`drag_body`).
            if matches!(b, Body::Text(_) | Body::Rich(_) | Body::List(_) | Body::Choice(_)) {
                self.an().scroll.0.borrow_mut().set_drag(true);
            }
            self.an().body = b;
        }
        self
    }

    /// The form of the body, to read its values after the answer.
    pub fn form_ref(&self) -> Option<&ModalForm> {
        match self.anatomy.as_deref().map(|a| &a.body) {
            Some(Body::Form(f)) => Some(&**f),
            _ => None,
        }
    }

    pub fn form_mut(&mut self) -> Option<&mut ModalForm> {
        match self.anatomy.as_deref_mut().map(|a| &mut a.body) {
            Some(Body::Form(f)) => Some(&mut **f),
            _ => None,
        }
    }

    /// Work is going on: every button is disabled, a line with `what` and a ring is shown above the footer, Enter, Esc and the close button do nothing.
    pub fn set_busy(&mut self, what: Option<&str>) {
        if self.anatomy.is_some() {
            self.an().busy = what.map(str::to_string);
        }
    }

    pub fn is_busy(&self) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.busy.is_some())
    }

    /// An error line above the footer (in the error colour); `None` clears it.
    pub fn set_error(&mut self, e: Option<&str>) {
        if self.anatomy.is_some() {
            self.an().error = e.map(str::to_string);
        }
    }

    /// Enable or disable the footer button with this id (the keyboard moves off a button that was disabled).
    pub fn set_enabled(&mut self, id: &str, on: bool) {
        if self.anatomy.is_none() {
            return;
        }
        for b in &mut self.an().footer {
            if b.id == id {
                b.enabled = on;
            }
        }
        let fb = self.an().footer.clone();
        if !fb.get(self.focus).is_some_and(|b| b.enabled) {
            self.focus = dialogparts::default_focus(&fb);
        }
    }

    /// The ids of the footer buttons, left to right.
    pub fn answer_ids(&self) -> Vec<String> {
        self.anatomy.as_deref().map(|a| a.footer.iter().map(|b| b.id.clone()).collect()).unwrap_or_default()
    }

    /// The wheel over the body.
    pub fn wheel(&mut self, n: i32) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.scroll.0.borrow_mut().wheel(n))
    }

    /// A pointer on the scroll bar of the body.
    pub fn pointer(&mut self, p: &Pointer) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.scroll.0.borrow_mut().pointer(p))
    }

    /// A drag of a finger on the body moves it.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.scroll.0.borrow_mut().gesture(g))
    }

    /// Whether the body is taller than its window (it scrolls).
    pub fn body_scrolls(&self) -> bool {
        self.anatomy.as_deref().is_some_and(|a| a.scroll.0.borrow().overflows())
    }

    fn answer(&self, i: usize) -> DialogEvent {
        let Some(a) = self.anatomy.as_deref() else { return DialogEvent::Button(i) };
        let Some(b) = a.footer.get(i) else { return DialogEvent::None };
        if !b.enabled || a.busy.is_some() {
            return DialogEvent::None;
        }
        DialogEvent::Answer(b.id.clone())
    }

    /// Press button `i`; the main one of a dialog with a form checks the form first.
    fn press(&mut self, i: usize) -> DialogEvent {
        let Some(a) = self.anatomy.as_deref_mut() else { return DialogEvent::Button(i) };
        if a.footer.get(i).is_some_and(|b| b.role == FooterRole::Primary) {
            if let Body::Form(f) = &mut a.body {
                if !f.validate() {
                    return DialogEvent::None;
                }
            }
        }
        self.answer(i)
    }

    /// Esc, the close button and (when asked) the backdrop.
    fn escape(&self) -> DialogEvent {
        let Some(a) = self.anatomy.as_deref() else { return DialogEvent::Cancel };
        if self.legacy {
            return DialogEvent::Cancel;
        }
        if a.busy.is_some() {
            return DialogEvent::None;
        }
        match dialogparts::escape_button(&a.footer) {
            Some(i) => self.answer(i),
            None => DialogEvent::Cancel,
        }
    }

    /// Something to be read and dismissed: one OK button (the old API: the answer is `Button(0)`).
    pub fn notice(action_base: u32, title: &str, message: &str) -> Dialog {
        Dialog::new(action_base, title, message, &["OK"])
    }

    /// Cancel and a main button (the old API: `Button(0)` is Cancel, `Button(1)` the main one). With `danger` the main button is destructive and the
    /// keyboard starts on Cancel, so a stray Enter does not destroy anything.
    pub fn confirm(action_base: u32, title: &str, message: &str, confirm_label: &str, danger: bool) -> Dialog {
        let role = if danger { FooterRole::Danger } else { FooterRole::Primary };
        let fb = vec![FooterButton::new("Cancel", "0", FooterRole::Secondary), FooterButton::new(confirm_label, "1", role)];
        Dialog::old(action_base, title, message, fb)
    }

    /// The link of a rich body the person pressed since the last call, once. The app opens it through the core (which asks) or refuses it.
    pub fn take_link(&mut self) -> Option<DialogLink> {
        self.anatomy.as_deref_mut().and_then(|a| a.pressed.take())
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + self.actions()
    }

    pub fn buttons(&self) -> &[String] {
        &self.buttons
    }

    /// The button the keyboard is on.
    pub fn focused(&self) -> usize {
        self.focus
    }

    pub fn action(&mut self, a: u32) -> DialogEvent {
        if self.is_closing() {
            return DialogEvent::None;
        }
        let ev = self.anatomy_action(a);
        self.old_answer(ev)
    }

    /// The old API answers `Button(i)` for the footer button `i`; the new one answers with the id.
    fn old_answer(&self, ev: DialogEvent) -> DialogEvent {
        match ev {
            DialogEvent::Answer(id) if self.legacy => id.parse().map(DialogEvent::Button).unwrap_or(DialogEvent::None),
            e => e,
        }
    }

    pub fn key(&mut self, k: UiKey) -> DialogEvent {
        self.key_mod(k, false)
    }

    /// Text typed or pasted: it goes into the field of a form body that has the keyboard (nothing else takes text).
    pub fn text_in(&mut self, t: &str) {
        if self.is_busy() {
            return;
        }
        if let Some(f) = self.form_mut() {
            f.text_in(t);
        }
    }

    fn anatomy_action(&mut self, a: u32) -> DialogEvent {
        if !self.owns(a) {
            return DialogEvent::None;
        }
        let r = a - self.base;
        if r >= ACTIONS && matches!(self.an_ref().body, Body::Choice(_)) {
            let i = (r - ACTIONS) as usize;
            return if self.is_busy() { DialogEvent::None } else { self.choose_row(i) };
        }
        if r >= ACTIONS && matches!(self.an_ref().body, Body::Rich(_)) {
            if !self.is_busy() {
                let hit = self.an_ref().links.borrow().iter().find(|(x, _)| *x == a).map(|(_, l)| l.clone());
                self.an().pressed = hit;
            }
            return DialogEvent::None;
        }
        if r >= ACTIONS {
            // a field or a button of the form body
            let busy = self.is_busy();
            let ev = match self.form_mut() {
                Some(f) if !busy => f.action(a),
                _ => FormEvent::None,
            };
            return self.from_form(ev);
        }
        match r {
            A_BACKDROP if self.anatomy.as_deref().is_some_and(|x| x.scrim == ScrimTap::Dismiss) => self.escape(),
            A_CLOSE => self.escape(),
            A_SCROLL | A_NOTE | A_BACKDROP => DialogEvent::None,
            _ => {
                let i = (r - A_BTN0) as usize;
                if i < self.buttons.len() {
                    if self.anatomy.as_deref().is_some_and(|x| x.footer.get(i).is_some_and(|b| b.enabled)) {
                        self.focus = i;
                    }
                    return self.press(i);
                }
                DialogEvent::None
            }
        }
    }

    /// Row `i` of a choice body was chosen.
    fn choose_row(&mut self, i: usize) -> DialogEvent {
        let n = match &self.an_ref().body {
            Body::Choice(l) => l.len(),
            _ => 0,
        };
        if i >= n {
            return DialogEvent::None;
        }
        let a = self.an();
        a.cursor = i;
        a.chosen = Some(i);
        DialogEvent::Answer(format!("choice:{i}"))
    }

    /// What a form body's event means for the dialog: Submit presses the main button, Cancel is Esc.
    fn from_form(&mut self, ev: FormEvent) -> DialogEvent {
        match ev {
            FormEvent::Submit => {
                let main = self.anatomy.as_deref().and_then(|a| a.footer.iter().rposition(|b| b.role == FooterRole::Primary));
                match main {
                    Some(i) => self.answer(i),
                    None => DialogEvent::None,
                }
            }
            FormEvent::Cancel => self.escape(),
            _ => DialogEvent::None,
        }
    }

    fn anatomy_key(&mut self, k: UiKey, shift: bool) -> DialogEvent {
        if self.is_busy() {
            return DialogEvent::None;
        }
        // the scroll keys of the body
        if matches!(k, UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End) {
            if let Some(a) = self.anatomy.as_deref() {
                a.scroll.0.borrow_mut().key(k);
            }
            return DialogEvent::None;
        }
        if k == UiKey::Esc {
            return self.escape();
        }
        if self.form_ref().is_some() {
            // a form takes the keys: Tab and the arrows walk its fields, Enter walks and presses the main button on the last one
            let ev = self.form_mut().map(|f| f.key_mod(k, shift)).unwrap_or(FormEvent::None);
            return self.from_form(ev);
        }
        let fb = self.anatomy.as_deref().map(|a| a.footer.clone()).unwrap_or_default();
        if let Some(n) = self.choice_len() {
            return self.choice_key(k, shift, &fb, n);
        }
        if let Some(ev) = self.rich_key(k, shift, &fb) {
            return ev;
        }
        match k {
            UiKey::Enter => return self.press(self.focus),
            UiKey::Tab if shift => self.focus = dialogparts::step_focus(&fb, self.focus, -1),
            UiKey::Tab | UiKey::Right | UiKey::Down => self.focus = dialogparts::step_focus(&fb, self.focus, 1),
            UiKey::Left | UiKey::Up => self.focus = dialogparts::step_focus(&fb, self.focus, -1),
            _ => {}
        }
        DialogEvent::None
    }

    /// The links of a rich body, in the text's order (empty for any other body).
    fn rich_links(&self) -> Vec<crate::richtext::Link> {
        match &self.an_ref().body {
            Body::Rich(t) => {
                let mut rt = RichText::new(self.base + ACTIONS);
                rt.set_text(t);
                rt.links().to_vec()
            }
            _ => Vec::new(),
        }
    }

    /// The keys of a rich body that has links (F-SDK-3904). The focus ring is the links in order, then the footer buttons, then the links again:
    /// Tab walks it, Enter on a link keeps it for the app (`take_link`; nothing is opened here). `None` when the key is not this ring's: the footer's
    /// own keys then apply, as they did before.
    fn rich_key(&mut self, k: UiKey, shift: bool, fb: &[FooterButton]) -> Option<DialogEvent> {
        let links = self.rich_links();
        if links.is_empty() {
            return None;
        }
        let n = links.len();
        let (first, last) = (fb.iter().position(|b| b.enabled), fb.iter().rposition(|b| b.enabled));
        match (k, self.an_ref().link_focus) {
            (UiKey::Enter, Some(i)) => {
                let l = &links[i.min(n - 1)];
                self.an().pressed = Some(DialogLink { url: l.url.clone(), text: l.text.clone(), web: crate::richtext::is_web(&l.url), deceptive: crate::richtext::is_deceptive(&l.text, &l.url) });
                Some(DialogEvent::None)
            }
            (UiKey::Tab, Some(i)) => {
                let next = if shift { i.checked_sub(1) } else { (i + 1 < n).then_some(i + 1) };
                self.an().link_focus = next;
                self.follow_link(next);
                if next.is_none() {
                    // off the links: onto the footer, at the end it came from
                    if let Some(b) = if shift { last } else { first } {
                        self.focus = b;
                    }
                }
                Some(DialogEvent::None)
            }
            (_, Some(_)) => Some(DialogEvent::None),
            (UiKey::Tab, None) if !shift && (last.is_none() || last == Some(self.focus)) => {
                self.an().link_focus = Some(0);
                self.follow_link(Some(0));
                Some(DialogEvent::None)
            }
            (UiKey::Tab, None) if shift && (first.is_none() || first == Some(self.focus)) => {
                self.an().link_focus = Some(n - 1);
                self.follow_link(Some(n - 1));
                Some(DialogEvent::None)
            }
            _ => None,
        }
    }

    /// The body scrolls the least that shows link `i` (the place it had in the last drawing), so the very next frame shows the link the keyboard is on.
    fn follow_link(&mut self, i: Option<usize>) {
        let Some(i) = i else { return };
        let place = self.an_ref().link_places.borrow().get(i).copied().flatten();
        if let Some((top, h)) = place {
            self.an_ref().scroll.0.borrow_mut().ensure_visible(top, h);
        }
    }

    fn choice_len(&self) -> Option<usize> {
        match &self.an_ref().body {
            Body::Choice(l) if !l.is_empty() => Some(l.len()),
            _ => None,
        }
    }

    /// The keys of a choice dialog. The focus ring is the list, then the footer buttons, then the list again: Tab never leaves the dialog.
    fn choice_key(&mut self, k: UiKey, shift: bool, fb: &[FooterButton], n: usize) -> DialogEvent {
        let first = fb.iter().position(|b| b.enabled);
        let last = fb.iter().rposition(|b| b.enabled);
        let in_list = self.an_ref().in_list;
        match k {
            UiKey::Enter if in_list => return self.choose_row(self.an_ref().cursor),
            UiKey::Enter => return self.press(self.focus),
            UiKey::Down if in_list => {
                let c = self.an_ref().cursor;
                self.an().cursor = (c + 1) % n;
            }
            UiKey::Up if in_list => {
                let c = self.an_ref().cursor;
                self.an().cursor = (c + n - 1) % n;
            }
            UiKey::Tab if !shift => {
                if in_list {
                    if let Some(f) = first {
                        self.an().in_list = false;
                        self.focus = f;
                    }
                } else if Some(self.focus) == last || last.is_none() {
                    self.an().in_list = true;
                } else {
                    self.focus = dialogparts::step_focus(fb, self.focus, 1);
                }
            }
            UiKey::Tab => {
                if in_list {
                    if let Some(l) = last {
                        self.an().in_list = false;
                        self.focus = l;
                    }
                } else if Some(self.focus) == first || first.is_none() {
                    self.an().in_list = true;
                } else {
                    self.focus = dialogparts::step_focus(fb, self.focus, -1);
                }
            }
            UiKey::Right if !in_list => self.focus = dialogparts::step_focus(fb, self.focus, 1),
            UiKey::Left if !in_list => self.focus = dialogparts::step_focus(fb, self.focus, -1),
            _ => {}
        }
        DialogEvent::None
    }

    pub fn key_mod(&mut self, k: UiKey, shift: bool) -> DialogEvent {
        if self.is_closing() {
            return DialogEvent::None;
        }
        let ev = self.anatomy_key(k, shift);
        self.old_answer(ev)
    }

    /// Draw the scrim over the whole `area` and the panel in the middle of it.
    ///
    /// When `area` is the whole canvas the dialog is drawn last on the app's whole surface (see [`Canvas::defer`]): the scrim and the panel cover every
    /// sidebar, header and nested scroll region of the app, whatever clip the page that opened the dialog is drawn in (KI-1490).
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if is_whole(c, area) {
            let (d, th, m) = (self.clone(), *th, *m);
            c.defer(Box::new(move |root| {
                let (w, h) = root.size();
                d.draw_anatomy(d.an_ref(), root, &th, &m, Rect::new(0.0, 0.0, w, h));
            }));
        } else {
            self.draw_anatomy(self.an_ref(), c, th, m, area);
        }
    }
}

impl Dialog {
    /// F-SDK-811b: [`Dialog::draw`] for a card that has been answered and is only finishing its exit (`dismiss`, until `is_closed`): it looks the same but
    /// registers no scrim and no buttons, so a tap meant for the page under it is not swallowed while it fades.
    pub fn draw_closing(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.draw(&mut NoHits { inner: c }, th, m, area);
    }
}

/// A canvas that draws on another and registers no hit area (also for what is deferred to the root canvas).
struct NoHits<'a> {
    inner: &'a mut dyn Canvas,
}

impl Canvas for NoHits<'_> {
    fn size(&self) -> (f32, f32) {
        self.inner.size()
    }
    fn rect(&mut self, r: Rect, c: crate::geom::Color) {
        self.inner.rect(r, c);
    }
    fn rrect(&mut self, r: Rect, radius: f32, c: crate::geom::Color) {
        self.inner.rrect(r, radius, c);
    }
    fn outline(&mut self, r: Rect, radius: f32, width: f32, c: crate::geom::Color) {
        self.inner.outline(r, radius, width, c);
    }
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: crate::geom::Color) {
        self.inner.line(x0, y0, x1, y1, width, c);
    }
    fn gradient(&mut self, r: Rect, top: crate::geom::Color, bottom: crate::geom::Color) {
        self.inner.gradient(r, top, bottom);
    }
    fn shadow(&mut self, r: Rect, radius: f32, spread: f32, c: crate::geom::Color) {
        self.inner.shadow(r, radius, spread, c);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, c: crate::geom::Color, s: &str, style: TextStyle) -> f32 {
        self.inner.text(x, y, size, c, s, style)
    }
    fn measure(&mut self, size: f32, s: &str, style: TextStyle) -> f32 {
        self.inner.measure(size, s, style)
    }
    fn clipped(&mut self, r: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        self.inner.clipped(r, &mut |cc| f(&mut NoHits { inner: cc }));
    }
    fn image(&mut self, r: Rect, img: &crate::canvas::Image) {
        self.inner.image(r, img);
    }
    fn set_type(&mut self, o: crate::typeface::TextOpts) {
        self.inner.set_type(o);
    }
    fn type_opts(&self) -> crate::typeface::TextOpts {
        self.inner.type_opts()
    }
    fn set_icon_weight(&mut self, weight: f32) {
        self.inner.set_icon_weight(weight);
    }
    fn icon_weight(&self) -> f32 {
        self.inner.icon_weight()
    }
    fn blur(&mut self, r: Rect, radius: f32) {
        self.inner.blur(r, radius);
    }
    fn note_revealed(&mut self, r: Rect, dots: usize, size: f32, style: TextStyle, c: crate::geom::Color) {
        self.inner.note_revealed(r, dots, size, style, c);
    }
    fn path(&mut self, fill: Option<crate::geom::Color>, stroke: Option<(crate::geom::Color, f32)>, segs: &[crate::path::Seg]) {
        self.inner.path(fill, stroke, segs);
    }
    fn layer(&mut self, alpha: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        self.inner.layer(alpha, &mut |cc| f(&mut NoHits { inner: cc }));
    }
    fn text_clusters(&mut self, x: f32, y: f32, size: f32, c: crate::geom::Color, s: &str, style: TextStyle, advances: &[f32]) -> f32 {
        self.inner.text_clusters(x, y, size, c, s, style, advances)
    }
    fn hit(&mut self, _r: Rect, _hit: Hit) {}
    fn defer(&mut self, f: Box<dyn FnOnce(&mut dyn Canvas)>) {
        self.inner.defer(Box::new(move |root| f(&mut NoHits { inner: root })));
    }
    fn finish_frame(&mut self) {
        self.inner.finish_frame();
    }
}

/// Whether `area` is the whole of the canvas `c` (a pane that gave its dialog all of it, not a part of it).
pub(crate) fn is_whole(c: &dyn Canvas, area: Rect) -> bool {
    let (w, h) = c.size();
    area.x.abs() < 0.5 && area.y.abs() < 0.5 && (area.w - w).abs() < 0.5 && (area.h - h).abs() < 0.5
}

/// The High contrast theme draws its focus ring thick; a dialog has no transition in it.
pub(crate) fn high_contrast(m: &Metrics) -> bool {
    m.tokens.high_contrast()
}

/// The dim backdrop over `area`: it swallows every tap (the action `backdrop`, which an app ignores).
pub fn scrim(c: &mut dyn Canvas, th: &Theme, area: Rect, backdrop: u32) {
    scrim_alpha(c, th, area, backdrop, crate::skin::DialogTokens::default().scrim_alpha);
}

/// The ink of the scrim: the dark ink of the theme over a light page (the page colour itself, as the scrim used to be, left a light page unchanged:
/// KI-1470), half the page colour over a dark one.
fn scrim_ink(th: &Theme) -> [u8; 4] {
    if iyakki_uikit::fx::luminance(th.bg_top) > SCRIM_LIGHT_ABOVE {
        th.text
    } else {
        // a dark page: the page colour at half strength, darker than the page itself (the page colour as it was left it as it was)
        [th.bg_top[0] / 2, th.bg_top[1] / 2, th.bg_top[2] / 2, th.bg_top[3]]
    }
}

/// The scrim at the strength of the skin's `dialog.scrim_alpha`.
pub fn scrim_alpha(c: &mut dyn Canvas, th: &Theme, area: Rect, backdrop: u32, alpha: u8) {
    let ink = scrim_ink(th);
    c.rect(area, [ink[0], ink[1], ink[2], alpha]);
    c.hit(area, Hit::new(backdrop, "Behind the dialog", Role::Button));
}

/// The width of a panel in `area`.
pub(crate) fn panel_width(m: &Metrics, area: Rect) -> f32 {
    m.em(PANEL_EM).min(area.w - 2.0 * m.gap(Space::Md)).max(0.0)
}

/// The buttons of a dialog laid out in a box `w` wide whose top-left corner is (0, 0): their rectangles in the order of `labels`, and the height
/// used. Side by side (the first at the left) when they fit, else one under the other with the last (the main one) on top.
pub(crate) fn lay_buttons(c: &mut dyn Canvas, m: &Metrics, w: f32, labels: &[String]) -> (Vec<Rect>, f32) {
    let sl = m.size(TypeRole::Label);
    let (bh, g) = (m.control_h().max(sl + 2.0 * m.gap(Space::Sm)), m.gap(Space::Sm));
    let widths: Vec<f32> = labels.iter().map(|l| m.em(EM_BUTTON).max(c.measure(sl, l, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs))).collect();
    let total: f32 = widths.iter().sum::<f32>() + g * labels.len().saturating_sub(1) as f32;
    if total <= w {
        let mut x = w - total;
        let rects = widths
            .iter()
            .map(|bw| {
                let r = Rect::new(x, 0.0, *bw, bh);
                x += bw + g;
                r
            })
            .collect();
        (rects, bh)
    } else {
        let n = labels.len();
        let rects = (0..n).map(|i| Rect::new(0.0, (n - 1 - i) as f32 * (bh + g), w, bh)).collect();
        (rects, n as f32 * bh + n.saturating_sub(1) as f32 * g)
    }
}
