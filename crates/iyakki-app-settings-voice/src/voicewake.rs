//! Settings -> Wake phrase (experimental) as a `SettingsPanel` (deep link `tab:voicewake`): the local wake phrase "My IYAKKI", which is EXPERIMENTAL, opt-in and
//! off by default, labelled so here and in every sentence it says. The page shows whether the phrase listens now (or why it does not: My IYAKKI is off,
//! the microphone is muted, a page is using the microphone, no wake model is there) and holds the choices around it: the sensitivity (low, normal, high),
//! the second check by the speech-to-text engine, sending microphone sound to a cloud machine (a card still asks in every session), spoken approvals
//! (the hard-ask list never takes a spoken yes) and echo cancellation. Anyone reads; only an administrator changes. Every change is audited as
//! `voice.assistant` (or `voice.cloud_stream`) and says in words what it does and what to expect. Keys: `M` the phrase, `N` the sensitivity, `T` the second
//! check, `L` the cloud sound, `A` spoken approvals, `E` echo cancellation.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;

use crate::draw::Tone;
use crate::draw::Ink;
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as SControl, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, Acts, Body, Meta, Modals, Pg, Status};
use crate::ports::{WakePort, WakeSwitch};
use iyakki_ui_sdk::mine::idle_words;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "wake phrase my iyakki listen hands free microphone sensitivity second check cloud sound spoken approvals confirm by voice yes no echo cancellation experimental opt in";

pub type WakePanel = Pg<Wake>;

const SENS: [&str; 3] = ["low", "normal", "high"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Switch(WakeSwitch),
    Sensitivity,
    ConfirmVoice,
    Idle,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {}

pub struct Wake {
    port: Box<dyn WakePort>,
    never_armed: bool,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn WakePort>) -> WakePanel {
    let meta = Meta { id: "voicewake", aliases: &["wake"], title: "Wake phrase (experimental)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "WakePort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Wake { port, never_armed: false, status: None, open: None })
}

fn tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("voice_wake_status", "Say whether the wake phrase (experimental) is on, whether it listens now and why not. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ToolSpec::new("voice_assistant_status", "Say how My IYAKKI and its voice choices are set. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ToolSpec::new("voice_assistant_set", "Change a choice of My IYAKKI (the wake phrase is experimental). The person approves first.", r#"{"type":"object","properties":{"wake":{"type":"boolean"}}}"#, true),
    ]
}

impl Wake {
    fn switch(&mut self, w: WakeSwitch) {
        if !admin_only(&*self.port, &mut self.status, "Wake phrase") {
            return;
        }
        let s = self.port.state();
        let on = !match w {
            WakeSwitch::Wake => s.wake_on,
            WakeSwitch::Confirm => s.confirm_on,
            WakeSwitch::CloudStream => s.cloud_stream,
            WakeSwitch::SpokenApprovals => s.spoken_approvals,
            WakeSwitch::EchoCancel => s.echo_cancel,
        };
        if let Err(e) = self.port.set(w, on) {
            return self.say(false, e);
        }
        let (action, detail, said) = match (w, on) {
            (WakeSwitch::Wake, true) => ("voice.assistant", "wake-on", "The wake phrase (experimental) is on: this computer listens for \"My IYAKKI\" on every screen while My IYAKKI is on and not muted. It may miss you or wake by mistake. A red sign shows while the microphone is open; sound stays in memory and is never saved or sent."),
            (WakeSwitch::Wake, false) => ("voice.assistant", "wake-off", "The wake phrase is off. Push to talk still works."),
            (WakeSwitch::Confirm, true) => ("voice.assistant", "wake-confirm-on", "The second check of the wake phrase (experimental) is on: the short clip that made the spotter fire goes to your speech-to-text engine, stays in memory and is dropped at once; the wake is dropped when the words are not there. If the engine is on another machine you have not agreed to, the check is skipped and the wake is taken."),
            (WakeSwitch::Confirm, false) => ("voice.assistant", "wake-confirm-off", "The second check of the wake phrase is off."),
            (WakeSwitch::CloudStream, true) => ("voice.cloud_stream", "allowed", "Sending your microphone sound to a cloud machine is allowed. A card still asks in every session before any sound leaves this device; it travels over a secure link and is never kept."),
            (WakeSwitch::CloudStream, false) => ("voice.cloud_stream", "off", "Sending your microphone sound to a cloud machine is off."),
            (WakeSwitch::SpokenApprovals, true) => ("voice.assistant", "spoken-approvals-on", "Spoken approvals are on: in a voice session a spoken yes can approve an ordinary ask. Deleting, installing, sending, secrets, the camera, the screen and shells still need a tap or a key."),
            (WakeSwitch::SpokenApprovals, false) => ("voice.assistant", "spoken-approvals-off", "Spoken approvals are off: approvals in a voice session need a tap or a key."),
            (WakeSwitch::EchoCancel, true) => ("voice.assistant", "echo-cancel-on", "Echo cancellation is on: what the microphone heard while the assistant spoke has the assistant's own voice taken out before it is understood. Experimental: it has not been tried on real speakers and microphones."),
            (WakeSwitch::EchoCancel, false) => ("voice.assistant", "echo-cancel-off", "Echo cancellation is off."),
        };
        self.port.audit(action, detail);
        self.say(true, said);
    }
}

impl Body for Wake {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading of the wake phrase (experimental). A change of a choice asks the person first, so the core's own tool does that.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "voice_wake_status" => {
                let s = self.port.state();
                Ok(format!(
                    "The wake phrase (experimental) is {}. My IYAKKI is {}. {}. Sensitivity: {}. Second check: {}. Cloud stream: {}. Spoken approvals: {}. Echo cancellation: {}. {}",
                    if s.wake_on { "on" } else { "off" },
                    if s.my_on { "on" } else { "off" },
                    match (&s.no_model, &s.paused, s.muted) {
                        (Some(why), _, _) => format!("It cannot listen: {why}"),
                        (None, Some(why), _) => format!("It is paused: {why}"),
                        (None, None, true) => "The microphone is muted".to_string(),
                        (None, None, false) => "It listens when it is on".to_string(),
                    },
                    ["low", "normal", "high"][usize::from(s.sensitivity).min(2)],
                    if s.confirm_on { "on" } else { "off" },
                    if s.cloud_stream { "on" } else { "off" },
                    if s.spoken_approvals { "on" } else { "off" },
                    if s.echo_cancel { "on" } else { "off" },
                    s.counts
                ))
            }
            "voice_assistant_set" => Err("A change of My IYAKKI or of the wake phrase asks the person first, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            'M' => Act::Switch(WakeSwitch::Wake),
            'N' => Act::Sensitivity,
            'V' => Act::ConfirmVoice,
            'I' => Act::Idle,
            'T' => Act::Switch(WakeSwitch::Confirm),
            'L' => Act::Switch(WakeSwitch::CloudStream),
            'A' => Act::Switch(WakeSwitch::SpokenApprovals),
            'E' => Act::Switch(WakeSwitch::EchoCancel),
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, _m: &mut Modals<Kind>) {
        if !matches!(a, Act::Idle) {
            self.never_armed = false;
        }
        match a {
            Act::Back => self.open = Some(Open::Tab("voice".into())),
            Act::Switch(w) => self.switch(w),
            Act::Idle => {
                if !admin_only(&*self.port, &mut self.status, "Idle timeout") {
                    return;
                }
                let confirmed = std::mem::take(&mut self.never_armed);
                match self.port.next_idle(confirmed) {
                    Ok(n) => {
                        self.port.audit("voice.assistant", &format!("idle-timeout {n} s"));
                        self.say(true, if n == 0 { "Stop listening after being idle for: never. My IYAKKI keeps the microphone open until you stop it (the red sign stays on).".to_string() } else { format!("Stop listening after being idle for: {}.", idle_words(n)) });
                    }
                    Err(e) if e == crate::ports::NEEDS_CONFIRM => {
                        self.never_armed = true;
                        self.say(false, "Never keeps the microphone open until you stop it. Press I (or the row) again to confirm, anything else leaves the timeout as it is.");
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::ConfirmVoice => {
                if !admin_only(&*self.port, &mut self.status, "Confirm by voice") {
                    return;
                }
                match self.port.next_confirm_voice() {
                    Ok(n) => {
                        self.port.audit("voice.assistant", "confirm-by-voice");
                        let (word, more) = match n {
                            0 => ("Off", "every approval card needs a tap, a click or a key"),
                            2 => ("All ordinary actions", "say yes or no after you tapped Talk"),
                            _ => ("Low-risk actions only", "say yes or no for opening an app or showing something"),
                        };
                        self.say(true, format!("Confirm by voice: {word}: {more}. The vault, keys, passwords, payments, updates, trust, developer mode, permissions, deleting, network and installs always need a tap on the screen."));
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Sensitivity => {
                if !admin_only(&*self.port, &mut self.status, "Wake phrase") {
                    return;
                }
                match self.port.next_sensitivity() {
                    Ok(n) => {
                        self.port.audit("voice.assistant", "wake-sensitivity");
                        self.say(true, format!("Wake phrase sensitivity: {}.", SENS[n.min(2) as usize]));
                    }
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(format!("Wake phrase (experimental): {}", if s.wake_on { "on" } else { "off" }))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = ink.para(c, 0.0, y, w, "EXPERIMENTAL, opt-in and off by default. Not tested on real voices yet: it may miss you or wake by mistake.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
        y = ink.para(c, 0.0, y, w, "The microphone uses My IYAKKI (default) unless Gemini live voice is turned on in Settings -> Gemini voice and served by the core. My IYAKKI answers with the chat model of Settings -> Models, keeps listening after an answer, and stops by itself when idle.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
        let mode = if s.wake_on { "Listening mode of the top-bar microphone button: by the wake phrase (experimental); a tap on the button still listens now." } else { "Listening mode of the top-bar microphone button: by tap. Choose the wake phrase (experimental) with the switch below or the small badge on the button." };
        y = ink.para(c, 0.0, y, w, mode, iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
        let (state, tone) = if s.wake_on {
            if !s.my_on {
                ("on, but My IYAKKI is off, so nothing listens".to_string(), Tone::Warn)
            } else if s.muted {
                ("on, but the microphone is muted, so nothing listens".to_string(), Tone::Warn)
            } else if let Some(why) = &s.no_model {
                (format!("on, but {why}"), Tone::Warn)
            } else if let Some(why) = &s.paused {
                (format!("on, now paused: {} It listens again by itself", why.trim_start_matches("Wake phrase paused: ")), Tone::Warn)
            } else {
                ("on: the microphone listens for \"My IYAKKI\" on every screen, a red sign shows while it does; sound stays in memory".to_string(), Tone::Good)
            }
        } else if let Some(why) = &s.no_model {
            (format!("off: {why}"), Tone::Muted)
        } else if !s.my_on {
            ("off: turn on My IYAKKI first (Voice tile, Assistant tab)".to_string(), Tone::Muted)
        } else {
            ("off".to_string(), Tone::Muted)
        };
        let admin = self.port.is_admin();
        let ctone = match tone { Tone::Good => CTone::Good, Tone::Warn => CTone::Warn, Tone::Bad => CTone::Bad, Tone::Muted => CTone::Muted, Tone::Text => CTone::Text, Tone::Info => CTone::Muted };
        let spec = CardSpec {
            name: "Wake phrase".into(),
            badges: vec![("experimental".into(), BadgeTone::Warn), ("off by default".into(), BadgeTone::Neutral)],
            state: { let mut t = state.clone(); if let Some(f) = t.get_mut(0..1) { f.make_ascii_uppercase(); } t },
            tone: ctone,
            switch: if admin { Some((s.wake_on, acts.reg(Act::Switch(WakeSwitch::Wake)))) } else { None },
            body: 0,
            buttons: Vec::new(),
            menu: 0,
            menu_items: Vec::new(),
            menu_open: false,
            expanded: false,
            focused: false,
            details: Vec::new(),
            progress: None,
        };
        y = cards::draw(ci, c, 0.0, y, w, &spec);
        let sw = |title: &str, sub: &str, on: bool, which: WakeSwitch, acts: &mut Acts<Act>| if admin { SRow::new(title, sub, SControl::Switch(on), acts.reg(Act::Switch(which))) } else { SRow::new(title, sub, SControl::Value(if on { "on" } else { "off" }.into()), 0) };
        let mut rs = Vec::new();
        rs.push(if admin { SRow::new("Wake sensitivity", "How easily the phrase wakes it.", SControl::Choice(SENS[s.sensitivity.min(2) as usize].to_string()), acts.reg(Act::Sensitivity)) } else { SRow::new("Wake sensitivity", "", SControl::Value(SENS[s.sensitivity.min(2) as usize].to_string()), 0) });
        let cv = ["Off", "Low-risk actions only", "All ordinary actions"][s.confirm_voice.min(2) as usize];
        rs.push(if admin { SRow::new("Confirm by voice", "Say yes or no after tapping Talk: off, low-risk actions only (default) or all ordinary actions. Vault, keys, payments, updates, deleting and network always need a tap.", SControl::Choice(cv.to_string()), acts.reg(Act::ConfirmVoice)) } else { SRow::new("Confirm by voice", "", SControl::Value(cv.to_string()), 0) });
        let idle_now = if s.idle_s == 0 { "never".to_string() } else { idle_words(s.idle_s) };
        rs.push(if admin { SRow::new("Stop listening after being idle for", "30 seconds, 1 minute (default), 5 minutes or never; never asks once.", SControl::Choice(idle_now), acts.reg(Act::Idle)) } else { SRow::new("Stop listening after being idle for", "", SControl::Value(idle_now), 0) });
        rs.push(sw("Wake second check (experimental)", &format!("The speech-to-text engine must hear the words too. {}", s.counts), s.confirm_on, WakeSwitch::Confirm, acts));
        rs.push(sw("Sound to a cloud machine", "A card asks in every session before microphone sound goes to a cloud machine.", s.cloud_stream, WakeSwitch::CloudStream, acts));
        rs.push(sw("Spoken approvals", "A spoken yes can approve an ordinary ask; the hard-ask list always needs a tap or key.", s.spoken_approvals, WakeSwitch::SpokenApprovals, acts));
        rs.push(sw("Echo cancellation (experimental)", "The assistant's own voice is taken out of what the microphone heard.", s.echo_cancel, WakeSwitch::EchoCancel, acts));
        if !admin {
            rs.push(SRow::new("An administrator changes these", "", SControl::Value(String::new()), 0));
        }
        rs.push(SRow::new("Open Voice", "", SControl::Chevron, acts.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Settings", rs))
    }
}
