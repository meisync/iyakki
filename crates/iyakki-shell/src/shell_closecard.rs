//! The shared Close card (F-SHELL-68). A tile that holds a draft or a running job answers `App::unsaved_work`; the header's Back, Home (both
//! through `app_may_leave`) and the tile's own Esc (a `Flow::Back` from `handle`) then open ONE question before the tile lets go:
//!
//! * Save (only when the tile can save, `Unsaved::can_save`): the tile saves through `App::save_work`, then it is left. A save that fails
//!   keeps the tile open and says why, so nothing is lost.
//! * Discard: the tile is left and its draft is gone.
//! * Keep working: the card closes and the tile stays as it was. Esc and `k` answer this too.
//!
//! Keys: `s` or Enter saves (when there is a Save), `d` discards, Esc or `k` keeps working; the buttons answer to a mouse and a touch.
//! A tile that has its own question (EDIT, CHAT's editor, DASH, the AI IDE: `leave_guard`) asks that one first and never answers
//! `unsaved_work`, so nobody is asked twice.
//!
//! To remove: delete this file, its two `mod` lines in shell.rs, `closecard` on the `Shell`, the `close_gate` calls in `app_may_leave` and
//! in the key path of an app, the `intercept` call and the `draw` call, and `App::unsaved_work` / `App::save_work` with `Unsaved`.

use super::*;
use crate::apps::Unsaved;
use crate::stale_stats::mark_stale;

pub(super) const SAVE: usize = 0x4D72;
pub(super) const DISCARD: usize = 0x4D73;
pub(super) const KEEP: usize = 0x4D74;

#[derive(Default)]
pub(super) struct CloseUi {
    /// The question that is up (None: no card).
    pub ask: Option<Unsaved>,
    /// F-SHELL-70: the card was opened by the Close button of pane `i`; after Save or Discard that pane is closed instead of left.
    pub then_close: Option<usize>,
}

impl Shell {
    /// A Close card is up.
    pub fn close_card_open(&self) -> bool {
        self.closecard.ask.is_some()
    }

    /// May the tile on screen be left now? A tile with something to lose opens the card and answers false; a clean tile answers true.
    /// A panic in the tile counts as nothing to lose (the tile is already gone).
    pub(super) fn close_gate(&mut self) -> bool {
        let cx = self.cx();
        let unsaved = match (&self.screen, &cx) {
            (Screen::App(app, _), Some(_cx)) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.unsaved_work())).unwrap_or(None),
            _ => None,
        };
        match unsaved {
            None => true,
            Some(u) => {
                iyakki_uikit::access::announce(&format!("{} is not saved. {}", u.what, if u.can_save { "Press s to save, d to discard, Escape to keep working." } else { "Press d to discard, Escape to keep working." }));
                self.closecard.ask = Some(u);
                mark_stale!(self);
                false
            }
        }
    }

    /// True when the card took the event (it takes every key and click while it is up).
    pub(super) fn close_intercept(&mut self, ev: &Event) -> bool {
        let Some(ask) = self.closecard.ask.clone() else { return false };
        if !matches!(self.screen, Screen::App(..)) {
            self.closecard.ask = None;
            return false;
        }
        #[derive(PartialEq)]
        enum A {
            Save,
            Discard,
            Keep,
        }
        let answer = match ev {
            Event::Key(Key::Char('s')) | Event::Key(Key::Enter) if ask.can_save => Some(A::Save),
            Event::Key(Key::Char('d')) => Some(A::Discard),
            Event::Key(Key::Esc) | Event::Key(Key::Char('k')) => Some(A::Keep),
            Event::Tab(SAVE) if ask.can_save => Some(A::Save),
            Event::Tab(DISCARD) => Some(A::Discard),
            Event::Tab(KEEP) => Some(A::Keep),
            Event::MouseDown(x, y) => match self.hits.iter().rev().find(|h| h.rect.contains(*x, *y)).map(|h| h.ev.clone()) {
                Some(Event::Tab(SAVE)) if ask.can_save => Some(A::Save),
                Some(Event::Tab(DISCARD)) => Some(A::Discard),
                Some(Event::Tab(KEEP)) => Some(A::Keep),
                _ => None,
            },
            // the heartbeat, the pointer moving and the Fn keys go on
            Event::Tick | Event::MouseMove(..) | Event::MouseUp(..) | Event::Fn(..) | Event::FocusAt(..) => return false,
            _ => None,
        };
        mark_stale!(self);
        match answer {
            Some(A::Keep) => {
                self.closecard.ask = None;
                self.closecard.then_close = None;
            }
            Some(A::Discard) => {
                self.closecard.ask = None;
                self.finish_leaving();
            }
            Some(A::Save) => {
                let cx = self.cx();
                let saved = match (&mut self.screen, cx) {
                    (Screen::App(app, _), Some(cx)) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.save_work(&cx))).unwrap_or_else(|_| Err("Saving failed.".into())),
                    _ => Err("Nothing to save.".into()),
                };
                self.closecard.ask = None;
                match saved {
                    Ok(()) => self.finish_leaving(),
                    Err(e) => {
                        self.closecard.then_close = None;
                        self.say(format!("Not saved, so the tile stays open: {e}"))
                    }
                }
            }
            None => {}
        }
        true
    }

    /// After Save or Discard: close the pane whose Close button asked, else leave the tile (F-SHELL-70).
    fn finish_leaving(&mut self) {
        match self.closecard.then_close.take() {
            Some(i) => self.ws_close(i),
            None => self.leave_app(),
        }
    }

    pub(super) fn draw_closecard(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        let Some(ask) = self.closecard.ask.clone() else { return };
        if self.lockui.active {
            return;
        }
        let area = R::new(0.0, 0.0, w as f32, h as f32);
        let p = crate::fx::modal(g, area, s, 560.0 * s, 260.0 * s, crate::fx::CYAN, false);
        g.text(p.x + 24.0 * s, p.y + 20.0 * s, 22.0 * s, TEXT, "Close this screen?", Face::Bold);
        let body = format!("{} is not saved yet.", ask.what);
        for (i, line) in g.wrap(16.0 * s, &body, Face::Sans, p.w - 48.0 * s).into_iter().enumerate() {
            g.text(p.x + 24.0 * s, p.y + 62.0 * s + i as f32 * 24.0 * s, 16.0 * s, MUTED, &line, Face::Sans);
        }
        let hint = g.fit(14.0 * s, if ask.can_save { "s saves, d discards, Esc keeps working." } else { "d discards, Esc keeps working." }, Face::Sans, p.w - 48.0 * s);
        g.text(p.x + 24.0 * s, p.y + 112.0 * s, 14.0 * s, DIM, &hint, Face::Sans);
        let buttons: Vec<(&str, usize)> = if ask.can_save { vec![("Save", SAVE), ("Discard", DISCARD), ("Keep working", KEEP)] } else { vec![("Discard", DISCARD), ("Keep working", KEEP)] };
        let n = buttons.len() as f32;
        let bw = ((p.w - 24.0 * s * 2.0 - 12.0 * s * (n - 1.0)) / n).min(180.0 * s);
        let y = p.y + p.h - 64.0 * s;
        for (i, (label, id)) in buttons.into_iter().enumerate() {
            let r = R::new(p.x + p.w - 24.0 * s - (bw + 12.0 * s) * (n - i as f32) + 12.0 * s, y, bw, 44.0 * s);
            let hot = g.hovered(r);
            let weight = if label == "Discard" { iyakki_uikit::ui::ERR } else { crate::fx::CYAN };
            let c = crate::fx::pill(g, r, s, weight, hot, true);
            let lw = g.text_width(16.0 * s, label, Face::Bold);
            g.text(r.x + (r.w - lw) / 2.0, r.y + (r.h - 16.0 * s) / 2.0 - s, 16.0 * s, c, label, Face::Bold);
            g.hit(r, Event::Tab(id), label);
        }
    }
}
