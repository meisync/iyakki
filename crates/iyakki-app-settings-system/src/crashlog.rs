//! Settings -> Last session log as a `SettingsPanel` (deep link `tab:sessionlog`, alias `crashlog`): the kernel log IYAKKI keeps on the data volume across
//! crashes. Read-only except "I have seen it", which clears the "ended unexpectedly" note, and "Copy to my home" (administrators), which writes the shown log
//! as a new private file in the person's home. The page shows the last 200 lines of the log of the session that ended unexpectedly (or of the previous or
//! the current boot); the page scrolls. Administrators only. Keys: `y` seen, `p` other boot, `r` read again, `c` copy.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Shell};
use crate::ports::{CrashPort, CrashView};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "crash crashed froze freeze hang hung log kernel panic oops unexpected shutdown power cut blank screen last session dmesg";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Seen,
    Other,
    Again,
    Copy,
}

pub struct CrashPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn CrashPort>,
    status: Option<(bool, String)>,
    which: u8,
    view: Option<CrashView>,
}

impl CrashPanel {
    pub fn new(port: Box<dyn CrashPort>) -> CrashPanel {
        CrashPanel { shell: Shell::default(), st: State { port, status: None, which: 0, view: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn view(&mut self) -> CrashView {
        if self.view.is_none() {
            self.view = Some(self.port.view(self.which));
        }
        self.view.clone().unwrap_or_default()
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Other => {
                self.which = (self.which + 1) % 3;
                self.view = None;
            }
            Act::Again => self.view = None,
            Act::Seen => {
                if self.view().note.is_some() {
                    self.port.mark_seen();
                    self.port.audit("system.unclean-shutdown.seen", "the note about the session that ended unexpectedly was cleared");
                    self.view = None;
                    self.say(true, "Cleared. The log file is kept; delete it from the data folder (log) when you no longer need it.");
                } else {
                    self.say(true, "There is no note to clear.");
                }
            }
            Act::Copy => {
                if !self.port.is_admin() {
                    return self.say(true, "Only an administrator can copy the log.");
                }
                let name = self.view().name;
                if name.is_empty() {
                    return self.say(true, "There is no kept log to copy for this choice.");
                }
                match self.port.copy_to_home(self.which) {
                    Ok(file) => {
                        self.port.audit("system.unclean-shutdown.copy", &format!("the kept kernel log {name} was copied to a file in the home folder"));
                        self.say(true, format!("Copied to {file} (private to you)."));
                    }
                    Err(e) => self.say(true, format!("Could not copy the log: {e}")),
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let v = self.view();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let what = match self.which {
            0 => "the session that ended unexpectedly",
            1 => "the boot before this one",
            _ => "this boot",
        };
        match &v.note {
            Some(n) => {
                y = ink.para(c, 0.0, y, w, &format!("The session that started {} ended unexpectedly.", n.started), TypeRole::Body, Tone::Warn, TextStyle::Bold);
                y = ink.para(c, 0.0, y, w, &format!("Up for about {} s. Last kernel line: {}", n.uptime_s, if n.last_line.is_empty() { "(none kept)" } else { &n.last_line }), TypeRole::Small, Tone::Muted, TextStyle::Mono);
            }
            None => y = ink.para(c, 0.0, y, w, "No session ended unexpectedly since you last cleared the note.", TypeRole::Body, Tone::Muted, TextStyle::Regular),
        }
        let rows = vec![
            SRow::new("I have seen it", "Clears the note about the unexpected end.", Control::Chevron, acts.reg(Act::Seen)),
            SRow::new("Other boot", "Show the one before.", Control::Chevron, acts.reg(Act::Other)),
            SRow::new("Read again", "", Control::Chevron, acts.reg(Act::Again)),
            SRow::new("Copy to my home", "A file you can send.", Control::Chevron, acts.reg(Act::Copy)),
        ];
        y = rows::draw(SInk { th: ink.th, m: ink.m }, c, 0.0, y, w, &Group::new("Session log", rows));
        let head = if v.name.is_empty() {
            format!("Showing {what}: no kernel log is kept for it.")
        } else if v.lines.is_empty() {
            // F-SDK-7498: a log that is kept but gave no lines was not read, which is not "last 0 lines"
            format!("Showing {what}: {} is kept, but no lines could be read from it now. Read again to try once more.", v.name)
        } else { format!("Showing {what}: last {} lines of {}", v.lines.len(), v.name) };
        y = ink.para(c, 0.0, y, w, &head, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        for l in &v.lines {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Caption, Tone::Text, TextStyle::Mono);
        }
        y
    }
}

impl SettingsPanel for CrashPanel {
    fn id(&self) -> &'static str {
        "sessionlog"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["crashlog"]
    }
    fn title(&self) -> String {
        "Last session log".into()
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
        "CrashPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.view(0).note.map(|n| format!("The last session ended unexpectedly ({})", n.started.split(' ').next().unwrap_or("")))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("last_session_status", "Say whether the last session ended unexpectedly, when, and the last kernel line. Changes nothing; the log text is never given to the model.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("last_session_log_copy", "Copy the kept kernel log into a new private file in the person's home (administrators).", r#"{"type":"object","properties":{}}"#, true),
        ]
    }
    /// F-SDK-2900: the panel's own tools run here, so the host can send a call to the page on show. The log text is never in an answer; the copy is the
    /// page's own `Act::Copy` (same rights, same audit line), so the two cannot drift apart.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "last_session_status" => match self.st.port.view(0).note {
                Some(n) => Ok(format!("The session that started {} ended unexpectedly after {} s. Last kernel line: {}", n.started, n.uptime_s, n.last_line)),
                None => Ok("No session ended unexpectedly since the note was last cleared.".into()),
            },
            "last_session_log_copy" => {
                if !self.st.port.is_admin() {
                    return Err("Only an administrator can copy the log.".into());
                }
                self.st.which = 0;
                self.st.view = None;
                self.st.act(Act::Copy);
                match self.st.status.clone() {
                    Some((_, t)) if t.starts_with("Copied") => Ok(t),
                    Some((_, t)) => Err(t),
                    None => Err("Nothing was copied.".into()),
                }
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('y')) => self.st.act(Act::Seen),
            UiEvent::Key(UiKey::Char('p')) => self.st.act(Act::Other),
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Again),
            UiEvent::Key(UiKey::Char('c')) => self.st.act(Act::Copy),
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
