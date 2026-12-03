//! Settings -> Vault as a `SettingsPanel` (deep link `tab:vault`) and Settings -> Vault state (`tab:vaultstate`, the one place that says whether a vault is
//! locked). The Vault page shows the system vault to administrators (its lock state, who holds a key, its secret names) and the person's own vault to everyone.
//! Values are typed in masked fields, go to the port once as a [`Secret`] and are never shown again: the page lists names and the reference text
//! (`vault:<name>` or `uvault:<name>`), never a value. Keys: Tab switches between the two vaults (administrators), Up and Down choose, `n` new secret, `d`
//! delete (asks), `l` lock the system vault, `f` make the unattended-unlock key file, `u` unlock my vault with my login password, `R` start a fresh personal
//! vault (asks), Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{Secret, VaultPort};

/// The words the search finds the Vault page by.
pub const KEYWORDS: &str = "secrets keys passwords tokens encrypted lock";
/// The words the search finds the Vault state page by.
pub const STATE_KEYWORDS: &str = "vault locked unlocked status lock state password waiting sign in unlock";

const A_FORM: u32 = 2000;

/// The status sentence of a vault (the text after "Status: ") and whether it is the good case.
pub fn status_words(system: bool, exists: bool, unlocked: bool) -> (String, bool) {
    match (system, exists, unlocked) {
        (true, false, _) => ("not created yet (created when an admin first signs in)".into(), false),
        (true, true, true) => ("unlocked".into(), true),
        (true, true, false) => ("LOCKED: sign in as an admin with access".into(), false),
        (false, _, true) => ("unlocked with your sign-in password".into(), true),
        (false, _, false) => ("LOCKED: sign in with your password, or press u to unlock it here (or R to start a fresh one)".into(), false),
    }
}

/// A secret name: lowercase letters, digits, `.`, `_`, `-`, at most 64 characters.
pub fn valid_secret_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Switch,
    New,
    Delete,
    Lock,
    Keyfile,
    Unlock,
    Reset,
    Pick(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    New,
    Keyfile,
    Unlock,
    Delete,
    Reset,
}

pub struct VaultPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn VaultPort>,
    /// 0: the system vault (administrators), 1: the person's own.
    section: usize,
    sel: usize,
    status: Option<(bool, String)>,
    /// What the open form or question is about: (system, name).
    target: (bool, String),
}

impl VaultPanel {
    pub fn new(port: Box<dyn VaultPort>) -> VaultPanel {
        VaultPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, section: 0, sel: 0, status: None, target: (false, String::new()) } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn system(&self) -> bool {
        self.section == 0 && self.port.is_admin()
    }

    fn names(&self) -> Result<Vec<String>, String> {
        self.port.names(self.system())
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let system = self.system();
        let names = self.names().unwrap_or_default();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Switch if self.port.is_admin() => {
                self.section = 1 - self.section;
                self.sel = 0;
            }
            Act::New => {
                let title = if system { "New system secret" } else { "New personal secret" };
                self.target = (system, String::new());
                m.open_form(Kind::New, ModalForm::new(A_FORM, title).text("Name", "", "lowercase, e.g. github-token").required().secret("Value", "never shown again").required());
            }
            Act::Delete => {
                if let Some(n) = names.get(self.sel) {
                    self.target = (system, n.clone());
                    m.ask(Kind::Delete, "Delete secret", &format!("Delete secret \u{201C}{n}\u{201D}? This cannot be undone."), "Delete", true);
                }
            }
            Act::Lock if system => {
                self.port.lock_system();
                self.port.audit("vault.system.lock", "");
                self.say(true, "System vault locked. An admin with access unlocks it by signing in.");
            }
            Act::Keyfile if system => {
                let f = ModalForm::new(A_FORM, "Unattended unlock key file").path("Path for the new key file", &self.port.default_keyfile(), "absolute path").required();
                m.open_form(Kind::Keyfile, f);
            }
            Act::Unlock if !system && !self.port.user_unlocked() => m.open_form(Kind::Unlock, ModalForm::new(A_FORM, "Unlock my vault").secret("Your login password", "opens only your own vault; you stay signed in").required()),
            Act::Reset if !system => m.ask(Kind::Reset, "Reset my vault", "Delete your personal vault and all secrets in it?", "Delete it", true),
            _ => {}
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm) -> Result<String, String> {
        match k {
            Kind::New => {
                let system = self.target.0;
                if system && !self.port.is_admin() {
                    return Err("Only an administrator can change the system vault.".into());
                }
                let name = f.value(0);
                let value = Secret::new(&f.raw(1));
                if !valid_secret_name(&name) {
                    return Err("Name: lowercase letters, digits, . _ - (max 64).".into());
                }
                if value.is_empty() {
                    return Err("Enter the secret value.".into());
                }
                self.port.set_secret(system, &name, &value)?;
                self.port.audit(if system { "vault.system.set" } else { "vault.user.set" }, &name);
                Ok(format!("Stored `{name}`."))
            }
            Kind::Keyfile => {
                if !self.port.is_admin() {
                    return Err("Only an administrator can do this.".into());
                }
                let path = f.value(0);
                self.port.enable_keyfile(&path)?;
                self.port.audit("vault.keyfile.enable", &path);
                Ok(format!("Key file created at {path}; the system vault will open at boot."))
            }
            Kind::Unlock => {
                let said = self.port.unlock_user(&Secret::new(&f.raw(0)))?;
                self.port.audit("vault.user.unlock", "");
                Ok(said)
            }
            Kind::Delete | Kind::Reset => Ok(String::new()),
        }
    }

    fn confirmed(&mut self, k: Kind) {
        match k {
            Kind::Delete => {
                let (system, name) = self.target.clone();
                if system && !self.port.is_admin() {
                    return self.say(false, "Only an administrator can change the system vault.");
                }
                match self.port.delete(system, &name) {
                    Ok(m) => {
                        self.sel = 0;
                        self.say(true, m);
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Kind::Reset => match self.port.reset_user() {
                Ok(m) => {
                    self.say(true, m);
                }
                Err(e) => self.say(false, e),
            },
            _ => {}
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let admin = self.port.is_admin();
        let system = self.system();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            b.push((if system { "My vault".to_string() } else { "System vault".to_string() }, acts.reg(Act::Switch), false));
        }
        b.push(("New secret".into(), acts.reg(Act::New), true));
        b.push(("Delete".into(), acts.reg(Act::Delete), false));
        if system {
            b.push(("Lock now".into(), acts.reg(Act::Lock), false));
            b.push(("Key file".into(), acts.reg(Act::Keyfile), false));
        } else {
            if !self.port.user_unlocked() {
                b.push(("Unlock my vault".into(), acts.reg(Act::Unlock), true));
            }
            b.push(("Reset vault".into(), acts.reg(Act::Reset), false));
        }
        y = ink.para(c, 0.0, y, w, if system { "System vault" } else { "My vault" }, TypeRole::Title, Tone::Text, TextStyle::Bold);
        if system {
            let (exists, unlocked) = self.port.system_state();
            let (st, good) = status_words(true, exists, unlocked);
            y = ink.para(c, 0.0, y, w, &format!("Status: {st}"), TypeRole::Body, if good { Tone::Good } else { Tone::Bad }, TextStyle::Bold);
            let slots = self.port.slots().join(", ");
            y = ink.para(c, 0.0, y, w, &format!("Key holders: {}", if slots.is_empty() { "-".into() } else { slots }), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        } else {
            let un = self.port.user_unlocked();
            let (st, _) = status_words(false, true, un);
            y = ink.para(c, 0.0, y, w, &format!("Status: {st}"), TypeRole::Body, if un { Tone::Good } else { Tone::Bad }, TextStyle::Bold);
            if let Some(t) = self.port.waiting_line() {
                y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
            y = waiting_list(c, ink, y, w, &*self.port);
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        match self.names() {
            Err(e) => ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Bad, TextStyle::Regular),
            Ok(names) => {
                if names.is_empty() {
                    return ink.para(c, 0.0, y, w, "No secrets yet. Choose New secret to add one. Values are never displayed after saving.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
                }
                for (i, n) in names.iter().enumerate() {
                    let id = acts.reg(Act::Pick(i));
                    y = ink.tap(c, 0.0, y, w, &format!("{n}   reference: {}:{n}", if system { "vault" } else { "uvault" }), Tone::Text, id, Some(i == self.sel));
                }
                y
            }
        }
    }
}

impl SettingsPanel for VaultPanel {
    fn id(&self) -> &'static str {
        "vault"
    }
    fn title(&self) -> String {
        "Vault".into()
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
        "VaultPort"
    }
    fn summary(&self) -> Option<String> {
        let (st, _) = status_words(false, true, self.st.port.user_unlocked());
        Some(format!("My vault: {st}"))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("vault_request", "Ask the person to type a secret into their vault: a form opens on THEIR screen with a masked field. You never receive, type or ask for the value; it is never spoken or sent anywhere.", r#"{"type":"object","properties":{"name":{"type":"string"},"system":{"type":"boolean"}},"required":["name"]}"#, true)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(k, &f) {
                    Ok(m) => {
                        f.clear_secrets();
                        self.st.say(true, m);
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(k) => self.st.confirmed(k),
                Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Tab) => self.st.act(Act::Switch, &mut self.modals),
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.names().unwrap_or_default().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'n' => Act::New,
                    'd' => Act::Delete,
                    'l' => Act::Lock,
                    'f' => Act::Keyfile,
                    'u' => Act::Unlock,
                    'R' => Act::Reset,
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

// ---- Vault state ----------------------------------------------------------------------------------------------------------------------------

pub struct VaultStatePanel {
    shell: Shell<StateAct>,
    port: Box<dyn VaultPort>,
    open: Option<Open>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StateAct {
    OpenVault,
}

impl VaultStatePanel {
    pub fn new(port: Box<dyn VaultPort>) -> VaultStatePanel {
        VaultStatePanel { shell: Shell::default(), port, open: None }
    }
}

impl SettingsPanel for VaultStatePanel {
    fn id(&self) -> &'static str {
        "vaultstate"
    }
    fn title(&self) -> String {
        "Vault state".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        STATE_KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "VaultPort"
    }
    fn summary(&self) -> Option<String> {
        let (st, good) = status_words(false, true, self.port.user_unlocked());
        (!good).then(|| format!("My vault: {st}"))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("vault_status", "Say whether the person's own vault and the system vault are locked, who holds a key, and which passwords wait for a locked vault. Never a value. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            other => {
                if let Some(StateAct::OpenVault) = self.shell.event(other) {
                    self.open = Some(Open::Tab("vault".into()));
                }
            }
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let port = &self.port;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| {
            let mut y = ink.para(c, 0.0, 0.0, w, "Nobody is signed in without typing the password (there is no automatic sign-in), so a vault is locked only when it could not be opened with that password. Other pages that need a vault point here.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            if port.is_admin() {
                let (exists, unlocked) = port.system_state();
                let (st, good) = status_words(true, exists, unlocked);
                y = ink.para(c, 0.0, y, w, &format!("System vault: {st}"), TypeRole::Body, if good { Tone::Good } else { Tone::Bad }, TextStyle::Bold);
            }
            let un = port.user_unlocked();
            let (st, good) = status_words(false, true, un);
            y = ink.para(c, 0.0, y, w, &format!("My vault: {st}"), TypeRole::Body, if good { Tone::Good } else { Tone::Bad }, TextStyle::Bold);
            if let Some(t) = port.waiting_line() {
                y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
            y = waiting_list(c, ink, y, w, &**port);
            let b = vec![("Open the Vault page".to_string(), acts.reg(StateAct::OpenVault), true)];
            ink.buttons(c, 0.0, y, w, &b)
        });
    }
}

/// The passwords that wait for the person's locked vault as a list, one line each (names only, never a value); nothing while the vault is open.
fn waiting_list(c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, port: &dyn VaultPort) -> f32 {
    let items = port.waiting_items();
    if items.is_empty() {
        return y;
    }
    let mut y = ink.para(c, 0.0, y, w, &format!("Waiting for this vault ({})", items.len()), TypeRole::Small, Tone::Text, TextStyle::Bold);
    for i in &items {
        y = ink.para(c, 0.0, y, w, &format!("\u{2022} {i}"), TypeRole::Small, Tone::Muted, TextStyle::Regular);
    }
    y
}
