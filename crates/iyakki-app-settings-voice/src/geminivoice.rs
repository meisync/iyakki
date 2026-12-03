//! Settings -> Gemini voice (experimental) as a `SettingsPanel` (deep link `tab:geminivoice`, aliases `gemini-voice` and `live`): a live voice session with Google
//! Gemini. It is EXPERIMENTAL, off by default, and while a session is open the microphone goes to Google: it needs the person's own yes on a consent card
//! (nothing here gives it for them, and the assistant never can), shows a red sign while the microphone is open, and has its own limits (the session
//! length, the quiet time, a daily cap of microphone seconds, how much of a reply is read aloud), the language, the start key, an opt-in wake hand-off
//! and a Stop now button that anyone may press. Anyone reads and may take their yes back or stop a session; only an administrator changes the settings
//! (audited as `settings.gemini_voice`). Keys: `o` on or off, `C` consent, `v` who speaks, `k` start key, `l` language, `w` wake hand-off, `+` and `-`
//! the numbers, `x` stop now.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use crate::page::{admin_only, line, note, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{GeminiVoicePort, GvChange, LiveConsent};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "gemini voice assistant live microphone talk speak google experimental consent yes wake phrase shortcut super v session limit cap stop red sign hands free press to talk";

pub type GeminiVoicePanel = Pg<GeminiVoice>;

const NO: &str = "No: keep my voice on this computer";
const YES: &str = "Yes: allow sending my microphone to Google while a session is open";

const LEN_STEPS: [u32; 7] = [30, 60, 120, 300, 600, 900, 900];
const QUIET_STEPS: [u32; 7] = [5, 10, 20, 30, 60, 120, 300];
const DAY_STEPS: [u32; 8] = [60, 300, 600, 1800, 3600, 7200, 18_000, 36_000];
const SPOKEN_STEPS: [u32; 7] = [100, 200, 400, 600, 900, 1400, 2000];

/// The next step above (or below) `v` in a sorted list of steps.
fn step(v: u32, up: bool, steps: &[u32]) -> u32 {
    if up {
        steps.iter().copied().find(|s| *s > v).unwrap_or(*steps.last().unwrap_or(&v))
    } else {
        steps.iter().rev().copied().find(|s| *s < v).unwrap_or(steps[0])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Num {
    Session,
    Quiet,
    DayCap,
    SpokenCap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Switch,
    Consent,
    VoiceOut,
    Number(Num, bool),
    Language(bool),
    Key,
    Wake,
    Stop,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Consent,
    Revoke,
}

pub struct GeminiVoice {
    port: Box<dyn GeminiVoicePort>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn GeminiVoicePort>) -> GeminiVoicePanel {
    let meta = Meta { id: "geminivoice", aliases: &["gemini-voice", "live"], title: "Gemini voice (experimental)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "GeminiVoicePort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, GeminiVoice { port, status: None, open: None })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("gemini_voice_status", "Say whether the Gemini voice assistant (experimental) is on, whether a session is open and the limits. Changes nothing.", none, false),
        ToolSpec::new("gemini_voice_set", "Change the Gemini voice assistant (on or off, who speaks, the start key, the limits, the wake hand-off). A hard ask every time; the consent card is answered by the person on the page.", r#"{"type":"object","properties":{"enabled":{"type":"boolean"}}}"#, true),
        ToolSpec::new("gemini_voice_stop", "Close the microphone and end any open Gemini voice session at once.", none, false),
    ]
}

impl GeminiVoice {
    fn apply(&mut self, c: GvChange, said: String) {
        if !admin_only(&*self.port, &mut self.status, "Gemini voice") {
            return;
        }
        match self.port.apply(&c) {
            Ok(()) => {
                self.port.audit("settings.gemini_voice", &said);
                self.say(true, said);
            }
            Err(e) => self.say(false, e),
        }
    }

    fn consent(&mut self, m: &mut Modals<Kind>) {
        match self.port.state().consent {
            LiveConsent::Given(date) => m.ask(Kind::Revoke, "Take your yes back?", &format!("You said yes on {date}. Take your yes back? Nothing goes to Google after that: not the microphone, not speech-to-text, not the assistant's messages."), "Take it back", true),
            _ => m.open_form(Kind::Consent, ModalForm::new(A_MODAL, "Send my microphone to Google? (EXPERIMENTAL)").with_note(&self.port.state().card).choice("Your answer", &[NO, YES], 0, "")),
        }
    }

    fn stop(&mut self) {
        let was = self.port.stop_now();
        self.port.audit("settings.gemini_voice", if was { "stopped an open session" } else { "stop asked, none was open" });
        self.say(true, if was { "The Gemini voice session is being closed: the microphone is shut and nothing more is sent." } else { "No Gemini voice session was open. Nothing is being sent." });
    }
}

impl Body for GeminiVoice {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading, and the stop (the same call and the same audit line as the red button: anyone may stop a session, nothing is asked). A change of
    /// the settings asks the person first and the yes is the person's own, so the core's own tool does those.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "gemini_voice_status" => {
                let s = self.port.state();
                Ok(format!(
                    "The Gemini voice assistant (experimental) is {}. Your yes: {}. {} speaks. Session limit {} s, idle limit {} s, day limit {} s, spoken limit {} characters. Language: {}. Start key: {}. Wake phrase hands over: {}. Key {}. A session is {}. {}",
                    if s.enabled { "on" } else { "off" },
                    match s.consent {
                        LiveConsent::Given(d) => format!("given on {d}"),
                        LiveConsent::OtherTier(d) => format!("given on {d} for the other tier"),
                        LiveConsent::Missing => "not given".to_string(),
                    },
                    if s.gemini_speaks { "Gemini" } else { "This computer's voice" },
                    s.session_secs,
                    s.idle_secs,
                    s.day_cap_secs,
                    s.spoken_cap_chars,
                    if s.language.is_empty() { "automatic" } else { &s.language },
                    s.shortcut,
                    if s.wake_handoff { "yes" } else { "no" },
                    if s.key_stored { "stored" } else { "not stored" },
                    if s.session_open { "open now" } else { "not open" },
                    s.meter
                ))
            }
            "gemini_voice_stop" => {
                self.stop();
                match self.status.clone() {
                    Some((true, t)) => Ok(t),
                    Some((false, t)) => Err(t),
                    None => Err("Nothing was done.".into()),
                }
            }
            "gemini_voice_set" => Err("A change of the settings asks the person first, and the yes to Google is the person's own to give, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            'o' => Act::Switch,
            'C' | 'c' => Act::Consent,
            'v' => Act::VoiceOut,
            'k' => Act::Key,
            'l' => Act::Language(true),
            'w' => Act::Wake,
            'x' | 'X' => Act::Stop,
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let s = self.port.state();
        match a {
            Act::Back => self.open = Some(Open::Tab("voice".into())),
            Act::Consent => self.consent(m),
            Act::Stop => self.stop(),
            Act::Switch => {
                let on = !s.enabled;
                self.apply(GvChange::Enabled(on), if on { "The Gemini voice assistant (EXPERIMENTAL) is available. Nothing is sent until you say yes and start a session.".into() } else { "The Gemini voice assistant is off.".into() });
            }
            Act::VoiceOut => {
                let g = !s.gemini_speaks;
                self.apply(GvChange::GeminiSpeaks(g), format!("Who speaks: {}.", if g { "Gemini" } else { "this computer's voice" }));
            }
            Act::Number(n, up) => match n {
                Num::Session => {
                    let v = step(s.session_secs, up, &LEN_STEPS);
                    self.apply(GvChange::SessionSecs(v), format!("A session ends after {v} seconds."));
                }
                Num::Quiet => {
                    let v = step(s.idle_secs, up, &QUIET_STEPS);
                    self.apply(GvChange::IdleSecs(v), format!("The microphone closes after {v} seconds of quiet."));
                }
                Num::DayCap => {
                    let v = step(s.day_cap_secs, up, &DAY_STEPS);
                    self.apply(GvChange::DayCap(v), format!("Your daily cap of microphone time sent to Google is {v} seconds."));
                }
                Num::SpokenCap => {
                    let v = step(s.spoken_cap_chars, up, &SPOKEN_STEPS);
                    self.apply(GvChange::SpokenCap(v), format!("At most {v} characters of a reply are read aloud."));
                }
            },
            Act::Language(up) => {
                let langs = self.port.languages();
                let at = langs.iter().position(|(c, _)| *c == s.language).map_or(0, |i| i + 1) as i32;
                let n = (at + if up { 1 } else { -1 }).clamp(0, langs.len() as i32) as usize;
                let (code, said) = if n == 0 { (String::new(), "The language is automatic: Gemini decides from the speech.".to_string()) } else { (langs[n - 1].0.clone(), format!("The language is {}.", langs[n - 1].1)) };
                self.apply(GvChange::Language(code), said);
            }
            Act::Key => {
                let keys = self.port.shortcuts();
                if keys.is_empty() {
                    return;
                }
                let i = keys.iter().position(|k| *k == s.shortcut).map_or(0, |i| (i + 1) % keys.len());
                self.apply(GvChange::Shortcut(keys[i].clone()), format!("The start key is {}.", keys[i]));
            }
            Act::Wake => {
                let on = !s.wake_handoff;
                self.apply(GvChange::WakeHandoff(on), if on { "The wake phrase (experimental, opt-in) may open a Gemini voice session. Nothing is sent before the phrase is heard on this computer; the wake phrase itself must be on (Settings, Voice).".into() } else { "The wake phrase no longer opens a Gemini voice session.".into() });
            }
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if k != Kind::Consent {
            return Ok(String::new());
        }
        if f.choice_of(0) != 1 {
            return Ok("Understood: your microphone stays on this computer.".into());
        }
        let _ = self.port.give_consent()?;
        self.port.audit("settings.gemini_voice", "consent given for the microphone");
        Ok("Your yes is kept. A session sends your microphone to Google only while it is open (red sign). You can take it back here at any time.".into())
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::Revoke {
            match self.port.revoke_consent() {
                Ok(_) => {
                    self.port.audit("settings.gemini_voice", "consent taken back");
                    self.say(true, "Your yes is taken back. Nothing goes to Google.");
                }
                Err(e) => self.say(false, e),
            }
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(format!("Gemini voice (experimental): {}", if s.enabled { "available" } else { "off" }))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let admin = self.port.is_admin();
        let st = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = ink.para(c, 0.0, y, w, "EXPERIMENTAL: off by default. While a session is open your microphone goes to Google.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
        y = line(c, ink, y, w, "Status", &format!("{} {}", if s.session_open { "A session is open: the microphone is open (red sign)." } else { "No session is open." }, s.meter), if s.session_open { Tone::Bad } else { Tone::Text });
        y = line(c, ink, y, w, "Gemini voice assistant", &if s.enabled { format!("on. Start it with {} or the microphone button. Key: {}.", s.shortcut, if s.key_stored { "stored" } else { "not stored (Settings, Models, Google Gemini)" }) } else { "off (the default). Nothing is sent to Google.".to_string() }, Tone::Text);
        let (said, tone) = match &s.consent {
            LiveConsent::Given(d) => (format!("yes, on {d}. The microphone goes to Google only while a session is open"), Tone::Good),
            LiveConsent::OtherTier(d) => (format!("you said yes on {d} for the other tier: the question is asked again"), Tone::Bad),
            LiveConsent::Missing => ("not given: nothing is sent. Choose Consent card to read it and answer".to_string(), Tone::Muted),
        };
        y = line(c, ink, y, w, "Your yes to sending the microphone", &said, tone);
        y = line(c, ink, y, w, "Who speaks", if s.gemini_speaks { "Gemini" } else { "this computer's voice" }, Tone::Text);
        y = line(c, ink, y, w, "Session length", &format!("{} seconds", s.session_secs), Tone::Text);
        y = line(c, ink, y, w, "Quiet time", &format!("the microphone closes after {} seconds without speech", s.idle_secs), Tone::Text);
        y = line(c, ink, y, w, "Daily cap of microphone time", &format!("{} seconds a day sent to Google (your own cap)", s.day_cap_secs), Tone::Text);
        y = line(c, ink, y, w, "Spoken reply", &format!("at most {} characters are read aloud; the rest stays on the screen", s.spoken_cap_chars), Tone::Text);
        let lang = self.port.languages().into_iter().find(|(c, _)| *c == s.language).map_or("automatic".to_string(), |(_, n)| n);
        y = line(c, ink, y, w, "Language", &lang, Tone::Text);
        y = line(c, ink, y, w, "Start key", &format!("{} starts a session; Esc ends it", s.shortcut), Tone::Text);
        y = line(c, ink, y, w, "Wake phrase hand-off (experimental, opt-in)", if s.wake_handoff { "on: the local wake phrase may open a session; nothing is sent before it is heard" } else { "off (the default)" }, Tone::Text);
        if !admin {
            y = note(c, ink, y, w, "An administrator changes the settings. You may take your yes back or stop a session.");
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        b.push(("Stop now".into(), acts.reg(Act::Stop), true));
        b.push((if matches!(s.consent, LiveConsent::Given(_)) { "Take my yes back" } else { "Consent card" }.into(), acts.reg(Act::Consent), false));
        if admin {
            b.push((if s.enabled { "Turn off" } else { "Turn on" }.into(), acts.reg(Act::Switch), false));
            b.push(("Who speaks".into(), acts.reg(Act::VoiceOut), false));
            for (label, n) in [("Session", Num::Session), ("Quiet time", Num::Quiet), ("Daily cap", Num::DayCap), ("Spoken reply", Num::SpokenCap)] {
                b.push((format!("{label} longer"), acts.reg(Act::Number(n, true)), false));
                b.push((format!("{label} shorter"), acts.reg(Act::Number(n, false)), false));
            }
            b.push(("Next language".into(), acts.reg(Act::Language(true)), false));
            b.push(("Previous language".into(), acts.reg(Act::Language(false)), false));
            b.push(("Next start key".into(), acts.reg(Act::Key), false));
            b.push(("Wake hand-off".into(), acts.reg(Act::Wake), false));
        }
        b.push(("Open Voice".into(), acts.reg(Act::Back), false));
        ink.buttons(c, 0.0, y, w, &b)
    }
}
