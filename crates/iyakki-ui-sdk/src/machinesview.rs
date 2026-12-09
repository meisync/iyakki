//! `MachinesView`: the Machines switcher (F-FLEET-22): the computers of the pair group, each with its state in words and a small picture, a
//! button to show one on this computer and one to come back (docs/development/MULTI-MACHINE-SWITCH-PLAN.md).
//!
//! Showing another computer asks first: a card with its name and fingerprint ("Allow" / "Deny", keys `y` and `n`), the same hard ask as the chat
//! tool `machine_show`. A computer that is not up is not offered for showing: its state and why are in words, with a "Try again" button that
//! reads the list again. Coming back never asks. Nothing on this page opens a network socket or reads a device: everything goes through the
//! [`MachinesPort`].
//!
//! What the app does: `tick()` to read the list (and again every so often), `action(a)` for `owns(a)`, `key(k)`, `draw(...)`.
//! HOW TO REMOVE: see `machines.rs`.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::event::{Mods, Phase, UiEvent, UiKey, SECONDARY};
use crate::geom::Rect;
use crate::machines::{InputOutcome, MachineInfo, MachineInput, MachineState, MachinesAsk, MachinesPort, MachinesRequest, ShownPicture, MAX_MACHINES};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets::{self, ButtonSpec};

const HALF: f32 = 0.5;
const GAPS: f32 = 3.0;
/// The small picture of a computer is wider than it is tall, like a screen.
const PIC_ASPECT: f32 = 1.6;

const A_BACK: u32 = 0;
const A_REFRESH: u32 = 1;
const A_ALLOW: u32 = 2;
const A_DENY: u32 = 3;
const A_HOST_ALLOW: u32 = 4;
const A_HOST_DENY: u32 = 5;
/// The picture of the shown computer (a region of the role Image: the pointer is for it).
const A_SHOWN: u32 = 6;
/// Take or give up the role "this computer's screen may be seen" (F-FLEET-19): the person's own switch for it, beside the chat tool.
const A_HOST_SHARE: u32 = 7;
/// Ticks (about 30 a second) between two reads of the list and of the masters waiting for this computer's person.
const SLOW_EVERY: u32 = 30;
const A_ROW0: u32 = 8;
/// How many action numbers a Machines view uses, from the base the app gave it.
pub const ACTIONS: u32 = A_ROW0 + MAX_MACHINES as u32;

pub struct MachinesView {
    port: Box<dyn MachinesPort>,
    base: u32,
    list: Vec<MachineInfo>,
    read: bool,
    ask: Option<MachinesAsk>,
    error: Option<String>,
    note: Option<String>,
    /// The picture of the shown computer and where it was last drawn (pointer positions are mapped through it).
    shown_pic: Option<ShownPicture>,
    pic_rect: Option<Rect>,
    /// The list is open over the shown computer (Control + Alt + S).
    switcher: bool,
    requests: Vec<MachinesRequest>,
    /// This computer shares its screen (`None`: the port has no such switch) and who is shown it right now.
    sharing: Option<bool>,
    viewed_by: Option<String>,
    buttons: u8,
    ticks: u32,
    /// The size the picture is asked in (the area of the last draw).
    want: (u32, u32),
}

impl MachinesView {
    pub fn new(port: Box<dyn MachinesPort>, action_base: u32) -> MachinesView {
        MachinesView { port, base: action_base, list: Vec::new(), read: false, ask: None, error: None, note: None, shown_pic: None, pic_rect: None, switcher: false, requests: Vec::new(), sharing: None, viewed_by: None, buttons: 0, ticks: 0, want: (1280, 720) }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// Read the list once (call again, or press Try again, to read it anew).
    pub fn tick(&mut self) {
        if !self.read {
            self.refresh();
            self.host_read();
        }
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks % SLOW_EVERY == 0 {
            // the host's card and the list move on their own (a master asked, the other computer went away)
            self.host_read();
            if self.ask.is_none() {
                self.refresh();
            }
        }
        if self.shown().is_some() {
            let after = self.shown_pic.as_ref().map(|p| p.seq).unwrap_or(0);
            if let Some(p) = self.port.picture(after, self.want.0, self.want.1) {
                self.shown_pic = Some(p);
            }
        } else {
            self.shown_pic = None;
            self.switcher = false;
        }
    }

    /// Another computer is shown, its first picture is here, and the picture fills the pane (the list is closed). Until the first picture comes
    /// (the other person has not approved yet, the link is still opening) the list stays, with the state in words and the Back button.
    pub fn viewing(&self) -> bool {
        self.shown().is_some() && self.shown_pic.is_some() && !self.switcher && self.ask.is_none()
    }

    /// The masters waiting for this computer's person.
    pub fn host_requests(&self) -> &[MachinesRequest] {
        &self.requests
    }

    /// What this computer does as a host: who waits, whether it shares its screen, who is shown it now.
    fn host_read(&mut self) {
        self.requests = self.port.host_requests();
        self.sharing = self.port.host_sharing();
        self.viewed_by = self.port.host_viewed_by();
    }

    /// The computer that is shown this computer's screen right now.
    pub fn viewed_by(&self) -> Option<&str> {
        self.viewed_by.as_deref()
    }

    fn input(&mut self, events: Vec<MachineInput>) {
        if events.is_empty() {
            return;
        }
        match self.port.input(events) {
            Ok(InputOutcome::Sent) => {}
            Ok(InputOutcome::Back) => {
                self.note = Some("Back on this computer's own screen.".into());
                self.error = None;
                self.shown_pic = None;
                self.refresh();
            }
            Ok(InputOutcome::Switcher) => {
                self.switcher = true;
                self.refresh();
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    /// A key, text, pointer or wheel event of the person while another computer is shown: it goes to that computer, in order, with the modifiers
    /// around the key; the master's own chords are decided by the core and never leave. `true` when the view took it (always, while viewing).
    pub fn event(&mut self, ev: &UiEvent) -> bool {
        if !self.viewing() {
            return false;
        }
        let evs = match ev {
            UiEvent::Key(k) => key_events(*k, Mods::NONE),
            UiEvent::KeyMod(k, m) => key_events(*k, *m),
            UiEvent::Text(t) => vec![MachineInput::Text(t.clone())],
            UiEvent::Wheel(n) => vec![MachineInput::Wheel { dx: 0, dy: -*n }],
            UiEvent::WheelX(n) => vec![MachineInput::Wheel { dx: -*n, dy: 0 }],
            UiEvent::Pointer(p) => {
                let (Some(r), Some(pic)) = (self.pic_rect, self.shown_pic.as_ref()) else { return true };
                let bit = if p.id == SECONDARY { 2 } else { 1 };
                let inside = r.contains(p.x, p.y);
                let letting_go = matches!(p.phase, Phase::Up | Phase::Cancel) && self.buttons & bit != 0;
                // outside the picture nothing is for the shown computer, except letting go of a button (or a finger) that went down inside it:
                // that is sent at the nearest point of its screen, so nothing stays held there
                if !inside && !letting_go {
                    return true;
                }
                let fx = ((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                let fy = ((p.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0);
                let x = ((fx * pic.screen_w as f32) as i32).min(pic.screen_w.saturating_sub(1) as i32);
                let y = ((fy * pic.screen_h as f32) as i32).min(pic.screen_h.saturating_sub(1) as i32);
                match p.phase {
                    Phase::Down => self.buttons |= bit,
                    Phase::Up | Phase::Cancel => self.buttons &= !bit,
                    Phase::Move => {}
                }
                vec![MachineInput::Pointer { x, y, buttons: self.buttons }]
            }
            _ => return false,
        };
        self.input(evs);
        true
    }

    /// Control + Alt + Home, taken by a host that cannot give the app the chord as keys (KI-5995): with the picture up it is the chord itself (the port lets go
    /// of the keys held on the other computer and the view ends); with the list open over the picture it is the Back button. Nothing shown: nothing happens.
    pub fn chord_back(&mut self) {
        if self.viewing() {
            self.event(&UiEvent::KeyMod(UiKey::Home, Mods { ctrl: true, alt: true, shift: false }));
        } else if self.shown().is_some() {
            self.action(self.base + A_BACK);
        }
    }

    fn refresh(&mut self) {
        match self.port.machines() {
            Ok(l) => {
                self.list = l;
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
        self.read = true;
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn question(&self) -> Option<&MachinesAsk> {
        self.ask.as_ref()
    }

    /// The computer shown now, if any.
    pub fn shown(&self) -> Option<&MachineInfo> {
        self.list.iter().find(|m| m.shown)
    }

    fn decide(&mut self, approve: bool) {
        let Some(a) = self.ask.take() else { return };
        match self.port.decide(&a.call, approve) {
            Ok(t) => {
                self.note = Some(t);
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
        self.refresh();
    }

    fn answer_request(&mut self, allow: bool) {
        let Some(r) = self.requests.first().cloned() else { return };
        match self.port.host_answer(&r.id, allow) {
            Ok(t) => {
                self.note = Some(t);
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
        self.host_read();
    }

    /// The person's own switch for the role: the port asks the core; the line and the button then say what is true now.
    fn share_toggle(&mut self) {
        let Some(on) = self.sharing else { return };
        match self.port.host_share(!on) {
            Ok(t) => {
                self.note = Some(t);
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
        self.host_read();
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_BACK => {
                if self.ask.is_none() {
                    match self.port.back() {
                        Ok(t) => {
                            self.note = Some(t);
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e.sentence()),
                    }
                    self.refresh();
                }
            }
            A_REFRESH => {
                self.note = None;
                self.refresh();
            }
            A_ALLOW => self.decide(true),
            A_DENY => self.decide(false),
            A_HOST_ALLOW => self.answer_request(true),
            A_HOST_DENY => self.answer_request(false),
            A_SHOWN => {}
            A_HOST_SHARE => {
                if self.ask.is_none() {
                    self.share_toggle();
                }
            }
            i if i >= A_ROW0 => {
                let idx = (i - A_ROW0) as usize;
                if self.ask.is_none() {
                    if let Some(id) = self.list.get(idx).map(|m| m.id.clone()) {
                        self.note = None;
                        match self.port.show(&id) {
                            Ok(q) => {
                                self.ask = Some(q);
                                self.error = None;
                            }
                            Err(e) => self.error = Some(e.sentence()),
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn key(&mut self, k: UiKey) -> bool {
        if self.ask.is_none() && !self.requests.is_empty() && !self.viewing() {
            match k {
                UiKey::Char('y') | UiKey::Char('Y') => {
                    self.answer_request(true);
                    return true;
                }
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => {
                    self.answer_request(false);
                    return true;
                }
                _ => {}
            }
        }
        if self.ask.is_some() {
            return match k {
                UiKey::Char('y') | UiKey::Char('Y') => {
                    self.decide(true);
                    true
                }
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => {
                    self.decide(false);
                    true
                }
                _ => false,
            };
        }
        false
    }

    /// Another computer fills the pane: its picture, and one line of words above it.
    fn draw_shown(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let cap = m.size(TypeRole::Caption);
        let inner = area.inset(m.gap(Space::Sm));
        let name = self.shown().map(|s| s.name.clone()).unwrap_or_default();
        let mut head = format!("Showing {name}. Control + Alt + Home comes back, Control + Alt + S opens the list.");
        if !self.requests.is_empty() {
            head = format!("{} wait to see this screen: open the list (Control + Alt + S) to answer.", self.requests.len());
        }
        let line = fit(c, cap, &head, TextStyle::Regular, inner.w);
        c.text(inner.x, inner.y, cap, th.muted, &line, TextStyle::Regular);
        let mut y = inner.y + m.leading(cap) + m.gap(Space::Xs);
        let words = self.port.link_words();
        if !words.is_empty() && !words.starts_with("Showing") {
            let tx = fit(c, cap, &words, TextStyle::Regular, inner.w);
            c.text(inner.x, y, cap, th.amber, &tx, TextStyle::Regular);
            y += m.leading(cap) + m.gap(Space::Xs);
        }
        if let Some(e) = self.error.clone() {
            let tx = fit(c, cap, &e, TextStyle::Regular, inner.w);
            c.text(inner.x, y, cap, th.err, &tx, TextStyle::Regular);
            y += m.leading(cap) + m.gap(Space::Xs);
        }
        let room = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(1.0));
        match self.shown_pic.as_ref().map(|p| p.image.clone()) {
            Some(img) if img.width > 0 && img.height > 0 => {
                let scale = (room.w / img.width as f32).min(room.h / img.height as f32);
                let (w, h) = (img.width as f32 * scale, img.height as f32 * scale);
                let r = Rect::new(room.x + (room.w - w) / 2.0, room.y, w, h);
                c.image(r, &img);
                // the pointer reaches the app over a region of the role Image (the host gives raw pointer events for it)
                c.hit(r, crate::canvas::Hit::new(self.base + A_SHOWN, &format!("Screen of {name}"), crate::canvas::Role::Image));
                self.pic_rect = Some(r);
            }
            _ => {
                self.pic_rect = None;
                c.text(room.x, room.y, cap, th.dim, &format!("Waiting for the first picture of {name}."), TextStyle::Regular);
            }
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        widgets::panel(c, th, m, area);
        self.want = (area.w.max(1.0) as u32, area.h.max(1.0) as u32);
        if self.viewing() {
            self.draw_shown(c, th, m, area);
            return;
        }
        self.pic_rect = None;
        let inner = area.inset(m.gap(Space::Md));
        let (xxs, xs, sm, md) = (m.gap(Space::Xxs), m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let mut y = inner.y;
        let head = fit(c, body, "Machines", TextStyle::Bold, inner.w);
        c.text(inner.x, y, body, th.text, &head, TextStyle::Bold);
        y += m.leading(body) + xs;
        for (text, col) in [(self.error.clone(), th.err), (self.note.clone().filter(|_| self.error.is_none()), th.ok)] {
            if let Some(e) = text {
                let tx = fit(c, cap, &e, TextStyle::Regular, inner.w);
                c.text(inner.x, y, cap, col, &tx, TextStyle::Regular);
                y += m.leading(cap) + xs;
            }
        }
        let words = self.port.link_words();
        if !words.is_empty() {
            let tx = fit(c, cap, &words, TextStyle::Regular, inner.w);
            c.text(inner.x, y, cap, th.muted, &tx, TextStyle::Regular);
            y += m.leading(cap) + xs;
        }
        // this computer as a host: whether its screen may be seen, and who sees it right now (never a silent watcher)
        if let Some(on) = self.sharing {
            let (line, col) = match (&self.viewed_by, on) {
                (Some(who), _) => (format!("{who} sees this computer's screen now and can type on it."), th.amber),
                (None, true) => ("This computer's screen may be seen by the computers you approved.".to_string(), th.muted),
                (None, false) => ("This computer's screen is not shared.".to_string(), th.muted),
            };
            let tx = fit(c, cap, &line, TextStyle::Regular, inner.w);
            c.text(inner.x, y, cap, col, &tx, TextStyle::Regular);
            y += m.leading(cap) + xs;
        }
        // the card at the bottom
        let mut bottom = inner.bottom();
        let host_card = self.requests.first().map(|r| (format!("{} [{}] asks to see this screen and type on it. Allow?", r.name, r.fingerprint), A_HOST_ALLOW, A_HOST_DENY));
        let card = self.ask.as_ref().map(|a| (a.summary.clone(), A_ALLOW, A_DENY)).or(host_card);
        if let Some((summary, allow, deny)) = card {
            let h = m.leading(body) + t + 2.0 * md;
            if bottom - h > y + t {
                let card = Rect::new(inner.x, bottom - h, inner.w, h);
                let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
                c.outline(card, rad, m.tokens.focus_width(), th.amber);
                let shown = fit(c, body, &summary, TextStyle::Bold, card.w - 2.0 * sm);
                c.text(card.x + sm, card.y + sm, body, th.text, &shown, TextStyle::Bold);
                let bw = ((card.w - GAPS * sm) * HALF).max(0.0);
                let by = card.bottom() - t - sm;
                widgets::button(c, th, m, Rect::new(card.x + sm, by, bw, t), "Allow", self.base + allow, true);
                widgets::button(c, th, m, Rect::new(card.x + 2.0 * sm + bw, by, bw, t), "Deny", self.base + deny, false);
                bottom = card.y - sm;
            }
        }
        if self.ask.is_none() {
            let mut specs = vec![ButtonSpec::new("Try again", self.base + A_REFRESH, false)];
            if self.shown().is_some() {
                specs.insert(0, ButtonSpec::new("Back to this computer", self.base + A_BACK, true));
            }
            if let Some(on) = self.sharing {
                specs.push(ButtonSpec::new(if on { "Stop sharing this screen" } else { "Share this screen" }, self.base + A_HOST_SHARE, false));
            }
            let end = widgets::button_flow(c, th, m, Rect::new(inner.x, y, inner.w, t * 2.2), &specs);
            y = end.bottom + sm;
        }
        // one row per computer: a small picture, the name, the state in words, the show button
        let ls = m.size(TypeRole::Label);
        let pic_h = (t * 1.6).max(m.leading(ls) * 2.0);
        let rh = pic_h + 2.0 * xs;
        let rows = (((bottom - y) / (rh + xxs)).floor() as usize).max(0);
        for (i, mc) in self.list.iter().enumerate().take(rows.min(MAX_MACHINES)) {
            let r = Rect::new(inner.x, y + i as f32 * (rh + xxs), inner.w, rh);
            widgets::surface(c, th, m, r, if mc.shown { th.card_sel } else { th.card }, Radius::Sm, false);
            let pic = Rect::new(r.x + xs, r.y + xs, pic_h * PIC_ASPECT, pic_h);
            let img = self.port.preview(&mc.id);
            match &img {
                Some(im) => c.image(pic, im),
                None => {
                    c.rrect(pic, m.radius(Radius::Sm), th.panel);
                }
            }
            let tx0 = pic.right() + sm;
            let can_show = mc.state == MachineState::Up && !mc.shown && self.ask.is_none();
            let bw = if can_show { ((r.right() - tx0) * 0.45).max(m.min_target() * 2.0).min((r.right() - tx0) * 0.6) } else { 0.0 };
            let tw = (r.right() - tx0 - bw - 2.0 * sm).max(0.0);
            let name = fit(c, ls, &format!("{} [{}]", mc.name, mc.fingerprint), TextStyle::Bold, tw);
            c.text(tx0, r.y + xs, ls, th.text, &name, TextStyle::Bold);
            let state = if mc.shown { "shown now".to_string() } else if mc.detail.is_empty() { mc.state.word().to_string() } else { format!("{}: {}", mc.state.word(), mc.detail) };
            let col = if matches!(mc.state, MachineState::NotReachable | MachineState::Refused) { th.amber } else { th.muted };
            let st = fit(c, cap, &state, TextStyle::Regular, tw);
            c.text(tx0, r.y + xs + m.leading(ls), cap, col, &st, TextStyle::Regular);
            if can_show {
                let br = Rect::new(r.right() - bw - sm, r.y + ((r.h - t) / 2.0).max(0.0), bw, t);
                widgets::button(c, th, m, br, &format!("Show {}", mc.name), self.base + A_ROW0 + i as u32, false);
            }
        }
        if self.list.is_empty() && self.error.is_none() {
            c.text(inner.x, y, cap, th.dim, "This computer is in no pair group, so there is no other computer to show.", TextStyle::Regular);
        }
    }
}

/// The physical key name (`KeyA`, `Digit3`, `Space`) of a character typed with Control or Alt, or `None` for one this table does not know.
fn code_of_char(c: char) -> Option<String> {
    match c {
        'a'..='z' => Some(format!("Key{}", c.to_ascii_uppercase())),
        'A'..='Z' => Some(format!("Key{c}")),
        '0'..='9' => Some(format!("Digit{c}")),
        ' ' => Some("Space".into()),
        _ => None,
    }
}

fn code_of_key(k: UiKey) -> Option<String> {
    Some(match k {
        UiKey::Char(c) => return code_of_char(c),
        UiKey::Enter => "Enter".into(),
        UiKey::Backspace => "Backspace".into(),
        UiKey::Delete => "Delete".into(),
        UiKey::Esc => "Escape".into(),
        UiKey::Tab => "Tab".into(),
        UiKey::Up => "ArrowUp".into(),
        UiKey::Down => "ArrowDown".into(),
        UiKey::Left => "ArrowLeft".into(),
        UiKey::Right => "ArrowRight".into(),
        UiKey::Home => "Home".into(),
        UiKey::End => "End".into(),
        UiKey::PageUp => "PageUp".into(),
        UiKey::PageDown => "PageDown".into(),
        UiKey::F(n) => format!("F{n}"),
    })
}

/// A key press as the events the shown computer should see: the modifiers go down, the key goes down and up, the modifiers come up. A plain
/// character with no Control or Alt is text (the person's layout already made the letter), so a password goes in as it was typed.
fn key_events(k: UiKey, m: Mods) -> Vec<MachineInput> {
    if let (UiKey::Char(c), false, false) = (k, m.ctrl, m.alt) {
        return vec![MachineInput::Text(c.to_string())];
    }
    let Some(code) = code_of_key(k) else { return vec![] };
    let key = |code: &str, down: bool| MachineInput::Key { code: code.to_string(), down };
    let mods: Vec<&str> = [(m.ctrl, "ControlLeft"), (m.alt, "AltLeft"), (m.shift, "ShiftLeft")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).collect();
    let mut out: Vec<MachineInput> = mods.iter().map(|n| key(n, true)).collect();
    out.push(key(&code, true));
    out.push(key(&code, false));
    out.extend(mods.iter().rev().map(|n| key(n, false)));
    out
}
