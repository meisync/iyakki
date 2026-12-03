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
use crate::page::{admin_only, line, note, Acts, Body, Meta, Modals, Pg, Status};
use crate::ports::{WakePort, WakeSwitch};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "wake phrase my iyakki listen hands free microphone sensitivity second check cloud sound spoken approvals echo cancellation experimental opt in";

pub type WakePanel = Pg<Wake>;

const SENS: [&str; 3] = ["low", "normal", "high"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Switch(WakeSwitch),
    Sensitivity,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {}

pub struct Wake {
    port: Box<dyn WakePort>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn WakePort>) -> WakePanel {
    let meta = Meta { id: "voicewake", aliases: &["wake"], title: "Wake phrase (experimental)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "WakePort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Wake { port, status: None, open: None })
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
            'T' => Act::Switch(WakeSwitch::Confirm),
            'L' => Act::Switch(WakeSwitch::CloudStream),
            'A' => Act::Switch(WakeSwitch::SpokenApprovals),
            'E' => Act::Switch(WakeSwitch::EchoCancel),
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, _m: &mut Modals<Kind>) {
        match a {
            Act::Back => self.open = Some(Open::Tab("voice".into())),
            Act::Switch(w) => self.switch(w),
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
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = ink.para(c, 0.0, y, w, "EXPERIMENTAL, opt-in and off by default. Not tested on real voices yet: it may miss you or wake by mistake.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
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
        y = line(c, ink, y, w, "Wake phrase (experimental)", &state, tone);
        y = line(c, ink, y, w, "Wake sensitivity", SENS[s.sensitivity.min(2) as usize], Tone::Text);
        y = line(c, ink, y, w, "Wake second check", &format!("{} (experimental). {}", if s.confirm_on { "on: the speech-to-text engine must hear the words too" } else { "off" }, s.counts), Tone::Text);
        y = line(c, ink, y, w, "Sound to a cloud machine", if s.cloud_stream { "allowed: a card asks in every session before microphone sound goes to a cloud machine" } else { "off: no microphone sound goes to a cloud machine" }, Tone::Text);
        y = line(c, ink, y, w, "Spoken approvals", if s.spoken_approvals { "on: a spoken yes can approve an ordinary ask; the hard-ask list always needs a tap or key" } else { "off: approvals in a voice session need a tap or key" }, Tone::Text);
        y = line(c, ink, y, w, "Echo cancellation", if s.echo_cancel { "on (experimental): the assistant's own voice is taken out of what the microphone heard while it spoke" } else { "off (experimental)" }, Tone::Text);
        if !self.port.is_admin() {
            y = note(c, ink, y, w, "An administrator changes these.");
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if self.port.is_admin() {
            b.push((if s.wake_on { "Wake phrase off" } else { "Wake phrase on" }.into(), acts.reg(Act::Switch(WakeSwitch::Wake)), true));
            b.push(("Sensitivity".into(), acts.reg(Act::Sensitivity), false));
            b.push((if s.confirm_on { "Second check off" } else { "Second check on" }.into(), acts.reg(Act::Switch(WakeSwitch::Confirm)), false));
            b.push((if s.cloud_stream { "Cloud sound off" } else { "Cloud sound on" }.into(), acts.reg(Act::Switch(WakeSwitch::CloudStream)), false));
            b.push((if s.spoken_approvals { "Spoken approvals off" } else { "Spoken approvals on" }.into(), acts.reg(Act::Switch(WakeSwitch::SpokenApprovals)), false));
            b.push((if s.echo_cancel { "Echo cancellation off" } else { "Echo cancellation on" }.into(), acts.reg(Act::Switch(WakeSwitch::EchoCancel)), false));
        }
        b.push(("Open Voice".into(), acts.reg(Act::Back), false));
        ink.buttons(c, 0.0, y, w, &b)
    }
}
