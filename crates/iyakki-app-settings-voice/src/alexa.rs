//! Settings -> Alexa (Amazon) as a `SettingsPanel` (deep link `tab:alexa`, alias `amazon`): Amazon's voice assistant, optional and off by default. It is not IYAKKI's
//! assistant: it uses none of the tools or approvals. It needs the owner's Alexa Voice Service product on this computer and the person's own yes on a consent
//! card before anything is sent; no call here gives that yes for the person. An administrator switches it on or off (audited as `settings.alexa`); anyone
//! gives their own yes or takes it back. Keys: `o` on or off, `C` the consent card (or take the yes back).

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use crate::page::{admin_only, line, note, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::AlexaPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "alexa amazon voice assistant echo microphone consent yes client id product avs optional off by default";

pub type AlexaPanel = Pg<Alexa>;

const NO: &str = "No: keep my voice on this computer";
const YES: &str = "Yes: allow sending my voice to Amazon during an Alexa turn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Switch,
    Consent,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Consent,
}

pub struct Alexa {
    port: Box<dyn AlexaPort>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn AlexaPort>) -> AlexaPanel {
    let meta = Meta { id: "alexa", aliases: &["amazon"], title: "Alexa (Amazon)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "AlexaPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Alexa { port, status: None, open: None })
}

fn tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("alexa_status", "Say whether Alexa is available, on, and whether the person said yes. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ToolSpec::new("alexa_set", "Switch Alexa on or off for this machine. The person approves first; the person's own yes on the consent card is never given by the assistant.", r#"{"type":"object","properties":{"enabled":{"type":"boolean"}},"required":["enabled"]}"#, true),
    ]
}

impl Body for Alexa {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading. Switching Alexa on asks the person first and the yes is the person's own to give, so the core's own tool does that.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "alexa_status" => {
                let s = self.port.state();
                Ok(format!("Alexa is {}{}. {} Your yes: {}.", if s.configured { "available" } else { "not set up on this computer" }, if s.enabled { ", on" } else { ", off" }, s.status, s.consent.as_deref().map_or("not given".to_string(), |d| format!("given on {d}"))))
            }
            "alexa_set" => Err("Switching Alexa on asks the person first, and the yes is the person's own to give, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'o' => Some(Act::Switch),
            'C' | 'c' => Some(Act::Consent),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let s = self.port.state();
        match a {
            Act::Back => self.open = Some(Open::Tab("voice".into())),
            Act::Switch => {
                if !admin_only(&*self.port, &mut self.status, "Alexa") {
                    return;
                }
                let on = !s.enabled;
                match self.port.set_enabled(on) {
                    Ok(()) => {
                        self.port.audit("settings.alexa", if on { "switched on" } else { "switched off" });
                        self.say(true, if on { "Alexa is available. Nothing is sent to Amazon until you say yes and start a turn." } else { "Alexa is off." });
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Consent => {
                if !s.configured {
                    return self.say(false, "Alexa is not available: the owner has not put an Alexa Voice Service product (client id and product id) on this computer. Nothing is sent to Amazon.");
                }
                if s.consent.is_some() {
                    return match self.port.revoke_consent() {
                        Ok(()) => {
                            self.port.audit("settings.alexa", "consent taken back");
                            self.say(true, "Your yes is taken back. Nothing goes to Amazon.");
                        }
                        Err(e) => self.say(false, e),
                    };
                }
                m.open_form(Kind::Consent, ModalForm::new(A_MODAL, "Send my voice to Amazon?").with_note(&s.card).choice("Your answer", &[NO, YES], 0, ""));
            }
        }
    }

    fn submit(&mut self, _k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if f.choice_of(0) != 1 {
            return Ok("Understood: your voice stays on this computer.".into());
        }
        self.port.give_consent()?;
        self.port.audit("settings.alexa", "consent given for the voice");
        Ok("Your yes is kept. Your voice goes to Amazon only during an Alexa turn you start. Choose Take my yes back to undo it.".into())
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(if !s.configured { "Alexa: not available".to_string() } else if s.enabled { "Alexa: on".to_string() } else { "Alexa: off".to_string() })
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let st = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = ink.para(c, 0.0, y, w, "Optional, off by default. Amazon's assistant is not IYAKKI's: it uses none of your tools or approvals.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
        y = line(c, ink, y, w, "Status", &s.status, Tone::Text);
        y = line(
            c,
            ink,
            y,
            w,
            "Alexa on this computer",
            if !s.configured {
                "not available: the owner has not put an Alexa Voice Service product (client id and product id) on this computer. Nothing is sent to Amazon."
            } else if s.enabled {
                "on. Nothing is sent until you say yes and start a turn."
            } else {
                "off (the default). Nothing is sent to Amazon."
            },
            Tone::Text,
        );
        y = match &s.consent {
            Some(d) => line(c, ink, y, w, "Your yes to sending your voice", &format!("yes, on {d}. Your voice goes to Amazon only during a turn you start"), Tone::Good),
            None => line(c, ink, y, w, "Your yes to sending your voice", "not given: nothing is sent. Choose Consent card to read it and answer", Tone::Muted),
        };
        if !self.port.is_admin() {
            y = note(c, ink, y, w, "An administrator switches Alexa on or off.");
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if self.port.is_admin() {
            b.push((if s.enabled { "Turn off" } else { "Turn on" }.into(), acts.reg(Act::Switch), true));
        }
        b.push((if s.consent.is_some() { "Take my yes back" } else { "Consent card" }.into(), acts.reg(Act::Consent), false));
        b.push(("Open Voice".into(), acts.reg(Act::Back), false));
        ink.buttons(c, 0.0, y, w, &b)
    }
}
