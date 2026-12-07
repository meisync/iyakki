//! Settings -> Battery as a `SettingsPanel` (deep link `tab:battery`): how full the battery is, what it is doing, how worn it is, and three switches: the
//! percentage in the top bar, the low-battery warnings and the clean shutdown at the critical level. The two display switches are for everyone signed in;
//! the shutdown switch is for administrators. A computer without a battery says so (the old list left the page out). Keys: `p`, `w`, `s`.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Shell};
use crate::ports::BatteryPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "battery charge percent percentage warnings low critical shutdown health cycles laptop power top bar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Percent,
    Warnings,
    Shutdown,
}

pub struct BatteryPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn BatteryPort>,
    status: Option<(bool, String)>,
}

impl BatteryPanel {
    pub fn new(port: Box<dyn BatteryPort>) -> BatteryPanel {
        BatteryPanel { shell: Shell::default(), st: State { port, status: None } }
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
        let sw = self.port.switches();
        let (r, what) = match a {
            Act::Percent => {
                let hide = sw.show_percent;
                (self.port.set_hide_percent(hide), format!("hide_percent={hide}"))
            }
            Act::Warnings => {
                let off = sw.warnings;
                (self.port.set_no_warnings(off), format!("no_warnings={off}"))
            }
            Act::Shutdown => {
                if !self.port.is_admin() {
                    self.port.audit("settings.denied", "Battery");
                    return self.say(false, "Only administrators can change this.");
                }
                let off = sw.shutdown;
                (self.port.set_no_shutdown(off), format!("no_shutdown={off}"))
            }
        };
        match r {
            Ok(()) => {
                self.port.audit("settings.battery", &what);
                self.say(true, "Saved.");
            }
            Err(e) => self.say(false, e),
        }
    }

    /// F-SDK-2900: one switch of the tool `battery_settings_set`. `want_on` is how the switch should read (the tool speaks of the switch, the port of
    /// the opposite: "hide", "no warnings"). Nothing is written or audited when the switch already reads so. The shutdown switch is for
    /// administrators and the refusal is audited as the key does. The change itself is the key's `act`, so the two cannot drift apart.
    /// (To remove: delete this method and the `run_tool` arm.)
    fn set_switch(&mut self, a: Act, want_on: bool) -> Result<(), String> {
        let sw = self.port.switches();
        let now = match a {
            Act::Percent => sw.show_percent,
            Act::Warnings => sw.warnings,
            Act::Shutdown => sw.shutdown,
        };
        if a == Act::Shutdown && !self.port.is_admin() {
            self.port.audit("settings.denied", "Battery");
            return Err("Only administrators can change this.".into());
        }
        if now == want_on {
            return Ok(());
        }
        self.act(a);
        match &self.status {
            Some((false, e)) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let r = self.port.reading();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        if !r.shown {
            return ink.para(c, 0.0, y, w, "This computer has no battery. On a laptop this page shows the charge, the wear and the warning switches.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        if r.readable {
            y = ink.bar(c, 0.0, y, w, r.fill, &r.bar_words);
        }
        let sw = self.port.switches();
        let admin = self.port.is_admin();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut rows = vec![
            SRow::new("Show the percentage", "The number beside the battery icon in the top bar.", Control::Switch(sw.show_percent), acts.reg(Act::Percent)),
            SRow::new("Low battery warnings", "A message at 20% and 10%, and a \"Plug in now\" card at 5%.", Control::Switch(sw.warnings), acts.reg(Act::Warnings)),
            SRow::new("Shut down at the critical level", if admin { "At 3% on battery: a 30 second countdown, then a clean shutdown. Plugging in cancels it." } else { "Administrators change this. At 3% on battery: a 30 second countdown, then a clean shutdown." }, Control::Switch(sw.shutdown), acts.reg(Act::Shutdown)),
        ];
        for (label, value) in &r.rows {
            let row = SRow::new(label, value, Control::Value(String::new()), 0);
            rows.push(if r.readable { row } else { row.tone(STone::Warn) });
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Battery", rows));
        y
    }
}

impl SettingsPanel for BatteryPanel {
    fn id(&self) -> &'static str {
        "battery"
    }
    fn title(&self) -> String {
        "Battery".into()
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
        "BatteryPort"
    }
    fn summary(&self) -> Option<String> {
        let r = self.st.port.reading();
        r.shown.then(|| format!("Battery {}", r.bar_words))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("battery_settings_status", "Say the battery switches: the percentage in the top bar, the low warnings and the shutdown at the critical level. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("battery_settings_set", "Change a battery switch (the shutdown switch is for administrators).", r#"{"type":"object","properties":{"show_percent":{"type":"boolean"},"warnings":{"type":"boolean"},"shutdown":{"type":"boolean"}}}"#, true),
        ]
    }

    /// F-SDK-2900: the panel's own tools run here, so the host can send a call to the page on show.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "battery_settings_status" => {
                let r = self.st.port.reading();
                let sw = self.st.port.switches();
                let on = |b: bool| if b { "on" } else { "off" };
                let head = if r.shown { r.bar_words } else { "no battery".to_string() };
                Ok(format!("Battery: {head}. Percentage in the top bar {}, warnings {}, shutdown at the critical level {}.", on(sw.show_percent), on(sw.warnings), on(sw.shutdown)))
            }
            "battery_settings_set" => {
                let a = Args::parse(args_json)?;
                if !a.has("show_percent") && !a.has("warnings") && !a.has("shutdown") {
                    return Err("Say which switch: show_percent, warnings or shutdown.".into());
                }
                for (k, act) in [("show_percent", Act::Percent), ("warnings", Act::Warnings), ("shutdown", Act::Shutdown)] {
                    if let Some(on) = a.bool(k) {
                        self.st.set_switch(act, on)?;
                    }
                }
                Ok("Saved.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('p')) => self.st.act(Act::Percent),
            UiEvent::Key(UiKey::Char('w')) => self.st.act(Act::Warnings),
            UiEvent::Key(UiKey::Char('s')) => self.st.act(Act::Shutdown),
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
