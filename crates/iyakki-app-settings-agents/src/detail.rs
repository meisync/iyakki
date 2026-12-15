//! The body of the dialog a tile opens: everything about one agent, in short grouped sections (Sign-in, Models, Permissions and safety, Behaviour, the Copilot
//! cloud route, the output of a job, and the buttons Test, Open, Look again). It draws a [`Detail`], a plain snapshot the page builds from the row, the jobs and the
//! port; every control carries the action the page registered for it, so a tap and `dev input click "LABEL"` reach the same code as the keyboard and the chat tool.

use crate::draw::{Ink, Tone};
use crate::tiles::AgentState;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cards::badge;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Control, Group, Row};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// A button of the dialog: the visible label is its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Btn {
    pub label: String,
    pub action: u32,
    pub primary: bool,
    pub danger: bool,
}

impl Btn {
    pub fn new(label: &str, action: u32) -> Btn {
        Btn { label: label.into(), action, primary: false, danger: false }
    }
    pub fn primary(mut self) -> Btn {
        self.primary = true;
        self
    }
    pub fn danger(mut self) -> Btn {
        self.danger = true;
        self
    }
}

/// A switch of the Behaviour section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sw {
    pub title: String,
    pub on: bool,
    pub action: u32,
}

/// What the dialog shows.
#[derive(Clone, Debug)]
pub struct Detail {
    pub name: String,
    pub state: AgentState,
    /// One short line under the state.
    pub hint: String,
    pub version: String,
    /// The Sign-in section's buttons (Install, Sign in, Sign out, Cancel, Use an API key, Move login to vault): only those that apply to the state.
    pub sign: Vec<Btn>,
    pub model: String,
    pub model_btn: Option<Btn>,
    pub mode: String,
    pub bridged: bool,
    pub copilot_tools_off: bool,
    pub switches: Vec<Sw>,
    /// The Copilot cloud route: one line and its buttons (the mirror repository).
    pub cloud: Option<(String, Vec<Btn>)>,
    /// The last lines of a job's output.
    pub output: Vec<String>,
    pub actions: Vec<Btn>,
}

/// The sentences of "Permissions and safety": three, short.
pub fn safety_lines(d: &Detail) -> [String; 3] {
    [
        "Works in the workspace folder only.".to_string(),
        if d.bridged { format!("IYAKKI's tools and approvals over a private local socket; audited.{}", if d.copilot_tools_off { " Its own write, shell and web tools are off." } else { "" }) } else { "Advisor: reads the workspace; you apply any edits.".to_string() },
        "IYAKKI never handles a password.".to_string(),
    ]
}

fn row_of_buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, items: &[Btn]) -> f32 {
    let size = m.size(TypeRole::Label);
    let h = m.min_target().max(size * 2.0);
    let gap = m.gap(Space::Sm);
    let (mut bx, mut by) = (x, y);
    for b in items {
        let bw = (c.measure(size, &b.label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(w);
        if bx > x && bx + bw > x + w {
            bx = x;
            by += h + gap;
        }
        widgets::button_with(c, th, m, Rect::new(bx, by, bw, h), &ButtonSpec { danger: b.danger, ..ButtonSpec::new(&b.label, b.action, b.primary) });
        bx += bw + gap;
    }
    by + h + gap
}

/// Draw the sections at (0, 0), `w` wide; returns the height used.
pub fn draw_body(c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, d: &Detail) -> f32 {
    let ink = Ink { th, m };
    let mut y = 0.0;
    // Sign-in: the chip, one hint line, the buttons that apply to the state
    y = ink.section(c, 0.0, y, w, "Sign-in");
    badge(c, th, m, (0.0, y), w, d.state.word(), d.state.tone());
    y += m.size(TypeRole::Small) + 2.0 * m.gap(Space::Xs) + m.gap(Space::Xs);
    if !d.hint.is_empty() {
        y = ink.para(c, 0.0, y, w, &d.hint, TypeRole::Small, if matches!(d.state, AgentState::Problem { .. }) { Tone::Bad } else { Tone::Muted }, TextStyle::Regular);
    }
    if !d.sign.is_empty() {
        y = row_of_buttons(c, th, m, 0.0, y, w, &d.sign);
    }
    // Models: the one chosen, and a chooser
    y = ink.section(c, 0.0, y + m.gap(Space::Xs), w, "Models");
    y = ink.para(c, 0.0, y, w, &format!("Model: {}", d.model), TypeRole::Small, Tone::Text, TextStyle::Regular);
    if let Some(b) = &d.model_btn {
        y = row_of_buttons(c, th, m, 0.0, y, w, std::slice::from_ref(b));
    }
    // Permissions and safety: three short lines
    y = ink.section(c, 0.0, y + m.gap(Space::Xs), w, "Permissions and safety");
    for l in safety_lines(d) {
        y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
    }
    // Behaviour: the mode and the switches
    y = ink.section(c, 0.0, y + m.gap(Space::Xs), w, "Behaviour");
    y = ink.para(c, 0.0, y, w, &format!("Mode: {}", d.mode), TypeRole::Small, Tone::Muted, TextStyle::Regular);
    if !d.switches.is_empty() {
        let rows: Vec<Row> = d.switches.iter().map(|s| Row::new(&s.title, None, Control::Switch(s.on), s.action)).collect();
        y += settingrows::group(c, th, m, Rect::new(0.0, y, w, 0.0), &Group::new("", rows));
    }
    // The Copilot cloud route
    if let Some((line, btns)) = &d.cloud {
        y = ink.section(c, 0.0, y + m.gap(Space::Xs), w, "Cloud route");
        y = ink.para(c, 0.0, y, w, line, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        y = row_of_buttons(c, th, m, 0.0, y, w, btns);
    }
    // The output of a running or failed job
    if !d.output.is_empty() {
        y = ink.section(c, 0.0, y + m.gap(Space::Xs), w, "Output");
        for l in &d.output {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
    }
    // the buttons that act on the agent, then the version
    y += m.gap(Space::Xs);
    if !d.actions.is_empty() {
        y = row_of_buttons(c, th, m, 0.0, y, w, &d.actions);
    }
    ink.para(c, 0.0, y, w, &format!("Version {}", if d.version.is_empty() { "unknown" } else { &d.version }), TypeRole::Small, Tone::Muted, TextStyle::Regular)
}
