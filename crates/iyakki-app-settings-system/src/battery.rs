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

use crate::draw::{Ink, Tone};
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
        y = ink.tap(c, 0.0, y, w, "Show the percentage in the top bar. The battery icon is always shown; this adds the number beside it.", Tone::Text, acts.reg(Act::Percent), Some(sw.show_percent));
        y = ink.tap(c, 0.0, y, w, "Low battery warnings. A message at 20% and 10%, and a \"Plug in now\" card at 5%.", Tone::Text, acts.reg(Act::Warnings), Some(sw.warnings));
        let t = if admin { "Shut down at the critical level. At 3% on battery the computer counts down 30 seconds and shuts down cleanly. Plugging in cancels it." } else { "Shut down at the critical level (administrators change this). At 3% on battery the computer counts down 30 seconds and shuts down cleanly." };
        y = ink.tap(c, 0.0, y, w, t, if admin { Tone::Text } else { Tone::Muted }, acts.reg(Act::Shutdown), Some(sw.shutdown));
        for (label, value) in &r.rows {
            y = ink.kv(c, 0.0, y, w, label, value, if r.readable { Tone::Text } else { Tone::Warn });
        }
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
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("battery_settings_status", "Say the battery switches: the percentage in the top bar, the low warnings and the shutdown at the critical level. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("battery_settings_set", "Change a battery switch (the shutdown switch is for administrators).", r#"{"type":"object","properties":{"show_percent":{"type":"boolean"},"warnings":{"type":"boolean"},"shutdown":{"type":"boolean"}}}"#, true),
        ]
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
