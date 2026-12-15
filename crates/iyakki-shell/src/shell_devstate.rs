//! The shell's side of `iyakki dev state` and `iyakki dev input click`: while a paired computer is asking (the device sets "wanted" for a
//! few seconds at a time, and only while developer mode is on), the frame is drawn with text capture on and handed over with the click
//! regions and the text fields. The safety rules (secret fields, private apps, credentials, limits) are applied by
//! `iyakki_shared::devmode_state::build`, not here.

use crate::stale_stats::mark_stale;
use super::*;
use iyakki_shared::devmode_state::{self as state, Raw, RawField, Rect};

impl Shell {
    /// A frame is about to be drawn: switch text capture on when a computer asked, and say the shell is alive.
    pub(super) fn dev_state_begin(&self, g: &mut Gfx) -> bool {
        let dir = self.env.data_dir();
        state::heartbeat(dir);
        let want = state::wanted(dir);
        g.text_cap = want.then(Vec::new);
        g.widget_cap = want.then(Vec::new);
        want
    }

    /// The frame is drawn (`self.hits` and `self.fields` are this frame's): hand it over.
    pub(super) fn dev_state_end(&self, g: &mut Gfx) {
        // F-DEV-26: letters drawn one at a time are joined here too, so a UI program that was patched gives whole texts to a core that was not
        let texts = state::coalesce(&g.text_cap.take().unwrap_or_default());
        let (app, page) = match &self.screen {
            Screen::Launcher => ("Home".to_string(), String::new()),
            Screen::Login(_) => ("Sign in".to_string(), String::new()),
            Screen::Setup(_) => ("Setup".to_string(), String::new()),
            Screen::HwCheck(_) => ("Hardware check".to_string(), String::new()),
            Screen::PowerMenu => ("Power menu".to_string(), String::new()),
            Screen::App(a, _) => (a.title().to_string(), a.page()),
        };
        let r = |x: &R| Rect { x: x.x, y: x.y, w: x.w, h: x.h };
        let mut fields: Vec<RawField> = self.fields.iter().map(|f| RawField { rect: r(&f.rect), focused: f.focused, secret: f.secret }).collect();
        // An SDK app draws its own fields and only says `wants_keyboard`: report that as the focus (KI-5600), without a position.
        if let Screen::App(a, _) = &self.screen {
            if a.wants_keyboard() && !fields.iter().any(|f| f.focused) {
                fields.push(RawField { rect: Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }, focused: true, secret: false });
            }
        }
        let raw = Raw {
            app,
            page,
            size: (g.pm_mut().width(), g.pm_mut().height()),
            texts,
            hits: self.hits.iter().map(|h| (h.label.clone(), r(&h.rect))).collect(),
            fields,
            // F-DEV-26: what the SDK app said its regions are (role, state, value), kept only while a computer asks
            widgets: g.widget_cap.take().unwrap_or_default().into_iter().take(state::MAX_HITS).map(|w| state::RawWidget { rect: r(&w.rect), name: w.name, role: w.role.to_string(), state: w.state, value: w.value }).collect(),
        };
        state::publish(self.env.data_dir(), &raw);
    }

    /// A computer asked for the state or a picture (developer mode only) while the screen saver or the black screen covers the desktop: end it,
    /// like the first input would. Without this the saver's own frames never go through the capture, so `iyakki dev state` and `dev screenshot`
    /// time out on any machine nobody has touched for the idle minutes (found on the Mac mini, 2026-11-09).
    pub(super) fn dev_wake_for_capture(&mut self) {
        if self.dev_capture_asked() && self.screen_stage().covers() {
            self.saver_touch_wake();
        }
    }

    /// Is a paired computer asking for the state or a picture of the screen right now?
    pub(super) fn dev_capture_asked(&self) -> bool {
        state::wanted(self.env.data_dir()) || self.env.screen().wanted(iyakki_shared::devmode::SCREEN_ANY) || crate::devgesture::shot_wanted(std::time::Instant::now()).is_some()
    }

    /// The lock screen was drawn: hand a computer that is asking the lock card and nothing else (state "Locked screen", the card's texts,
    /// no click regions), so a locked device answers instead of timing out. The screen stays locked.
    pub(super) fn dev_locked_answer(&mut self, g: &mut Gfx, want: bool) {
        if want {
            let texts = g.text_cap.take().unwrap_or_default();
            let raw = Raw { app: "Locked screen".to_string(), page: String::new(), size: (g.pm_mut().width(), g.pm_mut().height()), texts, hits: Vec::new(), fields: Vec::new(), widgets: Vec::new() };
            state::publish(self.env.data_dir(), &raw);
        }
        let svc = &self.env.services;
        if svc.screen().wanted(iyakki_shared::devmode::SCREEN_ANY) {
            svc.screen().serve_frame(iyakki_shared::devmode::SCREEN_ANY, Some(iyakki_shared::screencap::Frame { w: g.pm_mut().width(), h: g.pm_mut().height(), rgba: g.capture_rgba() }));
        }
    }

    /// Every beat: while a computer is asking, the picture is redrawn so a fresh frame is there to hand over.
    pub(super) fn dev_state_tick(&mut self) {
        state::heartbeat(self.env.data_dir());
        if state::wanted(self.env.data_dir()) {
            mark_stale!(self);
        }
    }
}
