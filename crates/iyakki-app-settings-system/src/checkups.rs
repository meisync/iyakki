//! Settings -> Check-ups (deep link `tab:checkups`, F-SDK-7504): one page with the last DOCTOR run of every computer this install has seen (passed, could not
//! run with the reason, or failed with what) and the last widget evidence run. Read only; "Read again" asks the port again. Everyone may read it.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Shell};
use crate::ports::{CheckState, CheckupsPort, Run};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "check-ups checkups doctor last run evidence widgets pass fail could not run per computer";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Again,
}

pub struct CheckupsPanel {
    shell: Shell<Act>,
    port: Box<dyn CheckupsPort>,
}

impl CheckupsPanel {
    pub fn new(port: Box<dyn CheckupsPort>) -> CheckupsPanel {
        CheckupsPanel { shell: Shell::default(), port }
    }
}

/// The result in words and the colour it is drawn in.
fn words(s: &CheckState) -> (String, Tone) {
    match s {
        CheckState::Pass => ("Passed".into(), Tone::Good),
        CheckState::CouldNotRun(why) => (format!("Could not run: {why}"), Tone::Warn),
        CheckState::Fail(what) => (format!("Failed: {what}"), Tone::Bad),
    }
}

fn line(r: &Run) -> String {
    format!("{} · {}", if r.this { format!("{} (this computer)", r.computer) } else { r.computer.clone() }, r.when)
}

impl SettingsPanel for CheckupsPanel {
    fn id(&self) -> &'static str {
        "checkups"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["doctorruns"]
    }
    fn title(&self) -> String {
        "Check-ups".into()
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
        "CheckupsPort"
    }
    fn summary(&self) -> Option<String> {
        let runs = self.port.doctor_runs();
        if runs.is_empty() {
            return Some("The check-up has not run yet".into());
        }
        let bad = runs.iter().filter(|r| r.state != CheckState::Pass).count();
        Some(if bad == 0 { format!("Check-up passed on {} computer{}", runs.len(), if runs.len() == 1 { "" } else { "s" }) } else { format!("Check-up: {bad} of {} computers need a look", runs.len()) })
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the one tool reads the port the page draws from; it changes nothing and is not audited (reading).
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "checkups_status" => {
                let (runs, evidence) = (self.port.doctor_runs(), self.port.widget_evidence());
                let mut out = Vec::new();
                if runs.is_empty() {
                    out.push("The check-up has not run on any computer of this install yet.".to_string());
                }
                for r in &runs {
                    out.push(format!("{}: {}", line(r), words(&r.state).0));
                }
                match evidence {
                    None => out.push("The widget check has not been run yet.".into()),
                    Some(e) => out.push(format!("Widget check {}: {} widget{} checked. {}", e.when, e.checked, if e.checked == 1 { "" } else { "s" }, words(&e.state).0)),
                }
                Ok(out.join("\n"))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("checkups_status", "Say the last DOCTOR run of each computer (passed, could not run and why, or failed) and the last widget evidence run. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            other => {
                // every action only re-reads, and `view` reads the port each time it draws
                let _ = self.shell.event(other);
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (runs, evidence) = (self.port.doctor_runs(), self.port.widget_evidence());
        self.shell.draw(canvas, cx, &mut |c, ink: Ink, w, acts: &mut Acts<Act>| {
            let mut y = ink.para(c, 0.0, 0.0, w, "Last check-up", TypeRole::Heading, Tone::Text, TextStyle::Bold);
            if runs.is_empty() {
                y = ink.para(c, 0.0, y, w, "The check-up has not run on any computer of this install yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            }
            for r in &runs {
                y = ink.para(c, 0.0, y, w, &line(r), TypeRole::Body, Tone::Text, TextStyle::Bold);
                let (t, tone) = words(&r.state);
                y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, tone, TextStyle::Regular);
            }
            y = ink.para(c, 0.0, y, w, "Last widget check", TypeRole::Heading, Tone::Text, TextStyle::Bold);
            match &evidence {
                None => y = ink.para(c, 0.0, y, w, "The widget check has not been run yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular),
                Some(e) => {
                    y = ink.para(c, 0.0, y, w, &format!("{} · {} widget{} checked", e.when, e.checked, if e.checked == 1 { "" } else { "s" }), TypeRole::Body, Tone::Text, TextStyle::Regular);
                    let (t, tone) = words(&e.state);
                    y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, tone, TextStyle::Regular);
                }
            }
            ink.buttons(c, 0.0, y, w, &[("Read again".to_string(), acts.reg(Act::Again), false)])
        });
    }
}
