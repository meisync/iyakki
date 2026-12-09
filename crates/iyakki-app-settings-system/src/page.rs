//! The little frame every panel of the area shares: a scrolling page whose buttons are registered while it is drawn (one action number each), and
//! the one modal (a form with masked fields, or a yes/no question) that sits over it. A panel keeps its own state in a second struct, so the closure
//! that draws the page and the frame it draws in are separate fields. Nothing here reads the machine.

use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::{ButtonRow, FooterButton, FooterRole, Panel};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;

use crate::draw::{Ink, Tone};

const A_SCROLL: u32 = 100;
const A_MODAL: u32 = 2000;
const A_CANCEL: u32 = 2190;
const A_LIST: u32 = 2200;
const A_DYN: u32 = 3000;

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
        let Some(s) = self.scroll.as_mut() else { return None };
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
    /// A form, question or search list was turned down.
    No(K),
    /// F-SDK-524: a row of a search list was chosen (its id).
    Picked(K, String),
}

/// F-SDK-524: a search list (a typed word narrows it): the SDK has no select widget, so it is a [`ListView`] in a dialog-looking modal, as the Models area
/// does. To remove: delete this struct, the `Pick` arm of `Modal` and the `pick*` methods.
struct Chooser {
    title: String,
    list: ListView,
}

enum Modal {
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
    /// The ids of the rows the open search list shows (empty when none is open).
    pub fn pick_rows(&self) -> Vec<String> {
        match &self.cur {
            Some((_, Modal::Pick(c))) => c.list.rows().into_iter().map(|i| c.list.items()[i].id.clone()).collect(),
            _ => Vec::new(),
        }
    }
    /// Open a search list: `(id, label)` rows.
    pub fn pick(&mut self, k: K, title: &str, rows: &[(String, String)]) {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.set_items(rows.iter().map(|(id, l)| Item::new(id, l)).collect());
        self.cur = Some((k, Modal::Pick(Chooser { title: title.to_string(), list })));
    }
    /// Open a search list of ready items (headings, a detail at the right); `current` is the chosen one. A typed word narrows it.
    pub fn pick_items(&mut self, k: K, title: &str, items: Vec<Item>, current: Option<&str>) {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.style = iyakki_ui_sdk::listview::ListStyle::Cards;
        list.set_items(items);
        if let Some(c) = current {
            list.pick.choose(c);
            list.cursor_to(c);
        }
        self.cur = Some((k, Modal::Pick(Chooser { title: title.to_string(), list })));
    }
    pub fn open_form(&mut self, k: K, f: ModalForm) {
        self.cur = Some((k, Modal::Form(f)));
    }
    pub fn ask(&mut self, k: K, title: &str, message: &str, yes: &str, danger: bool) {
        self.cur = Some((k, Modal::Ask(Dialog::ask(A_MODAL, title, message, yes, danger))));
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
        }
    }
    pub fn draw(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        match &mut self.cur {
            Some((_, Modal::Pick(c))) => {
                let area = Rect::new(0.0, 0.0, w, h);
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
            Some((_, Modal::Form(f))) => f.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h)),
            Some((_, Modal::Ask(d))) => d.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h)),
            None => {}
        }
    }
}
