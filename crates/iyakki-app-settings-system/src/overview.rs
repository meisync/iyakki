//! Settings -> Overview as a `SettingsPanel` (deep link `tab:overview`): the page Settings opens on. It lists what needs attention (no AI model chosen,
//! firewall open, clock wrong, Bluetooth firmware missing, an update that did not finish, data kept only in RAM), each with the button that opens the page
//! that fixes it, then the things people change most as one-tap buttons, and a button that opens a support bundle in DOCTOR. What needs attention is the
//! port's answer ([`OverviewPort::attention`]): the adapter reads it from the pages' own machine state, so this panel holds no other page's state and the
//! frozen panel contract needs no new method. A request to open a page is handed to the host with [`SettingsPanel::take_open`] (`Open::Tab`), the support
//! bundle with `Open::App("doctor", "share")`. Keys: Up and Down choose a line, Enter fixes it, `s` shares diagnostics.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self, CardSpec, Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Shell};
use crate::ports::OverviewPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "overview home start summary attention recommended problems fix status";

/// Things people look for most: (what they want to do, the page that does it).
pub const COMMON: [(&str, &str); 9] = [
    ("Join WiFi", "network"),
    ("Change my password", "account"),
    ("Bigger text", "display"),
    ("Choose the AI model", "models"),
    ("Sound and volume", "sound"),
    ("Time zone and clock", "time"),
    ("Firewall", "firewall"),
    ("Name of this computer", "computer"),
    ("Where my data is kept", "storage"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Fix the line of the list at this index.
    Fix(usize),
    Common(usize),
    Share,
}

pub struct OverviewPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn OverviewPort>,
    sel: usize,
    open: Option<Open>,
}

impl OverviewPanel {
    pub fn new(port: Box<dyn OverviewPort>) -> OverviewPanel {
        OverviewPanel { shell: Shell::default(), st: State { port, sel: 0, open: None } }
    }
}

impl State {
    fn act(&mut self, a: Act) {
        match a {
            Act::Fix(i) => {
                if let Some(at) = self.port.attention().get(i) {
                    self.open = Some(Open::Tab(at.page.clone()));
                }
            }
            Act::Common(i) => {
                if let Some((_, page)) = COMMON.get(i) {
                    self.open = Some(Open::Tab((*page).to_string()));
                }
            }
            Act::Share => {
                if self.port.allows_doctor() {
                    self.port.audit("settings.overview.diagnostics", "");
                    self.open = Some(Open::App("doctor".into(), "share".into()));
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let list = self.port.attention();
        self.sel = self.sel.min(list.len().saturating_sub(1));
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = 0.0;
        if list.is_empty() {
            y = ink.para(c, 0.0, y, w, "Everything looks fine.", TypeRole::Heading, Tone::Good, TextStyle::Bold);
            y = ink.para(c, 0.0, y, w, "Nothing needs your attention. Use the list, or the search box, to find a setting.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        } else {
            y = ink.para(c, 0.0, y, w, &format!("Needs attention ({})", list.len()), TypeRole::Heading, Tone::Warn, TextStyle::Bold);
            for (i, at) in list.iter().enumerate() {
                let fix = acts.reg(Act::Fix(i));
                let spec = CardSpec {
                    name: at.title.clone(),
                    badges: Vec::new(),
                    state: at.why.clone(),
                    tone: STone::Warn,
                    switch: None,
                    body: 0,
                    buttons: vec![("Fix it".to_string(), fix, true)],
                    menu: 0,
                    menu_items: Vec::new(),
                    menu_open: false,
                    expanded: false,
                    focused: i == self.sel,
                    details: Vec::new(),
                    progress: None,
                };
                y = cards::draw(sink, c, 0.0, y, w, &spec);
            }
        }
        let mut rows: Vec<SRow> = COMMON.iter().enumerate().map(|(i, (label, _))| SRow::new(label, "", Control::Chevron, acts.reg(Act::Common(i)))).collect();
        if self.port.allows_doctor() {
            rows.push(SRow::new("Share diagnostics", "Opens the check-up app.", Control::Chevron, acts.reg(Act::Share)));
        }
        rows::draw(sink, c, 0.0, y, w, &Group::new("Common things", rows))
    }
}

impl SettingsPanel for OverviewPanel {
    fn id(&self) -> &'static str {
        "overview"
    }
    fn title(&self) -> String {
        "Overview".into()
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
        "OverviewPort"
    }
    fn summary(&self) -> Option<String> {
        let list = self.st.port.attention();
        Some(if list.is_empty() { "Everything looks fine.".to_string() } else { format!("{} need attention: {}", list.len(), list.iter().map(|a| a.title.as_str()).collect::<Vec<_>>().join("; ")) })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: what needs attention, from the same port the page draws; each line names the page that fixes it. Reading: nothing is audited.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "settings_attention_status" => {
                let list = self.st.port.attention();
                if list.is_empty() {
                    return Ok("Nothing needs attention: everything looks fine.".into());
                }
                let lines: Vec<String> = list.iter().map(|a| format!("{} ({}; page {})", a.title, a.why, a.page)).collect();
                Ok(format!("{} thing{} need{} attention: {}", list.len(), if list.len() == 1 { "" } else { "s" }, if list.len() == 1 { "s" } else { "" }, lines.join("; ")))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("settings_attention_status", "Say what needs attention in Settings now (the firewall, no AI model, the clock, an update that did not finish, data kept only in memory) and which page fixes each. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.port.attention().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Enter) => {
                let i = self.st.sel;
                self.st.act(Act::Fix(i));
            }
            UiEvent::Key(UiKey::Char('s')) => self.st.act(Act::Share),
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
