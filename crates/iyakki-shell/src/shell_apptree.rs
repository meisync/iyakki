//! The running-apps switcher of Shift+Super (F-SHELL-APPTREE, owner 2026-12-20): an overlay like the host switch's list that shows the apps that run as a
//! TREE (an app, and under it the instances it lists: the tabs of the Browser, the files of the Editor, the sessions of the Terminal), to switch or close
//! quickly. The model (rows, keys, filter, the card that asks before unsaved work is closed, the chat tools) is `crate::apps::sdk_apptree`; the small pictures
//! are `crate::apps::sdk_apppreview`. This file only reads the running apps, draws the overlay, routes the keys and clicks and carries out the switch or the close.
//!
//! * Keyboard and mouse only: nothing here touches how touch is routed (frozen); the clicks are the same `Event::Tab` regions every popup of the bar uses.
//! * Cheap: opening reads what the apps already keep (`App::instances` is a read of a copy the app holds, never a call that waits); the pictures are only READ
//!   from the cache, which the heartbeat of the frame fills every two seconds by sampling the frame that was drawn anyway (about 320 by 200, never a full copy).
//! * Private: a screen that shows secrets (`App::preview_private`, a dialog that names a vault, key, password or update, the built-in secret tiles, and any app
//!   that is not a built-in tile) shows a lock, never a picture. Pictures go with sign-out, the lock and the closing of the app; nothing leaves this program.
//! * The CORE owns the truth of what the person runs: this reads the apps the shell holds for the person who is signed in (one switcher for one person; with
//!   several people signed in on several computers each screen has its own, as the switch of computers does) and every change is audited by names.
//!
//! HOW TO REMOVE: delete this file and `shell_apptree_tests.rs`, their `mod` lines in shell.rs, the `apptree` field, the arm in `handle`, the call in `render_frame`,
//! `fn_tick` and `end_session`, `FnKey::AppSwitcher` (uikit, input.rs, shell_fnkeys.rs), the three `App` methods and the three tools in `shell_app_tools.rs`.

use super::*;
use crate::apps::sdk_apppreview::{Preview, PreviewPolicy, SharedPreviews};
use crate::apps::sdk_apptree::{self as at, InstanceInfo, Outcome, RunningApp, Switcher, TKey};

const TAB_BACKDROP: usize = 0x4DC0;
const TAB_YES: usize = 0x4DC1;
const TAB_NO: usize = 0x4DC2;
const TAB_PANEL: usize = 0x4DC3;
const TAB_ROW: usize = 0x4E00;
const TAB_CLOSE: usize = 0x4E40;
const MAX_ROWS: usize = 64;
/// The id an app's one unnamed instance has when it holds unsaved work (so the close asks).
const SELF_INSTANCE: &str = "-";
/// The picture of the app in front is refreshed every this many heartbeats (about 2 s at 30 a second).
const SHOT_EVERY: u64 = 60;

#[derive(Default)]
pub(super) struct AppTreeUi {
    pub(super) sw: Option<Switcher>,
    pub(super) previews: SharedPreviews,
    policy: Option<PreviewPolicy>,
    /// The rows of the list as drawn last (index into the rows), for the wheel.
    top: usize,
}

fn secret_dialog(title: &str) -> bool {
    let t = title.to_lowercase();
    ["vault", "password", "passphrase", "key", "secret", "token", "update", "sign in", "sign-in", "recovery"].iter().any(|w| t.contains(w))
}

impl AppTreeUi {
    fn policy(&mut self) -> &PreviewPolicy {
        self.policy.get_or_insert_with(|| {
            let mut p = PreviewPolicy::default();
            for a in PApp::ALL {
                p.allow(a.id());
            }
            p
        })
    }
}

fn one(policy: &PreviewPolicy, pa: PApp, app: &dyn App, current: bool, background: bool) -> RunningApp {
    let mut instances = app.instances();
    if instances.is_empty() {
        if let Some(u) = app.unsaved_work() {
            instances.push(InstanceInfo { id: SELF_INSTANCE.into(), title: u.what, dirty: true });
        }
    }
    let private = policy.private(pa.id()) || app.preview_private() || app.dialog_title().is_some_and(|t| secret_dialog(&t));
    RunningApp { app: pa.id().to_string(), title: pa.label(), current, background, instances, private }
}

/// What the tools ask of the shell.
struct ShellControl<'a>(&'a mut Shell);

impl at::Control for ShellControl<'_> {
    fn focus(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        self.0.apptree_switch(app, instance)
    }
    fn close(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        self.0.apptree_close(app, instance)
    }
}

impl Shell {
    pub(super) fn apptree_open(&self) -> bool {
        self.session.is_some() && self.apptree.sw.is_some()
    }

    pub(super) fn is_apptree_tab(n: usize) -> bool {
        n == TAB_BACKDROP || n == TAB_PANEL || n == TAB_YES || n == TAB_NO || (TAB_ROW..TAB_ROW + MAX_ROWS).contains(&n) || (TAB_CLOSE..TAB_CLOSE + MAX_ROWS).contains(&n)
    }

    /// The running apps of the signed-in person, the one in front first, then the ones in the background, then the others.
    pub(super) fn apptree_running(&mut self) -> Vec<RunningApp> {
        if self.session.is_none() {
            return Vec::new();
        }
        self.apptree.policy();
        let Some(policy) = self.apptree.policy.as_ref() else { return Vec::new() };
        let (mut front, mut bg, mut rest): (Vec<RunningApp>, Vec<RunningApp>, Vec<RunningApp>) = (Vec::new(), Vec::new(), Vec::new());
        if let Screen::App(app, pa) = &self.screen {
            front.push(one(policy, *pa, app.as_ref(), true, false));
        }
        for (pa, app) in &self.bg.held {
            bg.push(one(policy, *pa, app.as_ref(), false, true));
        }
        if let Some((app, pa)) = &self.stash {
            rest.push(one(policy, *pa, app.as_ref(), false, false));
        }
        if let Some(ws) = self.panes.ws.as_mut() {
            ws.each_content(&mut |c| {
                if let Some((app, pa)) = c {
                    rest.push(one(policy, *pa, app.as_ref(), false, false));
                }
            });
        }
        let mut all = front;
        all.extend(bg);
        for r in rest {
            if !all.iter().any(|a| a.app == r.app) {
                all.push(r);
            }
        }
        // a picture of a screen that shows secrets now is dropped at once
        let flags: Vec<(String, bool)> = all.iter().map(|a| (a.app.clone(), a.private)).collect();
        self.apptree.previews.with(|c| {
            for (a, p) in &flags {
                c.set_private(a, None, *p);
            }
        });
        all
    }

    /// Shift+Super: open the switcher, or close it when it is open.
    pub(super) fn apptree_toggle(&mut self) {
        if self.apptree_open() {
            return self.apptree_close_ui();
        }
        if self.session.is_none() || self.is_locked() || self.clip.is_some() {
            return;
        }
        let apps = self.apptree_running();
        self.devpop.close();
        self.brand.close();
        self.installs.close();
        self.vol_close();
        self.hosts_close();
        self.help = false;
        self.apptree.top = 0;
        self.apptree.sw = Some(Switcher::new(apps));
        mark_stale!(self);
    }

    pub(super) fn apptree_close_ui(&mut self) {
        self.apptree.sw = None;
        mark_stale!(self);
    }

    /// Nothing of the person stays: sign-out, the lock and a suspend drop the pictures (zeroed) and the open switcher.
    pub(super) fn apptree_forget(&mut self) {
        self.apptree.sw = None;
        self.apptree.previews.clear();
    }

    /// Every heartbeat: a switcher that is open reads the list again now and then (an app closed, another started) and goes with the session or the lock.
    pub(super) fn apptree_tick(&mut self) {
        if self.apptree.sw.is_none() {
            return;
        }
        if self.session.is_none() || self.is_locked() {
            return self.apptree_forget();
        }
        if self.tick % 15 == 0 {
            let apps = self.apptree_running();
            if let Some(sw) = self.apptree.sw.as_mut() {
                sw.set_apps(apps);
            }
            mark_stale!(self);
        }
    }

    /// The tool side: the list in words and the two actions.
    pub(super) fn apptree_tool(&mut self, tool: &str, args: &str) -> Result<String, String> {
        if self.session.is_none() {
            return Err("nobody is signed in".into());
        }
        if self.is_locked() && tool != "apps_running_tree" {
            return Err("the screen is locked: the person has to unlock it first".into());
        }
        let apps = self.apptree_running();
        at::run_tool(&apps, tool, args, &mut ShellControl(self))
    }

    fn apptree_find(pa: &str) -> Option<PApp> {
        PApp::ALL.into_iter().find(|p| p.id() == pa)
    }

    /// Bring an app (and one of its instances) to the front.
    pub(super) fn apptree_switch(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        let pa = Self::apptree_find(app).ok_or_else(|| format!("{app} is not an app"))?;
        if self.is_locked() {
            return Err("the screen is locked".into());
        }
        let front = matches!(&self.screen, Screen::App(_, p) if *p == pa);
        if !front {
            if self.background_held(pa) {
                self.bring_back_held(pa);
            } else {
                self.open(pa);
            }
        }
        if !matches!(&self.screen, Screen::App(_, p) if *p == pa) {
            return Err(format!("{app} could not be brought to the front"));
        }
        if let Some(i) = instance.filter(|i| *i != SELF_INSTANCE) {
            let Some(cx) = self.cx() else { return Err("nobody is signed in".into()) };
            let ok = match &mut self.screen {
                Screen::App(a, _) => a.focus_instance(i, &cx),
                _ => false,
            };
            if !ok {
                return Err(format!("{app} could not show {i}"));
            }
        }
        if let Some(u) = self.session.as_ref().map(|s| s.user.clone()) {
            self.env.audit.record(&u, "app.switch", &format!("{app}{}", instance.map(|i| format!("/{i}")).unwrap_or_default()));
        }
        mark_stale!(self);
        Ok(format!("{app} is in front."))
    }

    /// Close an app, or one instance of it (the person was asked about unsaved work already).
    pub(super) fn apptree_close(&mut self, app: &str, instance: Option<&str>) -> Result<String, String> {
        let pa = Self::apptree_find(app).ok_or_else(|| format!("{app} is not an app"))?;
        if self.is_locked() {
            return Err("the screen is locked".into());
        }
        let user = self.session.as_ref().map(|s| s.user.clone()).ok_or("nobody is signed in")?;
        if let Some(i) = instance.filter(|i| *i != SELF_INSTANCE) {
            let Some(cx) = self.cx() else { return Err("nobody is signed in".into()) };
            let mut done = false;
            if let Screen::App(a, p) = &mut self.screen {
                if *p == pa {
                    done = a.close_instance(i, &cx);
                }
            }
            if !done {
                done = self.bg.held.iter_mut().any(|(p, a)| *p == pa && a.close_instance(i, &cx));
            }
            if !done {
                return Err(format!("{app} did not close {i}"));
            }
            self.env.audit.record(&user, "app.instance.close", &format!("{app}/{i}"));
            mark_stale!(self);
            return Ok(format!("{app}/{i} is closed."));
        }
        if matches!(&self.screen, Screen::App(_, p) if *p == pa) {
            self.leave_app();
        } else if !self.close_held(pa) {
            return Err(format!("{app} is open in a pane or under another app: close it there (Back)"));
        }
        self.apptree.previews.with(|c| c.drop_app(app));
        self.env.audit.record(&user, "app.close", app);
        mark_stale!(self);
        Ok(format!("{app} is closed."))
    }

    // ------------------------------------------------------------------------------------------------ events

    pub(super) fn apptree_event(&mut self, ev: &Event) {
        let Some(sw) = self.apptree.sw.as_mut() else { return };
        let out = match ev {
            Event::Tab(TAB_BACKDROP) => {
                if sw.asking() {
                    sw.cancel();
                    Outcome::None
                } else {
                    Outcome::Leave
                }
            }
            Event::Tab(TAB_YES) => sw.key(TKey::Enter),
            Event::Tab(TAB_NO) => sw.key(TKey::Esc),
            Event::Tab(n) if (TAB_ROW..TAB_ROW + MAX_ROWS).contains(n) => sw.click(self.apptree.top + (n - TAB_ROW)),
            Event::Tab(n) if (TAB_CLOSE..TAB_CLOSE + MAX_ROWS).contains(n) => sw.click_close(self.apptree.top + (n - TAB_CLOSE)),
            Event::Scroll(d) => sw.key(if *d > 0 { TKey::Up } else { TKey::Down }),
            Event::Key(k) => {
                let tk = match k {
                    Key::Up | Key::Nav { nav: Nav::Up, .. } => TKey::Up,
                    Key::Down | Key::Nav { nav: Nav::Down, .. } => TKey::Down,
                    Key::Left | Key::Nav { nav: Nav::Left, .. } => TKey::Left,
                    Key::Right | Key::Nav { nav: Nav::Right, .. } => TKey::Right,
                    Key::Enter => TKey::Enter,
                    Key::Delete => TKey::Delete,
                    Key::Esc => TKey::Esc,
                    Key::Backspace => TKey::Backspace,
                    Key::Char(c) => TKey::Char(*c),
                    _ => return,
                };
                sw.key(tk)
            }
            _ => return,
        };
        match out {
            Outcome::None | Outcome::Ask(_) => {}
            Outcome::Leave => self.apptree_close_ui(),
            Outcome::Switch { app, instance } => {
                self.apptree_close_ui();
                if let Err(e) = self.apptree_switch(&app, instance.as_deref()) {
                    self.say(e);
                }
            }
            Outcome::Close { app, instance } => {
                if let Err(e) = self.apptree_close(&app, instance.as_deref()) {
                    self.say(e);
                }
                let apps = self.apptree_running();
                if let Some(sw) = self.apptree.sw.as_mut() {
                    sw.set_apps(apps);
                }
            }
        }
        mark_stale!(self);
    }

    // ------------------------------------------------------------------------------------------------ pictures and drawing

    /// Called once a frame after the screen was drawn and before the overlays: every `SHOT_EVERY` heartbeats the app in front is sampled down to a small picture
    /// (a private screen is never kept). The switcher never asks for a picture to be made; it reads this cache.
    pub(super) fn apptree_frame(&mut self, g: &mut Gfx) {
        if self.session.is_none() || self.is_locked() || self.apptree.sw.is_some() {
            return;
        }
        if self.tick % SHOT_EVERY != 1 {
            return;
        }
        let Screen::App(app, pa) = &self.screen else { return };
        self.apptree.policy();
        let private = self.apptree.policy.as_ref().is_none_or(|p| p.private(pa.id())) || app.preview_private() || app.dialog_title().is_some_and(|t| secret_dialog(&t));
        let id = pa.id();
        if private {
            self.apptree.previews.with(|c| c.set_private(id, None, true));
            return;
        }
        let (w, h) = (g.width(), g.height());
        let now = self.tick * 33;
        let px = g.pm_mut().data();
        self.apptree.previews.try_offer(id, None, w, h, px, now);
    }

    fn apptree_icon(app: &str) -> Icon {
        PApp::ALL.into_iter().find(|p| p.id() == app).and_then(|p| TILES.iter().find(|t| t.app == p)).map_or(Icon::Chat, |t| t.icon)
    }

    fn draw_thumb(&self, g: &mut Gfx, r: R, s: f32, row: &at::Row) {
        let pv = self.apptree.previews.peek(&row.app, None);
        match pv {
            Preview::Pic(t) if !row.private => {
                // keep the picture's shape inside the box
                let k = (r.w / t.w as f32).min(r.h / t.h as f32);
                let (pw, ph) = (t.w as f32 * k, t.h as f32 * k);
                g.rgba_picture(r.x + (r.w - pw) / 2.0, r.y + (r.h - ph) / 2.0, pw, ph, t.w, t.h, &t.rgba);
            }
            other => {
                g.rrect(r.x, r.y, r.w, r.h, 4.0 * s, rgb(24, 28, 40));
                if row.private || matches!(other, Preview::Private) {
                    // a lock: the screen of this app shows secrets
                    g.icon(Icon::Lock, r.x + r.w / 2.0, r.y + r.h / 2.0, (r.h * 0.5).min(48.0 * s), MUTED);
                } else {
                    g.icon(Self::apptree_icon(&row.app), r.x + r.w / 2.0, r.y + r.h / 2.0, (r.h * 0.5).min(48.0 * s), MUTED);
                }
            }
        }
        g.rrect_outline(r.x, r.y, r.w, r.h, 4.0 * s, 1.0, rgb(70, 78, 100));
    }

    pub(super) fn draw_apptree(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        if !self.apptree_open() {
            return;
        }
        // everything outside the panel closes it (registered first, so the panel's own regions are above it)
        let screen = R::new(0.0, 0.0, w as f32, h as f32);
        g.rect(0.0, 0.0, w as f32, h as f32, crate::fx::with_alpha(rgb(0, 0, 0), 120));
        g.hit(screen, Event::Tab(TAB_BACKDROP), "close the running apps");
        let (rows, cursor, filter, asking, ask_what) = {
            let Some(sw) = self.apptree.sw.as_ref() else { return };
            (sw.rows(), sw.cursor(), sw.filter().to_string(), sw.asking(), sw.ask_card().map(|c| c.what.clone()))
        };
        let pw = (w as f32 - 40.0 * s).min(980.0 * s);
        let row_h = 40.0 * s;
        let head = 54.0 * s;
        let foot = 30.0 * s;
        let ph = (h as f32 - 60.0 * s).min(head + foot + row_h * (rows.len().max(1)) as f32 + 12.0 * s).max(head + foot + row_h * 3.0);
        let panel = R::new((w as f32 - pw) / 2.0, (h as f32 - ph) / 2.0, pw, ph);
        crate::fx::modal_panel(g, panel, s * 0.6, crate::fx::CYAN, false);
        g.hit(panel, Event::Tab(TAB_PANEL), "running apps");
        let title = if filter.is_empty() { "Running apps".to_string() } else { format!("Running apps: {filter}") };
        g.text(panel.x + 16.0 * s, panel.y + 14.0 * s, 17.0 * s, TEXT, &title, Face::Bold);
        g.text(panel.x + 16.0 * s, panel.y + 34.0 * s, 12.0 * s, MUTED, "Type to filter  (/ first lets it begin with x)", Face::Sans);
        let list_w = pw * 0.56;
        let area_h = ph - head - foot;
        let fit_rows = ((area_h / row_h) as usize).max(1);
        let top = if cursor >= fit_rows { cursor + 1 - fit_rows } else { 0 }.min(rows.len().saturating_sub(fit_rows));
        self.apptree.top = top;
        for (n, row) in rows.iter().enumerate().skip(top).take(fit_rows.min(MAX_ROWS)) {
            let i = n - top;
            let y = panel.y + head + i as f32 * row_h;
            let x = panel.x + 10.0 * s + row.depth as f32 * 24.0 * s;
            let rr = R::new(x, y, list_w - 20.0 * s - row.depth as f32 * 24.0 * s, row_h - 4.0 * s);
            crate::fx::row_at(g, rr.x, rr.y, rr.w, rr.h, 6.0 * s, n == cursor, g.hovered(rr), crate::fx::CYAN);
            g.hit(rr, Event::Tab(TAB_ROW + i), &format!("switch to {}", row.title));
            // the fold mark
            if row.expandable {
                let (cx, cy, k) = (rr.x + 10.0 * s, rr.y + rr.h / 2.0, 4.5 * s);
                let pts = if row.expanded { vec![(cx - k, cy - k * 0.6), (cx + k, cy - k * 0.6), (cx, cy + k * 0.8)] } else { vec![(cx - k * 0.6, cy - k), (cx + k * 0.8, cy), (cx - k * 0.6, cy + k)] };
                g.polygon(&pts, MUTED);
            }
            let th = R::new(rr.x + 20.0 * s, rr.y + 3.0 * s, 44.0 * s, rr.h - 6.0 * s);
            if row.depth == 0 {
                self.draw_thumb(g, th, s, row);
            }
            let tx = th.x + th.w + 8.0 * s;
            let close_w = 28.0 * s;
            let mut label = row.title.clone();
            if row.current {
                label.push_str("  (in front)");
            }
            let ink = if n == cursor { crate::fx::bar_accent() } else { TEXT };
            let t = g.fit(13.5 * s, &label, Face::Bold, rr.x + rr.w - close_w - tx - 8.0 * s);
            g.text(tx, rr.y + 4.0 * s, 13.5 * s, ink, &t, Face::Bold);
            let mut sub = row.note.clone();
            if row.dirty {
                if !sub.is_empty() {
                    sub.push_str("  ·  ");
                }
                sub.push_str("unsaved work");
            }
            if !sub.is_empty() {
                let t = g.fit(11.5 * s, &sub, Face::Sans, rr.x + rr.w - close_w - tx - 8.0 * s);
                g.text(tx, rr.y + rr.h - 6.0 * s - 11.5 * s, 11.5 * s, if row.dirty { rgb(255, 196, 94) } else { MUTED }, &t, Face::Sans);
            }
            let cr = R::new(rr.x + rr.w - close_w, rr.y + (rr.h - close_w) / 2.0, close_w, close_w);
            let hot = g.hovered(cr);
            g.line(cr.x + 9.0 * s, cr.y + 9.0 * s, cr.x + close_w - 9.0 * s, cr.y + close_w - 9.0 * s, 1.6, if hot { rgb(255, 120, 120) } else { MUTED });
            g.line(cr.x + close_w - 9.0 * s, cr.y + 9.0 * s, cr.x + 9.0 * s, cr.y + close_w - 9.0 * s, 1.6, if hot { rgb(255, 120, 120) } else { MUTED });
            g.hit(cr, Event::Tab(TAB_CLOSE + i), &format!("close {}", row.title));
        }
        if rows.is_empty() {
            g.text(panel.x + 20.0 * s, panel.y + head + 8.0 * s, 13.5 * s, MUTED, if filter.is_empty() { "No apps are running." } else { "Nothing matches." }, Face::Sans);
        }
        // the big picture of the highlighted row
        if let Some(row) = rows.get(cursor) {
            let big = R::new(panel.x + list_w + 4.0 * s, panel.y + head, pw - list_w - 20.0 * s, (pw - list_w - 20.0 * s) * 0.625);
            self.draw_thumb(g, big, s, row);
            let line = if row.private { "Hidden: this screen may show secrets" } else { "The last view of this app" };
            g.text(big.x, big.y + big.h + 8.0 * s, 12.0 * s, MUTED, line, Face::Sans);
        }
        g.text(panel.x + 16.0 * s, panel.y + ph - foot + 6.0 * s, 12.0 * s, MUTED, "Enter switch   Right/Left open/fold   Delete or x close   Esc leave", Face::Sans);
        if asking {
            let card = R::new(panel.x + pw * 0.2, panel.y + ph * 0.3, pw * 0.6, 130.0 * s);
            crate::fx::modal_panel(g, card, s * 0.6, crate::fx::CYAN, true);
            let what = ask_what.unwrap_or_default();
            let lines = g.wrap(13.5 * s, &format!("{what}. Close it anyway and lose it?"), Face::Sans, card.w - 24.0 * s);
            for (i, t) in lines.iter().take(3).enumerate() {
                g.text(card.x + 12.0 * s, card.y + 12.0 * s + i as f32 * 18.0 * s, 13.5 * s, TEXT, t, Face::Sans);
            }
            let bw = (card.w - 36.0 * s) / 2.0;
            for (i, (label, tab)) in [("Close anyway", TAB_YES), ("Keep it", TAB_NO)].into_iter().enumerate() {
                let b = R::new(card.x + 12.0 * s + i as f32 * (bw + 12.0 * s), card.y + card.h - 44.0 * s, bw, 32.0 * s);
                let c = crate::fx::pill(g, b, s, crate::fx::CYAN, g.hovered(b), true);
                let lw = g.text_width(14.0 * s, label, Face::Bold);
                g.text(b.x + (b.w - lw) / 2.0, b.y + (b.h - 14.0 * s) / 2.0 - s, 14.0 * s, c, label, Face::Bold);
                g.hit(b, Event::Tab(tab), label);
            }
        }
    }
}
