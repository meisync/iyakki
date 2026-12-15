//! The Wi-Fi picker popup on the screen (KI-5974): the sign-in screen's "Join Wi-Fi" button, the Devices list's Wi-Fi row, and Settings -> Network's
//! "Look for Wi-Fi" all open the same popup (`iyakki_apps::wifipick`) over whatever is open. The popup takes every key and click while it is up.
//! The password goes to the Wi-Fi source only; the audit line names the network, never the password.

use super::*;
use crate::wifipick::{self, Out, WifiPick, WifiSource};

/// Makes the machine's Wi-Fi source (a test hands in a made-up one).
pub(super) type WifiMaker = Box<dyn Fn() -> Box<dyn WifiSource>>;

impl Shell {
    /// Tests: the source the popup uses instead of the machine's own Wi-Fi.
    #[cfg(test)]
    pub(super) fn set_wifi_source(&mut self, f: WifiMaker) {
        self.wifi_maker = Some(f);
    }

    /// Whether the popup is up.
    pub fn wifi_pick_open(&self) -> bool {
        self.wifi.is_some()
    }

    /// Open the popup. Signed in, it is for administrators (the same rule as Settings -> Network); on the sign-in screen anyone at the console may
    /// join a network (the owner's request: a computer with no network must be able to get one before the first sign-in). Never on a remote session.
    pub(super) fn open_wifi_pick(&mut self) {
        if self.wifi.is_some() || self.lbar.remote {
            return;
        }
        if let Some(sess) = &self.session {
            if !sess.policy.manage_settings {
                self.say("Only an administrator can change the network.".to_string());
                return;
            }
        } else if !self.on_auth_screen() {
            return;
        }
        let src: Box<dyn WifiSource> = match &self.wifi_maker {
            Some(f) => f(),
            None => Box::new(wifipick::RealWifiSource::new()),
        };
        let who = self.session.as_ref().map_or("login screen".to_string(), |s| s.user.clone());
        self.env.audit.record(&who, "wifi.picker", "");
        let mut pick = WifiPick::open(src);
        pick.set_manage(self.session.is_some());
        self.wifi = Some(pick);
        mark_stale!(self);
    }

    fn wifi_done(&mut self, out: Out) {
        match out {
            Out::None => {}
            Out::Close => {
                self.wifi = None;
                mark_stale!(self);
            }
            Out::Forgot(ssid) => {
                // the popup stays open; the person's own tap on a saved network is audited by name
                let who = self.session.as_ref().map_or("login screen".to_string(), |s| s.user.clone());
                self.env.audit.record(&who, "wifi.forget", &ssid);
                self.devpop.invalidate();
                mark_stale!(self);
            }
            Out::Settings => {
                self.wifi = None;
                self.jump_to("settings", "tab:network");
                mark_stale!(self);
            }
            Out::Joined(ssid) => {
                self.wifi = None;
                let who = self.session.as_ref().map_or("login screen".to_string(), |s| s.user.clone());
                self.env.audit.record(&who, "wifi.join", &ssid);
                self.devpop.invalidate();
                self.say_info(format!("Joined {ssid}."));
                mark_stale!(self);
            }
        }
    }

    /// True when the popup (or the sign-in screen's button) took the event.
    pub(super) fn wifi_intercept(&mut self, ev: &Event) -> bool {
        if self.wifi.is_none() {
            if matches!(ev, Event::Tab(n) if *n == wifipick::TAB_OPEN) && self.session.is_none() && self.on_auth_screen() {
                self.open_wifi_pick();
                return true;
            }
            return false;
        }
        let Some(p) = self.wifi.as_mut() else { return false };
        let out = match ev {
            Event::Tick => {
                let was_moving = p.animating();
                let o = p.tick();
                // a frame only while the spinner turns (or the heartbeat just ended it): a resting list redrew ~27 times a second
                if was_moving || o != wifipick::Out::None {
                    mark_stale!(self);
                }
                self.wifi_done(o);
                return false;
            }
            Event::Key(k) => p.key(k),
            Event::Tab(n) if wifipick::is_tab(*n) => p.tab(*n),
            Event::Paste(t) => {
                p.paste(t);
                Out::None
            }
            // the click is found by the regions the popup drew (`click_inner`), which then dispatch the popup's own `Tab` ids back here
            Event::MouseMove(..) | Event::MouseUp(..) | Event::MouseDown(..) => return false,
            _ => Out::None,
        };
        mark_stale!(self);
        self.wifi_done(out);
        true
    }

    /// The sign-in screen's one button, next to the status: only when a Wi-Fi adapter exists and nothing is connected.
    pub(super) fn draw_wifi_offer(&mut self, g: &mut Gfx, s: f32) {
        if self.session.is_some() || !self.on_auth_screen() || self.lbar.remote || self.wifi.is_some() || self.lbar.card.is_some() {
            return;
        }
        if !wifipick::join_offer(self.devpop.snapshot().as_ref()) {
            return;
        }
        let s = s.max(0.85);
        g.button(10.0 * s, crate::loginbar::bar_h(s) + 8.0 * s, 13.0 * s, "Join Wi-Fi", crate::fx::CYAN, Event::Tab(wifipick::TAB_OPEN));
    }

    pub(super) fn draw_wifi_pick(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        if let Some(p) = self.wifi.as_mut() {
            p.draw(g, w, h, s);
        }
    }
}
