//! Desktop views: several named views on one screen, each with its own open apps, last tile and window arrangement (panes). The
//! model (names, order, lock flag, templates, key set) is `iyakki_shared::views`; this file keeps the live apps of every view and
//! switches between them.
//!
//! How a switch works: the shell has one live "screen" (the open app or the launcher), a workspace of panes when the person split the
//! display, and one app kept aside for Back. Those three are the *content* of a view. Switching moves them into the view being
//! left, and installs the target view's (or a fresh launcher the first time, with the apps of its template). Nothing is closed: the
//! apps of the other views stay as they are and come back as they were. Apps of a hidden view are not drawn and get a slow heartbeat
//! (one tick in twenty); work they started (a download, a run) goes on in the background. The other displays' panes switch with the view.
//!
//! The top bar has one chip with the number and name of the showing view (`draw_view_chip`); a tap steps to the next view.
//!
//! Keys: Ctrl+Alt+Super+1..9 jump, Ctrl+Alt+PageUp / PageDown (browser-style) and Control+Command+Left / Right (Mac-style) step. The
//! person picks which step set is on in Settings, Desktop views. None of them is the lock and sign-out chords (Control+Command+L and Q) or a pane key.
//!
//! A locked view asks for the password again: switching to it locks the screen (the existing lock screen, same password check and
//! throttle) and the switch happens when the right password is typed. Whether the lock returns to the first view is the person's
//! Settings choice (default: stay on the active view).

use crate::stale_stats::mark_stale;
use super::*;
use crate::panes::LayoutKey;
use iyakki_shared::views::Views;
use std::collections::HashMap;

/// Click regions of the strip: `Event::Tab(TAB + index in the person's order)`.
const TAB: usize = 0x5E00;
/// The one chip in the top bar.
pub(super) const TAB_CHIP: usize = 0x5EF0;

/// The content of a view that is not showing.
struct Slot {
    ws: Option<panes_impl::Workspace>,
    screen: Screen,
    custom_open: Option<String>,
    custom_at: u64,
    stash: Option<(Box<dyn App>, PApp)>,
    /// The working spaces of the other displays (the working display's own is `ws`).
    others: (Vec<Option<panes_impl::Workspace>>, usize),
}

/// A view that is not showing gets one heartbeat in this many shell ticks (it is not drawn): enough for an app to move its own state
/// along (a finished download, a changed list), little enough to cost nothing.
const HIDDEN_BEAT_EVERY: u64 = 20;

impl Shell {
    /// Every app held by a view that is not showing (its screen, its panes and its stash).
    pub(super) fn views_each_hidden_app(&mut self, f: &mut dyn FnMut(&mut Box<dyn App>)) {
        for slot in self.views.slots.values_mut() {
            if let Screen::App(app, _) = &mut slot.screen {
                f(app);
            }
            if let Some((app, _)) = &mut slot.stash {
                f(app);
            }
            if let Some(ws) = &mut slot.ws {
                ws.each_app(f);
            }
            for ws in slot.others.0.iter_mut().flatten() {
                ws.each_app(f);
            }
        }
    }

    /// The slow heartbeat of the apps of the views that are not showing (every [`HIDDEN_BEAT_EVERY`] ticks): one `Tick` each, no
    /// drawing. An app that panics on it is closed (its place becomes a launcher or an empty pane) and said so, as for a shown app.
    pub(super) fn views_hidden_beat(&mut self) {
        if self.session.is_none() || self.tick % HIDDEN_BEAT_EVERY != 0 || self.views.slots.is_empty() {
            return;
        }
        let Some(cx) = self.cx() else { return };
        let mut crashed: Vec<&'static str> = Vec::new();
        let beat = |app: &mut Box<dyn App>| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.handle(&Event::Tick, &cx))).is_ok();
        for slot in self.views.slots.values_mut() {
            if let Screen::App(app, _) = &mut slot.screen {
                if !beat(app) {
                    crashed.push("an app of another view");
                    slot.screen = Screen::Launcher;
                }
            }
            if let Some((app, _)) = &mut slot.stash {
                if !beat(app) {
                    crashed.push("an app of another view");
                    slot.stash = None;
                }
            }
            for ws in slot.ws.iter_mut().chain(slot.others.0.iter_mut().flatten()) {
                ws.each_content(&mut |c| {
                    if let Some((app, _)) = c {
                        if !beat(app) {
                            crashed.push("an app of another view");
                            *c = None;
                        }
                    }
                });
            }
        }
        if !crashed.is_empty() {
            self.say_info("An app in another view stopped and was closed");
        }
    }
}

pub(super) struct ViewsUi {
    pub(super) model: Views,
    /// The id of the view whose content is live on screen.
    pub(super) cur: u32,
    slots: HashMap<u32, Slot>,
    /// A locked view waiting for the password.
    pub(super) pending: Option<u32>,
    /// A view's apps are being put back: the one-window rule does not apply to that.
    restoring: bool,
}

#[cfg(test)]
impl ViewsUi {
    /// Whether view `id` holds content that is not showing (a test reads it).
    pub(super) fn has_slot_for_test(&self, id: u32) -> bool {
        self.slots.contains_key(&id)
    }
}

impl Default for ViewsUi {
    fn default() -> ViewsUi {
        ViewsUi { model: Views::default(), cur: 1, slots: HashMap::new(), pending: None, restoring: false }
    }
}

impl Shell {
    // ------------------------------------------------------------------ sign-in, sign-out, Settings changes

    /// After sign-in: read the person's views and show the one that was active. A view made from a template opens its apps.
    pub(super) fn views_sign_in(&mut self) {
        let Some(s) = self.session.as_ref() else { return };
        let model = Views::load(self.env.data_dir(), &s.user);
        crate::panes::set_custom_step(model.custom_keys.as_ref().map(|c| (c.prev.as_str(), c.next.as_str())));
        self.views = ViewsUi { cur: model.active, model, slots: HashMap::new(), pending: None, restoring: false };
        self.views_show_content(self.views.cur);
    }

    /// Forget the live apps of every view (they are dropped, the saved views stay).
    pub(super) fn views_sign_out(&mut self) {
        crate::panes::set_custom_step(None);
        self.views = ViewsUi::default();
    }

    /// Read the file again (Settings -> Desktop views writes it). A view that was deleted loses its apps; when the live view is the
    /// one deleted, what is on screen becomes the first view's.
    pub(super) fn views_reload(&mut self) {
        let Some(s) = self.session.as_ref() else { return };
        let model = Views::load(self.env.data_dir(), &s.user);
        if model == self.views.model {
            return;
        }
        crate::panes::set_custom_step(model.custom_keys.as_ref().map(|c| (c.prev.as_str(), c.next.as_str())));
        self.views.slots.retain(|id, _| model.get(*id).is_some());
        if model.get(self.views.cur).is_none() {
            self.views.cur = model.views[0].id;
            let mut m = model.clone();
            m.active = self.views.cur;
            m.save(self.env.data_dir(), &s.user);
            self.views.model = m;
        } else {
            self.views.model = model;
            self.views.model.active = self.views.cur;
        }
        if self.views.pending.is_some_and(|p| self.views.model.get(p).is_none()) {
            self.views.pending = None;
        }
        mark_stale!(self);
    }

    /// Look for what the assistant's view tools left in the data folder: a changed views file is read again, and a request to go to a view is
    /// followed (a locked view still shows the lock screen). Called a few times a second; two small file reads.
    pub(super) fn views_poll(&mut self) {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return };
        let dir = self.env.data_dir().to_path_buf();
        let to = iyakki_shared::views::take_switch(&dir, &user);
        let share = iyakki_shared::views::take_share(&dir, &user);
        self.views_reload();
        if let Some(id) = share {
            self.views_share(id);
        }
        if let Some(id) = to {
            self.views_goto(id);
        }
    }

    /// Show the app that is open full screen now in view `to` as well (F-VIEW-02): one instance, two views. The live app is wrapped in a shared
    /// holder (`SharedApp`) that both views draw from, so what is typed in one is there in the other, and the views take turns on the one
    /// instance. Refused, with a sentence, when no app is open full screen, when `to` is this view, or when `to` already has an app open.
    /// An app that sits in a pane of a split window is not shared (only the full-screen app is).
    pub(super) fn views_share(&mut self, to: u32) {
        if self.session.is_none() || self.lockui.active {
            return;
        }
        let Some(target) = self.views.model.get(to).map(|v| v.name.clone()) else { return self.say_info("There is no such view") };
        if to == self.views.cur {
            return self.say_info("That view is the one showing");
        }
        if !matches!(self.screen, Screen::App(..)) {
            return self.say_info("Open an app first, then share it");
        }
        if let Some(slot) = self.views.slots.get(&to) {
            if matches!(slot.screen, Screen::App(..)) {
                return self.say_info(format!("{target} already has an app open: close it there first"));
            }
        }
        let Screen::App(app, papp) = std::mem::replace(&mut self.screen, Screen::Launcher) else { return };
        let (mine, other): (Box<dyn App>, Box<dyn App>) = match app.share_handle() {
            Some(other) => (app, other),
            None => crate::apps::shared_app::SharedApp::pair(app),
        };
        let id = papp.id();
        self.screen = Screen::App(mine, papp);
        match self.views.slots.get_mut(&to) {
            Some(slot) => slot.screen = Screen::App(other, papp),
            None => {
                self.views.slots.insert(to, Slot { ws: None, screen: Screen::App(other, papp), custom_open: None, custom_at: 0, stash: None, others: (Vec::new(), 0) });
            }
        }
        if let Some(s) = &self.session {
            self.env.audit.record(&s.user, "view.share", &format!("{id} in {target}"));
        }
        self.say_info(format!("{} is shown in {target} as well", id.to_uppercase()));
        mark_stale!(self);
    }

    pub(super) fn views_save(&self) {
        if let Some(s) = &self.session {
            self.views.model.save(self.env.data_dir(), &s.user);
        }
    }

    // ------------------------------------------------------------------ keys and clicks

    /// A view key from `panes_key`: jump to view N, or step to the previous or next one.
    pub(super) fn views_key(&mut self, k: LayoutKey) {
        let target = match k {
            LayoutKey::View(n) => match self.views.model.nth(n) {
                Some(id) => id,
                None => return self.say_info(format!("There is no view {n}")),
            },
            LayoutKey::ViewStep { back, mac } => {
                let set = self.views.model.key_set;
                if (mac && !set.mac()) || (!mac && !set.browser()) {
                    return self.say_info("That key is off (Settings, Desktop views, Keys)");
                }
                match self.views.model.step(back) {
                    Some(id) => id,
                    None => return self.say_info("Only one view"),
                }
            }
            LayoutKey::ViewStepCustom { back } => {
                if self.views.model.custom_keys.is_none() {
                    return self.say_info("Your own step keys are off (Settings, Desktop views, or ask the assistant)");
                }
                match self.views.model.step(back) {
                    Some(id) => id,
                    None => return self.say_info("Only one view"),
                }
            }
            _ => return,
        };
        self.views_goto(target);
    }

    pub(super) fn views_owns_tab(&self, n: usize) -> bool {
        self.session.is_some() && (n == TAB_CHIP || (n >= TAB && n < TAB + self.views.model.views.len()))
    }

    pub(super) fn views_tab(&mut self, n: usize) {
        if n == TAB_CHIP {
            if let Some(id) = self.views.model.step(false) {
                self.views_goto(id);
            }
            return;
        }
        if let Some(v) = self.views.model.views.get(n - TAB) {
            let id = v.id;
            self.views_goto(id);
        }
    }

    // ------------------------------------------------------------------ switching

    /// The name of the view that is showing.
    pub fn view_name(&self) -> String {
        self.views.model.get(self.views.cur).map(|v| v.name.clone()).unwrap_or_default()
    }

    /// Names of the person's views in order, with whether each is locked.
    pub fn view_names(&self) -> Vec<(String, bool)> {
        self.views.model.views.iter().map(|v| (v.name.clone(), v.locked)).collect()
    }

    /// Go to a view. A locked one locks the screen first and the switch is made when the password is right.
    pub(super) fn views_goto(&mut self, to: u32) {
        if self.session.is_none() || self.lockui.active || !matches!(self.screen, Screen::Launcher | Screen::App(..)) {
            return;
        }
        if to == self.views.cur {
            return;
        }
        let Some(v) = self.views.model.get(to).cloned() else { return };
        if v.locked {
            self.views.pending = Some(to);
            if !self.lock_screen("desktop view locked") {
                self.views.pending = None;
                self.say("A guest has no password, so a locked view cannot be opened");
            }
            return;
        }
        self.views_switch(to);
    }

    /// Make view `to` the live one. Its content is put on screen; the content that was live goes into its slot.
    fn views_switch(&mut self, to: u32) {
        if to == self.views.cur || self.views.model.get(to).is_none() {
            return;
        }
        let from = self.views.cur;
        let ws = self.panes_take_for_view();
        let screen = std::mem::replace(&mut self.screen, Screen::Launcher);
        if let Some(l) = Self::panes_describe(ws.as_ref(), &screen) {
            self.views.model.remember(from, l);
        }
        let leaving = Slot { ws, screen, custom_open: self.custom_open.take(), custom_at: std::mem::take(&mut self.custom_at), stash: self.stash.take(), others: self.others_take() };
        // the other displays keep their own panes per view; the new view starts with an empty working space on each of them
        let displays = leaving.others.0.len();
        self.views.slots.insert(from, leaving);
        self.ctx = None;
        self.help = false;
        self.views.cur = to;
        self.views.model.active = to;
        self.views_save();
        let name = self.view_name();
        match self.views.slots.remove(&to) {
            Some(slot) => {
                self.screen = slot.screen;
                self.custom_open = slot.custom_open;
                self.custom_at = slot.custom_at;
                self.stash = slot.stash;
                self.panes_put_for_view(slot.ws);
                self.others_put(Some(slot.others), displays);
            }
            None => {
                self.others_put(None, displays);
                self.panes_put_for_view(None);
                self.views_show_content(to);
            }
        }
        if let Some(s) = &self.session {
            self.env.audit.record(&s.user, "view.switch", &name);
        }
        self.say_info(format!("View: {name}"));
        mark_stale!(self);
    }

    /// Put the apps of view `id` on screen for the first time in this session: the window arrangement it had when it was last left, else the apps of its template.
    fn views_show_content(&mut self, id: u32) {
        let Some(v) = self.views.model.get(id).cloned() else { return };
        self.views.restoring = true;
        match v.layout.filter(|_| self.views.model.remember_layout) {
            Some(l) => self.views_open_saved(&l),
            None => self.views_open_tiles(&v.tiles),
        }
        self.views.restoring = false;
    }

    /// Open the arrangement a view had: its layout, and in each pane the app that was there (an app the role may not open, or that is hidden, leaves
    /// that pane on the launcher). A layout that is gone or does not fit leaves the first app that can open, alone.
    fn views_open_saved(&mut self, l: &iyakki_shared::views::SavedLayout) {
        let Some(cx) = self.cx() else { return };
        let apps: Vec<Option<PApp>> = l
            .apps
            .iter()
            .map(|t| PApp::ALL.into_iter().find(|a| a.id() == t).filter(|a| *a != PApp::Inbox && cx.session.policy.allows_app(*a) && !self.cloud.hides_app(*a)))
            .collect();
        let alone = |sh: &mut Shell| {
            if let Some(a) = apps.iter().flatten().next().copied() {
                sh.open(a);
            }
        };
        if apps.len() < 2 || !self.panes_switch_on() || self.ws_apply(&l.layout, Some(0), true).is_err() {
            return alone(self);
        }
        for (i, a) in apps.iter().enumerate() {
            if let Some(a) = a {
                self.ws_focus(i);
                self.open(*a);
            }
        }
        self.ws_focus(l.focus.min(apps.len() - 1));
    }

    /// Keep the arrangement that is showing now (sign-out): written to the person's file so the next sign-in puts it back.
    pub(super) fn views_remember_live(&mut self) {
        if self.session.is_none() {
            return;
        }
        if let Some(l) = Self::panes_describe(self.panes.ws.as_ref(), &self.screen) {
            let cur = self.views.cur;
            if self.views.model.remember(cur, l) {
                self.views_save();
            }
        }
    }

    /// A refresh of the resume ticket also keeps the arrangement showing now, so a shell that is killed (no sign-out) is put back with its
    /// window panes (F-SHELL-65). Written only when it differs from what the file holds; a no-op when remembering is off.
    pub(super) fn views_remember_for_resume(&mut self) {
        if self.session.is_none() || !self.views.model.remember_layout {
            return;
        }
        let Some(l) = Self::panes_describe(self.panes.ws.as_ref(), &self.screen) else { return };
        let cur = self.views.cur;
        if self.views.model.get(cur).and_then(|v| v.layout.as_ref()) != Some(&l) && self.views.model.remember(cur, l) {
            self.views_save();
        }
    }

    /// The one-window rule: `app` is open in another pane of this view, or in another view. Goes there and says so (true); false when the rule
    /// is off for this app, or it is not open anywhere else (or the same window is already showing it), and the caller opens it as usual.
    pub(super) fn views_single_hit(&mut self, app: PApp) -> bool {
        if self.views.restoring || self.session.is_none() || !self.views.model.is_single(app.id()) || matches!(&self.screen, Screen::App(_, p) if *p == app) {
            return false;
        }
        if let Some(i) = self.panes.ws.as_ref().and_then(|ws| Self::panes_pane_of(ws, app)) {
            self.ws_focus(i);
            self.say_info(format!("{} is already open: went to it", app.id().to_uppercase()));
            return true;
        }
        let found = self.views.slots.iter().find_map(|(id, s)| match &s.screen {
            Screen::App(_, p) if *p == app => Some((*id, None)),
            _ => s.ws.as_ref().and_then(|ws| Self::panes_pane_of(ws, app)).map(|i| (*id, Some(i))),
        });
        let Some((id, pane)) = found else { return false };
        self.views_goto(id);
        if self.views.cur == id {
            if let Some(i) = pane {
                self.ws_focus(i);
            }
            self.say_info(format!("{} is already open in the view {}: went to it", app.id().to_uppercase(), self.view_name()));
        }
        true
    }

    /// The apps of a template, in pane order: the first fills the screen; with more, a layout is made and each opens in its pane.
    /// Apps the role may not open, or that are hidden in cloud mode, are left out; a layout that does not fit leaves the first app only.
    fn views_open_tiles(&mut self, tiles: &[String]) {
        let Some(cx) = self.cx() else { return };
        let apps: Vec<PApp> = tiles
            .iter()
            .filter_map(|t| PApp::ALL.into_iter().find(|a| a.id() == t))
            .filter(|a| *a != PApp::Inbox && cx.session.policy.allows_app(*a) && !self.cloud.hides_app(*a))
            .take(4)
            .collect();
        let Some(first) = apps.first().copied() else { return };
        self.open(first);
        if apps.len() < 2 || !self.panes_switch_on() {
            return;
        }
        let layout = match apps.len() {
            2 => "cols-50-50",
            3 => "thirds",
            _ => "grid",
        };
        if self.ws_apply(layout, Some(0), true).is_ok() {
            for (i, a) in apps.iter().enumerate().skip(1) {
                self.ws_focus(i);
                self.open(*a);
            }
            self.ws_focus(0);
        }
    }

    /// The screen was unlocked: go on to the view that asked for the password, or back to the first view when the person chose that.
    pub(super) fn views_after_unlock(&mut self) {
        if let Some(id) = self.views.pending.take() {
            self.views_switch(id);
        } else if self.views.model.reset_on_lock {
            let first = self.views.model.views[0].id;
            self.views_switch(first);
        }
    }

    /// The screen saver (or the black screen) ended without a lock: back to the first view when the person chose that. A locked screen
    /// is left alone here: its unlock does this ([`Shell::views_after_unlock`]).
    pub(super) fn views_after_saver(&mut self) {
        if self.session.is_some() && !self.is_locked() && self.views.model.reset_on_lock && self.views.pending.is_none() {
            let first = self.views.model.views[0].id;
            if self.views.cur != first {
                self.views_switch(first);
            }
        }
    }

    // ------------------------------------------------------------------ drawing

    /// Whether the chip is wanted in the top bar: signed in and two or more views.
    pub(super) fn view_chip_wanted(&self) -> bool {
        self.session.is_some() && self.views.model.views.len() >= 2
    }

    /// The chip's words: the number and name of the view that shows, and "locked" when it asks for the password.
    pub(super) fn view_chip_text(&self) -> String {
        let n = self.views.model.views.iter().position(|v| v.id == self.views.cur).unwrap_or(0);
        let (name, locked) = self.views.model.views.get(n).map(|v| (v.name.clone(), v.locked)).unwrap_or_default();
        format!("{} {}{}", n + 1, name, if locked { " (locked)" } else { "" })
    }

    /// The width the chip takes in a bar where an icon is `d` wide (an icon and the words, like the host switch).
    pub(super) fn view_chip_width(&self, d: f32) -> f32 {
        d + self.view_chip_text().chars().count().min(22) as f32 * d * 0.24 + d * 0.3
    }

    /// The one chip of the top bar that stands for the strip that was at the bottom right: tap or Enter steps to the next view
    /// (the jump and step chords and the chat tool reach any view directly). `icon_only` is the home bar's slot (the number only).
    pub(super) fn draw_view_chip(&mut self, g: &mut Gfx, r: R, s: f32, accent: [u8; 4], icon_only: bool) {
        let hot = g.hovered(r);
        crate::fx::chrome_button(g, r, s, hot, accent);
        let text = self.view_chip_text();
        let size = 13.0 * s;
        if icon_only {
            let num = text.split(' ').next().unwrap_or("");
            let tw = g.text_width(size, num, Face::Bold);
            g.text(r.x + (r.w - tw) / 2.0, r.y + (r.h - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, num, Face::Bold);
        } else {
            let room = (r.w - 16.0 * s).max(0.0);
            let fit = g.fit(size, &text, Face::Bold, room);
            g.text(r.x + 10.0 * s, r.y + (r.h - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, &fit, Face::Bold);
        }
        g.hit(r, Event::Tab(TAB_CHIP), "switch view");
    }
}
