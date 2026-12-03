//! Settings -> Cloud mode as a `SettingsPanel` (deep link `tab:cloud`): whether this machine hides what needs a local screen, speakers or camera. Automatic (the
//! default), On or Off, kept in the machine's settings (administrators; audited as `settings.cloud`). The page says what the shell decided, why, what is hidden,
//! and, with the AI hardware line, the administrator's "Show all AI tools" switch (audited as `settings.show_all_ai`). The mode is read when someone signs in; the
//! sound and camera services follow it at the next start. Keys: `c` (or Enter) the next setting, `a` show all AI tools.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Shell};
use crate::ports::CloudPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "cloud mode server headless remote desktop hide hardware screen sound camera bluetooth keyboard display virtual machine vm no screen auto on off boot parameter iyakki.mode ai tools hardware show all";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Mode,
    AllAi,
}

pub struct CloudPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn CloudPort>,
    status: Option<(bool, String)>,
}

impl CloudPanel {
    pub fn new(port: Box<dyn CloudPort>) -> CloudPanel {
        CloudPanel { shell: Shell::default(), st: State { port, status: None } }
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
            self.port.audit("settings.denied", "Cloud mode");
            return self.say(false, "Only administrators can change this.");
        }
        match a {
            Act::AllAi => {
                let next = !self.port.facts().show_all_ai;
                match self.port.set_show_all_ai(next) {
                    Ok(()) => {
                        self.port.audit("settings.show_all_ai", if next { "on" } else { "off" });
                        self.say(true, format!("Show all AI tools: {}. {}", if next { "on" } else { "off" }, if next { "Tools this machine's hardware does not suit are listed as not recommended." } else { "Tools this machine's hardware does not suit are hidden again." }));
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Mode => {
                if let Some(why) = self.port.facts().window_why {
                    return self.say(true, format!("{why} The setting does not apply here."));
                }
                match self.port.next_setting() {
                    Ok(label) => {
                        self.port.audit("settings.cloud", &label);
                        self.say(true, format!("Cloud mode: {label}. The menus follow it when someone signs in; the sound and camera services at the next start."));
                    }
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let join = |v: &[String]| if v.is_empty() { "nothing".to_string() } else { v.join(", ") };
        let setting = if f.window_why.is_some() { "Fixed: off in the window".to_string() } else { f.setting.clone() };
        let rows = [
            ("Setting", setting),
            ("Mode now", if f.on { "Cloud mode is on".into() } else { "Desktop (cloud mode is off)".to_string() }),
            ("Why", f.why.clone()),
            ("Hidden apps", join(&f.hidden_apps)),
            ("Hidden Settings pages", join(&f.hidden_pages)),
            ("Hidden Devices rows", join(&f.hidden_rows)),
            ("Fn and media keys", if f.fn_keys_off { "off".into() } else { "on".to_string() }),
            ("This machine (AI)", f.ai_summary.clone()),
            ("Show all AI tools", format!("{}. AI tools this hardware does not suit are hidden unless this is on.", if f.show_all_ai { "On" } else { "Off" })),
            ("Boot parameter", "iyakki.mode=cloud or iyakki.mode=desktop beats the setting".to_string()),
        ];
        for (l, v) in rows {
            y = ink.kv(c, 0.0, y, w, l, &v, Tone::Text);
        }
        let b = vec![(format!("Change the mode (now {})", f.setting), acts.reg(Act::Mode), true), (format!("Show all AI tools: {}", if f.show_all_ai { "on" } else { "off" }), acts.reg(Act::AllAi), false)];
        ink.buttons(c, 0.0, y, w, &b)
    }
}

impl SettingsPanel for CloudPanel {
    fn id(&self) -> &'static str {
        "cloud"
    }
    fn title(&self) -> String {
        "Cloud mode".into()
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
        "CloudPort"
    }
    fn summary(&self) -> Option<String> {
        let f = self.st.port.facts();
        Some(format!("Cloud mode: {}", if f.on { "on" } else { "off" }))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("cloud_mode_status", "Say whether cloud mode is on, why, and what it hides. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("cloud_mode_set", "Set cloud mode to automatic, on or off (administrators).", r#"{"type":"object","properties":{"mode":{"type":"string"}},"required":["mode"]}"#, true),
        ]
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading, as the rows show it. The setting only goes round on the page (Automatic, On, Off), one audited step a press, so a tool that
    /// named a value would audit every step of the round: `cloud_mode_set` is left to the core's own tool of the same name, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "cloud_mode_status" => {
                let f = self.st.port.facts();
                let join = |v: &[String]| if v.is_empty() { "nothing".to_string() } else { v.join(", ") };
                Ok(format!(
                    "Setting: {}. {}. Why: {}\nHidden apps: {}. Hidden Settings pages: {}. Hidden Devices rows: {}. Fn and media keys: {}.\nThis machine (AI): {}. Show all AI tools: {}.",
                    if f.window_why.is_some() { "Fixed: off in the window" } else { &f.setting },
                    if f.on { "Cloud mode is on" } else { "Desktop (cloud mode is off)" },
                    f.why,
                    join(&f.hidden_apps),
                    join(&f.hidden_pages),
                    join(&f.hidden_rows),
                    if f.fn_keys_off { "off" } else { "on" },
                    f.ai_summary,
                    if f.show_all_ai { "on" } else { "off" }
                ))
            }
            "cloud_mode_set" => Err("The setting only goes round on this page (Automatic, On, Off), one audited step at a time; the core's own tool of the same name sets the value you name.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('c' | ' ')) | UiEvent::Key(UiKey::Enter) => self.st.act(Act::Mode),
            UiEvent::Key(UiKey::Char('a')) => self.st.act(Act::AllAi),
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
