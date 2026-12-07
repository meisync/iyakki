//! Settings -> Google Gemini (experimental) as a `SettingsPanel` (deep link `tab:gemini`): the optional Gemini provider. It is off unless the person uses it,
//! and nothing is sent to Google until the person says Yes on the consent card. The API key is typed in a masked field and goes to the port once as a
//! [`Secret`] (checked first: the whole key, no spaces); the audit lines (`settings.gemini`) hold the tier and the switches, never the key. The consent can
//! be taken back here. A test is one tiny request to Google, run by the port and read on every beat. Keys: `g` setup, `C` consent, `t` test.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{Consent, GeminiDraft, GeminiPort, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "gemini google experimental api key consent yes free paid tier aistudio chat speech to text";

pub type GeminiPanel = Pg<Gemini>;

const NO: &str = "No: keep everything on this computer";
const YES: &str = "Yes: allow sending audio and text to Google";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Setup,
    Consent,
    Test,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Setup,
    Consent,
    Revoke,
}

pub struct Gemini {
    port: Box<dyn GeminiPort>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn GeminiPort>) -> GeminiPanel {
    let meta = Meta { id: "gemini", aliases: &[], title: "Google Gemini (experimental)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "GeminiPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Gemini { port, status: None, open: None })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("gemini_status", "Say whether Gemini is set up, the tier, the models and whether the person said yes. Never shows the key. Changes nothing.", none, false),
        ToolSpec::new("gemini_set", "Change the Gemini tier, models or switches. Asks every time. The key is typed by the person on the page; the assistant can never type it or give the consent.", r#"{"type":"object","properties":{"tier":{"type":"string"},"chat_model":{"type":"string"},"stt_model":{"type":"string"}}}"#, true),
        ToolSpec::new("gemini_consent_revoke", "Take the person's yes to Google back. Asks first.", none, true),
    ]
}

impl Gemini {
    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    fn consent_form(&self) -> ModalForm {
        ModalForm::new(A_MODAL, "Send audio and text to Google?").with_note(&self.port.state().card).choice("Your answer", &[NO, YES], 0, "")
    }

    fn setup_form(&self) -> ModalForm {
        let s = self.port.state();
        ModalForm::new(A_MODAL, "Google Gemini (experimental, optional)")
            .with_note(&format!("Off unless you use it. Nothing is sent to Google until you say Yes on the next card. Free key: aistudio.google.com, sign in, Get API key. The key is kept in the system vault, never in settings or logs. {}", s.limits))
            .secret("API key", if s.key_stored { "leave empty to keep the stored key" } else { "paste the key from aistudio.google.com" })
            .choice("Tier", &["free", "paid"], usize::from(s.paid), "changes the notice and the advice when the limit is reached")
            .text("Chat model", &s.chat_model, "")
            .text("Speech-to-text model", &s.stt_model, "")
            .choice("The assistant uses Gemini", &["no", "yes"], usize::from(s.use_chat), "")
            .choice("Speech-to-text uses Gemini", &["no", "yes"], usize::from(s.use_stt), "")
    }

    fn test(&mut self, m: &mut Modals<Kind>) {
        if !matches!(self.port.state().consent, Consent::Given(_)) {
            return self.act(Act::Consent, m);
        }
        if let Err(e) = self.port.start_test() {
            self.say(false, e);
        }
    }
}

impl Body for Gemini {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading. Never the key. Changing the tier or the models and taking the yes back ask the person, and the key and the yes are the person's
    /// own to give on the page, so the core's own tools of the same names do those, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "gemini_status" => {
                let s = self.port.state();
                Ok(format!(
                    "Gemini: key {}; tier {}; chat model {}; speech-to-text model {}; the assistant uses Gemini: {}; speech-to-text uses Gemini: {}; consent: {}. {}",
                    if s.key_stored { "stored" } else { "not stored" },
                    if s.paid { "paid" } else { "free" },
                    s.chat_model,
                    s.stt_model,
                    if s.use_chat { "yes" } else { "no" },
                    if s.use_stt { "yes" } else { "no" },
                    match s.consent {
                        Consent::Given(_) => "given",
                        Consent::OtherTier(_) => "given for the other tier",
                        Consent::Missing => "missing",
                    },
                    s.limits
                ))
            }
            "gemini_set" | "gemini_consent_revoke" => Err("This asks the person first, or takes a secret the person types, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, _m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            self.result(r);
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'g' => Some(Act::Setup),
            'C' | 'c' => Some(Act::Consent),
            't' => Some(Act::Test),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        match a {
            Act::Back => self.open = Some(Open::Tab("models".into())),
            Act::Setup => {
                if admin_only(&*self.port, &mut self.status, "Gemini") {
                    m.open_form(Kind::Setup, self.setup_form());
                }
            }
            Act::Consent => match self.port.state().consent {
                Consent::Given(date) => m.ask(Kind::Revoke, "Take your yes back?", &format!("You said yes on {date}. Take it back? Nothing goes to Google after that."), "Take it back", true),
                _ => m.open_form(Kind::Consent, self.consent_form()),
            },
            Act::Test => self.test(m),
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, m: &mut Modals<Kind>) -> Result<String, String> {
        match k {
            Kind::Setup => {
                if !self.port.is_admin() {
                    return Err("Only an administrator sets up Gemini.".into());
                }
                let key = Secret::new(f.raw(0).trim());
                if !key.is_empty() && (key.chars() < 16 || key.expose().chars().any(char::is_whitespace)) {
                    return Err("That does not look like a Gemini key: copy the whole key again from aistudio.google.com (no spaces).".into());
                }
                let d = GeminiDraft { key, paid: f.choice_of(1) == 1, chat_model: f.value(2), stt_model: f.value(3), use_chat: f.choice_of(4) == 1, use_stt: f.choice_of(5) == 1 };
                let said = self.port.save(&d)?;
                self.port.audit("settings.gemini", &format!("setup: tier {}, chat {}, speech {}", if d.paid { "paid" } else { "free" }, if d.use_chat { "on" } else { "off" }, if d.use_stt { "on" } else { "off" }));
                if !matches!(self.port.state().consent, Consent::Given(_)) {
                    self.say(true, said);
                    m.open_form(Kind::Consent, self.consent_form());
                    return Ok(String::new());
                }
                Ok(said)
            }
            Kind::Consent => {
                if f.choice_of(0) != 1 {
                    return Ok("Understood: nothing is sent to Google.".into());
                }
                let said = self.port.give_consent()?;
                self.port.audit("settings.gemini", "consent given");
                self.say(true, said);
                self.test(m);
                Ok(String::new())
            }
            Kind::Revoke => Ok(String::new()),
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::Revoke {
            let r = self.port.revoke_consent();
            if r.is_ok() {
                self.port.audit("settings.gemini", "consent taken back");
            }
            self.result(r);
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(match s.consent {
            Consent::Given(_) => "Gemini: sends to Google (you said yes)".into(),
            Consent::OtherTier(_) => "Gemini: tier changed, asks again".into(),
            Consent::Missing => "Gemini: nothing sent, no yes yet".into(),
        })
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        y = ink.para(c, 0.0, y, w, "EXPERIMENTAL and optional. Nothing is sent to Google until you say yes.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
        let (said, tone) = match &s.consent {
            Consent::Given(d) => (format!("Sends to Google: you said yes on {d}"), CTone::Good),
            Consent::OtherTier(d) => (format!("The tier changed since your yes on {d}: it asks again"), CTone::Bad),
            Consent::Missing => ("Nothing sent: no yes yet".to_string(), CTone::Muted),
        };
        let spec = CardSpec {
            name: "Google Gemini".into(),
            badges: vec![("experimental".into(), BadgeTone::Warn), (if s.paid { "paid" } else { "free" }.into(), BadgeTone::Neutral)],
            state: said,
            tone,
            switch: None,
            body: 0,
            buttons: Vec::new(),
            menu: 0,
            menu_items: Vec::new(),
            menu_open: false,
            expanded: true,
            focused: false,
            details: vec![(s.limits.clone(), CTone::Muted)],
            progress: None,
        };
        y = cards::draw(ci, c, 0.0, y, w, &spec);
        let mut rs = vec![
            SRow::new("Key", "", Control::Value(if s.key_stored { "stored in the system vault" } else { "not stored" }.into()), 0).tone(if s.key_stored { CTone::Good } else { CTone::Muted }),
            SRow::new("Chat model", "", Control::Value(s.chat_model.clone()), 0).tone(CTone::Text),
            SRow::new("Speech-to-text model", "", Control::Value(s.stt_model.clone()), 0).tone(CTone::Text),
            SRow::new("The assistant uses Gemini", "", Control::Value(if s.use_chat { "yes" } else { "no" }.into()), 0).tone(CTone::Text),
            SRow::new("Speech-to-text uses Gemini", "", Control::Value(if s.use_stt { "yes" } else { "no" }.into()), 0).tone(CTone::Text),
        ];
        if self.port.is_admin() {
            rs.push(SRow::new("Gemini setup", "Key, tier and models.", Control::Chevron, acts.reg(Act::Setup)));
        }
        rs.push(SRow::new(if matches!(s.consent, Consent::Given(_)) { "Take my yes back" } else { "Consent card" }, "", Control::Chevron, acts.reg(Act::Consent)));
        rs.push(SRow::new("Test", "Send one short test to Google (after your yes).", Control::Chevron, acts.reg(Act::Test)));
        rs.push(SRow::new("Open Models", "", Control::Chevron, acts.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Settings", rs))
    }
}
