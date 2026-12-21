//! Apps in the background, the shell's side (F-SDK-7412). The registry (who is in the background, with what status, the list in words, the two chat tools) is
//! `iyakki_ui_sdk::background` (re-exported as `apps::sdk_background`); this file is the part that owns the running apps: Ctrl+Shift+M sends the app in front to the background (it is kept alive and gets
//! every heartbeat, never a key and never a picture), the dock marks it as running, opening it again brings back the very app with its state, the list says
//! which of them waits for the person, and the two tools are served from here.
//!
//! WHAT is here for a restart of the screen program: the list rides in the resume ticket (F-SDK-7412) and each app hands over its own small state text (`App::resume_item`,
//! F-SDK-9979), which a new program gives back to the app when it puts it in the background again. An app that hands nothing over starts fresh, as it always did. HOW TO REMOVE: delete this file, `shell_background_tests.rs`, their two `mod` lines in shell.rs, the field `bg`, the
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
    pub(super) held: Vec<(PApp, Box<dyn App>)>,
    reg: Registry,
    /// The inbox keys of the waiting lines already raised: one line for each time an app starts to wait.
    raised: Vec<String>,
    /// Where the task bar was drawn last (None: it is tucked away); the pointer on it keeps it out.
    bar: Option<R>,
    /// Whether the bar was out at the last heartbeat (a change redraws).
    bar_out: bool,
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

    /// F-SHELL-APPTREE: the app `a` in the background is closed (dropped; what runs without a screen goes on). False: it is not there.
    pub(super) fn close_held(&mut self, a: PApp) -> bool {
        let Some(user) = self.bg_user() else { return false };
        let Some(at) = self.bg.held.iter().position(|(p, _)| *p == a) else { return false };
        self.bg.held.remove(at);
        self.bg.reg.bring_front(&user, a.id());
        self.bg_audit(&user);
        true
    }

    pub(super) fn bg_is_empty(&self) -> bool {
        self.bg.held.is_empty()
    }

    /// The ids of the apps in the background, in the order they were sent.
    pub(super) fn background_ids(&self) -> Vec<String> {
        self.bg.held.iter().map(|(p, _)| p.id().to_string()).collect()
    }

    /// The apps in the background with their ids, in the order they were sent (for what they hand over to the resume ticket, F-SDK-9979).
    pub(super) fn bg_held_apps(&self) -> impl Iterator<Item = (PApp, &dyn App)> {
        self.bg.held.iter().map(|(p, a)| (*p, a.as_ref()))
    }

    pub(super) fn background_held(&self, a: PApp) -> bool {
        self.bg.held.iter().any(|(p, _)| *p == a)
    }

    /// The list in words, the apps that wait for the person first (the SDK registry's own words).
    pub(super) fn background_words(&self) -> String {
        self.bg_user().map(|u| self.bg.reg.words(&u)).unwrap_or_else(|| "No apps are in the background.".into())
    }

    #[cfg(test)]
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

    /// The words for an app on the task bar: its tile's name (CHAT, BROWSER...), else its id.
    pub(super) fn app_label(a: PApp) -> String {
        TILES.iter().find(|t| t.app == a).map(|t| t.label.to_string()).unwrap_or_else(|| a.id().to_string())
    }

    /// F-SDK-7412: whether the task bar is on screen: somebody signed in, the screen not locked, no tenant strip, and an app (not the inbox) in front.
    /// F-SDK-9974: the launcher shows it too, but only while an app is in the background (it has the chips and no send button; the dock marks what runs).
    fn taskbar_shown(&self) -> bool {
        self.session.is_some() && !self.is_locked() && self.clip.is_none() && self.tenants.rects.is_empty() && (self.app_in_front() || (matches!(&self.screen, Screen::Launcher) && !self.bg_is_empty()))
    }

    /// An app (not the inbox) is in front.
    fn app_in_front(&self) -> bool {
        matches!(&self.screen, Screen::App(_, pa) if *pa != PApp::Inbox)
    }

    /// The chips for the apps in the background, the ones that wait for the person first (the registry's own order).
    fn taskbar_items(&self) -> Vec<crate::taskbar::Item> {
        let Some(user) = self.bg_user() else { return Vec::new() };
        self.bg.reg.list(&user).into_iter().filter_map(|e| PApp::ALL.into_iter().find(|p| p.id() == e.app).map(|p| crate::taskbar::Item { label: Self::app_label(p), waiting: e.status == BgStatus::Waiting })).collect()
    }

    /// Whether the bar is out: an app in the background waits for the person, or the pointer is at the bottom edge or on the bar itself.
    fn taskbar_out(&self) -> bool {
        if !self.taskbar_shown() {
            return false;
        }
        let (w, h) = self.size;
        let s = scale_for(w, h);
        let (mx, my) = self.mouse;
        let waiting = self.bg_user().is_some_and(|u| self.bg.reg.list(&u).iter().any(|e| e.status == BgStatus::Waiting));
        waiting || my as f32 >= h as f32 - crate::taskbar::HOT_STRIP * s || self.bg.bar.is_some_and(|r| r.contains(mx, my))
    }

    /// Draw the task bar over the app in front (after the app, before the cards that must stay above everything).
    pub(super) fn taskbar_render(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        if !self.taskbar_shown() {
            return;
        }
        if !self.taskbar_out() {
            self.bg.bar = None;
            return;
        }
        let items = self.taskbar_items();
        self.bg.bar = crate::taskbar::render(g, w, h, s, self.app_in_front(), &items, &|c| if c.id == crate::taskbar::MINIMIZE { "Send to background".to_string() } else { format!("Bring back {}{}", c.text, if c.waiting { ", waiting for you" } else { "" }) });
    }

    /// A tap on the send button or on a chip. A locked screen, a signed-out one and a screen with no app in front do nothing.
    pub(super) fn taskbar_event(&mut self, id: usize) {
        use crate::taskbar as tb;
        if !self.taskbar_shown() || !self.taskbar_out() {
            return;
        }
        if id == tb::MINIMIZE {
            // the launcher's bar has no send button; a stray tap does nothing there (minimize_app needs an app in front)
            self.minimize_app();
            return;
        }
        let Some(user) = self.bg_user() else { return };
        let at = id.wrapping_sub(tb::APP0);
        let Some(entry) = self.bg.reg.list(&user).into_iter().nth(at) else { return };
        if let Some(pa) = PApp::ALL.into_iter().find(|p| p.id() == entry.app) {
            self.bring_back_held(pa);
        }
    }

    /// The heartbeat: every background app gets it (it keeps running), a panic ends only that app, and now and then each says what it is doing.
    pub(super) fn tick_background(&mut self) {
        let out = self.taskbar_out();
        if out != self.bg.bar_out {
            self.bg.bar_out = out;
            mark_stale!(self);
        }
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
        if look {
            self.raise_waiting_lines(&user);
        }
        if !dead.is_empty() {
            self.bg.held.retain(|(p, _)| !dead.contains(p));
            for pa in dead {
                self.bg.reg.bring_front(&user, pa.id());
            }
            self.bg_audit(&user);
        }
    }

    /// F-SDK-7412: an app that starts to wait for the person leaves ONE line in their inbox (the line points at the app); another line only when it has stopped
    /// waiting and waits again. The words are the registry's own (`background_waiting_lines`).
    fn raise_waiting_lines(&mut self, user: &str) {
        let lines = self.bg.reg.waiting_lines(user);
        self.bg.raised.retain(|k| lines.iter().any(|(key, _)| key == k));
        for (key, words) in lines {
            if self.bg.raised.contains(&key) {
                continue;
            }
            let app = key.strip_prefix("background/").unwrap_or(&key).to_string();
            let _ = self.env.notify(user, iyakki_shared::inbox::Kind::Agent, &words, "", Some(iyakki_shared::inbox::Link::new(&app, "")));
            self.bg.raised.push(key);
        }
    }

    /// A person signed out: their background apps are closed and the list is empty.
    pub(super) fn background_sign_out(&mut self) {
        self.bg.held.clear();
        self.bg.raised.clear();
        self.bg.reg = Registry::new();
    }

    /// The lock asks every app the shell holds to let go of what it holds on the open profile first (the background ones too).
    pub(super) fn background_on_lock(&mut self, cx: &AppCx) {
        for (_, app) in self.bg.held.iter_mut() {
            app.on_lock(cx);
        }
    }
}
