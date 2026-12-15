//! The lock screen: the screen is covered by a password prompt for the person who is signed in, who is not signed out. Their apps and
//! runs go on behind it; their personal vault is closed and stays closed until the password is typed (the same account check as the
//! sign-in screen, with the same throttling, and `Services::unlock_user_vault`: nothing new in how a password is checked). The password
//! is never logged, audited or kept: the field is wiped after every attempt.
//!
//! When it locks: Super+L (or KEY_SCREENLOCK), Lock on the Power menu and the power key's card, the assistant's `lock_screen`, Settings
//! -> Lock now, when the computer goes to sleep, and after the person's idle minutes (Settings -> Display & sound -> Screen saver; off
//! until chosen). The idle count restarts while music or video plays, an approval waits or a dialog is open (the screen saver's own list
//! of what keeps the screen on), so the lock never appears under something the person is watching. A guest has no password: for a guest
//! Lock signs out, as before. A person who is not signed in sees the normal sign-in screen, unchanged.
//!
//! How the pieces meet: [`Shell::handle_awake`] asks [`Shell::lock_intercept`] first (while locked every key, click and touch goes to
//! the prompt, none reaches an app; heartbeats still run, so work in the background goes on), [`Shell::render`] draws
//! [`Shell::lock_render`] instead of the desktop, and the screen saver's heartbeat calls [`Shell::lock_tick`].

use crate::stale_stats::mark_stale;
use super::*;
use iyakki_shared::lockscreen::{self, LockConfig};

pub(super) struct LockUi {
    pub(super) active: bool,
    pub(super) form: Form,
    user: String,
    /// The vault was open when the screen locked (so a failure to open it again is worth saying).
    vault_was_open: bool,
    cfg: LockConfig,
    cfg_for: Option<String>,
    cfg_at: Option<u64>,
    /// The last time something kept the screen on (the idle count for the automatic lock starts again from there), in saver ms.
    kept_ms: u64,
    /// The Background line (F-IDE-102): counts of the person's work in the core, nothing else; empty when there is none to say.
    bg: String,
    /// The tick of the last read of it.
    bg_at: Option<u64>,
}

impl Default for LockUi {
    fn default() -> LockUi {
        LockUi { bg: String::new(), bg_at: None, active: false, form: LockUi::fresh_form(), user: String::new(), vault_was_open: false, cfg: LockConfig::default(), cfg_for: None, cfg_at: None, kept_ms: 0 }
    }
}

impl LockUi {
    fn fresh_form() -> Form {
        Form { fields: vec![TextField::new("Password", true)], focus: 0, error: None }
    }
}

impl Shell {
    pub fn is_locked(&self) -> bool {
        self.lockui.active
    }

    /// Lock the screen of the signed-in person. False when there is nothing to lock (nobody signed in) or the person has no password
    /// (a guest); the caller then signs out.
    pub fn lock_screen(&mut self, why: &str) -> bool {
        let Some(s) = self.session.as_ref() else { return false };
        if s.role == iyakki_sec::policy::Role::Guest {
            return false;
        }
        if self.lockui.active {
            return true;
        }
        let user = s.user.clone();
        // a password shown with the eye is hidden again when the screen locks
        iyakki_uikit::eye::hide_all();
        self.env.audit.record(&user, "lock", why);
        self.tell_apps_session(&user, "locked");
        // microphone, camera and screen capture stop with the lock; playback goes on (D-SESSION-END)
        self.end_session(&user, iyakki_shared::sessionend::Why::Lock, false);
        let vault_was_open = self.env.vault().user_vault_unlocked(&user);
        self.env.services.lock_user_vault(&user);
        // an encrypted home folder closes with the screen when the person chose that (F-STORE-05)
        let _ = iyakki_enchome::EncHome::on_screen_lock_if_any(self.env.data_dir(), &user);
        // a browser engine that holds the open profile lets it go before the data is sealed (KI-742)
        if iyakki_shared::profilepolicy::Policy::load(self.env.data_dir(), &user).lock_seal {
            self.apps_let_go_for_lock();
        }
        // protected browser data is sealed with the screen when the person chose that (F-VAULT-08)
        match iyakki_apps::agent().profile_lock().on_screen_lock(self.env.data_dir(), &user) {
            Ok(true) => self.env.audit.record(&user, "browser.data.sealed", "screen lock"),
            Ok(false) => {}
            Err(e) => self.env.audit.record(&user, "browser.data.seal.failed", &format!("screen lock: {e}")),
        }
        // nothing of the desktop stays open over the prompt
        self.ctx = None;
        self.clip = None;
        self.clipscan = None;
        self.devpop.open = false;
        self.help = false;
        self.shot = Shot::Off;
        self.fnk.power_card = false;
        self.lay.menu = None;
        if matches!(self.screen, Screen::PowerMenu) {
            self.screen = Screen::Launcher;
        }
        self.lockui.active = true;
        self.lockui.form = LockUi::fresh_form();
        self.lockui.user = user;
        self.lockui.vault_was_open = vault_was_open;
        self.lockui.bg_at = None;
        self.lock_bg_poll();
        self.hits.clear();
        mark_stale!(self);
        true
    }

    /// The apps that listen hear that the screen was locked or unlocked (a word, never who or why).
    fn tell_apps_session(&self, user: &str, state: &str) {
        use iyakki_core_api::appevents::{payload, Val};
        let _ = self.core.app_events().emit("session.changed", Some(user), payload(&[("state", Val::Text(state.into()))]));
    }

    /// Forget the lock (the session it belonged to is over).
    pub(super) fn lock_clear(&mut self) {
        self.lockui.active = false;
        self.lockui.form = LockUi::fresh_form();
        self.lockui.user.clear();
        self.lockui.bg.clear();
        self.lockui.bg_at = None;
    }

    #[cfg(test)]
    /// The Background line the lock screen shows now (empty: none).
    pub(super) fn lock_bg_line(&self) -> &str {
        &self.lockui.bg
    }

    /// Take the core's answer about the person's background work: the line is made of counts only ([`iyakki_agent_api::WorkDigestView::lock_line`]); an error or
    /// nothing to say leaves no line (a failure is never written on the lock screen).
    pub(super) fn lock_bg_apply(&mut self, view: Result<iyakki_agent_api::WorkDigestView, String>) {
        self.lockui.bg = view.map(|v| v.lock_line()).unwrap_or_default();
        mark_stale!(self);
    }

    /// Ask the core (one additive read, the digest of all the person's workspaces) and apply the answer.
    fn lock_bg_poll(&mut self) {
        let user = self.lockui.user.clone();
        if user.is_empty() {
            return;
        }
        let view = iyakki_apps::agent().host_probe().work(self.env.data_dir()).digest(&user, "");
        self.lock_bg_apply(view);
    }

    /// The lock key (Super+L, KEY_SCREENLOCK).
    pub(super) fn lock_key(&mut self) {
        if self.session.is_none() {
            return; // the sign-in screen has nothing to lock
        }
        if !self.lock_screen("lock key") {
            self.fn_notice("Guests have no password to lock with; use Sign out on the Power menu");
        }
    }

    /// Every heartbeat (from the screen saver's step): a request from Settings or the assistant, and the automatic lock.
    pub(super) fn lock_tick(&mut self, now: u64) {
        if self.lockui.active {
            // the Background line is read again every few seconds (it only counts; a heartbeat is about 15 per second)
            if self.lockui.bg_at.is_none_or(|t| self.tick.saturating_sub(t) >= 150) {
                self.lockui.bg_at = Some(self.tick);
                self.lock_bg_poll();
            }
            return;
        }
        let Some(s) = self.session.as_ref() else { return };
        if s.role == iyakki_sec::policy::Role::Guest {
            return;
        }
        let user = s.user.clone();
        // the timed write-back of protected browser data (F-VAULT-07): once a second is cheap, the work runs on its own thread
        if !self.lockui.active {
            let (audit, who) = (self.env.audit.clone(), user.clone());
            iyakki_apps::agent().profile_lock().tick_in_background(self.env.data_dir(), &user, iyakki_schema::now_secs(), Box::new(move |b| {
                if let iyakki_shared::profilepolicy::Beat::Failed(e) = b {
                    audit.record(&who, "browser.data.checkpoint.failed", e);
                }
            }));
        }
        if self.tick % 15 == 0 && lockscreen::take_request(self.env.data_dir(), &user) {
            self.lock_screen("asked for");
            return;
        }
        let due = self.lockui.cfg_at.is_none_or(|t| self.tick.saturating_sub(t) >= 30) || self.lockui.cfg_for.as_deref() != Some(user.as_str());
        if due {
            self.lockui.cfg = LockConfig::load(self.env.data_dir(), &user);
            self.lockui.cfg_at = Some(self.tick);
            self.lockui.cfg_for = Some(user);
        }
        let Some(after) = self.lockui.cfg.after_secs() else { return };
        if self.saver_keep_on().is_some() {
            self.lockui.kept_ms = now;
            return;
        }
        let quiet_ms = now.saturating_sub(self.lockui.kept_ms);
        let idle = self.saver_idle_secs(now).min(quiet_ms / 1000);
        if idle >= after {
            self.lock_screen("idle");
        }
    }

    /// While locked: true when the shell dealt with the event (it goes no further). Heartbeats are not taken, so everything behind the
    /// lock keeps running; every key, click, touch and pasted text is the prompt's.
    pub(super) fn lock_intercept(&mut self, ev: &Event) -> bool {
        if !self.lockui.active {
            return false;
        }
        match ev {
            Event::Tick => {
                // the caret blinks and the clock moves
                if self.tick % 15 == 0 {
                    mark_stale!(self);
                }
                return false;
            }
            Event::MouseMove(x, y) => {
                self.mouse = (*x, *y);
                mark_stale!(self);
            }
            Event::MouseDown(x, y) => {
                self.mouse = (*x, *y);
                if let Some(h) = self.hits.iter().rev().find(|h| h.rect.contains(*x, *y)).cloned() {
                    self.lock_prompt(&h.ev);
                }
            }
            other => self.lock_prompt(other),
        }
        true
    }

    /// A key, pasted text or a click on the prompt's own controls.
    fn lock_prompt(&mut self, ev: &Event) {
        match ev {
            Event::Key(Key::Enter) | Event::Key(Key::Ctrl('s')) => self.lock_submit(),
            Event::Key(Key::Esc) => {
                self.lockui.form.fields[0].clear();
                self.lockui.form.error = None;
            }
            Event::Key(k) => {
                self.lockui.form.error = None;
                self.lockui.form.fields[0].handle(k);
            }
            Event::Paste(t) => {
                self.lockui.form.error = None;
                self.lockui.form.fields[0].paste(t);
            }
            Event::FocusAt(_, x) => self.lockui.form.fields[0].click(*x),
            _ => {}
        }
        mark_stale!(self);
    }

    fn lock_submit(&mut self) {
        let pw = std::mem::take(&mut self.lockui.form.fields[0].value);
        self.lockui.form.fields[0].clear();
        if pw.is_empty() {
            self.lockui.form.error = Some("Type your password".into());
            return;
        }
        let user = self.lockui.user.clone();
        // the same check, and the same throttle, as the sign-in screen
        let r = Ok::<_, AccountError>(self.env.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner)).and_then(|mut s| s.authenticate(&user, &pw));
        match r {
            Ok(sess) if sess.user == user => self.lock_open(&user, &pw),
            Ok(_) => self.lockui.form.error = Some("That password does not open this screen".into()),
            Err(e) => {
                self.lockui.form.error = Some(e.to_string());
                self.env.audit.record(&user, "unlock.failed", "");
            }
        }
    }

    /// The password was right: the vault opens with it, the desktop comes back as it was.
    fn lock_open(&mut self, user: &str, pw: &str) {
        // ... and opens again with the same password (F-STORE-05)
        let _ = iyakki_enchome::EncHome::on_screen_unlock_if_any(self.env.data_dir(), user, pw);
        let vault = self.env.services.unlock_user_vault(user, pw);
        // ... and the browser data opens again if the lock sealed it (the key held since sign-in, else the vault's)
        let vault_key = self.env.vault().user_get(user, iyakki_shared::profilestore::VAULT_SECRET).ok();
        match iyakki_apps::agent().profile_store().on_screen_unlock(self.env.data_dir(), user, vault_key.as_ref().map(|k| k.as_str())) {
            Ok(true) => self.env.audit.record(user, "browser.data.opened", "screen unlock"),
            Ok(false) => {}
            Err(e) => self.env.audit.record(user, "browser.data.locked", &format!("screen unlock: {e}")),
        }
        self.lockui.active = false;
        self.lockui.bg.clear();
        self.lockui.form = LockUi::fresh_form();
        self.lockui.kept_ms = self.saver_now_ms();
        self.env.audit.record(user, "unlock", "");
        self.tell_apps_session(user, "unlocked");
        if vault.is_err() && self.lockui.vault_was_open {
            self.env.audit.record(user, "vault.user.locked", "after the lock screen");
            self.say("Your personal vault could not be opened (see Settings -> Vault).");
        }
        self.views_after_unlock();
        self.hits.clear();
        mark_stale!(self);
    }

    /// Draw the lock instead of the desktop. False when the screen is not locked.
    pub(super) fn lock_render(&mut self, g: &mut Gfx) -> bool {
        if !self.lockui.active {
            return false;
        }
        self.size = (g.width(), g.height());
        let (w, h) = self.size;
        let s = scale_for(w, h);
        self.live = false;
        g.hits.clear();
        g.clear_probes();
        g.mouse = self.mouse;
        crate::ctxmenu::start_frame();
        crate::fx::background(g);
        let tick = self.tick;
        if !crate::fx::reduced_motion() {
            crate::splash::draw_galaxy(g, tick as f32 * 0.033, w as f32 / 2.0, h as f32 / 2.0, s, 0.55);
        }
        let lift = self.osk_auth_lift(w, h, s);
        let clock = self.saver_clock_line();
        let (user, hostname) = (self.lockui.user.clone(), self.env.hostname.clone());
        let bg = self.lockui.bg.clone();
        draw_lock(g, w, h, s, &self.lockui.form, &user, &clock, tick, &hostname, lift, &bg);
        self.fields = crate::ctxmenu::fields();
        self.draw_osk(g, w, h, s);
        self.hits = std::mem::take(&mut g.hits);
        self.probes = g.probes();
        true
    }
}

/// The lock card: the sign-in card's look, one field, "Unlock".
#[allow(clippy::too_many_arguments)]
fn draw_lock(g: &mut Gfx, w: u32, h: u32, s: f32, f: &Form, user: &str, clock: &str, tick: u64, hostname: &str, lift: f32, bg: &str) {
    let mut c = auth_card(w, h, s, 1);
    c.y -= lift;
    let (ld, gap) = auth_logo(s);
    let lt = if crate::fx::reduced_motion() { 0.0 } else { tick as f32 * 0.033 };
    crate::splash::draw_logo(g, lt, c.x + c.w / 2.0, c.y - gap - ld / 2.0, ld);
    if !iyakki_uikit::chrome::on() {
        g.radial_glow(c.x + c.w / 2.0, c.y + c.h / 2.0, c.w * 0.7, [70, 225, 255, 22]);
    }
    crate::fx::modal_panel(g, c, s * 1.4, crate::fx::bar_accent(), false);
    let tw = g.text_width(54.0 * s, "IYAKKI", Face::Bold);
    g.text(c.x + (c.w - tw) / 2.0, c.y + 28.0 * s, 54.0 * s, TEXT, "IYAKKI", Face::Bold);
    name_strip(g, c.x + (c.w - tw) / 2.0, c.y + 98.0 * s, tw, 5.0 * s, s, true);
    let sub = g.fit(15.0 * s, &format!("Locked · {user}"), Face::Sans, c.w - 48.0 * s);
    let sw = g.text_width(15.0 * s, &sub, Face::Sans);
    g.text(c.x + (c.w - sw) / 2.0, c.y + 118.0 * s, 15.0 * s, MUTED, &sub, Face::Sans);
    let mut fr = auth_field_rect(w, h, s, 0, 1);
    fr.y -= lift;
    f.fields[0].render(g, fr, true, s, (tick / 15) % 2 == 0, Face::Sans, 0);
    let bw = g.text_width(16.0 * s, "Unlock", Face::Bold) + 16.0 * s * 1.7;
    g.button(c.x + (c.w - bw) / 2.0, c.y + c.h - 96.0 * s, 16.0 * s, "Unlock", rgb(120, 170, 255), Event::Key(Key::Ctrl('s')));
    if let Some(e) = &f.error {
        let e = g.fit(15.0 * s, e, Face::Sans, c.w - 64.0 * s);
        g.text(c.x + 32.0 * s, c.y + c.h - 40.0 * s, 15.0 * s, ERR, &e, Face::Sans);
    } else {
        let hint = "Your apps and runs are still going";
        let hw = g.text_width(13.0 * s, hint, Face::Sans);
        g.text(c.x + (c.w - hw) / 2.0, c.y + c.h - 36.0 * s, 13.0 * s, DIM, hint, Face::Sans);
    }
    if !clock.is_empty() {
        let cw = g.text_width(30.0 * s, clock, Face::Bold);
        g.text((w as f32 - cw) / 2.0, h as f32 - 64.0 * s, 30.0 * s, MUTED, clock, Face::Bold);
    }
    if !bg.is_empty() {
        let b = g.fit(16.0 * s, bg, Face::Sans, w as f32 - 48.0 * s);
        let bw = g.text_width(16.0 * s, &b, Face::Sans);
        g.text((w as f32 - bw) / 2.0, h as f32 - 100.0 * s, 16.0 * s, MUTED, &b, Face::Sans);
    }
    g.text(24.0 * s, h as f32 - 34.0 * s, 14.0 * s, DIM, hostname, Face::Sans);
}
