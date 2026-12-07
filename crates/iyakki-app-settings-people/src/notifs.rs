//! Settings -> Notifications as a `SettingsPanel` (deep link `tab:notifications`): for each source that leaves notes in the inbox (new devices, finished jobs,
//! flows, reminders...), the person chooses how much of it they want: Show (counted in the bell by kind), Quiet (kept in the inbox only: no number, no dot, no
//! sound) or Off (not kept at all). The choice is per person (audited as `settings.notifications`). One more switch describes camera alerts (the picture of a
//! single motion event goes to the chat model; audited as `settings.cameras.vision`). A line says where the person can be reached now and a button opens the
//! Matrix account page. Tap a row to choose it. Keys: Up/Down choose, `s` Show, `q` Quiet, `o` Off, `e` or Enter the next level, `v` describe camera alerts,
//! `a` the Matrix account page.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Shell};
use crate::ports::{Level, NotifsPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "notifications notes inbox bell quiet show off sources new devices finished jobs flows reminders alarms camera alerts describe vision where to reach me";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Pick(usize),
    Set(Option<Level>),
    /// The drop-down of one source: open or close its options.
    Choose(usize),
    /// An option of the open drop-down: that level for that source.
    SetAt(usize, Level),
    Camera,
    Matrix,
}

pub struct NotifsPanel {
    shell: Shell<Act>,
    st: State,
}

struct State {
    port: Box<dyn NotifsPort>,
    status: Option<(bool, String)>,
    sel: usize,
    open: Option<Open>,
    /// The source whose drop-down is open.
    choosing: Option<usize>,
}

impl NotifsPanel {
    pub fn new(port: Box<dyn NotifsPort>) -> NotifsPanel {
        NotifsPanel { shell: Shell::default(), st: State { port, status: None, sel: 0, open: None, choosing: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn mv(&mut self, d: i32) {
        let n = self.port.rows().len();
        self.sel = (self.sel as i32 + d).clamp(0, n.saturating_sub(1) as i32) as usize;
    }

    fn act(&mut self, a: Act) {
        if !matches!(a, Act::Choose(_)) {
            self.choosing = None;
        }
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Choose(i) => {
                self.sel = i;
                self.choosing = if self.choosing == Some(i) { None } else { Some(i) };
            }
            Act::SetAt(i, level) => {
                self.sel = i;
                return self.act(Act::Set(Some(level)));
            }
            Act::Matrix => self.open = Some(Open::Tab("matrix".into())),
            Act::Camera => {
                let on = !self.port.camvision();
                match self.port.set_camvision(on) {
                    Ok(()) => {
                        self.port.audit("settings.cameras.vision", if on { "on" } else { "off" });
                        self.say(true, if on { "Camera alerts are now described: the picture of each single motion event goes to your chat model." } else { "Camera alerts are no longer described; no picture goes to a model." });
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Set(level) => {
                let rows = self.port.rows();
                let Some(r) = rows.get(self.sel.min(rows.len().saturating_sub(1))) else { return };
                let level = level.unwrap_or_else(|| r.level.next());
                match self.port.set_level(&r.source, level) {
                    Ok(()) => {
                        self.port.audit("settings.notifications", &format!("{} {}", r.source, level.name()));
                        self.say(true, format!("{}: {}.", r.label, level.label()));
                    }
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let rows = self.port.rows();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Show counts on the bell. Quiet keeps it in the inbox only, with no number or sound. Off does not keep it. Information, new devices and finished jobs never add to the bell's number.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let mut list = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let sub = format!("From {}", r.source);
            list.push(Row::pick(&r.label, &sub, r.level.label(), acts.reg(Act::Choose(i))));
            if self.choosing == Some(i) {
                for l in [Level::Show, Level::Quiet, Level::Off] {
                    list.push(Row::option(l.label(), l == r.level, acts.reg(Act::SetAt(i, l))));
                }
            }
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("What leaves a note", list));
        let others = vec![
            Row::switch("Describe camera alerts", "The picture of a single motion event goes to your chat model, which adds one sentence to the notice.", self.port.camvision(), acts.reg(Act::Camera)),
            Row::go("Matrix account", &self.port.reach_line(), acts.reg(Act::Matrix)),
        ];
        y + settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Where to reach me", others))
    }
}

impl SettingsPanel for NotifsPanel {
    fn id(&self) -> &'static str {
        "notifications"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["notifs"]
    }
    fn title(&self) -> String {
        "Notifications".into()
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
        "NotifsPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.st.port.rows();
        let quiet = rows.iter().filter(|r| r.level != Level::Show).count();
        Some(format!("{} notification sources, {quiet} quiet or off", rows.len()))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("notification_filters", "Say how much of each source's notes the person wants (show, quiet or off). Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("notification_filter_set", "Choose show, quiet or off for one source.", r#"{"type":"object","properties":{"source":{"type":"string"},"level":{"type":"string"}},"required":["source","level"]}"#, true),
        ]
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the sources with their level, and a level set by name (show, quiet or off) for one source (named by its key or its label), through the same
    /// port call and the same audit line as the buttons. The level it already has changes and audits nothing; the buttons' "next level" goes round, a tool
    /// names its value, so no step of a cycle is audited.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "notification_filters" => {
                let rows = self.st.port.rows();
                let mut out: Vec<String> = rows.iter().map(|r| format!("{}: {} ({})", r.label, r.level.label(), r.source)).collect();
                out.push(format!("Describe camera alerts: {}.", if self.st.port.camvision() { "on" } else { "off" }));
                Ok(out.join("\n"))
            }
            "notification_filter_set" => {
                let a = Args::parse(args_json)?;
                let (Some(source), Some(level)) = (a.str("source"), a.str("level")) else { return Err("Say the source and the level (show, quiet or off).".into()) };
                let level = match level.trim().to_ascii_lowercase().as_str() {
                    "show" => Level::Show,
                    "quiet" => Level::Quiet,
                    "off" => Level::Off,
                    _ => return Err("The level is show, quiet or off.".into()),
                };
                let rows = self.st.port.rows();
                let Some(r) = rows.iter().find(|r| r.source.eq_ignore_ascii_case(source.trim()) || r.label.eq_ignore_ascii_case(source.trim())) else {
                    return Err(format!("There is no source called {source}. The sources are {}.", rows.iter().map(|r| r.source.as_str()).collect::<Vec<_>>().join(", ")));
                };
                if r.level == level {
                    return Ok(format!("{} is already {}.", r.label, level.label()));
                }
                self.st.port.set_level(&r.source, level)?;
                self.st.port.audit("settings.notifications", &format!("{} {}", r.source, level.name()));
                Ok(format!("{}: {}.", r.label, level.label()))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up) => self.st.mv(-1),
            UiEvent::Key(UiKey::Down) => self.st.mv(1),
            UiEvent::Key(UiKey::Char('s')) => self.st.act(Act::Set(Some(Level::Show))),
            UiEvent::Key(UiKey::Char('q')) => self.st.act(Act::Set(Some(Level::Quiet))),
            UiEvent::Key(UiKey::Char('o')) => self.st.act(Act::Set(Some(Level::Off))),
            UiEvent::Key(UiKey::Char('e' | ' ')) | UiEvent::Key(UiKey::Enter) | UiEvent::Key(UiKey::Right) => self.st.act(Act::Set(None)),
            UiEvent::Key(UiKey::Char('v')) => self.st.act(Act::Camera),
            UiEvent::Key(UiKey::Char('a')) => self.st.act(Act::Matrix),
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
