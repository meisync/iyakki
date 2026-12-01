//! "Announce this device on the local network" as a `SettingsPanel` (deep link `tab:announce`; the switch of the old Network page, key `n`): the device answers to a
//! random name (`iyakki-<id>.local`) so a developer computer finds it again after its address changed. On by default, off by default in cloud mode; the firewall
//! rule "device name (mDNS)" exists only while it is on. Administrators only; every change is audited as `settings.announce_name`.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Shell};
use crate::ports::AnnouncePort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "announce device name mdns local network bonjour avahi hostname .local discover find pair developer";

/// What the switch reveals, said before and after the person changes it.
pub const REVEALS: &str = "It tells other computers on this network a random name (not yours), that this is an IYAKKI device, and that developer mode or the web service is on. It never tells who you are.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Toggle,
}

pub struct AnnouncePanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn AnnouncePort>,
    status: Option<(bool, String)>,
}

impl AnnouncePanel {
    pub fn new(port: Box<dyn AnnouncePort>) -> AnnouncePanel {
        AnnouncePanel { shell: Shell::default(), st: State { port, status: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn toggle(&mut self) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Announce");
            return self.say(false, "Only administrators can change this.");
        }
        let next = !self.port.on();
        match self.port.set(next) {
            Ok(()) => {
                self.port.audit("settings.announce_name", if next { "on" } else { "off" });
                let name = self.port.name();
                self.say(true, if next { format!("This device is announced as {name} on the local network. {REVEALS}") } else { format!("This device is no longer announced ({name} stops answering). Paired computers need its address.") });
            }
            Err(e) => self.say(false, e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let on = self.port.on();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let line = if on { format!("Device name announcing is ON ({}).", self.port.name()) } else { "Device name announcing is OFF.".to_string() };
        y = ink.tap(c, 0.0, y, w, &format!("Announce this device on the local network. {line}"), if self.port.is_admin() { Tone::Text } else { Tone::Muted }, acts.reg(Act::Toggle), Some(on));
        ink.para(c, 0.0, y, w, REVEALS, TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }
}

impl SettingsPanel for AnnouncePanel {
    fn id(&self) -> &'static str {
        "announce"
    }
    fn title(&self) -> String {
        "Announce this device".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "AnnouncePort"
    }
    fn summary(&self) -> Option<String> {
        Some(format!("Device name announcing is {}", if self.st.port.on() { "on" } else { "off" }))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('n')) => self.st.toggle(),
            other => {
                if self.shell.event(other).is_some() {
                    self.st.toggle();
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
