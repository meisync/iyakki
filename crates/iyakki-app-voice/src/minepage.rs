//! My IYAKKI on the UI SDK (F-SDK-3606): push to talk to the person's assistant, mute, the switch, and the approval cards the assistant raises. The microphone opens only after
//! the person presses Talk (or t); the indicator shows what the port says is true, never a guess; a card is answered by a tap on Allow or Deny, or by y and n for the first
//! card, and never by voice or by a chat tool. The wake phrase is experimental and off by default: it is not on this page. The core owns the microphone, the speech and the
//! assistant: this page only sends words to the [`MinePort`].

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::mine::{IDLE_CHOICES, failure_headline, failure_hint, idle_words, trim_reason, MinePort, MineState, MineStatus};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::tokens::Space;

use crate::design;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

const A_M_BACK: u32 = 9001;
const A_M_TALK: u32 = 9002;
const A_M_STOP: u32 = 9003;
const A_M_MUTE: u32 = 9004;
const A_M_ENABLE: u32 = 9005;
const A_M_DISMISS: u32 = 9006;
/// Send the typed message; the box itself owns the actions from `A_M_TYPED` on.
const A_M_SEND: u32 = 9007;
const A_M_TYPED: u32 = 9100;
/// The longest typed message.
const MAX_TYPED: usize = 2000;
/// The idle choices: 9010 + the index in `IDLE_CHOICES`; the confirmation of "never" and its refusal.
const A_M_IDLE: u32 = 9010;
const A_M_NEVER_OK: u32 = 9020;
const A_M_NEVER_NO: u32 = 9021;
const A_M_SCROLL: u32 = 9300;
/// Card `i` has Allow at `A_M_ALLOW + i` and Deny at `A_M_DENY + i`.
const A_M_ALLOW: u32 = 9500;
const A_M_DENY: u32 = 9700;

const BOTH_SIDES: f32 = 2.0;
const LINES: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MineOut {
    Stay,
    Close,
}

pub struct MinePage {
    st: MineStatus,
    enabled: bool,
    msg: Option<(String, bool)>,
    scroll: ScrollArea,
    /// "Never" was tapped and waits for its confirmation (asked once).
    never_pending: bool,
    /// KI-48321: the message the person types instead of speaking (the same session as Talk).
    typed: MultiLine,
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let on = "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}";
    vec![
        ToolSpec::new("voice_mine_open", "Open the My IYAKKI page (the microphone opens only when Talk is pressed)", none, false),
        ToolSpec::new("voice_mine_status", "Say what My IYAKKI is doing, what it heard and said last, and how many approval cards wait", none, false),
        ToolSpec::new("voice_mine_talk", "Push to talk: open the microphone for the person's next words", none, true),
        ToolSpec::new("voice_mine_say", "Send a typed message to My IYAKKI as if the person had said it: it answers aloud, may raise approval cards for the person, and the microphone does not open", "{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}", true),
        ToolSpec::new("voice_mine_stop", "End what My IYAKKI is doing (listening, thinking or speaking)", none, false),
        ToolSpec::new("voice_mine_mute", "Mute or unmute My IYAKKI (on true mutes)", on, true),
        ToolSpec::new("voice_mine_idle_set", "Choose how long My IYAKKI keeps listening with nothing said before it stops by itself: seconds 30, 60 (default), 300, or 0 for never (always on until stopped)", "{\"type\":\"object\",\"properties\":{\"seconds\":{\"type\":\"integer\"}},\"required\":[\"seconds\"]}", true),
        ToolSpec::new("voice_mine_enable", "Switch My IYAKKI on or off (on true switches it on)", on, true),
    ]
}

fn state_words(s: MineState) -> &'static str {
    match s {
        MineState::Off => "Off",
        MineState::Idle => "Idle",
        MineState::Listening => "Listening: the microphone is open",
        MineState::Thinking => "Thinking: asking the model",
        MineState::Speaking => "Speaking",
        MineState::Muted => "Muted",
    }
}

impl MinePage {
    /// The event that leaves the page: what a tab switch sends.
    pub fn back() -> UiEvent {
        UiEvent::Action(A_M_BACK)
    }

    pub fn open(port: &mut dyn MinePort) -> MinePage {
        let mut typed = MultiLine::new(A_M_TYPED, "Type a message to My IYAKKI");
        typed.enter = EnterMode::Send;
        typed.min_rows = 1;
        typed.max_rows = 4;
        typed.set_max(MAX_TYPED);
        typed.placeholder = "Type what you would say, then press Enter".into();
        MinePage { st: port.status(), enabled: port.enabled(), msg: None, scroll: ScrollArea::new(A_M_SCROLL), never_pending: false, typed }
    }

    pub fn status(&self) -> &MineStatus {
        &self.st
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.msg = Some((t.into(), ok));
    }

    fn refresh(&mut self, port: &mut dyn MinePort) {
        self.st = port.status();
        self.enabled = port.enabled();
    }

    pub fn tick(&mut self, port: &mut dyn MinePort) {
        self.refresh(port);
    }

    pub fn talk(&mut self, port: &mut dyn MinePort) -> Result<(), String> {
        port.talk()?;
        self.refresh(port);
        Ok(())
    }

    /// KI-48321: send what was typed (the box is emptied only when the port took it).
    pub fn send_typed(&mut self, port: &mut dyn MinePort) -> Result<(), String> {
        let text = self.typed.text();
        self.say_typed(port, &text)?;
        self.typed.clear();
        Ok(())
    }

    fn say_typed(&mut self, port: &mut dyn MinePort, text: &str) -> Result<(), String> {
        port.type_message(text)?;
        self.refresh(port);
        self.say("Sent. My IYAKKI answers aloud, the same as when you speak.", true);
        Ok(())
    }

    /// The typed box has the keyboard (the host shows its keyboard and sends text to it).
    pub fn wants_keyboard(&self) -> bool {
        self.typed.wants_keyboard()
    }

    /// The typed message so far (a test reads it).
    pub fn typed_text(&self) -> String {
        self.typed.text()
    }

    pub fn stop(&mut self, port: &mut dyn MinePort) {
        port.stop();
        self.refresh(port);
    }

    pub fn mute(&mut self, port: &mut dyn MinePort, on: bool) -> Result<(), String> {
        port.mute(on)?;
        self.refresh(port);
        self.say(if on { "Muted: the microphone is closed and nothing is spoken." } else { "Unmuted." }, true);
        Ok(())
    }

    pub fn enable(&mut self, port: &mut dyn MinePort, on: bool) -> Result<(), String> {
        port.set_enabled(on)?;
        self.refresh(port);
        self.say(if on { "My IYAKKI is on. It listens only after you press Talk." } else { "My IYAKKI is off." }, true);
        Ok(())
    }

    /// Choose the idle timeout. "Never" needs the person's confirmation once (`confirmed`, or an earlier one saved).
    pub fn set_idle(&mut self, port: &mut dyn MinePort, secs: u32, confirmed: bool) -> Result<(), String> {
        if secs == 0 && !confirmed && !self.st.idle.never_ok {
            self.never_pending = true;
            return Ok(());
        }
        port.set_idle(secs, confirmed)?;
        self.never_pending = false;
        self.refresh(port);
        self.say(format!("Stop listening after being idle for: {}.", idle_words(secs)), true);
        Ok(())
    }

    /// The person's answer to the card at this place in the list (a tap or a key, never a tool).
    fn answer(&mut self, port: &mut dyn MinePort, i: usize, allow: bool) {
        let Some(card) = self.st.approvals.get(i).cloned() else { return };
        match port.answer(card.id, allow) {
            Ok(()) => self.say(format!("{}: {}.", card.tool, if allow { "allowed" } else { "denied" }), true),
            Err(e) => self.say(e, false),
        }
        self.refresh(port);
    }

    fn act(&mut self, port: &mut dyn MinePort, a: u32) {
        let r = match a {
            A_M_TALK => self.talk(port),
            A_M_STOP => {
                self.stop(port);
                Ok(())
            }
            A_M_MUTE => {
                let on = self.st.state != MineState::Muted;
                self.mute(port, on)
            }
            A_M_ENABLE => {
                let on = !self.enabled;
                self.enable(port, on)
            }
            A_M_SEND => self.send_typed(port),
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    pub fn event(&mut self, port: &mut dyn MinePort, ev: &UiEvent) -> MineOut {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            self.typed.event(ev);
            return MineOut::Stay;
        }
        let n = self.st.approvals.len() as u32;
        // KI-48321: while the box has the keyboard, keys and text are for the box (t, s, m, y and n are letters then, not shortcuts)
        if self.typed.focus() {
            match ev {
                UiEvent::Key(UiKey::Esc) => {
                    self.typed.set_focus(false);
                    return MineOut::Stay;
                }
                UiEvent::Key(k) | UiEvent::KeyMod(k, _) => {
                    let mods = if let UiEvent::KeyMod(_, m) = ev { *m } else { iyakki_ui_sdk::event::Mods::NONE };
                    if let Outcome::Submit(_) = self.typed.key_mod(*k, mods) {
                        if let Err(e) = self.send_typed(port) {
                            self.say(e, false);
                        }
                    }
                    return MineOut::Stay;
                }
                UiEvent::Text(t) => {
                    self.typed.insert(t);
                    return MineOut::Stay;
                }
                _ => {}
            }
        }
        match ev {
            UiEvent::Action(a) if self.typed.owns(*a) => {
                self.typed.event(ev);
            }
            UiEvent::Text(t) => {
                self.typed.set_focus(true);
                self.typed.insert(t);
            }
            UiEvent::Action(A_M_BACK) => return MineOut::Close,
            UiEvent::Action(A_M_DISMISS) => self.msg = None,
            UiEvent::Action(a) if (A_M_IDLE..A_M_IDLE + IDLE_CHOICES.len() as u32).contains(a) => {
                if let Err(e) = self.set_idle(port, IDLE_CHOICES[(*a - A_M_IDLE) as usize], false) {
                    self.say(e, false);
                }
            }
            UiEvent::Action(A_M_NEVER_OK) => {
                if let Err(e) = self.set_idle(port, 0, true) {
                    self.say(e, false);
                }
            }
            UiEvent::Action(A_M_NEVER_NO) => self.never_pending = false,
            UiEvent::Action(a) if (A_M_TALK..=A_M_ENABLE).contains(a) || *a == A_M_SEND => self.act(port, *a),
            UiEvent::Action(a) if (A_M_ALLOW..A_M_ALLOW + n).contains(a) => self.answer(port, (*a - A_M_ALLOW) as usize, true),
            UiEvent::Action(a) if (A_M_DENY..A_M_DENY + n).contains(a) => self.answer(port, (*a - A_M_DENY) as usize, false),
            UiEvent::Action(a) if self.scroll.owns(*a) => {
                self.scroll.action(*a);
            }
            UiEvent::Key(UiKey::Esc) => return MineOut::Close,
            UiEvent::Key(UiKey::Char('y')) => self.answer(port, 0, true),
            UiEvent::Key(UiKey::Char('n')) => self.answer(port, 0, false),
            UiEvent::Key(UiKey::Char('t') | UiKey::Char(' ')) => self.act(port, A_M_TALK),
            UiEvent::Key(UiKey::Char('s')) => self.act(port, A_M_STOP),
            UiEvent::Key(UiKey::Char('m')) => self.act(port, A_M_MUTE),
            UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => {
                self.typed.event(ev);
                self.scroll.event(ev);
            }
            _ => {}
        }
        MineOut::Stay
    }

    /// The tools of the page; there is none that answers a card.
    pub fn tool(&mut self, port: &mut dyn MinePort, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
            "voice_mine_status" => {
                self.refresh(port);
                let model = if self.st.model.is_empty() { String::new() } else { format!(" answers with: {};", self.st.model) };
                let failed = if self.st.failed { format!(" it failed: {};", trim_reason(&self.st.note, 320)) } else { String::new() };
                let i = &self.st.idle;
                let left = match (i.session, i.left_ms) {
                    (true, Some(ms)) => format!(", {} s left", ms.div_ceil(1000)),
                    (true, None) => ", always on until stopped".to_string(),
                    _ => String::new(),
                };
                let idle = format!(" voice agent: the microphone uses My IYAKKI (default) unless Gemini live voice is turned on and served; idle timeout: {}{left};", idle_words(i.limit_s));
                Ok(format!("My IYAKKI: {};{failed}{model}{idle} {} approval card(s) wait for the person; last heard: {}; last said: {}.", state_words(self.st.state), self.st.approvals.len(), if self.st.heard.is_empty() { "nothing" } else { &self.st.heard }, if self.st.said.is_empty() { "nothing" } else { &self.st.said }))
            }
            "voice_mine_idle_set" => {
                let n = args.uint("seconds").ok_or("seconds is 30, 60, 300, or 0 for never")?;
                let secs = u32::try_from(n).map_err(|_| "seconds is 30, 60, 300, or 0 for never".to_string())?;
                if !IDLE_CHOICES.contains(&secs) {
                    return Err("seconds is 30, 60, 300, or 0 for never".into());
                }
                // the card the person answered is the confirmation of "never"
                self.set_idle(port, secs, true)?;
                Ok(format!("My IYAKKI stops listening after being idle for {}.", idle_words(secs)))
            }
            "voice_mine_talk" => {
                self.talk(port)?;
                Ok("The microphone is open; the person can speak now.".into())
            }
            "voice_mine_say" => {
                let text = args.str("text").ok_or("text is the message to send")?;
                if text.chars().count() > MAX_TYPED {
                    return Err(format!("the message is longer than {MAX_TYPED} characters"));
                }
                self.say_typed(port, &text)?;
                Ok("Sent to My IYAKKI as typed words. It answers aloud and any approval card waits for the person's tap; read voice_mine_status for what it heard and said.".into())
            }
            "voice_mine_stop" => {
                self.stop(port);
                Ok("Stopped.".into())
            }
            "voice_mine_mute" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.mute(port, on)?;
                Ok(if on { "Muted.".into() } else { "Unmuted.".into() })
            }
            "voice_mine_enable" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.enable(port, on)?;
                Ok(if on { "My IYAKKI is on.".into() } else { "My IYAKKI is off.".into() })
            }
            other => Err(format!("this page has no tool `{other}`")),
        }
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let g = m.gutter();
        let (x, width) = (area.x + g, (area.w - BOTH_SIDES * g).max(0.0));
        let room = Rect::new(x, area.y, width, (area.bottom() - area.y - g).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_M_SCROLL));
        scroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            self.content(&mut cc, th, m, view.w)
        });
        self.scroll = scroll;
    }

    fn para(c: &mut dyn Canvas, m: &Metrics, y: f32, w: f32, size: f32, col: [u8; 4], style: TextStyle, text: &str) -> f32 {
        let mut y = y;
        for l in wrap(c, size, style, text, w).iter().take(LINES) {
            c.text(0.0, y, size, col, l, style);
            y += m.leading(size);
        }
        y
    }

    /// Every row of the text, wrapped to the width (a failure's words are never cut).
    fn para_all(c: &mut dyn Canvas, m: &Metrics, y: f32, w: f32, size: f32, col: [u8; 4], style: TextStyle, text: &str) -> f32 {
        let mut y = y;
        for l in wrap(c, size, style, text, w).iter() {
            c.text(0.0, y, size, col, l, style);
            y += m.leading(size);
        }
        y
    }

    /// The idle timeout: the choices, the always-on sign, the countdown of the last ten seconds and the confirmation of "never".
    fn idle_block(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, y: f32, gap: f32) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let i = self.st.idle.clone();
        let mut y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &format!("Stop listening after being idle for: {}", idle_words(i.limit_s)));
        let names = ["Idle 30 seconds", "Idle 1 minute", "Idle 5 minutes", "Idle never"];
        let btns: Vec<ButtonSpec> = IDLE_CHOICES.iter().zip(names).enumerate().map(|(k, (s, n))| ButtonSpec { enabled: self.enabled, ..ButtonSpec::new(n, A_M_IDLE + k as u32, i.limit_s == *s) }).collect();
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &btns).bottom + gap;
        if self.never_pending {
            y = MinePage::para_all(c, m, y, w, body, th.err, TextStyle::Bold, "Always listening keeps the microphone open until you stop it. Nothing is recorded to disk, and the red sign stays on.");
            let b = [ButtonSpec::new("Confirm always listening", A_M_NEVER_OK, true), ButtonSpec::new("Keep the timeout", A_M_NEVER_NO, false)];
            y = widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &b).bottom + gap;
        }
        if i.session && i.limit_s == 0 {
            y = MinePage::para_all(c, m, y, w, body, th.err, TextStyle::Bold, "Always listening until you stop it");
        } else if let Some(ms) = i.left_ms.filter(|ms| *ms <= iyakki_ui_sdk::mine::IDLE_WARN_MS) {
            y = MinePage::para_all(c, m, y, w, body, th.err, TextStyle::Bold, &format!("Stopping in {} s: say something to keep going", ms.div_ceil(1000)));
        }
        y
    }

    fn content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let mut y = design::head(c, th, m, 0.0, 0.0, w, "My IYAKKI", "Talk to your assistant by voice. The microphone opens only when you press Talk, and the sign below says when it is on.");
        if let Some((text, good)) = self.msg.clone() {
            let st = design::Status { icon: if good { "check" } else { "close" }, tone: if good { Tone::Ok } else { Tone::Err }, words: &text, hint: "", dismiss: Some(A_M_DISMISS) };
            y = design::status(c, th, m, 0.0, y, w, &st) + design::between(m);
        }
        y = design::card(self, c, th, m, 0.0, y, w, &|s, cc, iw| s.state_card(cc, th, m, iw)) + design::between(m);
        y = design::card(self, c, th, m, 0.0, y, w, &|s, cc, iw| s.typed_card(cc, th, m, iw)) + design::between(m);
        y = design::card(self, c, th, m, 0.0, y, w, &|s, cc, iw| s.idle_card(cc, th, m, iw)) + design::between(m);
        if !self.st.heard.is_empty() || !self.st.said.is_empty() || !self.st.model.is_empty() || self.st.listen_left_ms.is_some() {
            y = design::card(self, c, th, m, 0.0, y, w, &|s, cc, iw| s.talk_card(cc, th, m, iw)) + design::between(m);
        }
        let cards = self.st.approvals.clone();
        for (i, a) in cards.iter().enumerate() {
            y = design::card(self, c, th, m, 0.0, y, w, &|_s, cc, iw| MinePage::approval_card(cc, th, m, iw, i, a)) + design::between(m);
        }
        y = design::card(self, c, th, m, 0.0, y, w, &|_s, cc, iw| MinePage::can_do_card(cc, th, m, iw)) + design::between(m);
        y
    }

    /// The state: a ring in the colour of what is happening with its picture, the words, the always visible microphone sign, and the buttons.
    fn state_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, body, large) = (m.size(TypeRole::Small), m.size(TypeRole::Body), m.size(TypeRole::Large));
        let gap = m.gap(Space::Md);
        let live = matches!(self.st.state, MineState::Listening | MineState::Thinking | MineState::Speaking);
        let failed = self.st.failed && !live && self.st.state != MineState::Off;
        let (col, icon) = match self.st.state {
            MineState::Listening => (th.err, "mic"),
            MineState::Thinking => (th.amber, "chat"),
            MineState::Speaking => (th.accent, "speaker"),
            MineState::Muted => (th.dim, "volume-0"),
            MineState::Off => (th.dim, "power"),
            MineState::Idle => (th.muted, "mic"),
        };
        // the microphone sign is always there, top right: red while the microphone is open
        let sign = if self.st.mic_open { "Microphone is on" } else { "Microphone is off" };
        let sw = iyakki_ui_sdk::cards::badge_width(c, m, sign);
        let ring = 2.0 * m.font(m.tokens.glyph()) + m.gap(Space::Lg);
        let text_x = ring + gap;
        let tw = (w - text_x).max(0.0);
        let badge_at = if text_x + sw <= w { (w - sw, 0.0) } else { (0.0, ring + gap) };
        let top = if badge_at.1 > 0.0 { badge_at.1 + m.size(TypeRole::Small) + 2.0 * m.gap(Space::Xs) + gap } else { 0.0 };
        iyakki_ui_sdk::cards::badge(c, th, m, badge_at, w, sign, if self.st.mic_open { Tone::Err } else { Tone::Neutral });
        // the ring
        let rr = Rect::new(0.0, top, ring, ring);
        c.rrect(rr, ring / 2.0, th.well);
        c.outline(rr, ring / 2.0, m.line(iyakki_ui_sdk::tokens::Line::Thick), col);
        let side = m.font(m.tokens.glyph());
        c.icon(icon, Rect::new((ring - side) / 2.0, top + (ring - side) / 2.0, side, side), col);
        // the words beside the ring
        let words = if failed { failure_headline(&self.st.note) } else { state_words(self.st.state).to_string() };
        let head_w = if badge_at.1 == 0.0 { (tw - sw - gap).max(0.0) } else { tw };
        let mut ty = top;
        for l in wrap(c, large, TextStyle::Bold, &words, head_w).iter() {
            c.text(text_x, ty, large, if failed { th.err } else { th.text }, l, TextStyle::Bold);
            ty += m.leading(large);
        }
        let sub = if failed { failure_hint(&self.st.note, &self.st.others) } else if live { String::new() } else { self.st.note.clone() };
        for l in wrap(c, small, TextStyle::Regular, &sub, tw) {
            c.text(text_x, ty, small, th.muted, &l, TextStyle::Regular);
            ty += m.leading(small);
        }
        let _ = body;
        let mut y = ty.max(top + ring) + gap;
        let talk = ButtonSpec { key_hint: Some("t"), icon: Some("mic"), enabled: self.enabled, ..ButtonSpec::new("Talk", A_M_TALK, true) };
        y = design::big_button(c, th, m, 0.0, y, w, &talk) + gap;
        let specs = [
            ButtonSpec { key_hint: Some("s"), icon: Some("stop"), enabled: live, ..ButtonSpec::new("Stop", A_M_STOP, false) },
            ButtonSpec { key_hint: Some("m"), icon: Some(if self.st.state == MineState::Muted { "volume-3" } else { "volume-0" }), enabled: self.enabled, ..ButtonSpec::new(if self.st.state == MineState::Muted { "Unmute" } else { "Mute" }, A_M_MUTE, false) },
            ButtonSpec { icon: Some("power"), ..ButtonSpec::new(if self.enabled { "Turn off" } else { "Turn on" }, A_M_ENABLE, false) },
        ];
        design::toolbar(c, th, m, 0.0, y, w, &specs)
    }

    /// KI-48321: the typed way in: the same session as Talk (the same tools, cards and spoken answer), also for quiet use.
    fn typed_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, gap) = (m.size(TypeRole::Small), m.gap(Space::Md));
        let mut y = design::label_row(c, th, m, 0.0, 0.0, w, "Type instead", "");
        y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, "The same assistant, the same cards and the same spoken answer, with no microphone. Useful when it is quiet.");
        let send = ButtonSpec { enabled: self.enabled && !self.typed.is_empty(), icon: Some("send"), compact: true, ..ButtonSpec::new("Send message", A_M_SEND, false) };
        let side = m.control_h();
        let fw = (w - side - m.gap(Space::Xs)).max(0.0);
        let h = self.typed.height(c, m, fw);
        self.typed.draw(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), fw, h));
        widgets::button_with(c, th, m, Rect::new(fw + m.gap(Space::Xs), y + m.gap(Space::Xs), side, side), &send);
        y + m.gap(Space::Xs) + h.max(side) + gap - gap
    }

    fn idle_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let y = design::label_row(c, th, m, 0.0, 0.0, w, "Listening time", "");
        self.idle_block(c, th, m, w, y, gap) - gap
    }

    fn talk_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let small = m.size(TypeRole::Small);
        let mut y = design::label_row(c, th, m, 0.0, 0.0, w, "This conversation", "");
        if !self.st.heard.is_empty() {
            y = MinePage::para(c, m, y, w, small, th.text, TextStyle::Regular, &format!("You said: {}", self.st.heard));
        }
        if !self.st.said.is_empty() {
            y = MinePage::para(c, m, y, w, small, th.text, TextStyle::Regular, &format!("My IYAKKI said: {}", self.st.said));
        }
        if !self.st.model.is_empty() {
            y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &format!("Answers with: {}", self.st.model));
        }
        if let Some(left) = self.st.listen_left_ms {
            y = MinePage::para(c, m, y, w, small, th.accent, TextStyle::Regular, &format!("Listening for yes or no ({} s)", left.div_ceil(1000)));
        }
        y
    }

    fn approval_card(c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, i: usize, a: &iyakki_ui_sdk::mine::Approval) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let mut y = MinePage::para(c, m, 0.0, w, body, th.text, TextStyle::Bold, &format!("{} asks first", a.tool));
        y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &a.summary);
        let allow = format!("Allow {}", a.tool);
        let deny = format!("Deny {}", a.tool);
        let btns = [
            ButtonSpec { key_hint: if i == 0 { Some("y") } else { None }, icon: Some("check"), ..ButtonSpec::new(&allow, A_M_ALLOW + i as u32, true) },
            ButtonSpec { key_hint: if i == 0 { Some("n") } else { None }, icon: Some("close"), ..ButtonSpec::new(&deny, A_M_DENY + i as u32, false) },
        ];
        design::toolbar(c, th, m, 0.0, y + m.gap(Space::Xs), w, &btns)
    }

    /// A short list of what the assistant can do (static words).
    fn can_do_card(c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let small = m.size(TypeRole::Small);
        let mut y = design::label_row(c, th, m, 0.0, 0.0, w, "What it can do", "");
        for line in CAN_DO {
            y = MinePage::para(c, m, y, w, small, th.text, TextStyle::Regular, line);
        }
        y
    }
}

/// What My IYAKKI can do, in plain words (the person reads it before the first Talk).
const CAN_DO: [&str; 4] = ["Answer a question and say the answer aloud.", "Open an app or change a setting, after you say yes on a card.", "Read, summarise or write with the model you chose.", "Stop by itself when you have been quiet for the listening time."];
