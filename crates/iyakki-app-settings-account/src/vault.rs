//! Settings -> Vault as a `SettingsPanel` (deep link `tab:vault`) and Settings -> Vault state (`tab:vaultstate`, the one place that says whether a vault is
//! locked). The Vault page shows the system vault to administrators (its lock state, who holds a key, its secret names) and the person's own vault to everyone.
//! Values are typed in masked fields, go to the port once as a [`Secret`] and are never shown again: the page lists names and the reference text
//! (`vault:<name>` or `uvault:<name>`), never a value. Keys: Tab switches between the two vaults (administrators), Up and Down choose, `n` new secret, `d`
//! delete (asks), `e` turn the chosen entry on or off, `m` move or rename it, `/` find, Enter/Right/Left open and close a folder, `l` lock the system vault, `f` make the unattended-unlock key file, `u` unlock my vault with my login password, `R` start a fresh personal
//! vault (asks), Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::vaulttree::{valid_entry_name, Row, Tree};
use std::collections::BTreeSet;

use crate::cards::{self, CardSpec};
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
        (true, true, false) => ("Locked: sign in as an admin with access".into(), false),
        (false, _, true) => ("unlocked with your sign-in password".into(), true),
        (false, _, false) => ("Locked: sign in with your password, unlock it here, or start a fresh one".into(), false),
    }
}

/// A secret name: folders separated by `/`, each part lowercase letters, digits, `.`, `_`, `-` (at most 64), at most 160 characters in all.
pub fn valid_secret_name(n: &str) -> bool {
    valid_entry_name(n)
}

/// What a refused name says.
const BAD_NAME: &str = "Name: lowercase letters, digits, . _ - (max 64 per part); folders separated by /, for example cloud/google-drive/team-a.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Switch,
    New,
    Delete,
    Toggle,
    Move,
    Find,
    ClearFind,
    Expand,
    Collapse,
    Lock,
    Keyfile,
    Unlock,
    Reset,
    Pick(usize),
    /// The name of a secret's card: choose it and show or hide its details.
    Details(usize),
    /// The switch of a secret's card.
    SwitchAt(usize),
    /// The "More" menu of a secret's card, or of the vault's own card (`None`).
    MenuAt(Option<usize>),
    /// Items of a secret's menu: move and delete act on THAT secret.
    MoveAt(usize),
    DeleteAt(usize),
    /// A new secret in the folder of a folder card.
    NewIn(usize),
    /// The details of the vault's own card.
    VaultBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    New,
    Move,
    Find,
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
    /// KI-4038: the person has chosen a row (a click or an arrow key); `sel` starts on the first row only as the place the cursor rests, never as a choice to delete.
    picked: bool,
    status: Option<(bool, String)>,
    /// What the open form or question is about: (system, name).
    target: (bool, String),
    /// The folders that are open, per vault (0: system, 1: the person's own).
    opens: [BTreeSet<String>; 2],
    /// Part of a name the list is narrowed to ("" shows everything).
    filter: String,
    /// The open "More" menu: `Some(None)` the vault's own, `Some(Some(row))` a card's.
    menu: Option<Option<usize>>,
    /// The cards whose details are open (`side:name`), and whether the vault card's are.
    shown: BTreeSet<String>,
    vault_open: bool,
}

impl VaultPanel {
    pub fn new(port: Box<dyn VaultPort>) -> VaultPanel {
        VaultPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, section: 0, sel: 0, picked: false, status: None, target: (false, String::new()), opens: Default::default(), filter: String::new(), menu: None, shown: BTreeSet::new(), vault_open: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }

    /// The folder suggestions under field `i` of the open form (tests and the shell read them).
    pub fn form_suggestions(&self, i: usize) -> Vec<String> {
        self.modals.form().map(|f| f.suggestions(i)).unwrap_or_default()
    }
}

impl VaultPanel {
    /// The five vault tools (see `run_tool`); `self.st.section` already names the vault the call is about.
    fn run_vault_tool(&mut self, tool: &str, a: &iyakki_ui_sdk::toolargs::Args, system: bool) -> Result<String, String> {
        let name = a.str("name").map(|n| n.trim().to_string());
        let named = || -> Result<String, String> {
            let n = name.clone().ok_or("Say the name of the entry, for example cloud/google-drive/service-account/team-a.")?;
            if !valid_secret_name(&n) {
                return Err(BAD_NAME.into());
            }
            Ok(n)
        };
        // an entry the tool works on must exist (said in words, never silently ignored)
        let existing = |st: &State| -> Result<String, String> {
            let n = named()?;
            if st.port.entries(system)?.iter().any(|e| e.name == n) {
                Ok(n)
            } else {
                Err(format!("no such secret: {n}"))
            }
        };
        match tool {
            "vault_request" => {
                let n = named()?;
                let title = if system { "New system secret" } else { "New personal secret" };
                self.st.target = (system, String::new());
                let mut f = ModalForm::new(A_FORM, title).text("Name", &n, "folders with /, e.g. cloud/google-drive/team-a, lowercase").required().secret("Value", "never shown again").required();
                self.st.refresh_suggestions(&mut f);
                self.modals.open_form(Kind::New, f);
                Ok("A form is open on the person's screen to type the value into. The value is never sent to the assistant.".into())
            }
            "vault_tree" => {
                let tree = self.st.tree()?;
                let prefix = a.str("prefix").unwrap_or("").trim().to_string();
                let shown = Tree::new(tree.list_prefix(&prefix));
                let which = if system { "System vault" } else { "Your vault" };
                if shown.entries().is_empty() {
                    return Ok(if prefix.is_empty() { format!("{which} has no entries.") } else { format!("Nothing under {prefix}.") });
                }
                let all: BTreeSet<String> = shown.folders().into_iter().collect();
                let mut out = vec![{ let n = shown.entries().len(); format!("{which}: {n} {}.", if n == 1 { "entry" } else { "entries" }) }];
                for r in shown.rows(&all, "") {
                    let indent = "  ".repeat(r.depth());
                    out.push(match r {
                        Row::Folder { path, total, on, .. } => format!("{indent}{path}/ ({total} {}, {on} on)", if total == 1 { "entry" } else { "entries" }),
                        Row::Entry { name, enabled, .. } => format!("{indent}{name}{}", if enabled { "" } else { " (off)" }),
                    });
                }
                Ok(out.join("\n"))
            }
            "vault_set_enabled" => {
                let n = existing(&self.st)?;
                let on = a.bool("on").ok_or("Say whether to turn it on or off: on true or false.")?;
                self.st.set_enabled(&n, on);
                match &self.st.status {
                    Some((true, m)) => Ok(m.clone()),
                    Some((false, m)) => Err(m.clone()),
                    None => Err("nothing happened".into()),
                }
            }
            "vault_delete" => {
                let n = existing(&self.st)?;
                self.st.target = (system, n.clone());
                self.modals.ask(Kind::Delete, "Delete secret", &format!("Delete secret \u{201C}{n}\u{201D}? This cannot be undone."), "Delete", true);
                Ok(format!("A question about deleting `{n}` is open on the person's screen. Only their Delete removes it."))
            }
            _ => {
                let old = existing(&self.st)?;
                let new = a.str("new_name").map(str::trim).ok_or("Say the new name, for example cloud/google-drive/service-account/team-a.")?.to_string();
                if !valid_secret_name(&new) {
                    return Err(BAD_NAME.into());
                }
                let said = self.st.port.rename(system, &old, &new)?;
                self.st.port.audit(&self.st.audit_action("rename"), &format!("{old} -> {new}"));
                Ok(said)
            }
        }
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn system(&self) -> bool {
        self.section == 0 && self.port.is_admin()
    }

    /// 0 for the system vault, 1 for the person's own (the key of `opens`).
    fn side(&self) -> usize {
        usize::from(!self.system())
    }

    fn tree(&self) -> Result<Tree, String> {
        Ok(Tree::new(self.port.entries(self.system())?))
    }

    /// The lines of the page: folders (closed or open) and entries, narrowed by the find text.
    fn rows(&self) -> Result<Vec<Row>, String> {
        Ok(self.tree()?.rows(&self.opens[self.side()], &self.filter))
    }

    /// The chosen row's entry (full name, on) when it is an entry.
    fn chosen_entry(&self) -> Option<(String, bool)> {
        match self.rows().ok()?.get(self.sel)? {
            Row::Entry { name, enabled, .. } => Some((name.clone(), *enabled)),
            Row::Folder { .. } => None,
        }
    }

    /// The folder a new entry goes into by default: the chosen folder, or the folder of the chosen entry, as a prefix ending in `/` ("" at the top).
    fn default_folder(&self) -> String {
        match self.rows().ok().and_then(|r| r.get(self.sel).cloned()) {
            Some(Row::Folder { path, .. }) => format!("{path}/"),
            Some(Row::Entry { name, .. }) => match Tree::split(&name).0 {
                "" => String::new(),
                d => format!("{d}/"),
            },
            None => String::new(),
        }
    }

    fn audit_action(&self, what: &str) -> String {
        format!("vault.{}.{what}", if self.system() { "system" } else { "user" })
    }

    /// Show the entry `name` (open its folders, put the choice on it).
    fn reveal(&mut self, name: &str) {
        let side = self.side();
        let mut dir = Tree::split(name).0;
        while !dir.is_empty() {
            self.opens[side].insert(dir.to_string());
            dir = Tree::split(dir).0;
        }
        if let Some(i) = self.rows().ok().and_then(|r| r.iter().position(|x| matches!(x, Row::Entry { name: n, .. } if n == name))) {
            self.sel = i;
            self.picked = true;
        }
    }

    /// The folders that finish the path being typed in field 0 of a New or Move form, as the text to put in place of the word at the end.
    fn refresh_suggestions(&self, f: &mut ModalForm) {
        let Ok(tree) = self.tree() else { return };
        let typed = f.raw(0);
        let word = f.word_at_end(0);
        let prefix = typed.strip_suffix(word.as_str()).unwrap_or(&typed).to_string();
        let mut offers: Vec<String> = tree.suggest(&typed).into_iter().filter_map(|folder| folder.strip_prefix(prefix.as_str()).map(|rest| format!("{rest}/"))).filter(|s| s != "/").collect();
        offers.sort_by_key(|s| (s.matches('/').count(), s.clone()));
        f.set_suggestions(0, offers);
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if matches!(a, Act::Details(_) | Act::SwitchAt(_) | Act::MenuAt(Some(_)) | Act::MoveAt(_) | Act::DeleteAt(_) | Act::NewIn(_) | Act::Pick(_)) {
            self.picked = true;
        }
        if !matches!(a, Act::MenuAt(_)) {
            self.menu = None;
        }
        let system = self.system();
        let listed = self.rows();
        let rows = listed.clone().unwrap_or_default();
        match a {
            Act::Details(i) => {
                self.sel = i;
                match rows.get(i) {
                    Some(Row::Entry { name, .. }) => {
                        let k = format!("{}:{name}", self.side());
                        if !self.shown.remove(&k) {
                            self.shown.insert(k);
                        }
                    }
                    _ => return self.act(Act::Pick(i), m),
                }
            }
            Act::SwitchAt(i) => {
                self.sel = i;
                return self.act(Act::Toggle, m);
            }
            Act::MenuAt(w) => {
                if let Some(i) = w {
                    self.sel = i;
                }
                self.menu = if self.menu == Some(w) { None } else { Some(w) };
            }
            Act::MoveAt(i) => {
                self.sel = i;
                self.menu = None;
                return self.act(Act::Move, m);
            }
            Act::DeleteAt(i) => {
                self.sel = i;
                self.menu = None;
                return self.act(Act::Delete, m);
            }
            Act::NewIn(i) => {
                self.sel = i;
                self.menu = None;
                return self.act(Act::New, m);
            }
            Act::VaultBody => self.vault_open = !self.vault_open,
            Act::Pick(i) => {
                self.sel = i;
                if let Some(Row::Folder { path, open, .. }) = rows.get(i) {
                    let side = self.side();
                    if *open {
                        self.opens[side].remove(path);
                    } else {
                        self.opens[side].insert(path.clone());
                    }
                }
            }
            Act::Expand | Act::Collapse => {
                if let Some(Row::Folder { path, .. }) = rows.get(self.sel) {
                    let side = self.side();
                    if a == Act::Expand {
                        self.opens[side].insert(path.clone());
                    } else {
                        self.opens[side].remove(path);
                    }
                }
            }
            Act::Switch if self.port.is_admin() => {
                self.section = 1 - self.section;
                self.sel = 0;
                self.picked = false;
                self.filter.clear();
            }
            Act::New => {
                let title = if system { "New system secret" } else { "New personal secret" };
                self.target = (system, String::new());
                let mut f = ModalForm::new(A_FORM, title).text("Name", &self.default_folder(), "folders with /, e.g. cloud/google-drive/team-a, lowercase").required().secret("Value", "never shown again").required();
                self.refresh_suggestions(&mut f);
                m.open_form(Kind::New, f);
            }
            // F-SDK-7498: a vault the page could not read is said, never treated as holding nothing to delete
            Act::Delete | Act::Toggle | Act::Move if listed.is_err() => self.say(false, listed.err().unwrap_or_default()),
            Act::Delete if !self.picked && !rows.is_empty() => self.say(false, "Choose an entry to delete (a folder row is emptied by deleting its entries)."),
            Act::Delete => match self.chosen_entry() {
                Some((n, _)) => {
                    self.target = (system, n.clone());
                    m.ask(Kind::Delete, "Delete secret", &format!("Delete secret \u{201C}{n}\u{201D}? This cannot be undone."), "Delete", true);
                }
                None if rows.is_empty() => {}
                None => self.say(false, "Choose an entry to delete (a folder row is emptied by deleting its entries)."),
            },
            Act::Toggle => match self.chosen_entry() {
                Some((n, on)) => self.set_enabled(&n, !on),
                None if rows.is_empty() => {}
                None => self.say(false, "Choose an entry first: a folder row cannot be turned on or off."),
            },
            Act::Move => match self.chosen_entry() {
                Some((n, _)) => {
                    self.target = (system, n.clone());
                    let mut f = ModalForm::new(A_FORM, "Move or rename").text("New name", &n, "folders with /, e.g. cloud/google-drive/team-a").required();
                    self.refresh_suggestions(&mut f);
                    m.open_form(Kind::Move, f);
                }
                None if rows.is_empty() => {}
                None => self.say(false, "Choose an entry to move or rename."),
            },
            Act::Find => m.open_form(Kind::Find, ModalForm::new(A_FORM, "Find").text("Part of a name", &self.filter, "empty shows everything")),
            Act::ClearFind => {
                self.filter.clear();
                self.sel = 0;
                self.picked = false;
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

    /// Turn an entry on or off (the page and the chat tool): said in words, audited by NAME only.
    fn set_enabled(&mut self, name: &str, on: bool) {
        let system = self.system();
        if system && !self.port.is_admin() {
            return self.say(false, "Only an administrator can change the system vault.");
        }
        match self.port.set_enabled(system, name, on) {
            Ok(m) => {
                self.port.audit(&self.audit_action(if on { "enable" } else { "disable" }), name);
                self.say(true, m);
            }
            Err(e) => self.say(false, e),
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
                    return Err(BAD_NAME.into());
                }
                if value.is_empty() {
                    return Err("Enter the secret value.".into());
                }
                self.port.set_secret(system, &name, &value)?;
                self.port.audit(if system { "vault.system.set" } else { "vault.user.set" }, &name);
                self.reveal(&name);
                Ok(format!("Stored `{name}`."))
            }
            Kind::Move => {
                let (system, old) = self.target.clone();
                if system && !self.port.is_admin() {
                    return Err("Only an administrator can change the system vault.".into());
                }
                let new = f.value(0);
                if !valid_secret_name(&new) {
                    return Err(BAD_NAME.into());
                }
                let said = self.port.rename(system, &old, &new)?;
                self.port.audit(&self.audit_action("rename"), &format!("{old} -> {new}"));
                self.reveal(&new);
                Ok(said)
            }
            Kind::Find => {
                self.filter = f.value(0);
                self.sel = 0;
                self.picked = false;
                Ok(if self.filter.is_empty() { "Showing every entry.".into() } else { format!("Showing names with \u{201C}{}\u{201D}.", self.filter) })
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
                        self.port.audit(&format!("vault.{}.delete", if system { "system" } else { "user" }), &name);
                        self.sel = self.sel.saturating_sub(1);
                        self.picked = false;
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

    /// The state line of the vault's own card, in words, and whether it is the good case.
    fn vault_state(&self, system: bool) -> (String, Tone) {
        if system {
            let (exists, unlocked) = self.port.system_state();
            match (exists, unlocked) {
                (false, _) => ("Not created yet. It is created when an administrator first signs in.".into(), Tone::Info),
                (true, true) => ("Unlocked".into(), Tone::Good),
                (true, false) => ("The vault is locked. Sign in as an administrator with access to unlock it.".into(), Tone::Info),
            }
        } else if self.port.user_unlocked() {
            ("Unlocked with your sign-in password".into(), Tone::Good)
        } else {
            ("The vault is locked. Unlock it to see your secrets.".into(), Tone::Info)
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let admin = self.port.is_admin();
        let system = self.system();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Secrets the system and your apps may use by name. A value is never shown after it is saved.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let name = if system { "System vault" } else { "My vault" };
        let (state, tone) = self.vault_state(system);
        let locked = !system && !self.port.user_unlocked();
        let mut items: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            items.push((if system { "My vault" } else { "System vault" }.into(), acts.reg(Act::Switch), false));
        }
        items.push(("Find".into(), acts.reg(Act::Find), false));
        if !self.filter.is_empty() {
            items.push(("Clear find".into(), acts.reg(Act::ClearFind), false));
        }
        if system {
            items.push(("Lock now".into(), acts.reg(Act::Lock), false));
            items.push(("Key file".into(), acts.reg(Act::Keyfile), false));
        } else {
            items.push(("Reset vault".into(), acts.reg(Act::Reset), true));
        }
        let mut spec = CardSpec::new(name, &state, tone).body(acts.reg(Act::VaultBody), self.vault_open).menu(acts.reg(Act::MenuAt(None)), self.menu == Some(None), items);
        spec = if locked { spec.button("Unlock my vault", acts.reg(Act::Unlock), true) } else { spec.button("New secret", acts.reg(Act::New), true) };
        if system {
            let slots = self.port.slots().join(", ");
            spec = spec.detail(&format!("Key holders: {}", if slots.is_empty() { "none".into() } else { slots }));
        } else {
            if let Some(t) = self.port.waiting_line() {
                spec = spec.detail(&t);
            }
            let waiting = self.port.waiting_items();
            if !waiting.is_empty() {
                spec = spec.detail(&format!("Waiting for this vault ({}): {}", waiting.len(), waiting.join(", ")));
            }
        }
        y = cards::draw(ink, c, 0.0, y, w, &spec);
        if !self.filter.is_empty() {
            y = ink.para(c, 0.0, y, w, &format!("Showing names with \u{201C}{}\u{201D}", self.filter), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        match self.rows() {
            Err(e) => ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Bad, TextStyle::Regular),
            Ok(rows) => {
                if rows.is_empty() {
                    let t = if self.filter.is_empty() { "No secrets yet. Choose New secret to add one.".to_string() } else { format!("Nothing matches \u{201C}{}\u{201D}.", self.filter) };
                    return ink.para(c, 0.0, y, w, &t, TypeRole::Body, Tone::Muted, TextStyle::Regular);
                }
                for (i, r) in rows.iter().enumerate() {
                    let spec = match r {
                        Row::Folder { name, path, total, on, open, .. } => {
                            let _ = name;
                            let nm = format!("{path}/");
                            CardSpec::new(&nm, &format!("{total} {}, {on} on", if *total == 1 { "entry" } else { "entries" }), Tone::Muted)
                                .body(acts.reg(Act::Pick(i)), *open)
                                .button(if *open { "Close" } else { "Open" }, acts.reg(Act::Pick(i)), true)
                                .menu(acts.reg(Act::MenuAt(Some(i))), self.menu == Some(Some(i)), vec![("New secret here".to_string(), acts.reg(Act::NewIn(i)), false)])
                        }
                        Row::Entry { name, enabled, .. } => {
                            let shown = self.shown.contains(&format!("{}:{name}", self.side()));
                            CardSpec::new(name, if *enabled { "On" } else { "Off. Nothing can use it." }, if *enabled { Tone::Good } else { Tone::Muted })
                                .body(acts.reg(Act::Details(i)), shown)
                                .switch(*enabled, acts.reg(Act::SwitchAt(i)))
                                .menu(acts.reg(Act::MenuAt(Some(i))), self.menu == Some(Some(i)), vec![("Move".to_string(), acts.reg(Act::MoveAt(i)), false), ("Delete".to_string(), acts.reg(Act::DeleteAt(i)), true)])
                                .detail(&format!("Reference: {}:{name}", if system { "vault" } else { "uvault" }))
                        }
                    };
                    y = cards::draw(ink, c, 0.0, y, w, &spec.focused(i == self.sel));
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
        vec![
            ToolSpec::new("vault_request", "Ask the person to type a secret into their vault: a form opens on THEIR screen with a masked field. You never receive, type or ask for the value; it is never spoken or sent anywhere. The name may be a folder path, for example cloud/google-drive/service-account/team-a.", r#"{"type":"object","properties":{"name":{"type":"string"},"system":{"type":"boolean"}},"required":["name"]}"#, true),
            ToolSpec::new("vault_tree", "List the vault as a tree: folders with how many entries they hold and how many are on, then the entry names with (off) for a turned-off entry. Names and on/off only, never a value. Optional prefix limits it to one folder; system true lists the system vault (administrators).", r#"{"type":"object","properties":{"prefix":{"type":"string"},"system":{"type":"boolean"}}}"#, false),
            ToolSpec::new("vault_set_enabled", "Turn one vault entry on or off (for example one Google Drive service account). A turned-off entry stays in the vault; whatever uses it is told it is turned off. Asks the person first.", r#"{"type":"object","properties":{"name":{"type":"string"},"on":{"type":"boolean"},"system":{"type":"boolean"}},"required":["name","on"]}"#, true),
            ToolSpec::new("vault_delete", "Delete one vault entry for good. Asks the person, then a question with the full name opens on their screen and only their Delete removes it.", r#"{"type":"object","properties":{"name":{"type":"string"},"system":{"type":"boolean"}},"required":["name"]}"#, true),
            ToolSpec::new("vault_move", "Move or rename one vault entry (its value and on/off go along), for example into another folder. Asks the person first.", r#"{"type":"object","properties":{"name":{"type":"string"},"new_name":{"type":"string"},"system":{"type":"boolean"}},"required":["name","new_name"]}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: `vault_request` opens the same masked form as the page's New button, with the name filled in. The person types the value there; the
    /// assistant never gets it. A system secret is for administrators. To remove: delete with `runs_tools`.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        if !matches!(tool, "vault_request" | "vault_tree" | "vault_set_enabled" | "vault_delete" | "vault_move") {
            return Err(format!("this page has no tool {tool}"));
        }
        let a = iyakki_ui_sdk::toolargs::Args::parse(args_json)?;
        let system = a.bool("system").unwrap_or(false);
        if system && !self.st.port.is_admin() {
            return Err(if tool == "vault_request" { "Only an administrator adds a system secret." } else { "Only an administrator can use the system vault." }.into());
        }
        // the tools work on the vault they name; the page's own choice is put back afterwards
        let (was_section, was_sel) = (self.st.section, self.st.sel);
        self.st.section = if system { 0 } else { 1 };
        let r = self.run_vault_tool(tool, &a, system);
        if tool != "vault_request" {
            self.st.section = was_section;
            self.st.sel = was_sel;
        }
        r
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
                Out::No(_) => {}
                // the folder suggestions follow what is typed in a name field
                Out::None => {
                    let st = &self.st;
                    if let Some((Kind::New | Kind::Move, f)) = self.modals.form_mut() {
                        st.refresh_suggestions(f);
                    }
                }
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if self.st.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Tab) => self.st.act(Act::Switch, &mut self.modals),
            UiEvent::Key(UiKey::Up) => {
                self.st.picked = true;
                self.st.sel = self.st.sel.saturating_sub(1)
            }
            UiEvent::Key(UiKey::Down) => {
                self.st.picked = true;
                self.st.sel = (self.st.sel + 1).min(self.st.rows().unwrap_or_default().len().saturating_sub(1))
            }
            UiEvent::Key(UiKey::Right) => self.st.act(Act::Expand, &mut self.modals),
            UiEvent::Key(UiKey::Left) => self.st.act(Act::Collapse, &mut self.modals),
            UiEvent::Key(UiKey::Enter) if matches!(self.st.rows().ok().and_then(|r| r.get(self.st.sel).cloned()), Some(Row::Folder { .. })) => {
                let open = matches!(self.st.rows().ok().and_then(|r| r.get(self.st.sel).cloned()), Some(Row::Folder { open: true, .. }));
                self.st.act(if open { Act::Collapse } else { Act::Expand }, &mut self.modals);
            }
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'n' => Act::New,
                    'd' => Act::Delete,
                    'e' => Act::Toggle,
                    'm' => Act::Move,
                    '/' => Act::Find,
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
    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the state of the two vaults, who holds a key to the system vault and which passwords wait for an unlock. Never a value.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        if tool != "vault_status" {
            return Err(format!("this page has no tool {tool}"));
        }
        let (exists, unlocked) = self.port.system_state();
        let (system, _) = status_words(true, exists, unlocked);
        let own = if self.port.user_unlocked() { "open" } else { "locked" };
        let keys = self.port.slots();
        let keys = if keys.is_empty() { "no key holder".to_string() } else { keys.join(", ") };
        let waiting = self.port.waiting_items();
        let waiting = if waiting.is_empty() { "No password waits for an unlock.".to_string() } else { format!("Waiting for an unlock: {}.", waiting.join(", ")) };
        Ok(format!("Your vault is {own}. {system}. Key holders of the system vault: {keys}. {waiting} Values are never said."))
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
            let mut y = ink.para(c, 0.0, 0.0, w, "Whether your vaults are locked. Nobody is signed in without the password, so a vault is locked only when that password could not open it.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            if port.is_admin() {
                let (exists, unlocked) = port.system_state();
                let (st, tone) = match (exists, unlocked) {
                    (false, _) => ("Not created yet. It is created when an administrator first signs in.", Tone::Info),
                    (true, true) => ("Unlocked", Tone::Good),
                    (true, false) => ("The vault is locked. Sign in as an administrator with access to unlock it.", Tone::Info),
                };
                let slots = port.slots().join(", ");
                let mut spec = CardSpec::new("System vault", st, tone).detail(&format!("Key holders: {}", if slots.is_empty() { "none".into() } else { slots }));
                spec.expanded = true;
                y = cards::draw(ink, c, 0.0, y, w, &spec);
            }
            let un = port.user_unlocked();
            let mut spec = CardSpec::new("My vault", if un { "Unlocked" } else { "The vault is locked. Unlock it to see your secrets." }, if un { Tone::Good } else { Tone::Info });
            if let Some(t) = port.waiting_line() {
                spec = spec.detail(&t);
            }
            let waiting = port.waiting_items();
            if !waiting.is_empty() {
                spec = spec.detail(&format!("Waiting for this vault ({}): {}", waiting.len(), waiting.join(", ")));
            }
            spec.expanded = true;
            y = cards::draw(ink, c, 0.0, y, w, &spec);
            let b = vec![("Open the Vault page".to_string(), acts.reg(StateAct::OpenVault), true)];
            ink.buttons(c, 0.0, y, w, &b)
        });
    }
}
