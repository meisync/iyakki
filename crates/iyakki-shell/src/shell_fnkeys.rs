//! The shell's side of the media and Fn keys: what each key does, the on-screen display, held-key repeat, the radio keys that wait
//! for the kernel, the power card and applying the saved keyboard settings. The pure parts (key map, curves, backlight and
//! rfkill writers, drawing) are in `fnkeys.rs`.

use crate::stale_stats::mark_stale;
use super::*;
use crate::fnkeys::{self, FnKey, Osd, OsdKind, Radio, VolOp};
use iyakki_core_api::{LightKind, LightOp};

pub(crate) const NO_SOUND: &str = "No sound output";

impl Shell {
    fn fn_show(&mut self, o: Osd) {
        self.fnk.osd = Some(o);
        mark_stale!(self);
    }

    pub(super) fn fn_notice(&mut self, text: impl Into<String>) {
        let until = self.tick + fnkeys::OSD_TICKS;
        self.fn_show(Osd::notice(text, until));
    }

    /// True when the event was a media key or went to the power card.
    pub(super) fn handle_fn_event(&mut self, ev: &Event) -> bool {
        if let Event::Fn(key, down) = ev {
            // cloud mode: no Fn, volume, brightness or media key does anything (the power keys still do)
            if self.cloud.fn_keys_off && !matches!(key, FnKey::Power | FnKey::Sleep | FnKey::Lock | FnKey::SignOut) {
                return true;
            }
            // the power key again closes the card it opened
            if self.fnk.power_card && *down && matches!(key, FnKey::Power | FnKey::Sleep) {
                self.fnk.power_card = false;
                mark_stale!(self);
                return true;
            }
            self.handle_fn(*key, *down);
            return true;
        }
        if self.fnk.power_card {
            if let Event::Key(k) = ev {
                self.power_card_key(k);
                return true;
            }
        }
        false
    }

    fn handle_fn(&mut self, key: FnKey, down: bool) {
        // the bare Fn key only counts how long it is held (it cycles the Touch Bar strips); it never acts as a press
        if key == FnKey::Function {
            self.tbar_fn_key(down);
            return;
        }
        if !down {
            if key == FnKey::VoiceAssist {
                self.gv_release();
                return;
            }
            if self.fnk.held.is_some_and(|h| h.0 == key) {
                self.fnk.held = None;
            }
            return;
        }
        // the same key reported by two devices at once acts once
        if self.fnk.last_press.is_some_and(|(k, t)| k == key && self.tick.saturating_sub(t) <= 1) {
            return;
        }
        self.fnk.last_press = Some((key, self.tick));
        self.fnk.held = key.repeats().then_some((key, self.tick, self.tick));
        self.fn_act(key);
    }

    fn fn_act(&mut self, key: FnKey) {
        match key {
            FnKey::VolumeUp => self.fn_volume(VolOp::Up),
            FnKey::VolumeDown => self.fn_volume(VolOp::Down),
            FnKey::VolumeMute => self.fn_volume(VolOp::Mute),
            FnKey::MicMute => self.fn_notice("Microphone mute is not available yet"),
            // the screen's light is the core's to write (F-SDK-2330): the key asks, the core checks who asked, steps it and audits
            FnKey::BrightnessUp | FnKey::BrightnessDown => match self.core.host().backlight_step(LightKind::Panel, if key == FnKey::BrightnessUp { LightOp::Up } else { LightOp::Down }) {
                Ok(c) => {
                    let until = self.tick + fnkeys::OSD_TICKS;
                    self.fn_show(Osd::level(OsdKind::Brightness, c.fraction, until));
                }
                Err(e) => self.fn_notice(e),
            },
            FnKey::BrightnessAuto => self.fn_notice("Automatic brightness is not supported"),
            FnKey::KbdLightUp | FnKey::KbdLightDown | FnKey::KbdLightToggle => {
                let op = match key {
                    FnKey::KbdLightUp => LightOp::Up,
                    FnKey::KbdLightDown => LightOp::Down,
                    _ => LightOp::Toggle,
                };
                // the core remembers the level the light had before it went off (the toggle puts it back)
                match self.core.host().backlight_step(LightKind::Keyboard, op) {
                    Ok(c) => {
                        let until = self.tick + fnkeys::OSD_TICKS;
                        let mut o = Osd::level(OsdKind::KbdLight, c.fraction, until);
                        if c.value == 0 {
                            o.text = "Off".into();
                        }
                        self.fn_show(o);
                    }
                    Err(e) => self.fn_notice(e),
                }
            }
            FnKey::PlayPause | FnKey::Next | FnKey::Prev | FnKey::Stop => self.fn_media(key),
            FnKey::Power if self.session.is_some() && self.power_button_pressed(self.saver_now_ms()) => {}
            FnKey::Sleep | FnKey::Power => self.fn_power_card(),
            FnKey::RfKill | FnKey::Wlan | FnKey::Bluetooth => {
                let radio = match key {
                    FnKey::Wlan => Radio::Wifi,
                    FnKey::Bluetooth => Radio::Bluetooth,
                    _ => Radio::All,
                };
                // the kernel may switch the radio by itself (rfkill-input): wait a moment, and act only if nothing changed
                self.fnk.radio = Some(fnkeys::PendingRadio { radio, at: self.tick + 4, before: fnkeys::radio_snapshot(&self.core.host().radio_switches()) });
            }
            FnKey::SwitchVideo => self.fn_notice("Display mode key: IYAKKI uses the screen as it is"),
            FnKey::Print => {
                if self.session.is_some() && self.clip.is_none() {
                    self.start_shot();
                }
            }
            FnKey::Lock => self.lock_key(),
            FnKey::Saver => self.start_screen_saver(None),
            FnKey::SignOut => self.signout_ask(),
            FnKey::VoiceAssist => self.gv_press(),
            FnKey::AppSwitcher => self.apptree_toggle(),
            // the accessibility chords are taken earlier (`shell_access.rs`) and never get here
            FnKey::ScreenReader | FnKey::AccessNext | FnKey::AccessPrev | FnKey::AccessActivate | FnKey::AccessRepeat => {}
            // counted by handle_fn (held, it cycles the Touch Bar strips)
            FnKey::Function => {}
            FnKey::Calc => self.fn_notice("There is no calculator app yet"),
            FnKey::Homepage => {
                let allowed = self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Browser));
                if allowed && matches!(self.screen, Screen::Launcher) {
                    self.open(PApp::Browser);
                    mark_stale!(self);
                } else if allowed && !matches!(self.screen, Screen::App(_, PApp::Browser)) {
                    self.fn_notice("Return to the launcher to open the browser");
                }
            }
        }
    }

    pub(super) fn fn_volume(&mut self, op: VolOp) {
        self.fn_volume_with(|s| fnkeys::volume_apply(s, op));
    }

    /// Change IYAKKI's one master volume and show the bar, whatever moved it (a key, the top bar's speaker, its wheel or slider).
    pub(super) fn fn_volume_with(&mut self, f: impl FnOnce(&mut iyakki_shared::audioout::SoundSettings)) {
        if !self.fnk.sound_probe.unwrap_or_else(|| fnkeys::sound_present(&*self.core)) {
            return self.fn_notice(NO_SOUND);
        }
        match self.env.services.update_sound(f) {
            Ok(now) => {
                let until = self.tick + fnkeys::OSD_TICKS;
                self.devpop.invalidate(); // the volume in the top bar's Devices popover follows
                // the level is saved either way; say when no control moves the sound yet instead of showing a bar that lies
                match self.core.sound().volume_note() {
                    Some(note) => self.fn_notice(note),
                    None => self.fn_show(Osd::volume(&now, until)),
                }
            }
            Err(e) => self.say(e),
        }
    }

    fn fn_media(&mut self, key: FnKey) {
        let cx = self.cx();
        if let (Screen::App(app, _), Some(cx)) = (&mut self.screen, &cx) {
            if app.media_key(key, cx) {
                let radio = &self.env.radio();
                let t = match key {
                    FnKey::PlayPause if radio.is_paused() => "Paused",
                    FnKey::PlayPause => "Play / pause",
                    FnKey::Next => "Next",
                    FnKey::Prev => "Previous",
                    _ => "Stopped",
                };
                self.fn_notice(t);
                return;
            }
        }
        // the radio plays on in the background: it answers when no open app took the key
        let radio = &self.env.radio();
        let t = match key {
            FnKey::PlayPause if radio.resume() => "Radio playing",
            FnKey::PlayPause if radio.is_active() => if radio.pause() { "Radio paused" } else { "Radio is connecting" },
            FnKey::Stop if radio.is_active() => {
                radio.stop();
                "Radio stopped"
            }
            FnKey::Next | FnKey::Prev if radio.is_active() => "Open Radio to change the station",
            _ => "Nothing is playing",
        };
        self.fn_notice(t);
    }

    /// May this session use Power (the card, the `p` key, the bar's button)? The account's `power` permission, or anyone signed in at the
    /// machine's own screen: the login screen has Power with no password because someone at the machine can pull the plug anyway, so a
    /// plain user after sign-in gains nothing from being refused. A remote (browser, cloud) session keeps the permission.
    pub(crate) fn may_power(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.policy.power || !self.lbar.remote)
    }

    pub(super) fn fn_power_card(&mut self) {
        let allowed = self.may_power();
        if self.session.is_none() {
            // the login and setup screens of the local console have a power card of their own; a remote session never does
            if self.on_auth_screen() && !self.lbar.remote {
                self.open_login_power();
                return;
            }
            return self.fn_notice("Sign in to use the power menu");
        }
        if !allowed {
            return self.fn_notice("This account may not shut down the computer");
        }
        self.fnk.power_card = true;
        mark_stale!(self);
    }

    /// The power card never acts on its own: a choice is needed (y off, r restart, anything else closes it).
    fn power_card_key(&mut self, k: &Key) {
        let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
        match k {
            Key::Char('y') | Key::Char('o') => {
                self.fnk.power_card = false;
                self.env.audit.record(&user, "power.off", "power key");
                self.env.host.power_off();
            }
            Key::Char('r') => {
                self.fnk.power_card = false;
                self.env.audit.record(&user, "power.reboot", "power key");
                self.env.host.reboot();
            }
            Key::Char('s') if self.env.host.can_sleep() => {
                self.fnk.power_card = false;
                self.sleep_now(&user, "power key");
            }
            Key::Char('l') if self.session.is_some() => {
                self.fnk.power_card = false;
                self.lock_now(&user, "power key");
            }
            _ => self.fnk.power_card = false,
        }
        mark_stale!(self);
    }

    /// Lock (`shell_lock.rs`): the screen asks for the password and the personal vault closes; the person stays signed in.
    pub(super) fn lock_now(&mut self, user: &str, detail: &str) {
        self.env.audit.record(user, "power.lock", detail);
        // the screen locks and the person stays signed in; a guest has no password to lock with, so for them it signs out
        if !self.lock_screen("power menu") {
            self.sign_out();
        }
        mark_stale!(self);
    }

    /// Sleep: lock the screen first (apps and runs go on; a guest, who has no password, is signed out), audit it, then suspend. The
    /// call returns after the machine wakes, and the lock screen (or the sign-in screen) is what is showing.
    pub(super) fn sleep_now(&mut self, user: &str, detail: &str) {
        if self.session.is_some() && !self.lock_screen("sleep") {
            self.sign_out();
        }
        mark_stale!(self);
        // the microphone, the camera, screen capture, the wake listener and every sound stop before the machine sleeps (D-SESSION-END, KI-1022)
        self.end_session(user, iyakki_shared::sessionend::Why::Suspend, true);
        self.env.audit.record(if user.is_empty() { "login screen" } else { user }, "power.sleep", detail);
        self.env.host.sleep();
    }

    /// Every heartbeat: the display's time, a held key's repeat, the radio keys waiting for the kernel, the saved settings.
    pub(super) fn fn_tick(&mut self) {
        self.apptree_tick();
        if self.fnk.osd.as_ref().is_some_and(|o| o.until <= self.tick) {
            self.fnk.osd = None;
            mark_stale!(self);
        }
        if let Some((key, since, last)) = self.fnk.held {
            let (delay_ms, period_ms) = crate::input::current_repeat().unwrap_or((250, 33));
            let ticks = |ms: u32| (ms as u64).div_ceil(33);
            // a key held for more than ten seconds has lost its release (device unplugged)
            if self.tick - since > 300 {
                self.fnk.held = None;
            } else if self.tick - since >= ticks(delay_ms).max(8) && self.tick - last >= ticks(period_ms).max(3) {
                self.fnk.held = Some((key, since, self.tick));
                self.fn_act(key);
            }
        }
        if let Some(p) = self.fnk.radio.clone().filter(|p| self.tick >= p.at) {
            self.fnk.radio = None;
            let switches = self.core.host().radio_switches();
            let text = if fnkeys::radio_snapshot(&switches) != p.before { iyakki_core_api::radio_notice(&switches, p.radio) } else { self.core.host().radio_toggle(p.radio).unwrap_or_else(|e| e) };
            self.fn_notice(text);
        }
        // a change made by chat in the core (the settings are the core's): looked for every second, then written at once, not at the next ten seconds (F-SDK-1782)
        let changed_elsewhere = self.tick >= 3 && self.tick % 30 == 0 && self.fnk.synced_keyboard.as_ref().is_some_and(|last| self.env.settings().lock().map(|s| &s.get().keyboard != last).unwrap_or(false));
        if self.tick >= 3 && (changed_elsewhere || self.fnk.synced.is_none_or(|t| self.tick - t >= 300)) {
            self.fnk.synced = Some(self.tick);
            self.fn_sync_keyboard();
        }
    }

    /// Write the saved keyboard settings to the kernel (the Apple keyboard modes, the key repeat). Repeated every ten seconds,
    /// which also catches a driver that loads later; it writes only what differs.
    pub(super) fn fn_sync_keyboard(&mut self) {
        let k = self.env.settings().lock().map(|s| s.get().keyboard.clone()).unwrap_or_default();
        self.fnk.synced_keyboard = Some(k.clone());
        match iyakki_apps::agent().keyboard_apple().apply_saved(&k) {
            Ok(done) => done.iter().for_each(|d| log::info!("keyboard: {d}")),
            Err(e) => log::warn!("keyboard: {e}"),
        }
        if let Some((d, p)) = k.repeat() {
            crate::input::request_repeat(d, p);
        }
        let (tap, _) = k.trackpad();
        crate::input::request_touchpad(tap);
        crate::input::request_three_finger_drag(k.three_finger_drag_on());
        crate::input::request_home_swipe(k.home_swipe_on(), k.home_swipe_fingers_n());
        crate::input::request_touch_multi_swipe(k.touch_multi_swipe_on());
        let (mouse, pad) = k.pointer_speeds();
        crate::input::request_pointer_speed(mouse, pad);
        crate::scrolleng::request_config(crate::fnkeys::scroll_config(k.scroll()));
        crate::inputprofile::refresh(&k); // the Apple devices the kernel lists decide Automatic
    }
}

// ---- the login screens' top bar and power card (`loginbar.rs`)
impl Shell {
    pub(super) fn on_auth_screen(&self) -> bool {
        matches!(self.screen, Screen::Login(_) | Screen::Setup(_))
    }

    /// Open the card (local console, nobody signed in). Refused on a remote session.
    pub(super) fn open_login_power(&mut self) {
        if self.lbar.remote || self.session.is_some() || !self.on_auth_screen() {
            return;
        }
        self.lbar.card = Some(0);
        mark_stale!(self);
    }

    /// True when the event belonged to the power card (opening it, moving in it, choosing or closing it).
    pub(super) fn login_power_event(&mut self, ev: &Event) -> bool {
        if self.lbar.card.is_none() {
            // Ctrl+P opens it; on a remote session it is just another key for the form
            if matches!(ev, Event::Key(Key::Ctrl(c)) if *c == crate::loginbar::POWER_KEY) && !self.lbar.remote {
                self.open_login_power();
                return true;
            }
            return false;
        }
        let Some(sel) = self.lbar.card else { return false };
        let sleepable = self.env.host.can_sleep();
        let n = if sleepable { 4 } else { 3 }; // Power off, Restart, [Sleep], Cancel
        let Event::Key(k) = ev else { return true }; // the pointer moving and the heartbeat leave it open
        mark_stale!(self);
        let choice = match k {
            Key::Left | Key::Up | Key::BackTab => {
                self.lbar.card = Some((sel + n - 1) % n);
                return true;
            }
            Key::Right | Key::Down | Key::Tab => {
                self.lbar.card = Some((sel + 1) % n);
                return true;
            }
            Key::Enter | Key::Char('y') => sel,
            Key::Char('o') => 0,
            Key::Char('r') => 1,
            Key::Char('s') if sleepable => 2,
            // Esc and any other key close it without acting
            _ => n - 1,
        };
        self.lbar.card = None;
        if choice == n - 1 {
            return true;
        }
        if choice == 2 && sleepable {
            self.login_sleep_act();
        } else {
            self.login_power_act(choice == 1);
        }
        true
    }

    /// Power off or restart from the login screen: audited as "login screen", refused on a remote session, and says so when
    /// the host cannot do it.
    fn login_power_act(&mut self, restart: bool) {
        if self.lbar.remote || self.session.is_some() {
            log::warn!("login power: refused (remote session or signed in)");
            return;
        }
        if !self.env.host.can_power() {
            self.say(crate::loginbar::CANNOT);
            return;
        }
        self.env.audit.record("login screen", if restart { "power.reboot" } else { "power.off" }, "");
        if restart {
            self.env.host.reboot();
        } else {
            self.env.host.power_off();
        }
    }

    /// Sleep from the login screen (nobody is signed in, so there is nothing to lock): audited as "login screen".
    fn login_sleep_act(&mut self) {
        if self.lbar.remote || self.session.is_some() {
            log::warn!("login sleep: refused (remote session or signed in)");
            return;
        }
        self.sleep_now("", "");
    }

    /// The bar's slow work, every heartbeat: read the machine for the network and battery chips while a login screen shows.
    pub(super) fn login_bar_tick(&mut self) {
        if !self.on_auth_screen() || self.lbar.remote || self.session.is_some() {
            return;
        }
        // tests never look at the real machine
        if cfg!(test) && self.devprobe.is_none() {
            return;
        }
        if self.devpop.wants_refresh_idle() {
            let p = self.dev_probe();
            self.devpop.refresh_in_background(&p);
        }
        if self.devpop.take_fresh() {
            mark_stale!(self);
        }
    }

    pub(super) fn draw_login_bar(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        self.lbar.last.clear();
        self.lbar.power_rect = None;
        if !self.on_auth_screen() || self.lbar.remote || self.session.is_some() {
            self.lbar.card = None;
            return;
        }
        let snap = self.devpop.snapshot();
        let bar = crate::loginbar::Bar {
            host: self.env.hostname.clone(),
            net: crate::loginbar::network_chip(snap.as_ref()),
            battery: crate::loginbar::battery_chip(snap.as_ref()),
            time: clock_time_text(&self.clock),
            date: self.clock.date_text(),
        };
        let placed = crate::loginbar::draw(g, w, s, &bar, true);
        self.lbar.power_rect = placed.iter().find(|(c, _)| *c == crate::loginbar::Chip::Power).map(|(_, r)| *r);
        self.lbar.last = placed;
        if let Some(sel) = self.lbar.card {
            let can = self.env.host.can_power();
            crate::loginbar::draw_card(g, w, h, s, sel, can, self.env.host.can_sleep());
        }
    }
}
