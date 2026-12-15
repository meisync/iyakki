//! The Bluetooth picker popup in the shell (owner 2026-12-12): the Devices list's Bluetooth row opens it (`iyakki_apps::btpick`) over whatever is open.
//! It takes every key and click while it is up. A pairing and a forget are the person's own taps and are audited by device name; the number of a
//! comparison and any code are never written down.

use super::*;
use crate::btpick::{self, BtPick, BtSource, Out};

/// Makes the machine's Bluetooth source (a test hands in a made-up one).
pub(super) type BtMaker = Box<dyn Fn() -> Box<dyn BtSource>>;

impl Shell {
    #[cfg(test)]
    pub(super) fn set_bt_source(&mut self, f: BtMaker) {
        self.bt_maker = Some(f);
    }

    /// Whether the popup is up.
    pub fn bt_pick_open(&self) -> bool {
        self.bt.is_some()
    }

    /// Open the popup: for administrators (the same rule as Settings -> Bluetooth), never on the sign-in screen or a remote session.
    pub(super) fn open_bt_pick(&mut self) {
        if self.bt.is_some() || self.wifi.is_some() || self.lbar.remote {
            return;
        }
        let Some(sess) = &self.session else { return };
        if !sess.policy.manage_settings {
            self.say("Only an administrator can change Bluetooth.".to_string());
            return;
        }
        let src: Box<dyn BtSource> = match &self.bt_maker {
            Some(f) => f(),
            None => Box::new(btpick::RealBtSource::new()),
        };
        let who = sess.user.clone();
        self.env.audit.record(&who, "bluetooth.picker", "");
        let mut pick = BtPick::open(src);
        pick.set_manage(true);
        self.bt = Some(pick);
        mark_stale!(self);
    }

    fn bt_done(&mut self, out: Out) {
        let who = self.session.as_ref().map_or("login screen".to_string(), |s| s.user.clone());
        match out {
            Out::None => {}
            Out::Close => {
                self.bt = None;
                mark_stale!(self);
            }
            Out::Paired(name) => {
                self.env.audit.record(&who, "bluetooth.pair", &name);
                self.devpop.invalidate();
                self.say_info(format!("{name} is paired."));
                mark_stale!(self);
            }
            Out::Forgot(name) => {
                self.env.audit.record(&who, "bluetooth.forget", &name);
                self.devpop.invalidate();
                mark_stale!(self);
            }
            Out::Settings => {
                self.bt = None;
                self.jump_to("settings", "tab:bluetooth");
                mark_stale!(self);
            }
        }
    }

    /// True when the popup took the event.
    pub(super) fn bt_intercept(&mut self, ev: &Event) -> bool {
        let Some(p) = self.bt.as_mut() else { return false };
        let out = match ev {
            Event::Tick => {
                let was_moving = p.animating();
                let o = p.tick();
                if was_moving || o != Out::None {
                    mark_stale!(self);
                }
                self.bt_done(o);
                return false;
            }
            Event::Key(k) => p.key(k),
            Event::Tab(n) if btpick::is_tab(*n) => p.tab(*n),
            Event::MouseMove(..) | Event::MouseUp(..) | Event::MouseDown(..) => return false,
            _ => Out::None,
        };
        mark_stale!(self);
        self.bt_done(out);
        true
    }

    pub(super) fn draw_bt_pick(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        if let Some(p) = self.bt.as_mut() {
            p.draw(g, w, h, s);
        }
    }
}
