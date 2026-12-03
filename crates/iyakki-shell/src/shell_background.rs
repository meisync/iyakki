//! Apps in the background, the shell's side (F-SDK-7412). The registry (who is in the background, with what status, the list in words, the two chat tools) is
//! `iyakki_ui_sdk::background` (re-exported as `apps::sdk_background`); this file is the part that owns the running apps: Ctrl+Shift+M sends the app in front to the background (it is kept alive and gets
//! every heartbeat, never a key and never a picture), the dock marks it as running, opening it again brings back the very app with its state, the list says
//! which of them waits for the person, and the two tools are served from here.
//!
//! WHAT is not here: the core keeping the list per account across a restart of the screen program (the apps' own state is in this program's memory; a restart of
//! the program ends them, as it always did). HOW TO REMOVE: delete this file, `shell_background_tests.rs`, their two `mod` lines in shell.rs, the field `bg`, the
//! two lines in `open` and `sign_out`, the Ctrl+Shift+M arm and the `tick_background` call.
//!
//! A background app is never given a key, a click or a picture to draw; a screen that is locked changes nothing; a person who signs out loses the list (their
//! apps are dropped, so nothing of theirs is on the next person's screen); at most [`iyakki_ui_sdk::background::MAX_BACKGROUND`] apps are kept.

use super::*;
use crate::stale_stats::mark_stale;
use iyakki_core_api::StatusKind;
use crate::apps::sdk_background::{Registry, Status as BgStatus, MAX_BACKGROUND};

/// How many heartbeats pass between two looks at what the background apps say about themselves (one heartbeat is about 33 ms).
const STATUS_EVERY: u64 = 15;

#[derive(Default)]
pub(super) struct BackgroundUi {
    /// The apps kept running without a screen, in the order they were sent.
    held: Vec<(PApp, Box<dyn App>)>,
    reg: Registry,
}

impl Shell {
    fn bg_user(&self) -> Option<String> {
        self.session.as_ref().map(|s| s.user.clone())
    }

    /// Send the app in front to the background. False (and a line to say why when it is not obvious): nothing is on the screen but the launcher or the inbox,
    /// the screen is locked, nobody is signed in, the app is in the background already, or sixteen are kept.
    pub(super) fn minimize_app(&mut self) -> bool {
        if self.is_locked() || self.clip.is_some() {
            return false;
        }
        let Some(user) = self.bg_user() else { return false };
        let pa = match &self.screen {
            Screen::App(_, pa) if *pa != PApp::Inbox => *pa,
            _ => return false,
        };
        if self.bg.held.iter().any(|(p, _)| *p == pa) {
            return false;
        }
        if self.bg.held.len() >= MAX_BACKGROUND {
            self.say(format!("{MAX_BACKGROUND} apps are in the background already; bring one back first"));
            return false;
        }
        if self.bg.reg.send(&user, pa.id(), BgStatus::Running, "").is_err() {
            return false;
        }
        self.ctx = None;
        if let Screen::App(app, pa) = std::mem::replace(&mut self.screen, Screen::Launcher) {
            self.bg.held.push((pa, app));
        }
        self.bg_audit(&user);
        mark_stale!(self);
        true
    }

    /// The app `a` is in the background: bring it back to the screen (the one in front, if any, goes to the background in its place). False: it is not there.
    pub(super) fn bring_back_held(&mut self, a: PApp) -> bool {
        let Some(user) = self.bg_user() else { return false };
        let Some(at) = self.bg.held.iter().position(|(p, _)| *p == a) else { return false };
        // a locked screen brings nothing back
        if self.is_locked() {
            return false;
        }
        let (pa, app) = self.bg.held.remove(at);
        self.bg.reg.bring_front(&user, pa.id());
        if matches!(&self.screen, Screen::App(_, p) if *p != PApp::Inbox) {
            self.minimize_app();
        }
        self.ctx = None;
        self.screen = Screen::App(app, pa);
        self.bg_audit(&user);
        mark_stale!(self);
        true
    }

    pub(super) fn bg_is_empty(&self) -> bool {
        self.bg.held.is_empty()
    }

    /// The ids of the apps in the background, in the order they were sent.
    pub(super) fn background_ids(&self) -> Vec<String> {
        self.bg.held.iter().map(|(p, _)| p.id().to_string()).collect()
    }

    pub(super) fn background_held(&self, a: PApp) -> bool {
        self.bg.held.iter().any(|(p, _)| *p == a)
    }

    /// The list in words, the apps that wait for the person first (the SDK registry's own words).
    pub(super) fn background_words(&self) -> String {
        self.bg_user().map(|u| self.bg.reg.words(&u)).unwrap_or_else(|| "No apps are in the background.".into())
    }

    /// One notification line (key, words) for each background app that waits for the person.
    pub(super) fn background_waiting_lines(&self) -> Vec<(String, String)> {
        self.bg_user().map(|u| self.bg.reg.waiting_lines(&u)).unwrap_or_default()
    }

    /// The chat tool that brings an app back (the core asked the person before it came here).
    pub(super) fn foreground_tool(&mut self, app: &str) -> Result<String, String> {
        let Some(user) = self.bg_user() else { return Err("nobody is signed in".into()) };
        if self.is_locked() {
            return Err("the screen is locked: the person has to unlock it first".into());
        }
        if !self.bg.reg.is_background(&user, app) {
            return Err(format!("{app} is not in the background."));
        }
        match PApp::ALL.into_iter().find(|p| p.id() == app) {
            Some(pa) if self.bring_back_held(pa) => Ok(format!("{app} is in front.")),
            _ => Err(format!("{app} could not be brought back.")),
        }
    }

    /// Write out what the registry did (`app.background`, `app.foreground`: names only).
    fn bg_audit(&mut self, user: &str) {
        for (action, detail) in self.bg.reg.take_audit() {
            self.env.audit.record(user, &action, &detail);
        }
    }

    /// The heartbeat: every background app gets it (it keeps running), a panic ends only that app, and now and then each says what it is doing.
    pub(super) fn tick_background(&mut self) {
        let Some(user) = self.bg_user() else { return };
        let Some(cx) = self.cx() else { return };
        let look = self.tick % STATUS_EVERY == 0;
        let mut dead: Vec<PApp> = Vec::new();
        for (pa, app) in self.bg.held.iter_mut() {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.handle(&Event::Tick, &cx))).is_err() {
                dead.push(*pa);
                continue;
            }
            if look {
                let (status, note) = match app.status(&cx) {
                    Some(st) if st.kind == StatusKind::Attention => (BgStatus::Waiting, st.line),
                    Some(st) => (BgStatus::Running, st.line),
                    None => (BgStatus::Running, String::new()),
                };
                self.bg.reg.update(&user, pa.id(), status, &note);
            }
        }
        if !dead.is_empty() {
            self.bg.held.retain(|(p, _)| !dead.contains(p));
            for pa in dead {
                self.bg.reg.bring_front(&user, pa.id());
            }
            self.bg_audit(&user);
        }
    }

    /// A person signed out: their background apps are closed and the list is empty.
    pub(super) fn background_sign_out(&mut self) {
        self.bg.held.clear();
        self.bg.reg = Registry::new();
    }

    /// The lock asks every app the shell holds to let go of what it holds on the open profile first (the background ones too).
    pub(super) fn background_on_lock(&mut self, cx: &AppCx) {
        for (_, app) in self.bg.held.iter_mut() {
            app.on_lock(cx);
        }
    }
}
