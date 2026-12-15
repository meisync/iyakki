//! The little frame every panel of the area shares: a scrolling page whose buttons are registered while it is drawn (one action number each), and
//! the one modal (a form with masked fields, or a yes/no question) that sits over it. A panel keeps its own state in a second struct, so the closure
//! that draws the page and the frame it draws in are separate fields. Nothing here reads the machine.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;

use crate::draw::Ink;

const A_SCROLL: u32 = 100;
const A_MODAL: u32 = 2000;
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
    /// A form or question was turned down.
    No(K),
}

enum Modal {
    Form(ModalForm),
    Ask(Dialog),
}

/// The one modal over the page.
pub struct Modals<K: Copy> {
    cur: Option<(K, Modal)>,
    /// The file chooser a Browse button opens (when the host gave the panels the person's files).
    pick: iyakki_settings_panel::pick::Pick,
}

impl<K: Copy> Default for Modals<K> {
    fn default() -> Self {
        Modals { cur: None, pick: Default::default() }
    }
}

impl<K: Copy> Modals<K> {
    pub fn is_open(&self) -> bool {
        self.cur.is_some()
    }
    pub fn open_form(&mut self, k: K, f: ModalForm) {
        self.cur = Some((k, Modal::Form(f)));
    }
    pub fn ask(&mut self, k: K, title: &str, message: &str, yes: &str, danger: bool) {
        self.cur = Some((k, Modal::Ask(Dialog::ask(A_MODAL, title, message, yes, danger))));
    }
    /// The open form, if a form (not a question) is open.
    pub fn form(&self) -> Option<&ModalForm> {
        match &self.cur {
            Some((_, Modal::Form(f))) => Some(f),
            _ => None,
        }
    }
    /// The open form with its kind, to refresh suggestions while the person types.
    pub fn form_mut(&mut self) -> Option<(K, &mut ModalForm)>
    where
        K: Copy,
    {
        match &mut self.cur {
            Some((k, Modal::Form(f))) => Some((*k, f)),
            _ => None,
        }
    }
    /// Show a form again (a refused answer: the form carries the reason).
    pub fn reopen(&mut self, k: K, mut f: ModalForm, error: &str) {
        f.set_error(Some(error));
        self.cur = Some((k, Modal::Form(f)));
    }
    /// Give the event to the open modal: what it answered, if it did.
    pub fn feed(&mut self, ev: &UiEvent) -> Out<K> {
        if self.pick.active() {
            if let iyakki_settings_panel::pick::PickOut::Chosen(i, path) = self.pick.feed(ev) {
                if let Some((_, Modal::Form(f))) = self.cur.as_mut() {
                    f.set_value(i, &path);
                }
            }
            return Out::None;
        }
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
                    // F-SDK-870: a finger's drag and the bar of a long form scroll it, as they scroll a dialog's body
                    UiEvent::Gesture(g) => {
                        f.gesture(g);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    UiEvent::Pointer(p) => {
                        f.pointer(p);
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
                    FormEvent::Browse(i) => {
                        // the chooser when the host gave the person's files; else the person types the path
                        self.pick.begin(&f.label_of(i), &f.value(i), i);
                        self.cur = Some((k, Modal::Form(f)));
                        Out::None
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
        }
    }
    pub fn draw(&self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        match &self.cur {
            Some((_, Modal::Form(f))) => f.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h)),
            Some((_, Modal::Ask(d))) => d.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h)),
            None => {}
        }
        self.pick.draw(canvas, &th, &m);
    }
}
