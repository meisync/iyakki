//! My IYAKKI on the UI SDK (F-SDK-3606): push to talk to the person's assistant, mute, the switch, and the approval cards the assistant raises. The microphone opens only after
//! the person presses Talk (or t); the indicator shows what the port says is true, never a guess; a card is answered by a tap on Allow or Deny, or by y and n for the first
//! card, and never by voice or by a chat tool. The wake phrase is experimental and off by default: it is not on this page. The core owns the microphone, the speech and the
//! assistant: this page only sends words to the [`MinePort`].

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::mine::{MinePort, MineState, MineStatus};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

const A_M_BACK: u32 = 9001;
const A_M_TALK: u32 = 9002;
const A_M_STOP: u32 = 9003;
const A_M_MUTE: u32 = 9004;
const A_M_ENABLE: u32 = 9005;
const A_M_DISMISS: u32 = 9006;
const A_M_SCROLL: u32 = 9300;
/// Card `i` has Allow at `A_M_ALLOW + i` and Deny at `A_M_DENY + i`.
const A_M_ALLOW: u32 = 9500;
const A_M_DENY: u32 = 9700;

const BOTH_SIDES: f32 = 2.0;
const MESSAGE_LINES: usize = 3;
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
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let on = "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}";
    vec![
        ToolSpec::new("voice_mine_open", "Open the My IYAKKI page (the microphone opens only when Talk is pressed)", none, false),
        ToolSpec::new("voice_mine_status", "Say what My IYAKKI is doing, what it heard and said last, and how many approval cards wait", none, false),
        ToolSpec::new("voice_mine_talk", "Push to talk: open the microphone for the person's next words", none, true),
        ToolSpec::new("voice_mine_stop", "End what My IYAKKI is doing (listening, thinking or speaking)", none, false),
        ToolSpec::new("voice_mine_mute", "Mute or unmute My IYAKKI (on true mutes)", on, true),
        ToolSpec::new("voice_mine_enable", "Switch My IYAKKI on or off (on true switches it on)", on, true),
    ]
}

fn state_words(s: MineState) -> &'static str {
    match s {
        MineState::Off => "Off",
        MineState::Idle => "Idle",
        MineState::Listening => "Listening: the microphone is open",
        MineState::Thinking => "Thinking",
        MineState::Speaking => "Speaking",
        MineState::Muted => "Muted",
    }
}

impl MinePage {
    pub fn open(port: &mut dyn MinePort) -> MinePage {
        MinePage { st: port.status(), enabled: port.enabled(), msg: None, scroll: ScrollArea::new(A_M_SCROLL) }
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
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    pub fn event(&mut self, port: &mut dyn MinePort, ev: &UiEvent) -> MineOut {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            return MineOut::Stay;
        }
        let n = self.st.approvals.len() as u32;
        match ev {
            UiEvent::Action(A_M_BACK) => return MineOut::Close,
            UiEvent::Action(A_M_DISMISS) => self.msg = None,
            UiEvent::Action(a) if (A_M_TALK..=A_M_ENABLE).contains(a) => self.act(port, *a),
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
                Ok(format!("My IYAKKI: {}; {} approval card(s) wait for the person; last heard: {}; last said: {}.", state_words(self.st.state), self.st.approvals.len(), if self.st.heard.is_empty() { "nothing" } else { &self.st.heard }, if self.st.said.is_empty() { "nothing" } else { &self.st.said }))
            }
            "voice_mine_talk" => {
                self.talk(port)?;
                Ok("The microphone is open; the person can speak now.".into())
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
        let gap = m.gap(Space::Md);
        let mut y = area.y + gap;
        let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_M_BACK, false) };
        let bw = widgets::button_width(c, m, "Back").min(width);
        widgets::button_with(c, th, m, Rect::new(x, y, bw, m.control_h()), &spec);
        let big = m.size(TypeRole::Large);
        let tx = x + bw + gap;
        let t = fit(c, big, "My IYAKKI", TextStyle::Bold, (x + width - tx).max(0.0));
        c.text(tx, y + (m.control_h() - m.leading(big)) / 2.0, big, th.text, &t, TextStyle::Bold);
        c.hit(Rect::new(tx, y, (x + width - tx).max(0.0), m.control_h()), Hit::new(0, "My IYAKKI", Role::Text));
        y += m.control_h() + gap;
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let top = y;
            for row in wrap(c, cap, TextStyle::Regular, &text, width).iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_M_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }
        let room = Rect::new(x, y, width, (area.bottom() - y - g).max(0.0));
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

    fn content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let gap = m.gap(Space::Md);
        let live = matches!(self.st.state, MineState::Listening | MineState::Thinking | MineState::Speaking);
        let col = if self.st.mic_open { th.err } else { th.muted };
        let mut y = MinePage::para(c, m, 0.0, w, body, col, TextStyle::Bold, state_words(self.st.state));
        y += m.gap(Space::Xs);
        let specs = [
            ButtonSpec { key_hint: Some("t"), enabled: self.enabled, ..ButtonSpec::new("Talk", A_M_TALK, true) },
            ButtonSpec { key_hint: Some("s"), enabled: live, ..ButtonSpec::new("Stop", A_M_STOP, false) },
            ButtonSpec { key_hint: Some("m"), enabled: self.enabled, ..ButtonSpec::new(if self.st.state == MineState::Muted { "Unmute" } else { "Mute" }, A_M_MUTE, false) },
            ButtonSpec::new(if self.enabled { "Turn off" } else { "Turn on" }, A_M_ENABLE, false),
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs).bottom + gap;
        if !self.st.heard.is_empty() {
            y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &format!("You said: {}", self.st.heard));
        }
        if !self.st.said.is_empty() {
            y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &format!("My IYAKKI said: {}", self.st.said));
        }
        y += gap;
        let cards = self.st.approvals.clone();
        for (i, a) in cards.iter().enumerate() {
            y = MinePage::para(c, m, y, w, body, th.text, TextStyle::Bold, &format!("{} asks first", a.tool));
            y = MinePage::para(c, m, y, w, small, th.muted, TextStyle::Regular, &a.summary);
            let allow = format!("Allow {}", a.tool);
            let deny = format!("Deny {}", a.tool);
            let btns = [
                ButtonSpec { key_hint: if i == 0 { Some("y") } else { None }, ..ButtonSpec::new(&allow, A_M_ALLOW + i as u32, true) },
                ButtonSpec { key_hint: if i == 0 { Some("n") } else { None }, ..ButtonSpec::new(&deny, A_M_DENY + i as u32, false) },
            ];
            y = widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &btns).bottom + gap;
        }
        y
    }
}
