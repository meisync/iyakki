//! Settings -> Agents as a `SettingsPanel` (deep link `tab:agents`; administrators): Claude Code, GitHub Copilot and custom commands that can answer the chat next
//! to the built-in models. The page shows each one (installed, version, signed in, model, mode, Auto), installs with the exact command shown and asked first, picks
//! the API key from the vault by name, the model, Auto on or off (asked first), whether the agent writes PDFs itself, the default for new chats, hides it from the
//! model list, tests it (one tiny request, asked first, run by the port and polled), adds, edits and removes custom commands, starts the vendor's own sign-in or
//! sign-out, and switches the two project-context settings of the workspace last opened. IYAKKI never handles a vendor password.
//!
//! Keys: Up and Down choose; `d` look again, `i` install, `k` API key, `m` model, `a` Auto, `s` resume by itself after a restart, `p` PDFs, `v` Copilot advisor, `u` use for new chats, `U` built-in model
//! for new chats, `x` hide or show, `t` test, `n` add custom, `e` edit, `R` remove, `l` login, `o` logout, `c` and `g` the context. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{AgentRow, AgentsPort, CustomDraft, TestState};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "claude code copilot github coding agent cli codex gemini aider anthropic external install login api key auto approval";

const NO_ROW: &str = "No agent is selected.";
const ADMIN_ONLY: &str = "Only an administrator changes the agents.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Check,
    Install,
    InstallYes,
    Key,
    Model,
    Auto,
    AutoYes,
    /// F-IDE-80: let the agent resume interrupted work by itself after a restart (asked first), or stop.
    Resume,
    ResumeYes,
    Pdf,
    Advisor,
    Default,
    NoDefault,
    Shown,
    Test,
    TestYes,
    AddCustom,
    EditCustom,
    Remove,
    RemoveYes,
    Login,
    Logout,
    CtxAdd,
    CtxShare,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Key(String),
    Model(String),
    ModelId(String),
    Custom(Option<String>),
}

pub struct AgentsPanel {
    port: Box<dyn AgentsPort>,
    fr: Frame<Act, FormKind>,
    rows: Vec<AgentRow>,
    /// The agent a question or a form is about.
    target: Option<String>,
    /// The names offered by the open key chooser, and the model lines offered by the open model chooser.
    options: Vec<String>,
    testing: Option<String>,
    /// The agents allowed to resume interrupted work by themselves (F-IDE-80), read from the port with the rows.
    resume: Vec<String>,
    /// F-SDK-8304: the model chooser, the same tree as the Chat's and the AI IDE's, and the agent it is choosing for.
    picker: iyakki_ui_sdk::modelpicker::ModelPicker,
    picking: Option<String>,
}

/// F-SDK-8304: the id of the row that asks for a model id typed by the person.
const CUSTOM_CHOICE: &str = "custom-model-id";
const PICKER_BASE: u32 = 6_000;

impl AgentsPanel {
    pub fn new(port: Box<dyn AgentsPort>) -> AgentsPanel {
        let mut p = AgentsPanel { port, fr: Frame::new(), rows: Vec::new(), target: None, options: Vec::new(), testing: None, resume: Vec::new(), picker: iyakki_ui_sdk::modelpicker::ModelPicker::new(PICKER_BASE), picking: None };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn modal_open(&self) -> bool {
        self.fr.form_open() || self.fr.asking()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    pub fn testing(&self) -> Option<&str> {
        self.testing.as_deref()
    }

    fn refresh(&mut self) {
        self.rows = self.port.agents();
        self.resume = self.port.auto_resume();
        self.fr.clamp_sel(self.rows.len());
    }

    fn row(&mut self) -> Option<AgentRow> {
        let r = self.rows.get(self.fr.sel).cloned();
        if r.is_none() {
            self.fr.fail(NO_ROW);
        }
        r
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail(ADMIN_ONLY);
        false
    }

    /// The outcome of a change: said, audited as `settings.agents`.
    fn done(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => {
                self.port.audit("settings.agents", &m);
                self.fr.ok(m);
            }
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn heartbeat(&mut self) {
        match self.port.test_poll() {
            TestState::Idle => self.testing = None,
            TestState::Running(w) => self.testing = Some(w),
            TestState::Done(r) => {
                self.testing = None;
                match r {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
            }
        }
        self.refresh();
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i.min(self.rows.len().saturating_sub(1));
            return;
        }
        // the sign-in and the project context are the person's own, not an administrator's setting
        match a {
            Act::Login | Act::Logout => {
                let Some(r) = self.row() else { return };
                let res = self.port.login(&r.id, a == Act::Logout);
                match res {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
                return;
            }
            Act::CtxAdd | Act::CtxShare => {
                let name = self.port.context().map(|c| c.workspace);
                let r = if a == Act::CtxAdd { self.port.context_cycle_add() } else { self.port.context_toggle_share() };
                match r {
                    Ok(m) => {
                        self.port.audit("context.setting", &name.unwrap_or_default());
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
                return;
            }
            _ => {}
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::Check => {
                self.port.check();
                self.fr.ok("Looking at the agents (their --version and sign-in status; no model is called)...");
            }
            Act::AddCustom => self.fr.open_form(custom_form(&CustomDraft::default(), false), FormKind::Custom(None)),
            Act::InstallYes => {
                let Some(id) = self.target.take() else { return };
                let cli = self.rows.iter().find(|r| r.id == id).and_then(|r| r.cli.clone()).unwrap_or_default();
                self.port.audit("cli.install", &cli);
                let r = self.port.install(&id);
                match r {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
                self.refresh();
            }
            Act::AutoYes => {
                let Some(id) = self.target.take() else { return };
                let r = self.port.set_auto(&id, true);
                self.done(r);
            }
            Act::ResumeYes => {
                let Some(id) = self.target.take() else { return };
                let r = self.port.set_auto_resume(&id, true);
                self.done(r);
            }
            Act::RemoveYes => {
                let Some(id) = self.target.take() else { return };
                let r = self.port.remove_custom(&id);
                self.done(r);
            }
            Act::TestYes => {
                let Some(id) = self.target.take() else { return };
                self.port.audit("agents.test", &id);
                match self.port.test_start(&id) {
                    Ok(()) => {
                        self.testing = Some("testing the agent".into());
                        self.fr.ok("Testing: the version and sign-in check, then one tiny request...");
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            other => {
                let Some(r) = self.row() else { return };
                self.on_row(other, r);
            }
        }
    }

    fn on_row(&mut self, a: Act, r: AgentRow) {
        let label = r.label.clone();
        match a {
            Act::Install => {
                if r.installed {
                    return self.fr.ok(format!("{label} is already installed."));
                }
                if r.cli.is_none() {
                    return self.fr.fail(format!("{label} is a command you installed yourself; install it the vendor's way, then press d."));
                }
                match self.port.install_plan(&r.id) {
                    Some(plan) => {
                        self.target = Some(r.id.clone());
                        self.fr.ask(Act::InstallYes, "Install", &format!("Install {label}? {plan}"), "Install", false);
                    }
                    None => self.fr.fail(format!("{label} cannot be installed from here; use the CLI tile.")),
                }
            }
            Act::Key => match self.port.key_names() {
                Ok(names) => {
                    let mut o = vec!["(none: use the program's own sign-in)".to_string()];
                    o.extend(names);
                    let view: Vec<&str> = o.iter().map(String::as_str).collect();
                    let f = ModalForm::new(A_FORM, &format!("API key for {label} (from the system vault)")).choice("Key", &view, 0, "");
                    self.options = o;
                    self.fr.open_form(f, FormKind::Key(r.id));
                }
                Err(_) => self.fr.fail("The system vault is locked or empty. Add the key in Settings \u{2192} Vault first."),
            },
            Act::Model => {
                // F-SDK-8304: the tree chooser: the models of this agent as one group (full names wrapped, where each came from), the one in use marked, the agent's
                // own choice first, and the row for a model id typed by the person last
                let mut choices: Vec<iyakki_ui_sdk::assistant::Choice> = r.models.iter().map(|m| iyakki_ui_sdk::assistant::Choice { id: m.id.clone(), label: m.line.clone(), provider: label.clone(), name: m.label.clone(), cost: m.line.clone(), ..Default::default() }).collect();
                choices.push(iyakki_ui_sdk::assistant::Choice { id: CUSTOM_CHOICE.into(), label: format!("{label} \u{b7} Custom model id..."), provider: label.clone(), name: "Custom model id...".into(), ..Default::default() });
                let at = r.models.iter().position(|m| m.id == r.model).unwrap_or(0);
                self.picking = Some(r.id.clone());
                self.picker.open_named(&choices, at, &format!("{label}'s own choice"), false);
            }
            Act::Auto => {
                if r.auto {
                    let x = self.port.set_auto(&r.id, false);
                    self.done(x);
                } else {
                    self.target = Some(r.id.clone());
                    self.fr.ask(Act::AutoYes, "Allow Auto", &format!("Allow the approval mode Auto for {label}? Its edits in the workspace and ordinary commands then run without asking. Deleting things, secrets, anything outside the workspace and cluster teardown still ask."), "Allow", true);
                }
            }
            Act::Resume => {
                if self.resume.contains(&r.id) {
                    // turning it off asks nothing
                    let x = self.port.set_auto_resume(&r.id, false);
                    self.done(x);
                } else {
                    self.target = Some(r.id.clone());
                    self.fr.ask(Act::ResumeYes, "Resume by itself", &format!("Let {label} resume interrupted work by itself after a restart? It continues what a restart cut off, still inside the approvals of a new start. You can turn this off here at any time."), "Allow", false);
                }
            }
            Act::Pdf => {
                let x = self.port.set_pdf(&r.id, !r.pdf);
                self.done(x);
            }
            Act::Advisor => {
                if !r.copilot {
                    return self.fr.fail("Only GitHub Copilot has an advisor mode.");
                }
                let x = self.port.set_advisor(r.bridged);
                self.done(x);
            }
            Act::Default => {
                let x = self.port.set_default(Some(&r.id));
                self.done(x);
            }
            Act::NoDefault => {
                let x = self.port.set_default(None);
                self.done(x);
            }
            Act::Shown => {
                if r.custom {
                    return self.fr.fail("A custom agent is removed with R (or edited with e).");
                }
                let x = self.port.set_shown(&r.id, !r.shown);
                self.done(x);
            }
            Act::Test => {
                self.target = Some(r.id.clone());
                self.fr.ask(Act::TestYes, "Test", &format!("Test {label}? This runs its version and sign-in check, then sends ONE tiny request (\u{201c}Reply with OK\u{201d}) to the vendor, which uses a few tokens of your plan or key. Nothing is sent unless you say yes."), "Test", false);
            }
            Act::EditCustom => match r.custom.then(|| self.port.custom(r.id.trim_start_matches("custom:"))).flatten() {
                Some(c) => self.fr.open_form(custom_form(&c, true), FormKind::Custom(Some(c.id))),
                None => self.fr.fail("Only a custom agent has a command to edit; use m for the model, k for the key."),
            },
            Act::Remove => {
                if !r.custom {
                    return self.fr.fail("Built-in agents are hidden with x, not removed.");
                }
                let id = r.id.trim_start_matches("custom:").to_string();
                self.fr.ask(Act::RemoveYes, "Remove", &format!("Remove the custom agent \u{201c}{id}\u{201d}?"), "Remove", true);
                self.target = Some(id);
            }
            _ => {}
        }
    }

    /// F-SDK-8304: a pick of the chooser is the same change the old form made: the model is set for the agent and audited, or the form for a typed id opens.
    fn take_model_pick(&mut self) {
        use iyakki_ui_sdk::modelpicker::Pick;
        let Some(Pick::Choice(pick)) = self.picker.take_pick() else { return };
        let Some(id) = self.picking.clone() else { return };
        let Some(r) = self.rows.iter().find(|r| r.id == id).cloned() else { return };
        if pick == CUSTOM_CHOICE {
            let f = ModalForm::new(A_FORM, &format!("Custom model id for {}", r.label)).text("Model id", "", "letters, digits and . _ - : / @ + [ ] only, e.g. claude-sonnet-5");
            self.fr.open_form(f, FormKind::ModelId(id));
            return;
        }
        let r2 = self.port.set_model(&id, &pick, false);
        if r2.is_ok() {
            self.port.audit("settings.agents", &format!("{id} model {pick}"));
        }
        match r2 {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn submit(&mut self, tag: FormKind, f: ModalForm) {
        match tag {
            FormKind::Key(id) => {
                let pick = self.options.get(f.choice_of(0)).cloned().unwrap_or_default();
                let name = (!pick.starts_with('(')).then_some(pick);
                let r = self.port.set_key(&id, name.as_deref());
                self.done(r);
            }
            FormKind::Model(id) => {
                let pick = f.choice_of(0);
                let r = self.rows.iter().find(|r| r.id == id).cloned();
                match r.and_then(|r| r.models.get(pick).cloned()) {
                    Some(m) => {
                        let r = self.port.set_model(&id, &m.id, false);
                        if r.is_ok() {
                            self.port.audit("settings.agents", &format!("{id} model {}", m.id));
                        }
                        match r {
                            Ok(m) => self.fr.ok(m),
                            Err(e) => self.fr.fail(e),
                        }
                        self.refresh();
                    }
                    None => {
                        let label = self.rows.iter().find(|r| r.id == id).map_or(id.clone(), |r| r.label.clone());
                        let f = ModalForm::new(A_FORM, &format!("Custom model id for {label}")).text("Model id", "", "letters, digits and . _ - : / @ + [ ] only, e.g. claude-sonnet-5");
                        self.fr.open_form(f, FormKind::ModelId(id));
                    }
                }
            }
            FormKind::ModelId(id) => {
                let m = f.value(0).trim().to_string();
                if !valid_model_id(&m) {
                    return self.fr.refuse(FormKind::ModelId(id), f, "A model id uses letters, digits and . _ - : / @ + [ ] only: no spaces, quotes or shell characters.");
                }
                match self.port.set_model(&id, &m, true) {
                    Ok(said) => {
                        self.port.audit("settings.agents", &format!("{id} model {m}"));
                        self.fr.ok(said);
                        self.refresh();
                    }
                    Err(e) => self.fr.refuse(FormKind::ModelId(id), f, &e),
                }
            }
            FormKind::Custom(editing) => {
                let d = CustomDraft { id: f.value(0).trim().to_string(), name: f.value(1).trim().to_string(), command: f.value(2).trim().to_string(), key_env: f.value(3).trim().to_string(), models_command: f.value(4).trim().to_string() };
                match self.port.save_custom(editing.as_deref(), &d) {
                    Ok(said) => {
                        self.port.audit("settings.agents", &said);
                        self.fr.ok(said);
                        self.refresh();
                    }
                    Err(e) => self.fr.refuse(FormKind::Custom(editing), f, &e),
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(t) = &self.testing {
            y = ink.para(c, 0.0, y, w, &format!("Working: {t}..."), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        y = ink.para(c, 0.0, y, w, "Coding agents you installed and signed into. They answer the chat next to the built-in models (Ctrl+P in the chat) and obey IYAKKI's approvals.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let sel = self.fr.sel.min(self.rows.len().saturating_sub(1));
        let rows = self.rows.clone();
        for (i, r) in rows.iter().enumerate() {
            let (chip, tone) = if !r.checked { ("checking...", Tone::Muted) } else if r.ready { ("ready", Tone::Good) } else if r.installed { ("sign in", Tone::Bad) } else { ("not installed", Tone::Bad) };
            let mut chips = vec![chip.to_string()];
            if r.default {
                chips.push("default".into());
            }
            if !r.shown {
                chips.push("hidden".into());
            }
            if r.pdf {
                chips.push("writes PDFs".into());
            }
            let sub = format!("{} \u{b7} model {} \u{b7} {} \u{b7} Auto {}{}", if r.version.is_empty() { "version unknown" } else { &r.version }, if r.model.is_empty() { "default" } else { &r.model }, r.mode, if r.auto { "allowed" } else { "off" }, if r.key { " \u{b7} API key from the vault" } else { "" });
            let id = self.fr.reg(Act::Row(i));
            y = ink.tap(c, 0.0, y, w, &format!("{} [{}]: {}", r.label, chips.join(", "), sub), tone, id, Some(i == sel));
        }
        if let Some(r) = rows.get(sel) {
            y += ink.m.gap(Space::Sm);
            let list = r.models.iter().map(|m| if m.id == r.model { format!("[{}]", m.label) } else { m.label.clone() }).collect::<Vec<_>>().join(" \u{b7} ");
            y = ink.para(c, 0.0, y, w, &format!("Models ({}, press m): {list}", r.models_source), TypeRole::Small, Tone::Text, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, &if r.fix.is_empty() { format!("{} is ready.", r.label) } else { r.fix.clone() }, TypeRole::Small, if r.ready { Tone::Good } else { Tone::Bad }, TextStyle::Regular);
            let who: Vec<String> = self.resume.iter().map(|id| rows.iter().find(|x| &x.id == id).map_or(id.clone(), |x| x.label.clone())).collect();
            y = ink.para(c, 0.0, y, w, &if who.is_empty() { "Resumes by itself after a restart: nobody (press s to let this agent; interrupted work waits for you on the Features screen).".to_string() } else { format!("Resumes by itself after a restart: {} (press s to change).", who.join(", ")) }, TypeRole::Small, Tone::Text, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, "Works in the workspace folder only; nothing outside it is shared. Raw kubectl, k3s, kubeadm and docker rm are refused: cluster work goes through IYAKKI's tools.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            let mode = if r.bridged {
                format!("IYAKKI's tools (board, deploy, k8s, history...) and its approvals are offered to it over a private local socket; every action is audited.{}", if r.copilot { " Its own write, shell and web tools are off. v: make it a read-only advisor." } else { "" })
            } else {
                format!("Advisor mode: it may read the workspace and answers in the chat; you apply any edits yourself. IYAKKI cannot hold it to an approval policy, so files it changes anyway are reported.{}", if r.copilot { " v: let it use IYAKKI's tools." } else { "" })
            };
            y = ink.para(c, 0.0, y, w, &mode, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, "Login (l) runs the vendor's own sign-in and shows its address, code and a QR code; Logout (o) signs out. IYAKKI never handles a password; an API key only comes from the vault, as an environment variable.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            if let Some(s) = &r.signin {
                let head = if s.signed_out { "Sign in first: " } else { "Sign-in: " };
                y = ink.para(c, 0.0, y, w, &format!("{head}{}", s.text), TypeRole::Body, if s.signed_out { Tone::Warn } else { Tone::Good }, TextStyle::Bold);
            }
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let sel_row = rows.get(sel);
        for (label, act, primary) in [
            ("Look again", Act::Check, false),
            ("Install", Act::Install, false),
            ("Login", Act::Login, true),
            ("Logout", Act::Logout, false),
            ("API key", Act::Key, false),
            ("Model", Act::Model, false),
            ("Auto", Act::Auto, false),
            ("Resume by itself", Act::Resume, false),
            ("Writes PDFs", Act::Pdf, false),
            ("Copilot advisor", Act::Advisor, false),
            ("Use for new chats", Act::Default, false),
            ("Built-in for new chats", Act::NoDefault, false),
            ("Hide or show", Act::Shown, false),
            ("Test", Act::Test, false),
            ("Add custom", Act::AddCustom, false),
            ("Edit custom", Act::EditCustom, false),
            ("Remove custom", Act::Remove, false),
        ] {
            if act == Act::Advisor && !sel_row.is_some_and(|r| r.copilot) {
                continue;
            }
            let id = self.fr.reg(act);
            b.push((label.into(), id, primary));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        y += ink.m.gap(Space::Md);
        match self.port.context() {
            Some(x) => {
                y = ink.para(c, 0.0, y, w, &format!("Project context of {} (shared with everyone who clones this project):", x.workspace), TypeRole::Body, Tone::Text, TextStyle::Bold);
                let ids = [self.fr.reg(Act::CtxAdd), self.fr.reg(Act::CtxShare)];
                let b = vec![(format!("c  Agents may add to the context: {}", x.agents_may_add), ids[0], false), (format!("g  Share with external agents via CLAUDE.md / AGENTS.md: {}", if x.share_external { "on" } else { "off" }), ids[1], false)];
                y = ink.buttons(c, 0.0, y, w, &b);
            }
            None => y = ink.para(c, 0.0, y, w, "Project context: open a workspace in the AI IDE to change its settings here (agents may add, share via CLAUDE.md / AGENTS.md).", TypeRole::Small, Tone::Muted, TextStyle::Regular),
        }
        y
    }
}

/// The checks the old page made of a typed model id.
pub fn valid_model_id(m: &str) -> bool {
    !m.is_empty() && m.len() <= 80 && m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '@' | '+' | '[' | ']'))
}

fn custom_form(c: &CustomDraft, editing: bool) -> ModalForm {
    ModalForm::new(A_FORM, if editing { "Edit the custom agent" } else { "Add a custom agent" })
        .text("Id", &c.id, "letters, digits, dashes; e.g. aider")
        .text("Name", &c.name, "shown in the model list")
        .text("Command", &c.command, "e.g. aider --yes --message {prompt}  (no {prompt}: the request goes to standard input)")
        .text("Key variable", &c.key_env, "optional, e.g. OPENAI_API_KEY (the key comes from the vault)")
        .text("Models command", &c.models_command, "optional: a command that prints its models, one per line (run only when you press Detect)")
}

impl SettingsPanel for AgentsPanel {
    fn id(&self) -> &'static str {
        "agents"
    }
    fn title(&self) -> String {
        "Agents".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "AgentsPort"
    }
    fn summary(&self) -> Option<String> {
        let r = self.port.agents();
        let ready = r.iter().filter(|a| a.ready).count();
        Some(format!("{ready} of {} agents ready", r.len()))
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
            "agents_status" => {
                let rows = self.port.agents();
                if rows.is_empty() {
                    return Ok("No coding agent is known.".into());
                }
                // never a key or its name: only whether one is set
                let lines: Vec<String> = rows
                    .iter()
                    .map(|r| {
                        let state = if !r.installed { "not installed" } else if r.ready { "ready" } else { "installed, not ready" };
                        format!("{}: {state}{}{}{}{}", r.label, if r.version.is_empty() { String::new() } else { format!(" {}", r.version) }, if r.model.is_empty() { String::new() } else { format!(", model {}", r.model) }, if r.auto { ", Auto on" } else { "" }, if r.default { ", the default" } else { "" })
                    })
                    .collect();
                Ok(lines.join("; "))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("agents_status", "List the coding agents: installed, version, signed in, model, mode, Auto and the default. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("agents_set", "Change one agent: model, Auto, default for new chats, shown or hidden. The person is asked first.", r#"{"type":"object","properties":{"agent":{"type":"string"},"setting":{"type":"string"},"value":{"type":"string"}},"required":["agent","setting"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.picker.is_open() {
            // the model chooser has the keys, the typing, the wheel and its own taps while it is open
            match ev {
                UiEvent::Key(k) => {
                    self.picker.key(*k);
                }
                UiEvent::Text(t) => self.picker.text(t),
                UiEvent::Wheel(d) => self.picker.wheel(*d),
                UiEvent::Action(a) => {
                    self.picker.action(*a);
                }
                _ => {}
            }
            self.take_model_pick();
            return Flow::Stay;
        }
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Tick => self.heartbeat(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(t, f) => self.submit(t, f),
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Char(c) => {
                        let a = match c {
                            'd' | 'r' => Act::Check,
                            'i' => Act::Install,
                            'k' => Act::Key,
                            'm' => Act::Model,
                            'a' => Act::Auto,
                            's' => Act::Resume,
                            'p' => Act::Pdf,
                            'v' => Act::Advisor,
                            'u' => Act::Default,
                            'U' => Act::NoDefault,
                            'x' => Act::Shown,
                            't' => Act::Test,
                            'n' => Act::AddCustom,
                            'e' => Act::EditCustom,
                            'R' => Act::Remove,
                            'l' => Act::Login,
                            'o' => Act::Logout,
                            'c' => Act::CtxAdd,
                            'g' => Act::CtxShare,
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
        if self.picker.is_open() {
            self.picker.draw(canvas, &th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0)));
            return;
        }
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
