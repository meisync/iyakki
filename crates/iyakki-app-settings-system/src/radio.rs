//! Settings -> Radio as a `SettingsPanel` (deep link `tab:radio`, the station choices): how many times the radio connects the same live station again when its
//! connection ends (0 to 5) and whether it then goes on to the next station of the list. Administrators change the two choices (audited as
//! `settings.radio`); everyone who has the radio app can read the page. Starting the first station always needs the person. Keys: `r` the next number of tries,
//! `+` more, `-` fewer, `a` going on to the next station on or off.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Shell};
use crate::ports::RadioPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "radio station stations reconnect retry tries live stream next station drops connection";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Cycle,
    More,
    Fewer,
    Next,
}

pub struct RadioPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn RadioPort>,
    status: Option<(bool, String)>,
}

impl RadioPanel {
    pub fn new(port: Box<dyn RadioPort>) -> RadioPanel {
        RadioPanel { shell: Shell::default(), st: State { port, status: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn act(&mut self, a: Act) {
        if !self.port.is_admin() {
            return self.say(false, "Only administrators change these.");
        }
        let f = self.port.facts();
        let (r, what) = match a {
            Act::Next => (self.port.set_auto_switch(!f.auto_switch), format!("auto_switch={}", !f.auto_switch)),
            other => {
                let n = match other {
                    Act::More => (f.retries + 1).min(f.max),
                    Act::Fewer => f.retries.saturating_sub(1),
                    _ => (f.retries + 1) % (f.max + 1),
                };
                (self.port.set_retries(n), format!("retries={n}"))
            }
        };
        match r {
            Ok(()) => {
                self.port.audit("settings.radio", &what);
                self.say(true, "Saved.");
            }
            Err(e) => self.say(false, e),
        }
    }

    /// F-SDK-2900: the tool `radio_settings_set`. The same rights, the same audit lines and the same limits as the keys; a call that names nothing to
    /// change, or a number above the limit, is refused in words and changes nothing. (To remove: delete this method and the `run_tool` arm.)
    fn set_by_tool(&mut self, retries: Option<u64>, auto_switch: Option<bool>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only administrators change these.".into());
        }
        if retries.is_none() && auto_switch.is_none() {
            return Err("Say what to change: retries (0 to 5) and/or auto_switch.".into());
        }
        let f = self.port.facts();
        if let Some(n) = retries {
            if n > u64::from(f.max) {
                return Err(format!("The reconnect tries go from 0 to {}.", f.max));
            }
            self.port.set_retries(n as u32)?;
            self.port.audit("settings.radio", &format!("retries={n}"));
        }
        if let Some(on) = auto_switch {
            self.port.set_auto_switch(on)?;
            self.port.audit("settings.radio", &format!("auto_switch={on}"));
        }
        Ok("Saved.".into())
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let admin = self.port.is_admin();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let tone = if admin { Tone::Text } else { Tone::Muted };
        y = ink.tap(c, 0.0, y, w, &format!("Reconnect tries: {}. When a live station drops, the radio first plays out the sound it already has, then connects the same station again this many times (0 to {}). It says \"Reconnecting 1 of 2\" while it does.", f.retries, f.max), tone, acts.reg(Act::Cycle), Some(f.retries > 0));
        let b = vec![("More".to_string(), acts.reg(Act::More), false), ("Fewer".to_string(), acts.reg(Act::Fewer), false)];
        y = ink.buttons(c, 0.0, y, w, &b);
        y = ink.tap(c, 0.0, y, w, "Go on to the next station. When the tries fail, switch to the next station of your list (it wraps at the end and stops after one full pass, saying so). Off: the radio stops and tells you.", tone, acts.reg(Act::Next), Some(f.auto_switch));
        y = ink.para(c, 0.0, y, w, "The first station always starts only when you press play. Every switch is written to the audit log.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let keys = if admin { "Keys: r next number of tries, + more, - fewer, a switch to the next station on or off." } else { "Only administrators change these." };
        ink.para(c, 0.0, y, w, keys, TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }
}

impl SettingsPanel for RadioPanel {
    fn id(&self) -> &'static str {
        "radio"
    }
    fn title(&self) -> String {
        "Radio".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "RadioPort"
    }
    fn summary(&self) -> Option<String> {
        let f = self.st.port.facts();
        Some(format!("Radio reconnects {} times", f.retries))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("radio_settings_status", "Say how many times the radio reconnects a live station and whether it goes on to the next station. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("radio_settings_set", "Change the reconnect tries (0 to 5) and going on to the next station (administrators).", r#"{"type":"object","properties":{"retries":{"type":"integer"},"auto_switch":{"type":"boolean"}}}"#, true),
        ]
    }

    /// F-SDK-2900: the panel's own tools run here, so the host can send a call to the page on show.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "radio_settings_status" => {
                let f = self.st.port.facts();
                Ok(format!("The radio reconnects a live station {} time(s) (0 to {}); going on to the next station is {}.", f.retries, f.max, if f.auto_switch { "on" } else { "off" }))
            }
            "radio_settings_set" => {
                let a = Args::parse(args_json)?;
                self.st.set_by_tool(a.uint("retries"), a.bool("auto_switch"))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Cycle),
            UiEvent::Key(UiKey::Char('+')) => self.st.act(Act::More),
            UiEvent::Key(UiKey::Char('-')) => self.st.act(Act::Fewer),
            UiEvent::Key(UiKey::Char('a')) => self.st.act(Act::Next),
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
    }
}
