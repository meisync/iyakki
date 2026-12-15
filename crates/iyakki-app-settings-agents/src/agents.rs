//! Settings -> Agents as a `SettingsPanel` (deep link `tab:agents`; administrators): Claude Code, GitHub Copilot and custom commands that can answer the chat next
//! to the built-in models. The page shows each one (installed, version, signed in, model, mode, Auto), installs with the exact command shown and asked first, picks
//! the API key from the vault by name, the model, Auto on or off (asked first), whether the agent writes PDFs itself, the default for new chats, hides it from the
//! model list, tests it (one tiny request, asked first, run by the port and polled), adds, edits and removes custom commands, starts the vendor's own sign-in or
//! sign-out, and switches the two project-context settings of the workspace last opened. IYAKKI never handles a vendor password.
//!
//! F-SDK-8631: the page is a grid of square TILES, one per agent account and an `Add account` tile: icon, name, ONE status chip (Ready, Not installed, Sign in
//! needed, Signing in, Problem ...) and ONE primary button; the details (sign-in, model, permissions, behaviour, the Copilot cloud route) are in the dialog a tile opens.
//! (Before it, F-SDK-9953 made one card per account: `docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md`.) F-SDK-9954: an install or a sign-in shows its phase on the card (read from the port's
//! job), and the card finds its next state by itself when the job ends.
//!
//! Keys: the arrows choose a tile, Enter does its button, Space opens its details (Esc closes them), Delete removes; `d` look again, `i` install, `k` API key, `m` model, `a` Auto, `s` resume by itself after a restart, `p` PDFs, `v` Copilot advisor, `u` use for new chats, `U` built-in model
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
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;

use crate::detail::{self, Btn, Detail, Sw};
use crate::tiles::{self, AgentState, Primary};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::modal::{Dialog, DialogMemory, DialogSize};
use iyakki_ui_sdk::statustile::{self, StatusTile, TileButton};
use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{valid_account_label, AgentRow, AgentsPort, CustomDraft, JobState, JobView, TestState};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "claude code copilot github coding agent cli codex gemini aider anthropic external install login api key auto approval account accounts add sign in";

const NO_ROW: &str = "No agent is selected.";
const ADMIN_ONLY: &str = "Only an administrator changes the agents.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT card.
    At(usize, Sub),
    /// `+ Add account`.
    Add,
    RemoveAccountYes,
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
    /// F-SDK-9957: start a chat with the account of this card (the shell opens the Chat on `account:<id>`).
    OpenChat,
    EditCustom,
    Remove,
    RemoveYes,
    Login,
    Logout,
    /// KI-3938: move a plain-file login into the person's vault (asked first).
    MoveLogin,
    MoveLoginYes,
    CtxAdd,
    CtxShare,
    /// F-SDK-9944: the mirror repository of the Copilot cloud route: the form, and clearing it.
    MirrorSet,
    MirrorClear,
}

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Open,
    Body,
    Switch,
    Install,
    CancelInstall,
    Login,
    CancelLogin,
    Logout,
    MoveLogin,
    Key,
    Model,
    Auto,
    Resume,
    Pdf,
    Advisor,
    Shown,
    Check,
    Test,
    EditCustom,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    /// F-SDK-9953: the kind and the label of a new account.
    Account,
    Key(String),
    ModelId(String),
    Custom(Option<String>),
    /// F-SDK-9944: OWNER/NAME of the private mirror.
    Mirror,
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
    /// F-SDK-9954: the install and sign-in jobs shown on the cards now: (agent id, is an install, the view). A finished job is not kept.
    jobs: Vec<(String, bool, JobView)>,
    /// The agent whose details dialog is open (by id), the scroll the dialog keeps between frames, and the columns of the grid as last drawn.
    detail: Option<String>,
    mem: DialogMemory,
    cols: usize,
    /// The agents whose install or sign-in job ended a moment ago: (id, heartbeats left). The tile says Checking until the row shows the result.
    settling: Vec<(String, bool, u8)>,
    /// The kinds an account can be added for, read when the form opens.
    kinds: Vec<(String, String)>,
}

/// F-SDK-8304: the id of the row that asks for a model id typed by the person.
const CUSTOM_CHOICE: &str = "custom-model-id";
const PICKER_BASE: u32 = 6_000;
/// The action numbers of the details dialog (its own: the backdrop, the buttons, the close box and the scroll bar).
const A_DET: u32 = 5_000;
/// How many heartbeats a finished job holds its tile at Checking.
const SETTLE_BEATS: u8 = 30;

impl AgentsPanel {
    pub fn new(port: Box<dyn AgentsPort>) -> AgentsPanel {
        let mut p = AgentsPanel { port, fr: Frame::new(), rows: Vec::new(), target: None, options: Vec::new(), testing: None, resume: Vec::new(), picker: { let mut p = iyakki_ui_sdk::modelpicker::ModelPicker::new(PICKER_BASE); p.set_caller("settings-agents", "this_session"); p }, picking: None, jobs: Vec::new(), detail: None, mem: DialogMemory::new(), cols: 2, settling: Vec::new(), kinds: Vec::new() };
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
        self.fr.clamp_sel(self.rows.len() + 1);
        self.read_jobs();
        self.settle_clear();
        if self.detail.as_ref().is_some_and(|d| !self.rows.iter().any(|r| &r.id == d)) {
            self.detail = None;
        }
    }

    /// F-SDK-9954: read every agent's install and sign-in job. A job that was running and is now done (or gone) makes the page look again by itself and say
    /// what happened, so nobody has to press Look again; a failed job stays on its card until it is tried again.
    fn read_jobs(&mut self) {
        let mut now: Vec<(String, bool, JobView)> = Vec::new();
        let mut finished: Vec<(String, bool)> = Vec::new();
        for r in &self.rows {
            for install in [true, false] {
                let v = if install { self.port.install_job(&r.id) } else { self.port.login_job(&r.id) };
                match v {
                    Some(v) if v.state == JobState::Done => finished.push((r.id.clone(), install)),
                    Some(v) => now.push((r.id.clone(), install, v)),
                    None => {}
                }
            }
        }
        for (id, install, v) in &self.jobs {
            if v.state == JobState::Running && !now.iter().any(|n| &n.0 == id && n.1 == *install) && !finished.contains(&(id.clone(), *install)) {
                finished.push((id.clone(), *install));
            }
        }
        self.jobs = now;
        if finished.is_empty() {
            return;
        }
        self.port.check();
        self.rows = self.port.agents();
        for (id, install) in &finished {
            self.settling.retain(|x| &x.0 != id);
            self.settling.push((id.clone(), *install, SETTLE_BEATS));
        }
        self.settle_clear();
        for (id, install) in finished {
            let Some(r) = self.rows.iter().find(|r| r.id == id) else { continue };
            let name = card_name(&self.rows, r);
            if install && r.installed {
                self.fr.ok(format!("{name} is installed. Sign in next."));
            } else if !install && r.ready {
                self.fr.ok(format!("{name} is signed in."));
            }
        }
    }

    /// A settling agent whose row now shows the result is done settling: an install shows as installed, a sign-in as no longer signed out or looked up.
    fn settle_clear(&mut self) {
        let rows = &self.rows;
        self.settling.retain(|(id, install, _)| !rows.iter().find(|r| &r.id == id).is_some_and(|r| if *install { r.installed } else { r.installed && !matches!(tiles::signin_kind(r), tiles::SignInKind::Out | tiles::SignInKind::Looking) }));
    }

    /// One heartbeat of the settling countdown: a result that never shows up stops holding the tile at Checking.
    fn settle_beat(&mut self) {
        self.settling.retain_mut(|x| {
            x.2 = x.2.saturating_sub(1);
            x.2 > 0
        });
    }

    fn job(&self, id: &str, install: bool) -> Option<&JobView> {
        self.jobs.iter().find(|j| j.0 == id && j.1 == install).map(|j| &j.2)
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
        self.settle_beat();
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

    /// A key the page may use (Esc is handled by the caller). The arrows choose a tile, Enter does its button, Space opens its details.
    fn key(&mut self, k: UiKey) {
        let n = self.rows.len() + 1;
        let cols = self.cols.max(1) as i32;
        let open = self.detail.is_some();
        match k {
            UiKey::Left if !open => self.fr.move_sel(-1, n),
            UiKey::Right if !open => self.fr.move_sel(1, n),
            UiKey::Up if !open => self.fr.move_sel(-cols, n),
            UiKey::Down if !open => self.fr.move_sel(cols, n),
            UiKey::Up | UiKey::Down if open => {
                self.mem.wheel(if k == UiKey::Up { 1 } else { -1 });
            }
            UiKey::Delete => self.act(Act::Remove),
            UiKey::Char(' ') => {
                let i = self.fr.sel;
                if i < self.rows.len() {
                    self.at(i, Sub::Body)
                } else {
                    self.act(Act::Add)
                }
            }
            UiKey::Enter => {
                // the one button of the chosen tile
                let i = self.fr.sel;
                let Some(r) = self.rows.get(i).cloned() else { return self.act(Act::Add) };
                let sub = self.primary_of(&r).map_or(Sub::Body, Self::primary_sub);
                self.at(i, sub)
            }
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
                    'n' => Act::Add,
                    'e' => Act::EditCustom,
                    'R' => Act::Remove,
                    'l' => Act::Login,
                    'o' => Act::Logout,
                    'V' => Act::MoveLogin,
                    'c' => Act::CtxAdd,
                    'g' => Act::CtxShare,
                    _ => return,
                };
                self.act(a);
            }
            other => self.fr.scroll_key(other),
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::At(i, sub) = a {
            return self.at(i, sub);
        }
        // the sign-in and the project context are the person's own, not an administrator's setting
        match a {
            Act::Login | Act::Logout => {
                let Some(r) = self.row() else { return };
                let res = self.port.login(&r.id, a == Act::Logout);
                if res.is_ok() {
                    self.port.audit(if a == Act::Logout { "agents.logout" } else { "agents.login" }, &r.id);
                }
                match res {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
                return;
            }
            // KI-3938: the person's own login moves from a plain file into their vault, on their yes (the migration card)
            Act::MoveLogin => {
                let Some(r) = self.row() else { return };
                if r.custom {
                    return self.fr.fail("A custom agent keeps no login of IYAKKI's to move.");
                }
                self.target = Some(r.id.clone());
                self.fr.ask(Act::MoveLoginYes, "Move login", &format!("Move the {} login out of the plain file in your home folder into your vault? IYAKKI then hands it to {} only for the run that needs it. Your vault must be unlocked.", r.label, r.label), "Move", false);
                return;
            }
            Act::MoveLoginYes => {
                let Some(id) = self.target.take() else { return };
                self.port.audit("agents.login.move", &id);
                match self.port.login_move(&id) {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
                return;
            }
            Act::MirrorSet => {
                let f = ModalForm::new(A_FORM, "Mirror repository").text("Repository", &self.port.mirror(), "OWNER/NAME of your private GitHub repository");
                self.fr.open_form(f, FormKind::Mirror);
                return;
            }
            Act::MirrorClear => {
                let r = self.port.set_mirror("");
                if r.is_ok() {
                    self.port.audit("agents.mirror", "cleared");
                }
                self.done(r);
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
            Act::Add => self.open_add(),
            Act::RemoveAccountYes => {
                let Some(id) = self.target.take() else { return };
                let r = self.port.remove_account(&id);
                self.done(r);
            }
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
                    return self.fr.fail(format!("{label} is a command you installed yourself; install it the vendor's way, then look again."));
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
                Err(_) => self.fr.fail("The system vault is locked or empty. Add the key to the system vault first (open the Vault page)."),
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
            Act::OpenChat => {
                if let Err(e) = self.open_chat_check(&r) {
                    return self.fr.fail(e);
                }
                self.fr.request(Open::App("chat".into(), format!("account:{}", r.id)));
            }
            Act::EditCustom => match r.custom.then(|| self.port.custom(r.id.trim_start_matches("custom:"))).flatten() {
                Some(c) => self.fr.open_form(custom_form(&c, true), FormKind::Custom(Some(c.id))),
                None => self.fr.fail("Only a custom agent has a command to edit; use m for the model, k for the key."),
            },
            Act::Remove => {
                if !r.custom && r.account != "default" {
                    self.target = Some(r.id.clone());
                    let name = card_name(&self.rows, &r);
                    return self.fr.ask(Act::RemoveAccountYes, "Remove account", &format!("Remove the account \u{201c}{}\u{201d} of {label}? Its login leaves your vault and its run folder is deleted ({name}).", r.account), "Remove", true);
                }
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

    /// A control of the card at index `i`: it acts on that card (the card becomes the chosen one first).
    fn at(&mut self, i: usize, sub: Sub) {
        self.fr.sel = i.min(self.rows.len().saturating_sub(1));
        let Some(r) = self.rows.get(self.fr.sel).cloned() else { return };
        let a = match sub {
            Sub::Body => {
                self.detail = if self.detail.as_deref() == Some(r.id.as_str()) { None } else { Some(r.id.clone()) };
                return;
            }
            Sub::Switch => {
                if r.default {
                    Act::NoDefault
                } else {
                    Act::Default
                }
            }
            Sub::CancelInstall | Sub::CancelLogin => {
                if !self.admin_for_cancel(sub) {
                    return;
                }
                let install = sub == Sub::CancelInstall;
                let res = if install { self.port.cancel_install(&r.id) } else { self.port.cancel_login(&r.id) };
                if res.is_ok() {
                    self.port.audit(if install { "agents.install.cancel" } else { "agents.login.cancel" }, &r.id);
                    // a job the person stopped has no result to wait for: forget it before the next look
                    self.jobs.retain(|j| !(j.0 == r.id && j.1 == install));
                }
                match res {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                }
                self.refresh();
                return;
            }
            Sub::Install => Act::Install,
            Sub::Login => Act::Login,
            Sub::Logout => Act::Logout,
            Sub::MoveLogin => Act::MoveLogin,
            Sub::Key => Act::Key,
            Sub::Model => Act::Model,
            Sub::Auto => Act::Auto,
            Sub::Resume => Act::Resume,
            Sub::Pdf => Act::Pdf,
            Sub::Advisor => Act::Advisor,
            Sub::Shown => Act::Shown,
            Sub::Check => Act::Check,
            Sub::Test => Act::Test,
            Sub::Open => Act::OpenChat,
            Sub::EditCustom => Act::EditCustom,
            Sub::Remove => Act::Remove,
        };
        self.act(a);
    }

    /// Cancelling an install is an administrator's; cancelling the person's own sign-in is theirs.
    fn admin_for_cancel(&mut self, sub: Sub) -> bool {
        sub == Sub::CancelLogin || self.admin()
    }

    /// F-SDK-9953: `+ Add account`: the kind, then a label.
    fn open_add(&mut self) {
        self.kinds = self.port.account_kinds();
        let mut names: Vec<String> = self.kinds.iter().map(|k| k.1.clone()).collect();
        names.push("A command of your own".into());
        let view: Vec<&str> = names.iter().map(String::as_str).collect();
        let f = ModalForm::new(A_FORM, "Add an account").choice("Agent", &view, 0, "").text("Label", "", "lowercase letters, digits, - and _ (up to 28); not needed for a command of your own");
        self.fr.open_form(f, FormKind::Account);
    }

    fn submit_account(&mut self, f: ModalForm) {
        let pick = f.choice_of(0);
        let Some((kind, kname)) = self.kinds.get(pick).cloned() else {
            // the last choice: a command of the person's own, the old custom form
            self.fr.open_form(custom_form(&CustomDraft::default(), false), FormKind::Custom(None));
            return;
        };
        let label = f.value(1).trim().to_string();
        if let Err(e) = valid_account_label(&label) {
            return self.fr.refuse(FormKind::Account, f, &e);
        }
        match self.port.add_account(&kind, &label) {
            Ok(said) => {
                self.port.audit("settings.agents", &format!("{said} ({kname})"));
                self.refresh();
                let id = format!("{kind}@{label}");
                match self.port.login(&id, false) {
                    Ok(_) => {
                        self.port.audit("agents.login", &id);
                        self.fr.ok(format!("{said} Its sign-in is starting."));
                    }
                    Err(e) => self.fr.ok(format!("{said} {e}")),
                }
                self.refresh();
            }
            Err(e) => self.fr.refuse(FormKind::Account, f, &e),
        }
    }

    /// F-SDK-8304: a pick of the chooser is the same change the old form made: the model is set for the agent and audited, or the form for a typed id opens.
    fn take_model_pick(&mut self) {
        use iyakki_ui_sdk::modelpicker::Pick;
        let Some(Pick::Choice(pick) | Pick::Model(pick)) = self.picker.take_pick() else { return };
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
            FormKind::Account => self.submit_account(f),
            FormKind::Key(id) => {
                let pick = self.options.get(f.choice_of(0)).cloned().unwrap_or_default();
                let name = (!pick.starts_with('(')).then_some(pick);
                let r = self.port.set_key(&id, name.as_deref());
                self.done(r);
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
            FormKind::Mirror => {
                let repo = f.value(0).trim().to_string();
                match self.port.set_mirror(&repo) {
                    Ok(said) => {
                        self.port.audit("agents.mirror", if repo.is_empty() { "cleared" } else { "set" });
                        self.fr.ok(said);
                        self.refresh();
                    }
                    Err(e) => self.fr.refuse(FormKind::Mirror, f, &e),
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

    /// F-SDK-9957: whether a chat can start with this account now; the refusal is the sentence.
    fn open_chat_check(&self, r: &AgentRow) -> Result<(), String> {
        let name = card_name(&self.rows, r);
        if r.custom {
            return Err(format!("{name} is a command of your own; the chat does not start one."));
        }
        if !r.installed {
            return Err(format!("{name} is not installed yet. Install it first."));
        }
        if r.signin.as_ref().is_some_and(|s| s.signed_out) {
            return Err(format!("Sign in to {name} first."));
        }
        Ok(())
    }

    /// The one state of an agent now: from its row, its jobs, where its login is kept and whether a job just ended.
    fn state(&self, r: &AgentRow) -> AgentState {
        let stored = self.port.login_storage().into_iter().find(|x| x.0 == r.id).map(|x| x.1);
        tiles::state_of(r, self.job(&r.id, true), self.job(&r.id, false), stored.as_deref(), self.settling.iter().any(|x| x.0 == r.id))
    }

    /// The button of a tile (or of the Enter key) as a control of the card at `i`.
    fn primary_sub(p: Primary) -> Sub {
        match p {
            Primary::Install | Primary::TryInstall => Sub::Install,
            Primary::SignIn | Primary::TrySignIn => Sub::Login,
            Primary::CancelInstall => Sub::CancelInstall,
            Primary::CancelSignIn => Sub::CancelLogin,
            Primary::Open => Sub::Open,
            Primary::Test => Sub::Test,
            Primary::Details => Sub::Body,
        }
    }

    fn primary_of(&self, r: &AgentRow) -> Option<Primary> {
        self.state(r).primary(r.cli.is_some() && !r.custom, self.open_chat_check(r).is_ok())
    }

    /// The short line under the state in the dialog: what it means or what happened.
    fn hint(&self, r: &AgentRow, st: &AgentState) -> String {
        let vendor = vendor_of(&r.id);
        let install = self.job(&r.id, true);
        let login = self.job(&r.id, false);
        match st {
            AgentState::Checking => "Looking at it...".to_string(),
            AgentState::NotInstalled => format!("Install {} to use it in the chat.", r.label),
            AgentState::Installing(_) => install.map_or(String::new(), |v| format!("{}...", v.phase)),
            AgentState::SignInNeeded => format!("Sign in opens the page of {vendor}. The login stays in your vault."),
            AgentState::SigningIn(_) => login.map_or(String::new(), |v| format!("{}{}", v.line, v.code.as_ref().map_or(String::new(), |c| format!(". Code to enter: {c}")))),
            AgentState::Ready => match r.signin.as_ref().filter(|_| tiles::signin_kind(r) == tiles::SignInKind::In).map(|s| s.text.as_str()) {
                Some(t) => sentence(t),
                None => "Sign-in cannot be read from here. Test it to be sure.".to_string(),
            },
            AgentState::Problem { why, retry: Some(tiles::Retry::Install) } => format!("{why} The whole log is in the Installs list beside the clock (Log)."),
            AgentState::Problem { why, .. } => why.clone(),
        }
    }

    /// Everything the dialog shows about the agent at index `i`; each control gets its action from the frame.
    fn detail_of(&mut self, i: usize, r: &AgentRow) -> Detail {
        let name = card_name(&self.rows, r);
        let st = self.state(r);
        let hint = self.hint(r, &st);
        let reg = |s: &mut Self, sub: Sub| s.fr.reg(Act::At(i, sub));
        let mut sign: Vec<Btn> = Vec::new();
        match &st {
            AgentState::Installing(_) => sign.push(Btn::new("Cancel", reg(self, Sub::CancelInstall))),
            AgentState::SigningIn(_) => sign.push(Btn::new("Cancel", reg(self, Sub::CancelLogin))),
            _ => {
                if st.shows_install() && r.cli.is_some() {
                    sign.push(Btn::new(if matches!(st, AgentState::NotInstalled) { "Install" } else { "Try again" }, reg(self, Sub::Install)).primary());
                }
                if st.shows_sign_in() {
                    sign.push(Btn::new(if matches!(st, AgentState::SignInNeeded) { "Sign in" } else { "Try again" }, reg(self, Sub::Login)).primary());
                }
                if st.shows_sign_out() && !r.custom {
                    sign.push(Btn::new("Sign out", reg(self, Sub::Logout)));
                }
            }
        }
        if r.installed && !r.custom {
            sign.push(Btn::new("Use an API key", reg(self, Sub::Key)));
            if self.port.login_storage().iter().any(|x| x.0 == r.id && x.1.contains("plain file")) {
                sign.push(Btn::new("Move login to vault", reg(self, Sub::MoveLogin)));
            }
        }
        let model = if r.model.is_empty() { "the agent's own choice".to_string() } else { r.model.clone() };
        let model_btn = Some(Btn::new("Choose model", reg(self, Sub::Model)));
        let mut switches = vec![Sw { title: "Use for new chats".into(), on: r.default, action: reg(self, Sub::Switch) }, Sw { title: "Auto approvals".into(), on: r.auto, action: reg(self, Sub::Auto) }, Sw { title: "Resume after restart".into(), on: self.resume.contains(&r.id), action: reg(self, Sub::Resume) }, Sw { title: "Writes PDFs".into(), on: r.pdf, action: reg(self, Sub::Pdf) }];
        if r.copilot {
            switches.push(Sw { title: "Copilot advisor".into(), on: !r.bridged, action: reg(self, Sub::Advisor) });
        }
        if !r.custom {
            switches.push(Sw { title: "Shown in the model list".into(), on: r.shown, action: reg(self, Sub::Shown) });
        }
        let cloud = r.copilot.then(|| {
            let mirror = self.port.mirror();
            let line = if mirror.is_empty() { "No mirror repository: the cloud route is off.".to_string() } else { format!("The cloud agent works on your private mirror {mirror}.") };
            let mut b = vec![Btn::new("Set mirror repository", self.fr.reg(Act::MirrorSet))];
            if !mirror.is_empty() {
                b.push(Btn::new("Clear mirror repository", self.fr.reg(Act::MirrorClear)));
            }
            (line, b)
        });
        let mut output: Vec<String> = Vec::new();
        for job in [self.job(&r.id, true), self.job(&r.id, false)].into_iter().flatten() {
            let n = job.tail.len();
            output.extend(job.tail[n.saturating_sub(3)..].iter().cloned());
        }
        let mut actions: Vec<Btn> = Vec::new();
        if r.installed {
            actions.push(Btn::new("Test", reg(self, Sub::Test)));
        }
        if self.open_chat_check(r).is_ok() {
            actions.push(Btn::new("Open", reg(self, Sub::Open)));
        }
        actions.push(Btn::new("Look again", reg(self, Sub::Check)));
        if r.custom {
            actions.push(Btn::new("Edit command", reg(self, Sub::EditCustom)));
        }
        if r.custom || r.account != "default" {
            actions.push(Btn::new("Remove account", reg(self, Sub::Remove)).danger());
        }
        Detail { name, state: st, hint, version: r.version.clone(), sign, model, model_btn, mode: r.mode.clone(), bridged: r.bridged, copilot_tools_off: r.copilot, switches, cloud, output, actions }
    }

    /// The dialog of the agent whose details are open, over the page.
    fn draw_detail(&mut self, canvas: &mut dyn Canvas, th: &iyakki_ui_sdk::theme::Theme, m: &iyakki_ui_sdk::size::Metrics, now_ms: u64) {
        let Some(id) = self.detail.clone() else { return };
        let Some(i) = self.rows.iter().position(|r| r.id == id) else { return };
        let r = self.rows[i].clone();
        let d = self.detail_of(i, &r);
        let title = d.name.clone();
        let (w, h) = canvas.size();
        let footer = Footer::Custom(vec![FooterButton::new("Close", "close", FooterRole::Primary).with_key_hint("Esc")]);
        let dlg = Dialog::with_footer(A_DET, &title, footer).size(DialogSize::Large).custom(move |c, th, m, r| detail::draw_body(c, th, m, r.w, &d)).remember(&self.mem);
        // until the body has been drawn once it is taken to be this tall (the first frame)
        self.mem.body_size_hint(h * 0.6);
        dlg.run(now_ms);
        dlg.draw(canvas, th, m, Rect::new(0.0, 0.0, w, h));
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(t) = &self.testing {
            y = ink.para(c, 0.0, y, w, &format!("Working: {t}..."), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        y = ink.para(c, 0.0, y, w, "Coding agents for the chat. Tap a tile for details.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let rows = self.rows.clone();
        struct T {
            name: String,
            icon: &'static str,
            state: AgentState,
            open: u32,
            primary: Option<(&'static str, String, u32)>,
        }
        let mut data: Vec<T> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let name = card_name(&self.rows, r);
            let state = self.state(r);
            let open = self.fr.reg(Act::At(i, Sub::Body));
            let primary = state.primary(r.cli.is_some() && !r.custom, self.open_chat_check(r).is_ok()).map(|p| (p.label(), tiles::control_name(p.label(), &name), self.fr.reg(Act::At(i, Self::primary_sub(p)))));
            data.push(T { name, icon: tiles::icon_of(r), state, open, primary });
        }
        let add = self.fr.reg(Act::Add);
        let add_name = "Add account".to_string();
        let sel = self.fr.sel;
        let mut tiles_v: Vec<StatusTile> = data
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut s = StatusTile::new(&t.name, t.state.word(), t.state.tone(), t.open);
                s.icon = t.icon;
                s.progress = t.state.progress();
                s.cursor = i == sel;
                s.primary = t.primary.as_ref().map(|(l, n, a)| TileButton { label: l, name: n, action: *a, filled: matches!(t.state, AgentState::NotInstalled | AgentState::SignInNeeded) });
                s
            })
            .collect();
        let mut at = StatusTile::new("Add account", "", iyakki_ui_sdk::cards::Tone::Neutral, add);
        at.icon = "plus";
        at.open_name = &add_name;
        at.cursor = sel == rows.len();
        tiles_v.push(at);
        self.cols = statustile::status_cols(ink.m, w);
        y += statustile::status_grid(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &tiles_v);
        y += ink.m.gap(Space::Md);
        match self.port.context() {
            Some(x) => {
                y = ink.para(c, 0.0, y, w, &format!("Project context of {}", x.workspace), TypeRole::Body, Tone::Text, TextStyle::Bold);
                let ids = [self.fr.reg(Act::CtxAdd), self.fr.reg(Act::CtxShare)];
                let b = vec![(format!("Agents may add to the context: {}", x.agents_may_add), ids[0], false), (format!("Share via CLAUDE.md / AGENTS.md: {}", if x.share_external { "on" } else { "off" }), ids[1], false)];
                y = ink.buttons(c, 0.0, y, w, &b);
            }
            None => y = ink.para(c, 0.0, y, w, "Open a workspace in the AI IDE to change its context settings.", TypeRole::Small, Tone::Muted, TextStyle::Regular),
        }
        y
    }
}

/// The name of a card: the agent, and the account when the kind has more than one or the account is not the default.
fn card_name(rows: &[AgentRow], r: &AgentRow) -> String {
    let same = rows.iter().filter(|x| !x.custom && kind_of(&x.id) == kind_of(&r.id)).count();
    if r.custom || (r.account == "default" && same <= 1) {
        r.label.clone()
    } else {
        format!("{} \u{b7} {}", r.label, r.account)
    }
}

/// The kind of an agent id: `claude-code@work` is `claude-code`.
fn kind_of(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}

/// Whose sign-in page opens.
fn vendor_of(id: &str) -> &'static str {
    match kind_of(id) {
        "claude-code" => "Anthropic",
        "copilot" | "github-copilot" => "GitHub",
        _ => "the vendor",
    }
}

/// The first letter in capitals ("signed in as maria" is "Signed in as maria").
fn sentence(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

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
        let stored = self.port.login_storage();
        let ready = r.iter().filter(|a| tiles::state_of(a, None, None, stored.iter().find(|x| x.0 == a.id).map(|x| x.1.as_str()), false) == AgentState::Ready).count();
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
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "agents_status" => {
                let a = Args::parse(args_json)?;
                let all = self.port.agents();
                // F-SDK-9958: an optional account narrows the list to that account of every agent
                let want = a.str("account").map(str::trim).filter(|x| !x.is_empty());
                let rows: Vec<AgentRow> = all.iter().filter(|r| want.is_none_or(|w| r.account == w)).cloned().collect();
                if rows.is_empty() {
                    return Ok(match want {
                        Some(w) => format!("No account {w} of a coding agent is known."),
                        None => "No coding agent is known.".into(),
                    });
                }
                // never a key or its name: only whether one is set
                let stored = self.port.login_storage();
                let lines: Vec<String> = rows
                    .iter()
                    .map(|r| {
                        let state = tiles::state_of(r, self.port.install_job(&r.id).as_ref(), self.port.login_job(&r.id).as_ref(), stored.iter().find(|x| x.0 == r.id).map(|x| x.1.as_str()), false).sentence();
                        format!("{}: {state}{}{}{}{}", card_name(&all, r), if r.version.is_empty() { String::new() } else { format!(" {}", r.version) }, if r.model.is_empty() { String::new() } else { format!(", model {}", r.model) }, if r.auto { ", Auto on" } else { "" }, if r.default { ", the default" } else { "" })
                    })
                    .collect();
                Ok(lines.join("; "))
            }
            // KI-3938: where each login is kept (never a token, never the path of a file)
            "agents_login_status" => {
                let a = Args::parse(args_json)?;
                // F-SDK-9958: another account keeps its login in its own folder and its own vault entry (the entry's NAME is said, never a value)
                if let Some(acc) = a.str("account").map(str::trim).filter(|x| !x.is_empty() && *x != "default") {
                    let rows = self.port.agents();
                    let Some(r) = rows.iter().find(|r| r.account == acc && !r.custom) else { return Ok(format!("No account {acc} of a coding agent is known.")) };
                    let kind = if kind_of(&r.id).contains("copilot") { "copilot" } else { kind_of(&r.id) };
                    return Ok(format!("{} \u{b7} {acc}: the login is kept in the account's own folder and in the vault entry cloud/agents/{kind}/{acc}.", r.label));
                }
                let rows = self.port.login_storage();
                if rows.is_empty() {
                    return Ok("No login of Claude Code or GitHub Copilot is known on this system.".into());
                }
                Ok(rows.into_iter().map(|(_, words)| words).collect::<Vec<_>>().join("; "))
            }
            // the card the person answers is the ask of this tool: a yes moves the login, nothing is read back
            "agents_login_move" => {
                let a = login_agent_arg(args_json)?;
                if Args::parse(args_json)?.str("account").map(str::trim).is_some_and(|x| !x.is_empty() && x != "default") {
                    return Err("Only the default account's plain-file login can be moved into the vault; another account signs in under its own folder.".into());
                }
                self.port.audit("agents.login.move", &a);
                self.port.login_move(&a)
            }
            // F-SDK-9958: several accounts of one agent kind. Each change asked first (the tool asks) and audited by names.
            "agents_account_add" => {
                let a = Args::parse(args_json)?;
                let kind = a.str("kind").unwrap_or("").trim().to_string();
                let label = a.str("label").unwrap_or("").trim().to_string();
                if !self.port.account_kinds().iter().any(|k| k.0 == kind) {
                    return Err("Say the agent kind: claude-code or copilot.".into());
                }
                valid_account_label(&label)?;
                let said = self.port.add_account(&kind, &label)?;
                self.port.audit("agents.account.add", &format!("{kind} {label}"));
                Ok(said)
            }
            "agents_account_remove" => {
                let id = Args::parse(args_json)?.str("id").unwrap_or("").trim().to_string();
                if !id.contains('@') {
                    return Err("Say the account as kind@label, for example claude-code@work. The default account stays.".into());
                }
                let said = self.port.remove_account(&id)?;
                self.port.audit("agents.account.remove", &id);
                Ok(said)
            }
            // F-SDK-9957: the Open button of a card; it changes nothing, the chat asks for whatever the run does
            "agents_account_open" => {
                let id = Args::parse(args_json)?.str("id").unwrap_or("").trim().to_string();
                let Some(r) = self.port.agents().into_iter().find(|r| r.id == id) else {
                    return Err("That account is not there. Say it as kind or kind@label.".into());
                };
                self.open_chat_check(&r)?;
                self.fr.request(Open::App("chat".into(), format!("account:{}", r.id)));
                Ok(format!("Opening a chat with {}.", card_name(&self.rows, &r)))
            }
            "agents_default_set" => {
                let id = Args::parse(args_json)?.str("id").unwrap_or("").trim().to_string();
                if !self.port.agents().iter().any(|r| r.id == id) {
                    return Err("That account is not there. Say it as kind or kind@label.".into());
                }
                let said = self.port.set_default(Some(&id))?;
                self.port.audit("agents.default", &id);
                Ok(said)
            }
            // F-SDK-9958: one setting of one account (the account is optional, `default` when absent)
            "agents_set" => {
                let a = Args::parse(args_json)?;
                let agent = a.str("agent").unwrap_or("").trim().to_string();
                let acc = a.str("account").map(str::trim).filter(|x| !x.is_empty()).unwrap_or("default").to_string();
                let rows = self.port.agents();
                let row = rows.iter().find(|r| (r.id == agent || kind_of(&r.id) == agent || (agent == "copilot" && r.id.contains("copilot"))) && r.account == acc).ok_or_else(|| format!("No account {acc} of {agent} is known."))?;
                let value = a.str("value").unwrap_or("").trim().to_string();
                let on = || match value.as_str() {
                    "on" | "true" | "yes" => Ok(true),
                    "off" | "false" | "no" => Ok(false),
                    _ => Err("Say the value as on or off.".to_string()),
                };
                let setting = a.str("setting").unwrap_or("");
                let said = match setting {
                    "model" => self.port.set_model(&row.id, &value, false)?,
                    "auto" => self.port.set_auto(&row.id, on()?)?,
                    "default" => self.port.set_default(if on()? { Some(&row.id) } else { None })?,
                    "shown" => self.port.set_shown(&row.id, on()?)?,
                    _ => return Err("Say the setting: model, auto, default or shown.".into()),
                };
                self.port.audit("agents.set", &format!("{} {setting} {value}", row.id));
                Ok(said)
            }
            // F-SDK-9956: the install and sign-in progress in words (the one-time code is on the person's screen, never in chat)
            "agents_job_status" => {
                let mut said = Vec::new();
                for r in self.port.agents() {
                    let name = card_name(&self.rows, &r);
                    for (install, what) in [(true, "install"), (false, "sign-in")] {
                        let v = if install { self.port.install_job(&r.id) } else { self.port.login_job(&r.id) };
                        let Some(v) = v else { continue };
                        said.push(match &v.state {
                            JobState::Running => format!("{name}: {what} running, {}{}", v.phase, v.percent.map(|p| format!(" ({p}%)")).unwrap_or_default()),
                            JobState::Done => format!("{name}: {what} finished"),
                            JobState::Failed(why) => format!("{name}: {what} failed: {why}"),
                        });
                    }
                }
                Ok(if said.is_empty() { "No install or sign-in is running.".to_string() } else { said.join("; ") })
            }
            // F-SDK-9956: stop an install or a sign-in; the person is asked first (the tool asks), the same stop as the card's Cancel
            "agents_job_stop" => {
                let a = Args::parse(args_json)?;
                let id = a.str("agent").unwrap_or("").trim().to_string();
                let rows = self.port.agents();
                let row = rows.iter().find(|r| r.id == id || (id == "copilot" && r.id.contains("copilot"))).ok_or("Say the agent: claude-code or github-copilot.")?;
                let install = match a.str("what").unwrap_or("") {
                    "install" => true,
                    "sign-in" | "login" => false,
                    _ => return Err("Say what to stop: install or sign-in.".into()),
                };
                if install && !self.port.is_admin() {
                    return Err("Only an administrator can stop an install.".into());
                }
                let res = if install { self.port.cancel_install(&row.id) } else { self.port.cancel_login(&row.id) };
                if res.is_ok() {
                    self.port.audit(if install { "agents.install.cancel" } else { "agents.login.cancel" }, &row.id);
                    self.jobs.retain(|j| !(j.0 == row.id && j.1 == install));
                }
                res
            }
            // F-SDK-5950: the private mirror the Copilot cloud agent works on (the setting agent.mirror_repo)
            "agents_mirror_status" => {
                let m = self.port.mirror();
                Ok(if m.is_empty() { "No mirror repository is set, so the Copilot cloud route is off. Set one with agents_mirror_set (OWNER/NAME of your private repository).".to_string() } else { format!("The Copilot cloud agent works on your private mirror {m}.") })
            }
            "agents_mirror_set" => {
                let a = Args::parse(args_json)?;
                let repo = a.str("repo").unwrap_or("").trim().to_string();
                self.port.audit("agents.mirror", if repo.is_empty() { "cleared" } else { "set" });
                self.port.set_mirror(&repo)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("agents_status", "List the coding agents: installed, version, signed in, model, mode, Auto and the default. An optional account (default: every account) narrows it. Changes nothing.", r#"{"type":"object","properties":{"account":{"type":"string"}}}"#, false),
            ToolSpec::new("agents_set", "Change one agent: model, Auto, default for new chats, shown or hidden. The person is asked first.", r#"{"type":"object","properties":{"agent":{"type":"string"},"account":{"type":"string"},"setting":{"type":"string"},"value":{"type":"string"}},"required":["agent","setting"]}"#, true),
            ToolSpec::new("agents_login_status", "Say where the Claude Code and GitHub Copilot logins are kept: in the vault, in a plain file, or none. An optional account names another account of the agent. Changes nothing and shows no token.", r#"{"type":"object","properties":{"account":{"type":"string"}}}"#, false),
            ToolSpec::new("agents_job_status", "Say how an install or a sign-in of a coding agent is going (phase and percent). Changes nothing and never says the one-time code.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("agents_job_stop", "Stop a running install or sign-in of a coding agent (agent: claude-code or github-copilot; what: install or sign-in). The person is asked first.", r#"{"type":"object","properties":{"agent":{"type":"string"},"what":{"type":"string"}},"required":["agent","what"]}"#, true),
            ToolSpec::new("agents_mirror_status", "Say which private GitHub repository (the mirror) the Copilot cloud agent works on, or that none is set. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("agents_mirror_set", "Set (or clear, with an empty value) the private mirror repository OWNER/NAME of the Copilot cloud agent. The person is asked first.", r#"{"type":"object","properties":{"repo":{"type":"string"}},"required":["repo"]}"#, true),
            ToolSpec::new("agents_login_move", "Move the plain-file login of one agent (claude-code or copilot) into the person's vault and remove the plain file. The person is asked first; the vault must be unlocked.", r#"{"type":"object","properties":{"agent":{"type":"string"},"account":{"type":"string"}},"required":["agent"]}"#, true),
            ToolSpec::new("agents_account_add", "Add another account of an agent kind (kind: claude-code or copilot; label: lowercase letters, digits, - and _, up to 28). The sign-in comes next. The person is asked first.", r#"{"type":"object","properties":{"kind":{"type":"string"},"label":{"type":"string"}},"required":["kind","label"]}"#, true),
            ToolSpec::new("agents_account_remove", "Remove an account (id as kind@label) and forget its login in the vault; the default account stays. The person is asked first.", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
            ToolSpec::new("agents_account_open", "Open the Chat with one agent account (id as kind or kind@label) chosen for the next message. The account must be installed and signed in. The person is asked first.", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
            ToolSpec::new("agents_default_set", "Choose the account new chats start with (id as kind or kind@label). The person is asked first.", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.picker.is_open() {
            // the model chooser has the keys, the typing, the wheel and its own taps while it is open
            match ev {
                UiEvent::Key(k) => {
                    self.picker.key(*k);
                }
                UiEvent::KeyMod(k, m) => {
                    self.picker.key_mod(*k, *m);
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
        // the dialog of an agent: its own wheel, bar and close; a question or a form over it takes its own events first
        if let Some(id) = self.detail.clone().filter(|_| !self.fr.form_open() && !self.fr.asking()) {
            if let Some(i) = self.rows.iter().position(|r| r.id == id) {
                self.fr.sel = i;
            }
            match ev {
                UiEvent::Wheel(n) => {
                    self.mem.wheel(*n);
                    return Flow::Stay;
                }
                UiEvent::Gesture(g) => {
                    self.mem.gesture(g);
                    return Flow::Stay;
                }
                UiEvent::Pointer(p) if self.mem.pointer(p) => return Flow::Stay,
                // the backdrop, the Close button and the close box; the bar's own action is not a close
                UiEvent::Action(a) if (A_DET..A_DET + iyakki_ui_sdk::modal::ACTIONS).contains(a) => {
                    if matches!(a - A_DET, 0 | 1 | 5) {
                        self.detail = None;
                    }
                    return Flow::Stay;
                }
                _ => {}
            }
        }
        match self.fr.route(ev) {
            Got::Leave => {
                if self.detail.take().is_some() {
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Tick => self.heartbeat(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(t, f) => self.submit(t, f),
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => self.key(k),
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
        self.draw_detail(canvas, &th, &m, cx.now_ms);
        self.fr.overlays(canvas, &th, &m);
    }
}

/// The `agent` argument of a login tool: only the two ids that keep a login.
fn login_agent_arg(args_json: &str) -> Result<String, String> {
    let a = Args::parse(args_json)?;
    match a.str("agent") {
        Some(x @ ("claude-code" | "copilot")) => Ok(x.to_string()),
        _ => Err("Say the agent: claude-code or copilot.".into()),
    }
}
