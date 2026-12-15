//! The host switch in the top bar (D-HOSTSWITCH-1, F-FLEET-48): a chip with an icon and the name of the computer in front of the person, a list
//! of the computers of the pair group under it (`name . up . working`, the master first, a computer that is not up greyed), one tap to show a host's
//! screen on a display of this computer, and the way back (the master's own row, Control + Alt + Home).
//!
//! The model is `iyakki_ui_sdk::hostswitch::HostSwitch` over the Machines port of the core (the same calls as the chat tools `machines_list`,
//! `machine_show`, `machine_back`, so the core asks the person and writes the audit by names). This file only draws it, routes the person's
//! taps and keys to it and carries out what it asks of the displays: [`Cmd::ShowHost`] puts the MACHINES tile (F-FLEET-33, once SAMPLE on its Machines pane) on the chosen
//! display (what was there is kept), [`Cmd::Restore`] gives the display back what it held. The other displays are never touched.
//!
//! To remove: delete this file and its tests, its `mod` lines in shell.rs, the `hosts` field, `Extra::Hosts` and `BarButton::Hosts`, the arms in
//! `dispatch` and the call in `fn_tick`.

use super::*;
use crate::stale_stats::mark_stale;
use iyakki_apps::hostswitch_api::{self as hs, DisplayChoice, HostDisplays, HostSwitch};
use std::sync::{Arc, Mutex};

/// Clicks (`Event::Tab`): the chip, the rows of the list (+ i), the display buttons (+ i), Allow and Deny.
pub(super) const TAB_CHIP: usize = 0x4D80;
const TAB_ROW: usize = 0x4D81;
const TAB_DISP: usize = 0x4D90;
const TAB_YES: usize = 0x4D9A;
const TAB_NO: usize = 0x4D9B;

/// What the model asked of the displays; the shell does it after the call returns (the model never holds the shell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cmd {
    ShowHost(usize),
    Restore(usize),
}

type Content = (Option<(Box<dyn App>, PApp)>, Option<String>);

/// What a display held before it showed a host.
enum Saved {
    /// A pane of a workspace: (display, pane, its content).
    Pane(usize, usize, Content),
    /// The one screen of a shell with no workspace.
    Screen(Option<(Box<dyn App>, PApp)>),
}

/// The displays as the model sees them: a count the shell keeps current, and a queue of what to do.
struct ShellDisplays {
    count: Arc<Mutex<usize>>,
    queue: Arc<Mutex<Vec<Cmd>>>,
}

impl HostDisplays for ShellDisplays {
    fn displays(&self) -> Vec<DisplayChoice> {
        let n = (*self.count.lock().unwrap_or_else(std::sync::PoisonError::into_inner)).max(1);
        (0..n).map(|i| DisplayChoice { index: i, name: format!("Display {}", i + 1) }).collect()
    }
    fn show_host_on(&mut self, d: usize) -> Result<(), String> {
        if d >= self.displays().len() {
            return Err(format!("there is no display {}", d + 1));
        }
        self.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(Cmd::ShowHost(d));
        Ok(())
    }
    fn restore_master(&mut self, d: usize) -> Result<(), String> {
        self.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(Cmd::Restore(d));
        Ok(())
    }
}

pub(super) struct HostsUi {
    sw: Option<HostSwitch>,
    count: Arc<Mutex<usize>>,
    queue: Arc<Mutex<Vec<Cmd>>>,
    saved: Option<Saved>,
    /// Where the chip stood in the last frame (the list hangs under it) and the rows' rectangles.
    chip: Option<R>,
    /// The tick of the last read of the fleet.
    read_at: u64,
}

impl Default for HostsUi {
    fn default() -> HostsUi {
        HostsUi { sw: None, count: Arc::new(Mutex::new(1)), queue: Arc::default(), saved: None, chip: None, read_at: 0 }
    }
}

/// Ticks (about 30 a second) between two reads of the fleet while the list is closed and while it is open.
const READ_CLOSED: u64 = 150;
const READ_OPEN: u64 = 60;

impl Shell {
    /// A test (or the start-up) gives the switch its two ports; the real ones are made on the first beat after sign-in.
    pub(super) fn hosts_install(&mut self, port: Box<dyn hs::MachinesPort>, displays: usize) {
        *self.hosts.count.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = displays;
        let d = ShellDisplays { count: self.hosts.count.clone(), queue: self.hosts.queue.clone() };
        let mut sw = HostSwitch::new(port, Box::new(d));
        sw.refresh();
        self.hosts.sw = Some(sw);
    }

    /// Whether the chip is drawn: signed in, and a pair group with another computer in it.
    pub(super) fn hosts_visible(&self) -> bool {
        self.session.is_some() && self.hosts.sw.as_ref().is_some_and(|s| s.visible())
    }

    pub(super) fn hosts_open(&self) -> bool {
        self.session.is_some() && self.hosts.sw.as_ref().is_some_and(|s| s.is_open())
    }

    /// The width the chip takes in a bar where an icon is `d` wide.
    pub(super) fn hosts_chip_width(&self, d: f32) -> f32 {
        let name = self.hosts.sw.as_ref().map(|s| hs::chip_text(&s.chip_label(), 20)).unwrap_or_default();
        // a bold label with a number needs a little more room per letter than a plain name (KI-5997)
        let per = if self.hosts.sw.as_ref().is_some_and(|s| !s.asks().is_empty()) { 0.3 } else { 0.22 };
        d + name.chars().count() as f32 * d * per + d * 0.3
    }

    /// Every heartbeat: make the switch when a person signed in, read the fleet now and then, do what the model asked of the displays.
    pub(super) fn hosts_tick(&mut self) {
        if self.session.is_none() {
            if self.hosts.sw.is_some() && self.hosts.saved.is_none() {
                self.hosts.sw = None;
            }
            return;
        }
        *self.hosts.count.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.host_display_count();
        if self.hosts.sw.is_none() {
            // tests never reach the real core's fleet; they install a fake with `hosts_install`
            if cfg!(test) {
                return;
            }
            let Some(cx) = self.cx() else { return };
            self.hosts_install(Box::new(crate::apps::machines_port::CoreMachinesPort::new(&cx)), self.host_display_count());
        }
        let every = if self.hosts_open() { READ_OPEN } else { READ_CLOSED };
        if self.tick.saturating_sub(self.hosts.read_at) >= every {
            self.hosts.read_at = self.tick;
            let was = self.hosts.sw.as_ref().map(|s| s.chip());
            if let Some(sw) = self.hosts.sw.as_mut() {
                sw.refresh();
            }
            // the host was sent back by the other end, the chord on the shown screen or the core: the display gets its own screen again
            let shown = self.hosts.sw.as_ref().is_some_and(|s| s.rows().iter().any(|r| !r.is_master && r.current));
            if !shown && self.hosts.saved.is_some() {
                if let Some(sw) = self.hosts.sw.as_mut() {
                    let _ = sw.back();
                }
            }
            // a host that chat started (`machine_show`, maybe with a `display`) is put on its display (F-FLEET-49)
            if shown && self.hosts.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty() {
                if let Some(sw) = self.hosts.sw.as_mut() {
                    let _ = sw.place_shown();
                }
            }
            if was != self.hosts.sw.as_ref().map(|s| s.chip()) {
                mark_stale!(self);
            }
        }
        self.hosts_apply();
    }

    /// Carry out the displays' part of what the model decided.
    pub(super) fn hosts_apply(&mut self) {
        let cmds: Vec<Cmd> = std::mem::take(&mut *self.hosts.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for c in cmds {
            match c {
                Cmd::ShowHost(d) => self.hosts_put_host(d),
                Cmd::Restore(d) => self.hosts_restore(d),
            }
            mark_stale!(self);
        }
        let lines = self.hosts.sw.as_mut().map(|s| s.take_audit()).unwrap_or_default();
        if let Some(user) = self.session.as_ref().map(|s| s.user.clone()) {
            for l in lines {
                let (what, rest) = l.split_once(' ').unwrap_or((&l, ""));
                self.env.audit.record(&user, what, rest);
            }
        }
    }

    /// F-FLEET-33: Control + Alt + S. In front of the Machines tile it is the tile's own chord (with a computer shown it opens the list over the picture); anywhere
    /// else it opens the Machines tile, under the person's role like any app.
    pub(super) fn hosts_chord(&mut self) {
        let Some(cx) = self.cx() else { return };
        if let Screen::App(a, PApp::Machines) = &mut self.screen {
            a.open_item("chord:machines", &cx);
        } else {
            self.open(PApp::Machines);
        }
        mark_stale!(self);
    }

    /// F-FLEET-21 (KI-5995): Control + Alt + Home. In front of the Machines tile it is the tile's (it comes back to this computer, with the picture up or the list
    /// open over it); anywhere else it is nothing (it never opens the tile).
    pub(super) fn hosts_back_chord(&mut self) {
        let Some(cx) = self.cx() else { return };
        if let Screen::App(a, PApp::Machines) = &mut self.screen {
            a.open_item("chord:back", &cx);
            mark_stale!(self);
        }
    }

    fn hosts_put_host(&mut self, d: usize) {
        let Some(cx) = self.cx() else { return };
        let app = self.make_tile(PApp::Machines, &cx);
        if self.hosts.saved.is_some() {
            // a host is already shown: its screen simply moves (the old content is kept as it was)
            self.hosts_restore(d);
        }
        match self.host_pane_put(d, (Some((app, PApp::Machines)), None)) {
            Some((p, prev)) => self.hosts.saved = Some(Saved::Pane(d, p, prev)),
            None => {
                // no workspace: the one screen shows it, and what was on it is kept
                let tile = self.make_tile(PApp::Machines, &cx);
                let prev = std::mem::replace(&mut self.screen, Screen::App(tile, PApp::Machines));
                self.hosts.saved = Some(Saved::Screen(match prev {
                    Screen::App(a, p) => Some((a, p)),
                    _ => None,
                }));
            }
        }
        self.ctx = None;
    }

    fn hosts_restore(&mut self, _d: usize) {
        match self.hosts.saved.take() {
            Some(Saved::Pane(d, p, prev)) => self.host_pane_restore(d, p, prev),
            Some(Saved::Screen(prev)) => {
                self.screen = match prev {
                    Some((a, p)) => Screen::App(a, p),
                    None => Screen::Launcher,
                };
            }
            None => {}
        }
        self.ctx = None;
    }

    // ------------------------------------------------------------------------------------------------ events

    pub(super) fn is_hosts_tab(n: usize) -> bool {
        n == TAB_CHIP || n == TAB_YES || n == TAB_NO || (TAB_ROW..TAB_ROW + hs::MAX_ROWS).contains(&n) || (TAB_DISP..TAB_DISP + hs::MAX_ROWS).contains(&n)
    }

    pub(super) fn hosts_close(&mut self) {
        if let Some(sw) = self.hosts.sw.as_mut() {
            sw.close();
        }
        mark_stale!(self);
    }

    fn hosts_toggle(&mut self) {
        if self.hosts_open() {
            self.hosts_close();
            return;
        }
        // KI-5997: a master asks to see this screen: the chip leads to the card (in the Machines tile), which only this computer's person answers
        if self.hosts.sw.as_ref().is_some_and(|s| !s.asks().is_empty()) {
            self.hosts_chord();
            return;
        }
        let d = self.host_pointer_display();
        self.devpop.close();
        self.brand.close();
        self.installs.close();
        self.vol_close();
        self.help = false;
        if let Some(sw) = self.hosts.sw.as_mut() {
            sw.open(d);
        }
        mark_stale!(self);
    }

    /// A tap or a key for the switch. Control + Alt + Home is handled by the Machines pane of the shown computer and by the next beat's read.
    pub(super) fn hosts_event(&mut self, ev: &Event) {
        let Some(sw) = self.hosts.sw.as_mut() else { return };
        match ev {
            Event::Tab(TAB_CHIP) => return self.hosts_toggle(),
            Event::Tab(TAB_YES) => {
                sw.answer(true);
            }
            Event::Tab(TAB_NO) => {
                sw.answer(false);
            }
            Event::Tab(n) if (TAB_ROW..TAB_ROW + hs::MAX_ROWS).contains(n) => {
                let id = sw.rows().get(n - TAB_ROW).map(|r| r.id.clone());
                if let Some(id) = id {
                    let _ = sw.pick(&id);
                }
            }
            Event::Tab(n) if (TAB_DISP..TAB_DISP + hs::MAX_ROWS).contains(n) => sw.set_target_display(n - TAB_DISP),
            Event::Key(k) => {
                let uk = match k {
                    Key::Up => hs::UiKey::Up,
                    Key::Down => hs::UiKey::Down,
                    Key::Enter => hs::UiKey::Enter,
                    Key::Esc => hs::UiKey::Esc,
                    Key::Char(c) => hs::UiKey::Char(*c),
                    _ => return,
                };
                sw.key(uk, hs::Mods::NONE);
            }
            _ => {}
        }
        self.hosts_apply();
        mark_stale!(self);
    }

    // ------------------------------------------------------------------------------------------------ drawing

    /// The chip in a bar: an icon of two screens and the name of the computer in front of the person, in the box `r`.
    pub(super) fn draw_hosts_chip(&mut self, g: &mut Gfx, r: R, s: f32, accent: [u8; 4], icon_only: bool) {
        let open = self.hosts_open();
        let hot = g.hovered(r) || open;
        crate::fx::chrome_button(g, r, s, hot, accent);
        let ink = if open { crate::fx::bar_accent() } else { MUTED };
        // two screens, one behind the other; in the home bar's small box (icon_only) they are smaller and sit high so the computer's name fits
        // under them as a short caption (F-FLEET-48)
        let base = s / 2.5;
        let caption = if icon_only { self.hosts.sw.as_ref().map(|sw| hs::chip_text(&sw.chip(), 7)).filter(|n| !n.is_empty()) } else { None };
        let k = if caption.is_some() { s * 0.62 } else { s };
        let c = (r.x + if icon_only { r.w / 2.0 } else { 20.0 * s }, if caption.is_some() { r.y + r.h * 0.36 } else { r.y + r.h / 2.0 });
        g.rrect_outline(c.0 - 9.0 * k, c.1 - 8.0 * k, 13.0 * k, 10.0 * k, 2.0 * k, 1.4, ink);
        g.rrect_outline(c.0 - 4.0 * k, c.1 - 3.0 * k, 13.0 * k, 10.0 * k, 2.0 * k, 1.4, ink);
        if let Some(name) = caption {
            let size = 9.5 * base;
            let name = g.fit(size, &name, Face::Bold, r.w - 2.0 * base);
            let tw = g.text_width(size, &name, Face::Bold);
            let ty = (r.y + r.h - g.line_height(size, Face::Bold) - 2.0 * base).max(r.y);
            g.text(r.x + (r.w - tw) / 2.0, ty, size, MUTED, &name, Face::Bold);
        }
        if !icon_only {
            let name = self.hosts.sw.as_ref().map(|s| hs::chip_text(&s.chip_label(), 20)).unwrap_or_default();
            let room = r.w - 38.0 * s;
            let name = g.fit(13.0 * s, &name, Face::Bold, room.max(0.0));
            g.text(r.x + 34.0 * s, r.y + (r.h - g.line_height(13.0 * s, Face::Bold)) / 2.0, 13.0 * s, TEXT, &name, Face::Bold);
        }
        g.hit(r, Event::Tab(TAB_CHIP), "switch computer");
        self.hosts.chip = Some(r);
    }

    /// The list under the chip (or the question, after a pick). Nothing is drawn while it is closed.
    pub(super) fn draw_hosts_pop(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        if !self.hosts_open() {
            return;
        }
        let Some(sw) = self.hosts.sw.as_ref() else { return };
        let rows = sw.rows();
        let choices = sw.display_choices();
        let touch = w <= 1100;
        let l = hs::popup_layout((w as f32, h as f32), s, touch, rows.len(), choices.len());
        let panel = R::new(l.panel.x, l.panel.y, l.panel.w, l.panel.h);
        crate::fx::modal_panel(g, panel, s * 0.6, crate::fx::CYAN, false);
        if let Some(ask) = sw.pending() {
            // the hard ask: the sentence, then Allow and Deny
            let lines = g.wrap(13.0 * s, &ask.summary, Face::Sans, panel.w - 24.0 * s);
            let lh = g.line_height(13.0 * s, Face::Sans) + 3.0 * s;
            let bh = if touch { 44.0 } else { 32.0 } * s;
            let body = lines.len() as f32 * lh;
            let panel = R::new(panel.x, panel.y, panel.w, (body + bh + 36.0 * s).max(panel.h));
            crate::fx::modal_panel(g, panel, s * 0.6, crate::fx::CYAN, false);
            for (i, t) in lines.iter().enumerate() {
                g.text(panel.x + 12.0 * s, panel.y + 12.0 * s + i as f32 * lh, 13.0 * s, TEXT, t, Face::Sans);
            }
            let by = panel.y + 18.0 * s + body;
            let bw = (panel.w - 36.0 * s) / 2.0;
            for (i, (label, tab)) in [("Allow", TAB_YES), ("Deny", TAB_NO)].into_iter().enumerate() {
                let b = R::new(panel.x + 12.0 * s + i as f32 * (bw + 12.0 * s), by, bw, bh);
                let hot = g.hovered(b);
                let c = crate::fx::pill(g, b, s, crate::fx::CYAN, hot, true);
                let lw = g.text_width(14.0 * s, label, Face::Bold);
                g.text(b.x + (b.w - lw) / 2.0, b.y + (b.h - 14.0 * s) / 2.0 - s, 14.0 * s, c, label, Face::Bold);
                g.hit(b, Event::Tab(tab), label);
            }
            return;
        }
        for (i, (row, r)) in rows.iter().zip(l.rows.iter()).enumerate() {
            let rr = R::new(r.x, r.y, r.w, r.h);
            let hot = g.hovered(rr) && row.pickable;
            crate::fx::row_at(g, rr.x, rr.y, rr.w, rr.h, 6.0 * s, row.current || sw.focus() == i, hot, crate::fx::CYAN);
            let ink = if !row.pickable { DIM } else if row.current { crate::fx::bar_accent() } else { TEXT };
            let t = g.fit(13.5 * s, &row.text(), Face::Sans, rr.w - 16.0 * s);
            g.text(rr.x + 10.0 * s, rr.y + (rr.h - g.line_height(13.5 * s, Face::Sans)) / 2.0, 13.5 * s, ink, &t, Face::Sans);
            // a greyed row is still a target: the tap says why it cannot be picked
            g.hit(rr, Event::Tab(TAB_ROW + i), &if row.pickable { row.name.clone() } else { row.why.clone() });
        }
        for (c, r) in choices.iter().zip(l.displays.iter()) {
            let rr = R::new(r.x, r.y, r.w, r.h);
            crate::fx::row_at(g, rr.x + 2.0 * s, rr.y + 2.0 * s, rr.w - 4.0 * s, rr.h - 4.0 * s, 6.0 * s, sw.target_display() == c.index, g.hovered(rr), crate::fx::CYAN);
            let t = g.fit(12.5 * s, &c.name, Face::Bold, rr.w - 8.0 * s);
            let tw = g.text_width(12.5 * s, &t, Face::Bold);
            g.text(rr.x + (rr.w - tw) / 2.0, rr.y + (rr.h - g.line_height(12.5 * s, Face::Bold)) / 2.0, 12.5 * s, if sw.target_display() == c.index { crate::fx::bar_accent() } else { MUTED }, &t, Face::Bold);
            g.hit(rr, Event::Tab(TAB_DISP + c.index), &format!("show on {}", c.name));
        }
        if let Some(n) = sw.note() {
            let t = g.fit(12.0 * s, n, Face::Sans, panel.w - 16.0 * s);
            g.text(panel.x + 8.0 * s, panel.y + panel.h + 4.0 * s, 12.0 * s, rgb(255, 196, 94), &t, Face::Sans);
        }
    }
}
