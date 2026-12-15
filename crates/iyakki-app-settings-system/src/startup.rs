//! Settings -> Startup as a `SettingsPanel` (deep link `tab:startup`): every service of the machine with where its start stands: the name, the word (ready,
//! starting, pending, failed, stopped, off) and the step it is on or the reason it failed. Tap a row to choose it; "Retry" starts a failed service again (audited
//! as `startup.retry`) and "Open its page" goes to the service's own page. Administrators only. Keys: Up/Down choose, `e` retry, `o` open, `r` look again.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self, CardSpec, Ink as SInk, Tone as STone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{Acts, Shell};
use crate::ports::{StartState, StartupPort, StartupRow};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "startup start boot services starting ready failed retry pending stopped what is still starting slow";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Pick(usize),
    /// A button of the card at this index: it acts on THAT service.
    Card(usize, StartSub),
    Retry,
    Open,
    Again,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartSub {
    Retry,
    Open,
}

pub struct StartupPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn StartupPort>,
    status: Option<(bool, String)>,
    sel: usize,
    open: Option<Open>,
}

impl StartupPanel {
    pub fn new(port: Box<dyn StartupPort>) -> StartupPanel {
        StartupPanel { shell: Shell::default(), st: State { port, status: None, sel: 0, open: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn selected(&self) -> usize {
        self.st.sel
    }
}

fn word(s: StartState) -> (&'static str, Tone) {
    match s {
        StartState::Ready => ("ready", Tone::Good),
        StartState::Starting => ("starting", Tone::Warn),
        StartState::Pending => ("pending", Tone::Warn),
        StartState::Failed => ("failed", Tone::Bad),
        StartState::Stopped => ("stopped", Tone::Muted),
        StartState::Disabled => ("off", Tone::Muted),
    }
}

/// The second line of a row.
fn detail(r: &StartupRow, admin: bool) -> String {
    match r.state {
        StartState::Failed if !admin => "did not start".into(),
        StartState::Failed => r.detail.clone(),
        StartState::Ready => String::new(),
        StartState::Stopped => "stopped (by choice or because nothing needs it)".into(),
        StartState::Disabled => "not on this machine".into(),
        _ => r.detail.clone(),
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn act(&mut self, a: Act) {
        let rows = self.port.rows();
        let a = match a {
            Act::Card(i, sub) => {
                self.sel = i.min(rows.len().saturating_sub(1));
                match sub {
                    StartSub::Retry => Act::Retry,
                    StartSub::Open => Act::Open,
                }
            }
            other => other,
        };
        match a {
            Act::Card(..) => {}
            Act::Pick(i) => self.sel = i.min(rows.len().saturating_sub(1)),
            Act::Again => {
                self.port.poll();
                self.say(true, "Looked again.");
            }
            Act::Retry | Act::Open => {
                let Some(row) = rows.get(self.sel.min(rows.len().saturating_sub(1))) else { return };
                if !self.port.is_admin() {
                    return self.say(false, "Only an administrator can do that.");
                }
                if a == Act::Retry {
                    if !row.can_retry || row.state != StartState::Failed {
                        return self.say(false, format!("{} is not waiting for a retry.", row.name));
                    }
                    self.port.audit("startup.retry", &row.id);
                    self.port.retry(&row.id);
                    self.say(true, format!("Starting {} again.", row.name));
                } else {
                    match row.goes.as_deref().and_then(Open::parse) {
                        Some(o) => self.open = Some(o),
                        None => self.say(false, format!("{} has no page of its own.", row.name)),
                    }
                }
            }
        }
    }

    fn mv(&mut self, d: i32) {
        let n = self.port.rows().len();
        self.sel = (self.sel as i32 + d).clamp(0, n.saturating_sub(1) as i32) as usize;
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let rows = self.port.rows();
        let admin = self.port.is_admin();
        let s = self.port.summary();
        let sink = SInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let head = if s.not_ready == 0 { format!("All services are ready ({} running).", s.ready) } else { format!("{} of {} services are not ready yet.", s.not_ready, s.tracked) };
        y = ink.para(c, 0.0, y, w, &head, TypeRole::Body, if s.not_ready == 0 { Tone::Good } else { Tone::Warn }, TextStyle::Bold);
        let again = acts.reg(Act::Again);
        y = ink.buttons(c, 0.0, y, w, &[("Look again".to_string(), again, false)]);
        let sel = self.sel.min(rows.len().saturating_sub(1));
        for (i, r) in rows.iter().enumerate() {
            let (wd, tone) = word(r.state);
            let d = detail(r, admin);
            let age = if r.state == StartState::Starting { format!(" \u{b7} {} s", r.age) } else { String::new() };
            let sign = match r.state {
                StartState::Ready => "\u{25cf}",
                StartState::Failed => "!",
                StartState::Starting | StartState::Pending => "\u{25d0}",
                _ => "\u{25cb}",
            };
            let state = if d.is_empty() { format!("{sign} {wd}{age}") } else { format!("{sign} {wd}{age}. {d}") };
            let body = acts.reg(Act::Pick(i));
            let mut buttons = Vec::new();
            if admin && r.can_retry && r.state == StartState::Failed {
                buttons.push(("Retry".to_string(), acts.reg(Act::Card(i, StartSub::Retry)), true));
            }
            if admin && r.goes.is_some() {
                buttons.push(("Open its page".to_string(), acts.reg(Act::Card(i, StartSub::Open)), false));
            }
            let spec = CardSpec {
                name: r.name.clone(),
                badges: vec![(wd.to_string(), match r.state { StartState::Ready => BadgeTone::Ok, StartState::Failed => BadgeTone::Err, StartState::Starting | StartState::Pending => BadgeTone::Warn, _ => BadgeTone::Neutral })],
                state,
                tone: match tone { Tone::Good => STone::Good, Tone::Warn => STone::Warn, Tone::Bad => STone::Bad, Tone::Muted => STone::Muted, Tone::Text => STone::Text, Tone::Info => STone::Muted },
                switch: None,
                body,
                buttons,
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: false,
                focused: i == sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(sink, c, 0.0, y, w, &spec);
        }
        y
    }
}

impl SettingsPanel for StartupPanel {
    fn id(&self) -> &'static str {
        "startup"
    }
    fn title(&self) -> String {
        "Startup".into()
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
        "StartupPort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.st.port.summary();
        Some(if s.not_ready == 0 { format!("All services are ready ({} running)", s.ready) } else { format!("{} services are not ready yet", s.not_ready) })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("startup_status", "List every service with where its start stands (ready, starting, failed...). Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }

    /// F-SDK-2900: this page runs its one tool (read only). To remove: delete this method and `run_tool`; the host then does not offer it.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "startup_status" => {
                // administrators only, as the page itself (the reason a service failed is not for everyone)
                if !self.st.port.is_admin() {
                    return Err("Only administrators see why a service did not start.".into());
                }
                let rows: Vec<String> = self
                    .st
                    .port
                    .rows()
                    .iter()
                    .map(|r| {
                        let w = word(r.state).0;
                        if r.detail.is_empty() { format!("{}: {w}", r.name) } else { format!("{}: {w}, {}", r.name, r.detail) }
                    })
                    .collect();
                let s = self.st.port.summary();
                Ok(format!("{} of {} services are not ready yet. Services: {}.", s.not_ready, s.tracked, rows.join("; ")))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up) => self.st.mv(-1),
            UiEvent::Key(UiKey::Down) => self.st.mv(1),
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Again),
            UiEvent::Key(UiKey::Char('e')) => self.st.act(Act::Retry),
            UiEvent::Key(UiKey::Char('o')) => self.st.act(Act::Open),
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
