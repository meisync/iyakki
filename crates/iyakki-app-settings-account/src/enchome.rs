//! Settings -> Encrypted home as a `SettingsPanel` (deep links `tab:encryptedhome`, `encrypted`, `encryption`, `enchome`; F-STORE-05,
//! `docs/development/DATA-VOLUME-ENCRYPTION.md`): the person's private folder as an encrypted container that opens at sign-in with the sign-in password. The page
//! shows the state in plain words, makes the home (with the recovery key shown ONCE and typed back before it counts as saved), opens and locks it, makes a new
//! recovery key, allows or removes the optional administrator slot, moves an existing plain home (a plan first, a yes, and a way to cancel) and removes the old
//! plain copy once the person agrees.
//!
//! What happens on each step is decided by the port (the real one runs the engine's flow); this file draws the state and turns each step into a masked-field
//! form or a question. Passwords and the recovery key go from the field straight into the one port call, as [`Secret`]s, and the field is cleared; they are never in
//! an audit line, a status sentence, the assistant or the page's own frame. The recovery key is shown once, in the form that asks for it back, and nowhere else.
//! A step that takes time runs in the port; the page reads it on every beat. The assistant's tools (`encrypted_home_*`) only leave a one-word request that opens the
//! same form here. Keys: `c` make it, `m` move my files, `u` open, `r` open with the recovery key, `l` lock now, `k` new recovery key, `a` administrator slot,
//! `s` close with the screen lock, `x` export (locked) or remove the old plain copy (open), `c` cancels a running move, Esc leaves.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{EncHomePort, EncPurpose, EncState, EncStep, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "encrypted encryption encrypt home folder private files lock unlock password recovery key admin slot dm-crypt theft stolen lost drive protect move migrate";

const A_FORM: u32 = 2000;

const EXPLAIN_PROTECTED: &str = "Protected: the files in your private folder, your browser data and keys, if this computer, stick or drive is lost or stolen while you are signed out or it is switched off. Nobody can read them without your password or recovery key.";
const EXPLAIN_NOT: &str = "Not protected: a computer that is signed in and unlocked (the keys are in memory then); the boot partition; system files, logs, service data and other people's folders, which stay readable until whole-drive encryption exists; and anything you copy out of the folder. A weak password weakens all of it.";
const EXPLAIN_RECOVERY: &str = "The recovery key is shown once. Without the password AND the recovery key the files cannot be opened by anyone, ever: there is no backdoor and no copy. Keep the key away from this computer.";
const REMOVE_NOTE: &str = "On a flash drive a deleted file may stay readable until the drive overwrites it.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Create,
    Migrate,
    Unlock,
    Recovery,
    Lock,
    NewKey,
    AdminSlot,
    Screen,
    Export,
    RemovePlain,
    CancelMove,
    Body,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ask,
    Recovery,
    Plan,
    RemovePlain,
}

pub struct EncHomePanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn EncHomePort>,
    status: Option<(bool, String)>,
    /// The question that is open: its purpose and stage.
    asking: Option<(EncPurpose, u8)>,
    /// A step runs in the port: what it says, and whether it is the move.
    working: Option<(String, bool)>,
    ticks: u64,
    menu: bool,
    /// The details of the card, when the person opened or closed them (otherwise open only while there is nothing set up or it is damaged).
    shown: Option<bool>,
}

impl EncHomePanel {
    pub fn new(port: Box<dyn EncHomePort>) -> EncHomePanel {
        EncHomePanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, asking: None, working: None, ticks: 0, menu: false, shown: None } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }

    /// A step runs in the port.
    pub fn working(&self) -> bool {
        self.st.working.is_some()
    }
}

fn ask_form(purpose: EncPurpose, stage: u8, note: Option<&str>, error: Option<&str>) -> ModalForm {
    // (title, note, the masked fields as (label, hint))
    let (title, base, fields): (&str, String, Vec<(&str, &str)>) = match (purpose, stage) {
        (EncPurpose::Create, _) => ("Make my home encrypted", format!("{EXPLAIN_PROTECTED} {EXPLAIN_RECOVERY} Making the folder takes a few seconds."), vec![("Your sign-in password", "it also opens the folder from now on")]),
        (EncPurpose::Unlock, _) => ("Open my encrypted home", String::new(), vec![("Password", "your sign-in password")]),
        (EncPurpose::UnlockWithRecovery, 0) => ("Open with the recovery key", "Type the recovery key you wrote down when the folder was made (spaces and lower case are fine).".into(), vec![("Recovery key", "14 groups of 4 letters and digits")]),
        (EncPurpose::UnlockWithRecovery, _) => ("Open with the recovery key", "The key is right. Now type the password you sign in with today: the folder will open with it from now on.".into(), vec![("Your current sign-in password", "")]),
        (EncPurpose::ChangeRecovery, _) => ("New recovery key", "The old recovery key stops working. A new one is shown once; you type it back to confirm.".into(), vec![("Your sign-in password", "")]),
        (EncPurpose::AdminSlot { enable: false }, _) => ("Remove the administrator slot", "Afterwards only your password and your recovery key open the folder.".into(), vec![("Your sign-in password", "")]),
        (EncPurpose::AdminSlot { enable: true }, 0) => ("Allow an administrator slot", "Whoever knows the administrator's password can open and READ this folder and reset your sign-in password without losing it. You can remove the slot here at any time.".into(), vec![("Your sign-in password", "")]),
        (EncPurpose::AdminSlot { enable: true }, _) => ("Allow an administrator slot", "Choose the password the administrator will use for this folder (it is not their sign-in password).".into(), vec![("Administrator's password for this folder", ""), ("Repeat it", "")]),
        (EncPurpose::Export, _) => ("Export as a LUKS2 file", "Writes your whole encrypted home as a standard LUKS2 file in the data folder (it never overwrites a file). It opens with this same password on any Linux computer. The folder must be locked first. Your recovery key is not part of it.".into(), vec![("Your sign-in password", "")]),
        (EncPurpose::Migrate, _) => ("Move my existing files", "The next screen shows exactly what will be copied. Nothing is changed before you press Move.".into(), vec![("Your sign-in password", "")]),
    };
    let note = match note {
        Some(n) if base.is_empty() => n.to_string(),
        Some(n) => format!("{base} {n}"),
        None => base,
    };
    let mut f = ModalForm::new(A_FORM, title);
    if !note.is_empty() {
        f = f.with_note(&note);
    }
    for (l, h) in fields {
        f = f.secret(l, h).required();
    }
    if let Some(e) = error {
        f.set_error(Some(e));
    }
    f
}

fn recovery_form(key: &Secret, note: Option<&str>, error: Option<&str>) -> ModalForm {
    let mut text = format!("Write this key down now, on paper, away from this computer. It is shown only this once.   {}   Then type it below to prove it is written correctly. {EXPLAIN_RECOVERY}", key.expose());
    if let Some(n) = note {
        text = format!("{n} {text}");
    }
    let mut f = ModalForm::new(A_FORM, "Your recovery key").with_note(&text).secret("Type the recovery key here", "it is hidden as you type");
    if let Some(e) = error {
        f.set_error(Some(e));
    }
    f
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn audit_step(&self, step: &EncStep, was_move: bool) {
        let cut = |s: &str| s.chars().take(300).collect::<String>();
        match step {
            EncStep::MigratePlan { error: Some(er), .. } if was_move => self.port.audit("enchome.move", &format!("failed: {}", cut(er))),
            EncStep::Done { ok, text } if was_move => self.port.audit("enchome.move", &if *ok { "done".to_string() } else { format!("failed: {}", cut(text)) }),
            EncStep::Done { ok: true, .. } => self.port.audit("enchome.step", "done"),
            EncStep::Done { ok: false, text } => self.port.audit("enchome.step.failed", &cut(text)),
            EncStep::ShowRecovery { error: None, .. } => self.port.audit("enchome.step", "recovery key shown"),
            EncStep::Ask { error: Some(e), .. } | EncStep::ShowRecovery { error: Some(e), .. } | EncStep::MigratePlan { error: Some(e), .. } => self.port.audit("enchome.step.failed", &cut(e)),
            EncStep::Ask { .. } | EncStep::MigratePlan { .. } => self.port.audit("enchome.step", "step"),
            EncStep::Working { .. } => {}
        }
    }

    /// Show where the flow is: a form, the plan, or (when it is over) the sentence.
    fn show(&mut self, step: EncStep, m: &mut Modals<Kind>, was_move: bool) {
        self.audit_step(&step, was_move);
        self.asking = None;
        match step {
            EncStep::Ask { purpose, stage, note, error } => {
                self.asking = Some((purpose, stage));
                m.open_form(Kind::Ask, ask_form(purpose, stage, note.as_deref(), error.as_deref()));
            }
            EncStep::ShowRecovery { key, note, error } => m.open_form(Kind::Recovery, recovery_form(&key, note.as_deref(), error.as_deref())),
            EncStep::MigratePlan { text, error } => {
                let why = error.map(|e| format!("The move did not work: {e}  ")).unwrap_or_default();
                m.ask(Kind::Plan, "Move my existing files", &format!("{why}{text}"), "Move", false);
            }
            EncStep::Working { words, is_move } => self.working = Some((words, is_move)),
            EncStep::Done { ok, text } => {
                self.working = None;
                self.say(ok, text);
            }
        }
    }

    fn start(&mut self, purpose: EncPurpose, m: &mut Modals<Kind>) {
        self.port.audit("enchome.form", &format!("{purpose:?}"));
        let step = self.port.begin(purpose);
        self.show(step, m, false);
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        match a {
            Act::Menu => {
                self.menu = !self.menu;
                return;
            }
            Act::Body => {
                let now = self.shown.unwrap_or_else(|| matches!(self.port.status().state, EncState::NotSetUp | EncState::Damaged));
                self.shown = Some(!now);
                return;
            }
            _ => self.menu = false,
        }
        if a == Act::CancelMove {
            if self.working.as_ref().is_some_and(|w| w.1) {
                self.port.cancel_move();
                self.port.audit("enchome.move.cancel", "");
                self.say(true, "Cancelling the move: it stops at the next file, the new encrypted folder is deleted and your files stay as they are. If it is already switching over it finishes first.");
            }
            return;
        }
        if self.working.is_some() {
            return self.say(false, "Another operation is still running. Wait for it to finish.");
        }
        let st = self.port.status();
        use EncState::*;
        match (a, st.state) {
            (Act::Create, NotSetUp) => self.start(EncPurpose::Create, m),
            (Act::Migrate, NotSetUp) => self.start(EncPurpose::Migrate, m),
            (Act::Export, Locked) => self.start(EncPurpose::Export, m),
            (Act::Unlock, Locked) => self.start(EncPurpose::Unlock, m),
            (Act::Recovery, Locked) => self.start(EncPurpose::UnlockWithRecovery, m),
            (Act::Lock, Open) => match self.port.lock() {
                Ok(t) => {
                    self.port.audit("enchome.lock", "");
                    self.say(true, t);
                }
                Err(e) => self.say(false, e),
            },
            (Act::NewKey, Locked | Open) => self.start(EncPurpose::ChangeRecovery, m),
            (Act::AdminSlot, Locked | Open) => self.start(EncPurpose::AdminSlot { enable: !st.has_admin_slot }, m),
            (Act::Screen, Locked | Open) => {
                let on = !st.lock_with_screen;
                match self.port.set_lock_with_screen(on) {
                    Ok(t) => {
                        self.port.audit("enchome.lock_with_screen", if on { "on" } else { "off" });
                        self.say(true, t);
                    }
                    Err(e) => self.say(false, e),
                }
            }
            (Act::Export, Open) | (Act::RemovePlain, Open) if st.plain_copy => m.ask(Kind::RemovePlain, "Remove the old copy", &format!("Remove the old plain copy of your folder? {REMOVE_NOTE}"), "Remove it", true),
            _ => {}
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, m: &mut Modals<Kind>) -> Result<(), String> {
        if k == Kind::Ask {
            if let Some((EncPurpose::AdminSlot { enable: true }, 1)) = self.asking {
                if f.raw(0) != f.raw(1) || f.raw(0).is_empty() {
                    return Err("The two passwords are not the same (or empty).".into());
                }
            }
        }
        let answers = vec![Secret::new(&f.raw(0))];
        let step = self.port.submit(&answers);
        self.show(step, m, false);
        Ok(())
    }

    fn buttons(&self, st: &crate::ports::EncStatus, acts: &mut Acts<Act>) -> Vec<(String, u32, bool)> {
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let mut add = |l: &str, a: Act, p: bool, acts: &mut Acts<Act>| b.push((l.to_string(), acts.reg(a), p));
        if let Some((_, is_move)) = &self.working {
            if *is_move {
                add("Cancel the move", Act::CancelMove, false, acts);
            }
            return b;
        }
        let slot = if st.has_admin_slot { "Remove administrator slot" } else { "Allow administrator slot" };
        match st.state {
            EncState::NotSetUp => {
                add("Make my home encrypted", Act::Create, true, acts);
                add("Move my existing files", Act::Migrate, false, acts);
            }
            EncState::Locked => {
                add("Open", Act::Unlock, true, acts);
                add("Open with recovery key", Act::Recovery, false, acts);
                add("New recovery key", Act::NewKey, false, acts);
                add(slot, Act::AdminSlot, false, acts);
                add("Close with screen lock", Act::Screen, false, acts);
                add("Export as LUKS2 file", Act::Export, false, acts);
            }
            EncState::Open => {
                add("Lock now", Act::Lock, true, acts);
                add("New recovery key", Act::NewKey, false, acts);
                add(slot, Act::AdminSlot, false, acts);
                add("Close with screen lock", Act::Screen, false, acts);
                if st.plain_copy {
                    add("Remove old plain copy", Act::RemovePlain, false, acts);
                }
            }
            EncState::Damaged => {}
        }
        b
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let st = self.port.status();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Keeps your private folder unreadable to anyone without your password or recovery key.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let (head, tone) = match st.state {
            EncState::NotSetUp => ("Not encrypted", Tone::Warn),
            EncState::Locked => ("Encrypted and locked", Tone::Text),
            EncState::Open => ("Encrypted and open", Tone::Good),
            EncState::Damaged => ("Damaged: cannot be opened", Tone::Bad),
        };
        let b = self.buttons(&st, acts);
        let working = self.working.clone();
        let (state, tone) = match &working {
            Some((words, _)) => (format!("{words}..."), Tone::Warn),
            None => (head.to_string(), tone),
        };
        let shown = working.is_some() || self.shown.unwrap_or(matches!(st.state, EncState::NotSetUp | EncState::Damaged));
        let mut spec = CardSpec::new("Encrypted home", &state, tone).body(acts.reg(Act::Body), shown);
        let mut it = b.into_iter();
        if let Some((l, a, _)) = it.next() {
            spec = spec.button(&l, a, true);
        }
        spec = spec.menu(acts.reg(Act::Menu), self.menu, it.map(|(l, a, _)| (l, a, false)).collect());
        if working.is_some() {
            let prog = self.port.progress();
            spec = spec.detail(&if prog.is_empty() { "This takes a few seconds. You can leave this page; the work goes on and the result is shown here.".to_string() } else { format!("{prog}. You can leave this page; the work goes on and the result is shown here.") });
        }
        spec = spec.detail(&st.describe);
        if let Some(bn) = &st.banner {
            spec.details.push((bn.clone(), Tone::Bad));
        }
        if let Some(cn) = &st.container {
            spec = spec.detail(&format!("Container: {cn} (a file on the data drive; the file is sparse, so it only takes the space you use)."));
        }
        if st.state == EncState::NotSetUp {
            spec = spec.detail("Make my home encrypted starts an empty encrypted folder (it needs your folder to be empty). Move my existing files copies what you have, checks every file against the original, and only then switches; your old folder is kept until you agree to remove it. Nothing is ever moved by itself.");
        }
        for t in [EXPLAIN_PROTECTED, EXPLAIN_NOT, EXPLAIN_RECOVERY, "Your sign-in password is also the folder's password. If an administrator resets your sign-in password, the folder stays sealed until you use the recovery key (or an administrator slot you allowed). The administrator is warned before they reset."] {
            spec = spec.detail(t);
        }
        cards::draw(ink, c, 0.0, y, w, &spec)
    }
}

impl SettingsPanel for EncHomePanel {
    fn id(&self) -> &'static str {
        "enchome"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["encryptedhome", "encrypted", "encryption"]
    }
    fn title(&self) -> String {
        "Encrypted home".into()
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
        "EncHomePort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.st.port.status();
        Some(match s.state {
            EncState::NotSetUp => "Home folder not encrypted".into(),
            EncState::Locked => "Encrypted home locked".into(),
            EncState::Open => "Encrypted home open".into(),
            EncState::Damaged => "Encrypted home damaged".into(),
        })
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("encrypted_home_status", "Say whether the person's private folder is encrypted, open or locked. Changes nothing.", none, false),
            ToolSpec::new("encrypted_home_plan_move", "Show what moving the existing files into the encrypted home would copy (nothing changes).", none, false),
            ToolSpec::new("encrypted_home_create", "Make the private folder encrypted: asks first, then opens a form on THEIR screen with masked fields. You never receive the password or the recovery key.", none, true),
            ToolSpec::new("encrypted_home_unlock", "Open the encrypted home: asks first, then the person types the password on their screen.", none, true),
            ToolSpec::new("encrypted_home_new_recovery_key", "Make a new recovery key: asks first; the key is shown once on the person's screen, never in the chat.", none, true),
            ToolSpec::new("encrypted_home_set_admin_slot", "Allow or remove the optional administrator slot: asks first; passwords are typed on the person's screen.", r#"{"type":"object","properties":{"enable":{"type":"boolean"}},"required":["enable"]}"#, true),
            ToolSpec::new("encrypted_home_move_files", "Move the existing files into the encrypted home: asks first; a plan and a second yes follow on the screen.", none, true),
            ToolSpec::new("encrypted_home_export_luks2", "Write the LOCKED home as a standard LUKS2 file in the data folder (never overwrites). Asks first; the password is typed on the screen.", none, true),
            ToolSpec::new("encrypted_home_lock", "Close the encrypted folder. Asks first.", none, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the state in words (and a banner the last sign-in left, never a secret). Closing the folder is for administrators; every step that
    /// takes a password, a key or a move is done on the page, so the assistant is told so. To remove: delete with `runs_tools`.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "encrypted_home_status" => {
                let s = self.st.port.status();
                let banner = s.banner.map(|b| format!(" {b}")).unwrap_or_default();
                let copy = if s.plain_copy { " An old plain copy of the folder waits to be removed." } else { "" };
                Ok(format!("{}{banner}{copy}", s.describe))
            }
            "encrypted_home_lock" => {
                if !self.st.port.is_admin() {
                    return Err("Only an administrator closes the encrypted folder.".into());
                }
                self.st.port.lock()
            }
            "encrypted_home_plan_move" | "encrypted_home_create" | "encrypted_home_unlock" | "encrypted_home_new_recovery_key" | "encrypted_home_set_admin_slot" | "encrypted_home_move_files" => {
                Err("This step is done on the page: the password or key is typed there, never in the chat, and the page shows the plan first.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            if self.st.working.is_some() {
                let was_move = self.st.working.as_ref().is_some_and(|w| w.1);
                if let Some(step) = self.st.port.poll() {
                    self.st.working = None;
                    self.st.show(step, &mut self.modals, was_move);
                }
            } else if !self.modals.is_open() && self.st.ticks % 10 == 0 {
                if let Some(p) = self.st.port.take_request() {
                    self.st.start(p, &mut self.modals);
                }
            }
            self.st.ticks += 1;
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(k, &f, &mut self.modals) {
                    Ok(()) => f.clear_secrets(),
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(Kind::Plan) => {
                    let step = self.st.port.confirm_move();
                    self.st.show(step, &mut self.modals, false);
                }
                Out::Yes(Kind::RemovePlain) => match self.st.port.remove_plain_copy() {
                    Ok(t) => {
                        self.st.port.audit("enchome.plain.removed", "");
                        self.st.say(true, t);
                    }
                    Err(e) => self.st.say(false, e),
                },
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'c' if self.st.working.is_some() => Act::CancelMove,
                    'c' => Act::Create,
                    'm' => Act::Migrate,
                    'u' => Act::Unlock,
                    'r' => Act::Recovery,
                    'l' => Act::Lock,
                    'k' => Act::NewKey,
                    'a' => Act::AdminSlot,
                    's' => Act::Screen,
                    'x' => Act::Export,
                    _ => return Flow::Stay,
                };
                self.st.act(a, &mut self.modals);
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
