//! F-SDK-7490n: the working half of the Manage models dialog: the rows, the buttons and the two add forms over a [`ManagePort`]. The dialog itself (tabs,
//! Back, Close, the links to Settings) stays in the parent module; this file only fills the two tabs when an app gave the picker a port.

use super::*;
use crate::modelmanage::{check_typed, ManageAction, ManageAgent, ManageModel, ManagePort};

/// The first of the dynamic action numbers (after the fixed ones); a table built by each draw says what each number does.
pub(super) const DYN_BASE: u32 = TREE_ACTIONS + 21;
/// How many dynamic numbers the dialog may hand out in one draw.
pub(super) const DYN_MAX: u32 = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Cmd {
    Agent(String, ManageAction),
    Default(String),
    Up(String),
    Down(String),
    Remove(String),
    YesRemove(String),
    KeepRemove,
    AddKey,
    UseKey(String),
    AddLocal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// The vault names are shown; the person picks one.
    KeyName,
    /// The vault name is chosen; the model id is typed.
    KeyModel(String, String),
    Local(String),
}

#[derive(Default)]
pub(super) struct ManageState {
    pub(super) port: Option<Box<dyn ManagePort>>,
    pub(super) cmds: Vec<Cmd>,
    pub(super) agents: Vec<ManageAgent>,
    pub(super) models: Vec<ManageModel>,
    pub(super) keys: Vec<String>,
    pub(super) form: Option<Form>,
    pub(super) confirm: Option<String>,
    pub(super) note: String,
    pub(super) changed: bool,
    pub(super) refresh: bool,
    pub(super) scroll: usize,
}

impl ModelPicker {
    /// F-SDK-7490n: give the Manage models dialog its port. Without one the dialog is the read-only page with its link to Settings.
    pub fn set_manage_port(&mut self, port: Box<dyn ManagePort>) {
        self.mm.port = Some(port);
        self.mm_reload();
    }

    /// F-SDK-7490n: true once after a change made in the dialog and a return to the list: the app builds the picker's list again (an agent that became
    /// ready now has its models there).
    pub fn take_refresh(&mut self) -> bool {
        std::mem::take(&mut self.mm.refresh)
    }

    /// Whether the dialog was given a port (so it is the working one).
    pub fn has_manage_port(&self) -> bool {
        self.mm.port.is_some()
    }

    pub(super) fn has_port(&self) -> bool {
        self.mm.port.is_some()
    }

    pub(super) fn mm_tab_changed(&mut self) {
        self.mm.form = None;
        self.mm.confirm = None;
        self.mm.scroll = 0;
    }

    pub(super) fn mm_reload(&mut self) {
        if let Some(p) = self.mm.port.as_mut() {
            self.mm.agents = p.agents();
            self.mm.models = p.models();
        }
    }

    /// The form takes the keys while it is open: text goes in through [`ModelPicker::text`], Backspace, Enter and Esc here. True: used.
    pub(super) fn mm_key(&mut self, k: UiKey) -> bool {
        if self.mm.confirm.is_some() && k == UiKey::Esc {
            self.mm.confirm = None;
            return true;
        }
        let Some(form) = self.mm.form.clone() else { return false };
        match (k, form) {
            (UiKey::Esc, _) => {
                self.mm.form = None;
                self.mm.note.clear();
            }
            (UiKey::Backspace, Form::KeyModel(key, mut t)) => {
                t.pop();
                self.mm.form = Some(Form::KeyModel(key, t));
            }
            (UiKey::Backspace, Form::Local(mut t)) => {
                t.pop();
                self.mm.form = Some(Form::Local(t));
            }
            (UiKey::Enter, Form::KeyModel(key, t)) => match check_typed(&t) {
                Err(why) => self.mm.note = why,
                Ok(()) => {
                    let r = self.mm.port.as_mut().map(|p| p.add_key_model(&key, &t));
                    self.mm_done(r.map(|r| r.map(|()| format!("Added {key} {t}."))));
                    if !self.mm.note.starts_with("Added") {
                        return true;
                    }
                    self.mm.form = None;
                }
            },
            (UiKey::Enter, Form::Local(t)) => match check_typed(&t) {
                Err(why) => self.mm.note = why,
                Ok(()) => {
                    let r = self.mm.port.as_mut().map(|p| p.add_local_model(&t));
                    self.mm_done(r.map(|r| r.map(|()| format!("Added {t}."))));
                    if !self.mm.note.starts_with("Added") {
                        return true;
                    }
                    self.mm.form = None;
                }
            },
            _ => {}
        }
        true
    }

    /// Typed text while a form wants an id or a name. True: taken.
    pub(super) fn mm_text(&mut self, t: &str) -> bool {
        match self.mm.form.as_mut() {
            Some(Form::KeyModel(_, s)) | Some(Form::Local(s)) => {
                if s.chars().count() + t.chars().count() <= crate::modelmanage::MAX_TYPED + 20 {
                    s.push_str(t);
                }
                true
            }
            _ => false,
        }
    }

    /// The result of a port call: the words show in the dialog, a success marks the picker for a refresh and reloads the rows.
    fn mm_done(&mut self, r: Option<Result<String, String>>) {
        match r {
            None => self.mm.note = "No settings are connected here.".into(),
            Some(Ok(w)) => {
                self.mm.note = w;
                self.mm.changed = true;
                self.mm_reload();
            }
            Some(Err(why)) => self.mm.note = why,
        }
        self.say(format!("manage models caller={} result={}", self.caller, if self.mm.note.is_empty() { "none" } else { "words" }));
    }

    pub(super) fn mm_cmd(&mut self, n: u32) {
        let Some(cmd) = self.mm.cmds.get(n as usize).cloned() else { return };
        match cmd {
            Cmd::Agent(id, what) => {
                let r = self.mm.port.as_mut().map(|p| p.agent_action(&id, what));
                self.mm_done(r);
            }
            Cmd::Default(id) => {
                let Some(a) = self.mm.agents.iter().find(|a| a.id == id) else { return };
                if a.models.is_empty() {
                    return;
                }
                let at = a.default_model.as_ref().and_then(|d| a.models.iter().position(|m| m == d)).map_or(0, |i| (i + 1) % a.models.len());
                let next = a.models[at].clone();
                let r = self.mm.port.as_mut().map(|p| p.set_default_model(&id, &next).map(|()| format!("The default model is {next}.")));
                self.mm_done(r);
            }
            Cmd::Up(id) => self.mm_move(&id, true),
            Cmd::Down(id) => self.mm_move(&id, false),
            Cmd::Remove(id) => self.mm.confirm = Some(id),
            Cmd::KeepRemove => self.mm.confirm = None,
            Cmd::YesRemove(id) => {
                self.mm.confirm = None;
                let r = self.mm.port.as_mut().map(|p| p.remove_model(&id).map(|()| "Removed.".to_string()));
                self.mm_done(r);
            }
            Cmd::AddKey => {
                self.mm.keys = self.mm.port.as_mut().map(|p| p.vault_keys()).unwrap_or_default();
                self.mm.form = Some(Form::KeyName);
                self.mm.note.clear();
            }
            Cmd::UseKey(k) => self.mm.form = Some(Form::KeyModel(k, String::new())),
            Cmd::AddLocal => {
                self.mm.form = Some(Form::Local(String::new()));
                self.mm.note.clear();
            }
        }
    }

    fn mm_move(&mut self, id: &str, up: bool) {
        let r = self.mm.port.as_mut().map(|p| p.move_model(id, up).map(|()| "Moved.".to_string()));
        self.mm_done(r);
    }

    pub(super) fn mm_wheel(&mut self, n: i32) {
        let max = self.mm.agents.len().max(self.mm.models.len());
        self.mm.scroll = (self.mm.scroll as i32 + n.signum()).clamp(0, max.saturating_sub(1) as i32) as usize;
    }

    /// The Agents tab with a port: one row for each agent, its state word and the buttons its state allows. Returns the y under the last row.
    pub(super) fn draw_agents_rows(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, mut y: f32) -> f32 {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        self.mm.cmds.clear();
        let agents = self.mm.agents.clone();
        for a in agents.iter().skip(self.mm.scroll) {
            if y > area.bottom() - m.control_h() {
                break;
            }
            let line = fit(c, small, &format!("{} \u{b7} {}", a.name, a.state), TextStyle::Regular, area.w - 2.0 * sm);
            c.text(area.x + sm, y, small, th.text, &line, TextStyle::Regular);
            y += m.leading(small) + xs;
            if let Some(j) = a.job.as_ref() {
                y = self.draw_job(c, th, m, area, y, j);
            }
            if !a.detail.is_empty() {
                let d = fit(c, small, &a.detail, TextStyle::Regular, area.w - 2.0 * sm);
                c.text(area.x + sm, y, small, th.muted, &d, TextStyle::Regular);
                y += m.leading(small) + xs;
            }
            let mut labels: Vec<(String, u32)> = Vec::new();
            for &w in &a.actions {
                let n = self.mm.cmds.len() as u32;
                self.mm.cmds.push(Cmd::Agent(a.id.clone(), w));
                labels.push((format!("{} {}", w.word(), a.name), n));
            }
            if let (Some(d), true) = (a.default_model.as_ref(), a.models.len() > 1) {
                let n = self.mm.cmds.len() as u32;
                self.mm.cmds.push(Cmd::Default(a.id.clone()));
                labels.push((format!("Default model for {}: {d}", a.name), n));
            }
            y = self.mm_buttons(c, th, m, area, y, &labels, false);
        }
        y
    }

    /// KI-25000: the install of one agent under its state line: a bar with the step and the percent (or the time it has run when no size is known),
    /// the last output lines, and when it ended badly why in words.
    fn draw_job(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, mut y: f32, j: &crate::modelmanage::ManageJob) -> f32 {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        let elapsed = crate::modelmanage::elapsed_words(j.elapsed_secs);
        if let Some(why) = j.failed.as_ref() {
            let w = fit(c, small, why, TextStyle::Regular, area.w - 2.0 * sm);
            c.text(area.x + sm, y, small, th.err, &w, TextStyle::Regular);
            y += m.leading(small) + xs;
        } else {
            let text = match j.percent {
                Some(p) => format!("{p} % \u{b7} {elapsed}"),
                None => elapsed,
            };
            let used = crate::cards::progress_bar(c, th, m, Rect::new(area.x + sm, y, (area.w - 2.0 * sm).max(0.0), m.leading(small) * 2.0), &j.line, f32::from(j.percent.unwrap_or(0)) / 100.0, &text, crate::cards::Tone::Accent);
            y = used.bottom() + xs;
        }
        for l in j.tail.iter().rev().take(4).rev() {
            let t = fit(c, small, l, TextStyle::Regular, area.w - 2.0 * sm);
            c.text(area.x + sm, y, small, th.muted, &t, TextStyle::Regular);
            y += m.leading(small) + xs;
        }
        y
    }

    /// The Models tab with a port: the models in their order with Up, Down and Remove, the two add buttons and the open form.
    pub(super) fn draw_models_rows(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, mut y: f32) -> f32 {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        self.mm.cmds.clear();
        let can_key = self.mm.port.as_ref().is_some_and(|p| p.can_add_key());
        let can_order = self.mm.port.as_ref().is_some_and(|p| p.can_order());
        let mut adds = Vec::new();
        if can_key {
            adds.push(("Add a key from the vault".to_string(), self.push(Cmd::AddKey)));
        }
        adds.push(("Add a local model".to_string(), self.push(Cmd::AddLocal)));
        y = self.mm_buttons(c, th, m, area, y, &adds, true);
        if let Some(form) = self.mm.form.clone() {
            match form {
                Form::KeyName => {
                    let keys = self.mm.keys.clone();
                    if keys.is_empty() {
                        c.text(area.x + sm, y, small, th.text, "There is no key in the vault. Add one in Settings, Keys.", TextStyle::Regular);
                        y += m.leading(small) + xs;
                    }
                    let labels: Vec<(String, u32)> = keys.iter().map(|k| (format!("Use key {k}"), self.push(Cmd::UseKey(k.clone())))).collect();
                    y = self.mm_buttons(c, th, m, area, y, &labels, false);
                    c.text(area.x + sm, y, small, th.muted, "Pick the key by its name. Esc goes back.", TextStyle::Regular);
                    y += m.leading(small) + xs;
                }
                Form::KeyModel(k, t) => {
                    let s = fit(c, small, &format!("Key {k}. Model id: {t}"), TextStyle::Regular, area.w - 2.0 * sm);
                    c.text(area.x + sm, y, small, th.text, &s, TextStyle::Regular);
                    y += m.leading(small) + xs;
                    c.text(area.x + sm, y, small, th.muted, "Type the model id, then Enter adds it. Esc goes back.", TextStyle::Regular);
                    y += m.leading(small) + xs;
                }
                Form::Local(t) => {
                    let s = fit(c, small, &format!("Model name: {t}"), TextStyle::Regular, area.w - 2.0 * sm);
                    c.text(area.x + sm, y, small, th.text, &s, TextStyle::Regular);
                    y += m.leading(small) + xs;
                    c.text(area.x + sm, y, small, th.muted, "Type the name of the local model, then Enter adds it. Esc goes back.", TextStyle::Regular);
                    y += m.leading(small) + xs;
                }
            }
        }
        let models = self.mm.models.clone();
        for md in models.iter().skip(self.mm.scroll) {
            if y > area.bottom() - m.control_h() {
                break;
            }
            let kind = if md.kind == crate::modelmanage::ModelKind::Key { "key" } else { "local" };
            let line = fit(c, small, &format!("{} \u{b7} {kind}", md.label), TextStyle::Regular, area.w - 2.0 * sm);
            c.text(area.x + sm, y, small, th.text, &line, TextStyle::Regular);
            y += m.leading(small) + xs;
            let labels: Vec<(String, u32)> = if self.mm.confirm.as_deref() == Some(md.id.as_str()) {
                c.text(area.x + sm, y, small, th.err, &format!("Remove {}?", md.label), TextStyle::Regular);
                y += m.leading(small) + xs;
                vec![(format!("Yes, remove {}", md.label), self.push(Cmd::YesRemove(md.id.clone()))), (format!("Keep {}", md.label), self.push(Cmd::KeepRemove))]
            } else {
                let mut v = Vec::new();
                if can_order {
                    v.push((format!("Move {} up", md.label), self.push(Cmd::Up(md.id.clone()))));
                    v.push((format!("Move {} down", md.label), self.push(Cmd::Down(md.id.clone()))));
                }
                v.push((format!("Remove {}", md.label), self.push(Cmd::Remove(md.id.clone()))));
                v
            };
            y = self.mm_buttons(c, th, m, area, y, &labels, false);
        }
        y
    }

    fn push(&mut self, c: Cmd) -> u32 {
        self.mm.cmds.push(c);
        (self.mm.cmds.len() - 1) as u32
    }

    fn mm_buttons(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, labels: &[(String, u32)], primary: bool) -> f32 {
        if labels.is_empty() {
            return y;
        }
        let base = self.base + DYN_BASE;
        let specs: Vec<ButtonSpec> = labels
            .iter()
            .filter(|(_, n)| *n < DYN_MAX)
            .map(|(l, n)| ButtonSpec { variant: Some(if primary { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(l, base + n, false) })
            .collect();
        let end = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)), &specs);
        end.bottom + m.gap(Space::Xs)
    }

    /// The note line under the rows (the last answer in words).
    pub(super) fn draw_note(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32) -> f32 {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        if self.mm.note.is_empty() {
            return y;
        }
        let small = m.size(TypeRole::Small);
        let s = fit(c, small, &self.mm.note, TextStyle::Regular, area.w - 2.0 * sm);
        c.text(area.x + sm, y, small, th.text, &s, TextStyle::Regular);
        y + m.leading(small) + xs
    }
}
