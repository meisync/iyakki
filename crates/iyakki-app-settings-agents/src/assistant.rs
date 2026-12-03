//! Settings -> Assistant as a `SettingsPanel` (deep link `tab:assistant`, aliases `history`, `forget`, `stall`): what the assistant remembers of the work in a
//! workspace (the history switch, Forget per workspace and per chat, each asked first), the assistant preset a bundle brought (a card, then the choice), how long a
//! model may think or stay silent before a call is given up (all models, or one provider; an administrator changes it) and the Waiting settings (when the
//! assistant says it will report back). The history and the choice of a preset are the person's own; the limits are the machine's.
//!
//! Keys: Up and Down choose; Enter or `o` opens a workspace, switches or uses; `h` the history switch; `f` forget; `t` `T` think more or less; `q` `Q` silence more
//! or less; `0` the default; `+` and `-` step a Waiting number. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got};
use crate::ports::AssistantPort;
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "assistant history memory remember forget workspace chat stall limit think thinking silent silence timeout seconds provider";

/// The steps a limit moves through, in seconds (0 = the default).
pub const STEPS: [u32; 8] = [0, 30, 60, 120, 180, 300, 600, 900];

pub fn step_up(v: u32) -> u32 {
    STEPS.iter().copied().find(|s| *s > v).unwrap_or(STEPS[STEPS.len() - 1])
}

pub fn step_down(v: u32) -> u32 {
    STEPS.iter().rev().copied().find(|s| *s < v).unwrap_or(0)
}

pub fn secs_words(v: u32) -> String {
    match v {
        0 => "default".into(),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Switch,
    /// F-SDK-8200: offer the open apps' tools to the assistant.
    Offer,
    Workspace(String, usize, usize),
    Chat(String, String, usize),
    Preset(Option<String>),
    Limits(Option<String>),
    Waiting(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Toggle,
    /// F-SDK-8200: switch the offer of the open apps' tools (turning it off needs no question, turning it on is the usual state).
    Offer,
    Open,
    Forget,
    ForgetYes,
    Preset,
    PresetYes,
    Think(bool),
    Silence(bool),
    Default,
    Wait(i32),
    /// F-SDK-7498: read the Waiting settings again after the core did not answer.
    Retry,
}

/// The heading of the Waiting settings.
const WAITING_TITLE: &str = "Waiting: when the assistant says it will report back";
/// F-SDK-7498: what the page says when the core did not serve the Waiting settings (never "there are none").
pub const WAITING_NOT_SERVED: &str = "Cannot read the Waiting settings from the core. This does not mean there are none: press Retry.";

pub struct AssistantPanel {
    port: Box<dyn AssistantPort>,
    fr: Frame<Act, ()>,
    rows: Vec<Row>,
    open: Option<String>,
    /// The row a question is about.
    target: Option<Row>,
}

impl AssistantPanel {
    pub fn new(port: Box<dyn AssistantPort>) -> AssistantPanel {
        let mut p = AssistantPanel { port, fr: Frame::new(), rows: Vec::new(), open: None, target: None };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    fn refresh(&mut self) {
        let mut rows = vec![Row::Switch];
        for w in self.port.workspaces() {
            let name = w.name.clone();
            rows.push(Row::Workspace(w.name, w.entries, w.chats));
            if self.open.as_deref() == Some(name.as_str()) {
                for (chat, n) in self.port.chats(&name) {
                    rows.push(Row::Chat(name.clone(), chat, n));
                }
            }
        }
        let presets = self.port.presets();
        if !presets.is_empty() {
            rows.push(Row::Preset(None));
            rows.extend(presets.into_iter().map(|p| Row::Preset(Some(p.name))));
        }
        rows.push(Row::Limits(None));
        rows.extend(self.port.providers().into_iter().map(|p| Row::Limits(Some(p))));
        rows.extend(self.port.waiting().into_iter().map(|w| Row::Waiting(w.key)));
        // F-SDK-8200: last, so the keyboard path to the rows above does not move
        rows.push(Row::Offer);
        self.rows = rows;
        self.fr.clamp_sel(self.rows.len());
    }

    fn row(&self) -> Option<Row> {
        self.rows.get(self.fr.sel).cloned()
    }

    fn set_limits(&mut self, pv: Option<String>, think: u32, silence: u32) {
        if !self.port.is_admin() {
            return self.fr.fail("Only an administrator changes how long a model may think or stay silent.");
        }
        match self.port.set_limits(pv.as_deref(), think, silence) {
            Ok(()) => {
                let who = pv.as_deref().unwrap_or("all models");
                self.port.audit("settings.assistant.limits", &format!("{who}: think {} silence {}", secs_words(think), secs_words(silence)));
                self.fr.ok(format!("Saved: {} may think for {} and stay silent for {}.", pv.as_deref().unwrap_or("every model"), secs_words(think), secs_words(silence)));
            }
            Err(e) => self.fr.fail(e),
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i.min(self.rows.len().saturating_sub(1));
            return;
        }
        let row = self.row();
        match a {
            Act::Toggle => {
                let now = self.port.remember();
                match self.port.set_remember(!now) {
                    Ok(()) => {
                        self.port.audit("settings.assistant.history", if now { "off" } else { "on" });
                        self.fr.ok(if now { "The assistant no longer keeps a history of the work of a workspace. What is kept stays until you forget it." } else { "The assistant remembers the work of a workspace again." });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Offer => {
                let now = self.port.app_tools_offered();
                match self.port.set_app_tools_offered(!now) {
                    Ok(()) => {
                        self.port.audit("settings.assistant.app_tools", if now { "off" } else { "on" });
                        self.fr.ok(if now { "The tools of the apps you have open are no longer offered to the assistant." } else { "The tools of the apps you have open are offered to the assistant again." });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Open => match row {
                Some(Row::Offer) => self.act(Act::Offer),
                Some(Row::Workspace(n, ..)) => self.open = if self.open.as_deref() == Some(n.as_str()) { None } else { Some(n) },
                Some(Row::Switch) => self.act(Act::Toggle),
                Some(Row::Waiting(k)) => self.wait(&k, 0),
                Some(Row::Preset(_)) => self.act(Act::Preset),
                _ => {}
            },
            Act::Forget => match row {
                Some(r @ Row::Workspace(..)) | Some(r @ Row::Chat(..)) => {
                    let what = match &r {
                        Row::Workspace(n, e, _) => format!("all {e} entries of the workspace {n}"),
                        Row::Chat(w, _, e) => format!("the {e} entries of this chat in {w}"),
                        _ => String::new(),
                    };
                    self.target = Some(r);
                    self.fr.ask(Act::ForgetYes, "Forget", &format!("This forgets {what} and cannot be undone."), "Forget", true);
                }
                _ => self.fr.fail("Select a workspace or one of its chats first."),
            },
            Act::ForgetYes => {
                let (n, what) = match self.target.take() {
                    Some(Row::Workspace(w, ..)) => (self.port.forget_workspace(&w), format!("workspace {w}")),
                    Some(Row::Chat(w, c, _)) => (self.port.forget_chat(&w, &c), format!("chat {c} in {w}")),
                    _ => return,
                };
                self.port.audit("settings.assistant.forget", &format!("{what}: {n} entries"));
                self.fr.ok(format!("Forgot {n} entries of the {what}."));
            }
            Act::Preset => match row {
                Some(Row::Preset(name)) => {
                    let what = match &name {
                        Some(n) => match self.port.presets().into_iter().find(|p| &p.name == n) {
                            Some(p) => format!("use the assistant preset {} ({})", p.name, if p.summary.is_empty() { "no summary".to_string() } else { p.summary }),
                            None => return self.fr.fail(format!("There is no assistant preset called {n} any more.")),
                        },
                        None => "use the assistant as it is, with no preset".to_string(),
                    };
                    self.target = Some(Row::Preset(name));
                    self.fr.ask(Act::PresetYes, "Assistant preset", &format!("This will {what}. A preset is text from a bundle that tells the assistant what to focus on and how to answer; it cannot give it a tool or a permission or skip an approval."), "Use", false);
                }
                _ => self.fr.fail("Select a preset first."),
            },
            Act::PresetYes => {
                let Some(Row::Preset(name)) = self.target.take() else { return };
                match self.port.choose_preset(name.as_deref()) {
                    Ok(()) => {
                        self.port.audit("settings.assistant.preset", name.as_deref().unwrap_or("none"));
                        self.fr.ok(match &name {
                            Some(n) => format!("The assistant now follows the preset {n} in your chats."),
                            None => "The assistant answers as it is, with no preset.".to_string(),
                        });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Think(up) | Act::Silence(up) => {
                let Some(Row::Limits(pv)) = row else { return self.fr.fail("Select a line under Stall limits first.") };
                let (t, q) = self.port.limits(pv.as_deref());
                let (t, q) = if matches!(a, Act::Think(_)) { (if up { step_up(t) } else { step_down(t) }, q) } else { (t, if up { step_up(q) } else { step_down(q) }) };
                self.set_limits(pv, t, q);
            }
            Act::Default => {
                let Some(Row::Limits(pv)) = row else { return self.fr.fail("Select a line under Stall limits first.") };
                self.set_limits(pv, 0, 0);
            }
            Act::Wait(d) => match row {
                Some(Row::Waiting(k)) => self.wait(&k, d),
                _ => self.fr.fail("Select a line under Waiting first."),
            },
            // F-SDK-7498: only reads, so everyone may; nothing is audited
            Act::Retry => {
                self.refresh();
                if self.port.waiting_served() {
                    self.fr.ok("The core answered: the Waiting settings are shown.");
                } else {
                    self.fr.fail("The core still did not answer: the Waiting settings cannot be read now.");
                }
            }
            Act::Row(_) => {}
        }
        self.refresh();
    }

    fn wait(&mut self, key: &str, dir: i32) {
        match self.port.waiting_change(key, dir) {
            Ok(v) => {
                self.port.audit("pending.settings", &format!("{key} {v}"));
                self.fr.ok(format!("Saved: {key} {v}."));
            }
            Err(e) => self.fr.fail(e),
        }
    }

    fn line(&self, r: &Row) -> (String, String) {
        match r {
            Row::Switch => ("Remember the work of each workspace".into(), if self.port.remember() { "On: steps, results and summaries are kept per workspace so a later chat can look them up." } else { "Off: nothing new is kept. What is already kept stays until you forget it." }.into()),
            Row::Offer => ("Offer the open apps' tools to the assistant".into(), if self.port.app_tools_offered() { "On: the assistant may use the tools of the apps you have open (changes still ask)." } else { "Off: the assistant sees no tool of any open app." }.into()),
            Row::Workspace(n, e, c) => (n.clone(), format!("{e} entries from {c} chat{}", if *c == 1 { "" } else { "s" })),
            Row::Chat(_, c, e) => (format!("   chat {c}"), format!("{e} entries")),
            Row::Preset(None) => ("The assistant as it is".into(), if self.port.chosen_preset().is_none() { "In use: no preset." } else { "No preset. Choose this to stop using one." }.into()),
            Row::Preset(Some(n)) => {
                let s = self.port.presets().into_iter().find(|p| &p.name == n).map(|p| p.summary).unwrap_or_default();
                (n.clone(), format!("{}{}", if self.port.chosen_preset().as_deref() == Some(n.as_str()) { "In use. " } else { "" }, if s.is_empty() { "From an installed bundle.".to_string() } else { s }))
            }
            Row::Limits(pv) => {
                let (t, q) = self.port.limits(pv.as_deref());
                (pv.clone().unwrap_or_else(|| "All models".into()), format!("think {} \u{b7} silent {}{}", secs_words(t), secs_words(q), if pv.is_some() && t == 0 && q == 0 { " (follows all models)" } else { "" }))
            }
            Row::Waiting(k) => match self.port.waiting().into_iter().find(|w| &w.key == k) {
                Some(w) => (w.label, format!("{}: {}", w.value, w.hint)),
                None => (k.clone(), String::new()),
            },
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        let admin = self.port.is_admin();
        let sel = self.fr.sel.min(self.rows.len().saturating_sub(1));
        let rows = self.rows.clone();
        let (mut limits, mut waiting, mut preset) = (false, false, false);
        y = ink.section(c, 0.0, y, w, "What the assistant remembers");
        for (i, r) in rows.iter().enumerate() {
            if matches!(r, Row::Preset(_)) && !preset {
                preset = true;
                y = ink.section(c, 0.0, y, w, "Assistant preset: a way of working a bundle brought (yours to choose)");
            }
            if matches!(r, Row::Limits(_)) && !limits {
                limits = true;
                y = ink.section(c, 0.0, y, w, if admin { "Stall limits: how long a model may think or stay silent" } else { "Stall limits (an administrator changes them)" });
            }
            if matches!(r, Row::Offer) {
                y = ink.section(c, 0.0, y, w, "Open apps: their tools for the assistant");
            }
            if matches!(r, Row::Waiting(_)) && !waiting {
                waiting = true;
                y = ink.section(c, 0.0, y, w, WAITING_TITLE);
            }
            let (t, d) = self.line(r);
            let id = self.fr.reg(Act::Row(i));
            y = ink.tap(c, 0.0, y, w, &format!("{t}: {d}"), Tone::Text, id, Some(i == sel));
        }
        // F-SDK-7498: a core that did not serve the Waiting settings is said, with a Retry; the section is never left out as if there were none
        if !self.port.waiting_served() {
            if !waiting {
                y = ink.section(c, 0.0, y, w, WAITING_TITLE);
            }
            y = ink.para(c, 0.0, y, w, WAITING_NOT_SERVED, TypeRole::Small, Tone::Bad, TextStyle::Regular);
            let id = self.fr.reg(Act::Retry);
            y = ink.buttons(c, 0.0, y, w, &[("Retry".to_string(), id, false)]);
        }
        y += ink.m.gap(Space::Sm);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let mut add = |fr: &mut Frame<Act, ()>, l: &str, a: Act, p: bool| {
            let id = fr.reg(a);
            b.push((l.to_string(), id, p));
        };
        match rows.get(sel) {
            Some(Row::Workspace(..)) => {
                add(&mut self.fr, "Show chats", Act::Open, true);
                add(&mut self.fr, "Forget this history", Act::Forget, false);
            }
            Some(Row::Chat(..)) => add(&mut self.fr, "Forget this chat", Act::Forget, false),
            Some(Row::Limits(_)) => {
                for (l, a) in [("Think +", Act::Think(true)), ("Think -", Act::Think(false)), ("Silence +", Act::Silence(true)), ("Silence -", Act::Silence(false)), ("Default", Act::Default)] {
                    add(&mut self.fr, l, a, false);
                }
            }
            Some(Row::Preset(_)) => add(&mut self.fr, "Use this preset", Act::Preset, true),
            Some(Row::Waiting(_)) => {
                add(&mut self.fr, "Switch", Act::Open, true);
                add(&mut self.fr, "More (+)", Act::Wait(1), false);
                add(&mut self.fr, "Less (-)", Act::Wait(-1), false);
            }
            _ => {}
        }
        add(&mut self.fr, "Remember on or off", Act::Toggle, matches!(rows.get(sel), Some(Row::Switch)));
        add(&mut self.fr, "Offer apps' tools on or off", Act::Offer, matches!(rows.get(sel), Some(Row::Offer)));
        ink.buttons(c, 0.0, y, w, &b)
    }
}

impl SettingsPanel for AssistantPanel {
    fn id(&self) -> &'static str {
        "assistant"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["history", "forget", "stall"]
    }
    fn title(&self) -> String {
        "Assistant".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "AssistantPort"
    }
    fn summary(&self) -> Option<String> {
        Some(format!("History {}, {} workspace(s) remembered", if self.port.remember() { "on" } else { "off" }, self.port.workspaces().len()))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    // F-SDK-2900: the panel's READ tool runs here (a status line from the port). The changing tools keep going through the core's own tool and its card,
    // so no step of a cycled value is audited here. To remove: delete `run_tool` and `runs_tools` below.
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "assistant_memory_status" => {
                let ws = self.port.workspaces();
                let entries: usize = ws.iter().map(|w| w.entries).sum();
                Ok(format!("The assistant {} the work of workspaces: {} workspace(s), {entries} entries kept.", if self.port.remember() { "remembers" } else { "does not remember" }, ws.len()))
            }
            "assistant_limits_status" => {
                let (think, silence) = self.port.limits(None);
                let words = |s: u32| if s == 0 { "the default".to_string() } else { format!("{s} seconds") };
                Ok(format!("A model may think for {} and stay silent for {} (all models).", words(think), words(silence)))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("assistant_memory_status", "Say whether the assistant remembers the work of workspaces and what is kept.", none, false),
            ToolSpec::new("assistant_memory_set", "Switch the history of the work of workspaces on or off. The person is asked.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
            ToolSpec::new("assistant_memory_forget", "Forget the history of one workspace or one chat. The person is asked every time.", r#"{"type":"object","properties":{"workspace":{"type":"string"},"chat":{"type":"string"}},"required":["workspace"]}"#, true),
            ToolSpec::new("assistant_limits_status", "Say how long a model may think or stay silent.", none, false),
            ToolSpec::new("assistant_limits_set", "Set how long a model may think or stay silent, for all models or one provider. The person is asked.", r#"{"type":"object","properties":{"provider":{"type":"string"},"think_secs":{"type":"integer"},"silence_secs":{"type":"integer"}}}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Tick => self.refresh(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(..) | Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Home => self.fr.move_sel(-(len as i32), len),
                    UiKey::End => self.fr.move_sel(len as i32, len),
                    UiKey::Enter => self.act(Act::Open),
                    UiKey::Char(c) => {
                        let a = match c {
                            'o' => Act::Open,
                            'h' => Act::Toggle,
                            'a' => Act::Offer,
                            'f' => Act::Forget,
                            't' => Act::Think(true),
                            'T' => Act::Think(false),
                            'q' => Act::Silence(true),
                            'Q' => Act::Silence(false),
                            '0' => Act::Default,
                            '+' => Act::Wait(1),
                            '-' => Act::Wait(-1),
                            _ => return Flow::Stay,
                        };
                        self.act(a);
                    }
                    other => self.fr.scroll_key(other),
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
