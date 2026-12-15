//! The ports of the `account` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Account, Vault, Vault state,
//! Secret providers and Encrypted home pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of
//! each trait is the shell adapter's (over the session, the vault, the settings and the encrypted-home engine).
//!
//! A secret (a password, a vault value, an access token, a recovery key) travels only as a [`Secret`]: it prints as stars in `Debug`, is overwritten when it is
//! dropped, and is never part of an audit line, a status sentence or a drawn frame. The page takes a secret from a masked form field, hands it to the one port
//! call that needs it and clears the field. A job that takes time (the encrypted home, a provider test) is started with one call and read with a polled call.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub use iyakki_ui_sdk::vaulttree::EntryInfo;

/// A typed secret: stars in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn chars(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- Account ------------------------------------------------------------------------------------------------------------------------------

/// The person's own limits (shown on the Account page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountFacts {
    pub user: String,
    pub role: String,
    pub vfs_quota_mb: u64,
    pub max_memory_mb: u64,
    pub apps: Vec<String>,
}

pub trait AccountPort: AreaPort {
    fn facts(&self) -> AccountFacts;
    /// Change the password: the current one is checked, the person's vault is re-keyed. The reason when it is refused.
    fn change_password(&self, current: &Secret, new: &Secret) -> Result<String, String>;
}

struct AccountInner {
    facts: AccountFacts,
    password: String,
    changes: usize,
    admin: bool,
}

#[derive(Clone)]
pub struct MemAccount {
    inner: Arc<Mutex<AccountInner>>,
    pub audit: AuditLog,
}

impl MemAccount {
    pub fn new(admin: bool) -> MemAccount {
        let facts = AccountFacts { user: "owner".into(), role: if admin { "Administrator".into() } else { "User".into() }, vfs_quota_mb: 512, max_memory_mb: 1024, apps: vec!["files".into(), "notes".into()] };
        MemAccount { inner: Arc::new(Mutex::new(AccountInner { facts, password: "correct horse".into(), changes: 0, admin })), audit: Default::default() }
    }
    pub fn set_apps(&self, n: usize) {
        lock(&self.inner).facts.apps = (0..n).map(|i| format!("app-number-{i}")).collect();
    }
    pub fn password_now(&self) -> String {
        lock(&self.inner).password.clone()
    }
    pub fn changes(&self) -> usize {
        lock(&self.inner).changes
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemAccount {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl AccountPort for MemAccount {
    fn facts(&self) -> AccountFacts {
        lock(&self.inner).facts.clone()
    }
    fn change_password(&self, current: &Secret, new: &Secret) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if current.expose() != i.password {
            return Err("The current password is wrong.".into());
        }
        if new.chars() < 8 {
            return Err("The new password needs at least 8 characters.".into());
        }
        i.password = new.expose().to_string();
        i.changes += 1;
        Ok("Password changed. Your personal vault keeps working with the new one.".into())
    }
}

// ---- Vault --------------------------------------------------------------------------------------------------------------------------------

pub trait VaultPort: AreaPort {
    /// The names of the secrets of the system vault (`system`) or of the person's own; the reason when it cannot be read (locked).
    fn names(&self, system: bool) -> Result<Vec<String>, String>;
    /// (exists, unlocked) of the system vault.
    fn system_state(&self) -> (bool, bool);
    /// Who holds a key to the system vault.
    fn slots(&self) -> Vec<String>;
    fn lock_system(&self);
    /// The person's own vault is open.
    fn user_unlocked(&self) -> bool;
    /// One sentence naming what waits for the person's locked vault.
    fn waiting_line(&self) -> Option<String>;
    /// What waits for the person's locked vault, one line each ("Wi-Fi password"; never a value). None while the vault is open.
    fn waiting_items(&self) -> Vec<String> {
        Vec::new()
    }
    fn set_secret(&self, system: bool, name: &str, value: &Secret) -> Result<(), String>;
    fn delete(&self, system: bool, name: &str) -> Result<String, String>;
    /// The names with their on/off flag, never a value (the page's tree). The default lists `names` with every entry on.
    fn entries(&self, system: bool) -> Result<Vec<EntryInfo>, String> {
        Ok(self.names(system)?.into_iter().map(|name| EntryInfo { name, enabled: true }).collect())
    }
    /// Turn an entry on or off (it stays in the vault and in the list; whoever reads it is told it is turned off). The sentence says what happened.
    fn set_enabled(&self, _system: bool, _name: &str, _on: bool) -> Result<String, String> {
        Err("This vault cannot turn entries on or off.".into())
    }
    /// Rename or move an entry (value and flag go along, in one step). Refused in words when the new name is invalid or already used.
    fn rename(&self, _system: bool, _old: &str, _new: &str) -> Result<String, String> {
        Err("This vault cannot rename entries.".into())
    }
    /// Open the person's own vault with their login password.
    fn unlock_user(&self, password: &Secret) -> Result<String, String>;
    /// Delete the person's own vault (a new empty one is made at the next sign-in).
    fn reset_user(&self) -> Result<String, String>;
    /// Make the unattended-unlock key file at this path.
    fn enable_keyfile(&self, path: &str) -> Result<(), String>;
    /// Where the key file is first offered.
    fn default_keyfile(&self) -> String;
}

struct VaultInner {
    system: Vec<String>,
    user: Vec<String>,
    state: (bool, bool),
    user_unlocked: bool,
    slots: Vec<String>,
    waiting: Option<String>,
    waiting_items: Vec<String>,
    refuse: Option<String>,
    values: Vec<(bool, String, String)>,
    locks: usize,
    keyfiles: Vec<String>,
    password: String,
    resets: usize,
    admin: bool,
    /// Entries turned off: (system, name).
    off: Vec<(bool, String)>,
}

#[derive(Clone)]
pub struct MemVault {
    inner: Arc<Mutex<VaultInner>>,
    pub audit: AuditLog,
}

impl MemVault {
    pub fn new(admin: bool) -> MemVault {
        MemVault { inner: Arc::new(Mutex::new(VaultInner { system: vec![], user: vec![], state: (true, true), user_unlocked: true, slots: vec!["owner".into()], waiting: None, waiting_items: vec![], refuse: None, values: vec![], locks: 0, keyfiles: vec![], password: "correct horse".into(), resets: 0, admin, off: vec![] })), audit: Default::default() }
    }
    pub fn edit(&self, f: impl FnOnce(&mut Vec<String>, &mut Vec<String>, &mut (bool, bool), &mut bool)) {
        let mut i = lock(&self.inner);
        let VaultInner { system, user, state, user_unlocked, .. } = &mut *i;
        f(system, user, state, user_unlocked);
    }
    pub fn set_waiting(&self, w: Option<&str>) {
        lock(&self.inner).waiting = w.map(String::from);
    }
    /// What waits for the locked vault, one line each.
    pub fn set_waiting_items(&self, items: &[&str]) {
        lock(&self.inner).waiting_items = items.iter().map(|s| (*s).to_string()).collect();
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    /// Whether an entry is on (false for one that is off or missing).
    pub fn is_on(&self, system: bool, name: &str) -> bool {
        let i = lock(&self.inner);
        (if system { &i.system } else { &i.user }).iter().any(|n| n == name) && !i.off.iter().any(|(s, n)| *s == system && n == name)
    }
    /// What was stored: (system, name, value). A test may read the value; the page never does.
    pub fn stored(&self) -> Vec<(bool, String, String)> {
        lock(&self.inner).values.clone()
    }
    pub fn locks(&self) -> usize {
        lock(&self.inner).locks
    }
    pub fn keyfiles(&self) -> Vec<String> {
        lock(&self.inner).keyfiles.clone()
    }
    pub fn resets(&self) -> usize {
        lock(&self.inner).resets
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemVault {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl VaultPort for MemVault {
    fn names(&self, system: bool) -> Result<Vec<String>, String> {
        let i = lock(&self.inner);
        if system && !i.state.1 {
            return Err("The system vault is locked. Sign in as an administrator who has access to it.".into());
        }
        Ok(if system { i.system.clone() } else { i.user.clone() })
    }
    fn system_state(&self) -> (bool, bool) {
        lock(&self.inner).state
    }
    fn slots(&self) -> Vec<String> {
        lock(&self.inner).slots.clone()
    }
    fn lock_system(&self) {
        let mut i = lock(&self.inner);
        i.locks += 1;
        i.state.1 = false;
    }
    fn user_unlocked(&self) -> bool {
        lock(&self.inner).user_unlocked
    }
    fn waiting_line(&self) -> Option<String> {
        let i = lock(&self.inner);
        if i.user_unlocked {
            None
        } else {
            i.waiting.clone()
        }
    }
    fn waiting_items(&self) -> Vec<String> {
        let i = lock(&self.inner);
        if i.user_unlocked {
            Vec::new()
        } else {
            i.waiting_items.clone()
        }
    }
    fn set_secret(&self, system: bool, name: &str, value: &Secret) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        // the real vault's rule for a name (the vault tree model, which the SDK re-exports): folders separated by `/`, each part lowercase letters, numerals, `.` `_` `-`;
        // anything else is refused in words and nothing is kept (found by the conformance harness: the fake took any name)
        if !iyakki_ui_sdk::vaulttree::valid_entry_name(name) {
            return Err("invalid secret name (folders separated by /, each part lowercase letters, numerals, . _ -; part max 64)".into());
        }
        // a second value for a name REPLACES the first and the name is listed once, as the real vault does (found by the conformance harness: the fake listed it twice)
        i.values.retain(|v| !(v.0 == system && v.1 == name));
        i.values.push((system, name.to_string(), value.expose().to_string()));
        let list = if system { &mut i.system } else { &mut i.user };
        if !list.iter().any(|n| n == name) {
            list.push(name.to_string());
        }
        Ok(())
    }
    fn delete(&self, system: bool, name: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        let list = if system { &mut i.system } else { &mut i.user };
        list.retain(|n| n != name);
        i.off.retain(|(s, n)| !(*s == system && n == name));
        Ok(format!("Deleted secret `{name}`."))
    }
    fn entries(&self, system: bool) -> Result<Vec<EntryInfo>, String> {
        let names = self.names(system)?;
        let i = lock(&self.inner);
        Ok(names.into_iter().map(|name| EntryInfo { enabled: !i.off.iter().any(|(s, n)| *s == system && *n == name), name }).collect())
    }
    fn set_enabled(&self, system: bool, name: &str, on: bool) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        if !(if system { &i.system } else { &i.user }).iter().any(|n| n == name) {
            return Err(format!("no such secret: {name}"));
        }
        i.off.retain(|(s, n)| !(*s == system && n == name));
        if !on {
            i.off.push((system, name.to_string()));
        }
        Ok(format!("Secret `{name}` is now {}.", if on { "on" } else { "off" }))
    }
    fn rename(&self, system: bool, old: &str, new: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        if !iyakki_ui_sdk::vaulttree::valid_entry_name(new) {
            return Err("invalid secret name (folders separated by /, each part lowercase letters, numerals, . _ -; part max 64)".into());
        }
        let list = if system { &mut i.system } else { &mut i.user };
        if old != new && list.iter().any(|n| n == new) {
            return Err(format!("a secret named {new} already exists"));
        }
        let Some(at) = list.iter().position(|n| n == old) else { return Err(format!("no such secret: {old}")) };
        list[at] = new.to_string();
        for v in i.values.iter_mut().filter(|v| v.0 == system && v.1 == old) {
            v.1 = new.to_string();
        }
        for o in i.off.iter_mut().filter(|o| o.0 == system && o.1 == old) {
            o.1 = new.to_string();
        }
        Ok(format!("Moved `{old}` to `{new}`."))
    }
    fn unlock_user(&self, password: &Secret) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if password.expose() != i.password {
            return Err("that password does not open your vault".into());
        }
        i.user_unlocked = true;
        Ok("Your vault is open. Passwords that were waiting for it are being saved.".into())
    }
    fn reset_user(&self) -> Result<String, String> {
        let mut i = lock(&self.inner);
        i.resets += 1;
        i.user.clear();
        Ok("Personal vault removed; a new empty one is created at your next sign-in.".into())
    }
    fn enable_keyfile(&self, path: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.keyfiles.push(path.to_string());
        Ok(())
    }
    fn default_keyfile(&self) -> String {
        "/data/vault.key".into()
    }
}

// ---- External secret providers ------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Hashicorp,
    Onepassword,
}

/// A provider as the page shows and saves it: never the access token (that is a [`Secret`] stored in the system vault).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderSpec {
    pub alias: String,
    pub kind: ProviderKind,
    pub addr: String,
    pub mount: String,
    pub namespace: Option<String>,
    /// The vault name the token is kept under (`vault:<alias>-token`).
    pub token_ref: String,
}

pub trait SecretProvidersPort: AreaPort {
    fn providers(&self) -> Vec<ProviderSpec>;
    /// The settings would still be valid with this provider added (checked before the token is stored).
    fn check(&self, spec: &ProviderSpec) -> Result<(), String>;
    /// Store the provider's access token in the system vault (the real port audits `vault.system.set`).
    fn store_token(&self, name: &str, token: &Secret) -> Result<(), String>;
    fn save(&self, spec: &ProviderSpec) -> Result<(), String>;
    fn remove(&self, alias: &str) -> Result<String, String>;
    /// Ask the provider whether it is reachable and takes the token (a polled job).
    fn start_test(&self, alias: &str) -> Result<(), String>;
    /// The result of a test, once: (alias, outcome).
    fn poll_test(&self) -> Option<(String, Result<(), String>)>;
}

struct ProvInner {
    providers: BTreeMap<String, ProviderSpec>,
    tokens: Vec<(String, String)>,
    tests: Vec<String>,
    done: Option<(String, Result<(), String>)>,
    refuse: Option<String>,
    admin: bool,
}

#[derive(Clone)]
pub struct MemProviders {
    inner: Arc<Mutex<ProvInner>>,
    pub audit: AuditLog,
}

impl MemProviders {
    pub fn new(admin: bool) -> MemProviders {
        MemProviders { inner: Arc::new(Mutex::new(ProvInner { providers: BTreeMap::new(), tokens: vec![], tests: vec![], done: None, refuse: None, admin })), audit: Default::default() }
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    pub fn tokens(&self) -> Vec<(String, String)> {
        lock(&self.inner).tokens.clone()
    }
    pub fn tests(&self) -> Vec<String> {
        lock(&self.inner).tests.clone()
    }
    pub fn finish_test(&self, alias: &str, r: Result<(), String>) {
        lock(&self.inner).done = Some((alias.into(), r));
    }
    pub fn add(&self, spec: ProviderSpec) {
        lock(&self.inner).providers.insert(spec.alias.clone(), spec);
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemProviders {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl SecretProvidersPort for MemProviders {
    fn providers(&self) -> Vec<ProviderSpec> {
        lock(&self.inner).providers.values().cloned().collect()
    }
    fn check(&self, spec: &ProviderSpec) -> Result<(), String> {
        if !spec.addr.starts_with("https://") {
            return Err("The address must start with https://".into());
        }
        Ok(())
    }
    fn store_token(&self, name: &str, token: &Secret) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.tokens.push((name.to_string(), token.expose().to_string()));
        drop(i);
        self.audit("vault.system.set", name);
        Ok(())
    }
    fn save(&self, spec: &ProviderSpec) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.providers.insert(spec.alias.clone(), spec.clone());
        Ok(())
    }
    fn remove(&self, alias: &str) -> Result<String, String> {
        lock(&self.inner).providers.remove(alias);
        Ok(format!("Removed `{alias}`."))
    }
    fn start_test(&self, alias: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if i.done.is_some() {
            return Err("Another operation is still running.".into());
        }
        i.tests.push(alias.to_string());
        Ok(())
    }
    fn poll_test(&self) -> Option<(String, Result<(), String>)> {
        lock(&self.inner).done.take()
    }
}

// ---- Encrypted home -----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncState {
    NotSetUp,
    Locked,
    Open,
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncStatus {
    pub state: EncState,
    /// The plain-words description of the state.
    pub describe: String,
    /// A banner the last sign-in left (never a secret).
    pub banner: Option<String>,
    pub container: Option<String>,
    pub has_admin_slot: bool,
    pub lock_with_screen: bool,
    /// An old plain copy of the folder waits to be removed.
    pub plain_copy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncPurpose {
    Create,
    Unlock,
    UnlockWithRecovery,
    ChangeRecovery,
    AdminSlot { enable: bool },
    Export,
    Migrate,
}

/// Where the encrypted-home flow is. The recovery key is a [`Secret`]: the page shows it once, in the form that asks for it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncStep {
    /// A question with masked fields: one, or two for the administrator's password and its repeat.
    Ask { purpose: EncPurpose, stage: u8, note: Option<String>, error: Option<String> },
    ShowRecovery { key: Secret, note: Option<String>, error: Option<String> },
    /// What moving the existing files would copy, waiting for a yes.
    MigratePlan { text: String, error: Option<String> },
    /// A step runs in the port; the words say which.
    Working { words: String, is_move: bool },
    Done { ok: bool, text: String },
}

pub trait EncHomePort: AreaPort {
    fn status(&self) -> EncStatus;
    /// Start a flow: the first step.
    fn begin(&self, purpose: EncPurpose) -> EncStep;
    /// Answer the step that was asked (the typed secrets, one or two): the next step.
    fn submit(&self, answers: &[Secret]) -> EncStep;
    /// Yes on the migration plan (starts the move: a `Working` step).
    fn confirm_move(&self) -> EncStep;
    /// A working step ended: its next step, once.
    fn poll(&self) -> Option<EncStep>;
    /// How far the working step has come, in words.
    fn progress(&self) -> String;
    /// Ask the move to stop at the next file.
    fn cancel_move(&self);
    fn lock(&self) -> Result<String, String>;
    fn set_lock_with_screen(&self, on: bool) -> Result<String, String>;
    fn remove_plain_copy(&self) -> Result<String, String>;
    /// A request the assistant left (one word): which form to open.
    fn take_request(&self) -> Option<EncPurpose>;
}

struct EncInner {
    status: EncStatus,
    next: Vec<EncStep>,
    submitted: Vec<Vec<String>>,
    begun: Vec<EncPurpose>,
    request: Option<EncPurpose>,
    done: Option<EncStep>,
    working: bool,
    cancels: usize,
    refuse: Option<String>,
    progress: String,
    calls: Vec<String>,
}

#[derive(Clone)]
pub struct MemEncHome {
    inner: Arc<Mutex<EncInner>>,
    pub audit: AuditLog,
}

impl MemEncHome {
    pub fn new() -> MemEncHome {
        let status = EncStatus { state: EncState::NotSetUp, describe: "Your private folder is not encrypted.".into(), banner: None, container: None, has_admin_slot: false, lock_with_screen: false, plain_copy: false };
        MemEncHome { inner: Arc::new(Mutex::new(EncInner { status, next: vec![], submitted: vec![], begun: vec![], request: None, done: None, working: false, cancels: 0, refuse: None, progress: String::new(), calls: vec![] })), audit: Default::default() }
    }
    pub fn set_status(&self, f: impl FnOnce(&mut EncStatus)) {
        f(&mut lock(&self.inner).status);
    }
    /// The steps the next calls to `begin`, `submit` and `confirm_move` answer, in order.
    pub fn script(&self, mut steps: Vec<EncStep>) {
        steps.reverse();
        lock(&self.inner).next = steps;
    }
    pub fn submitted(&self) -> Vec<Vec<String>> {
        lock(&self.inner).submitted.clone()
    }
    pub fn begun(&self) -> Vec<EncPurpose> {
        lock(&self.inner).begun.clone()
    }
    pub fn request(&self, p: EncPurpose) {
        lock(&self.inner).request = Some(p);
    }
    pub fn end_working(&self, step: EncStep) {
        let mut i = lock(&self.inner);
        i.working = false;
        i.done = Some(step);
    }
    pub fn set_progress(&self, s: &str) {
        lock(&self.inner).progress = s.into();
    }
    pub fn cancels(&self) -> usize {
        lock(&self.inner).cancels
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner).calls.clone()
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
    fn pop(&self) -> EncStep {
        let mut i = lock(&self.inner);
        let s = i.next.pop().unwrap_or(EncStep::Done { ok: true, text: "Done.".into() });
        i.working = matches!(s, EncStep::Working { .. });
        s
    }
}

impl Default for MemEncHome {
    fn default() -> Self {
        MemEncHome::new()
    }
}

impl AreaPort for MemEncHome {
    fn is_admin(&self) -> bool {
        false
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl EncHomePort for MemEncHome {
    fn status(&self) -> EncStatus {
        lock(&self.inner).status.clone()
    }
    fn begin(&self, purpose: EncPurpose) -> EncStep {
        lock(&self.inner).begun.push(purpose);
        self.pop()
    }
    fn submit(&self, answers: &[Secret]) -> EncStep {
        lock(&self.inner).submitted.push(answers.iter().map(|s| s.expose().to_string()).collect());
        self.pop()
    }
    fn confirm_move(&self) -> EncStep {
        lock(&self.inner).calls.push("confirm_move".into());
        self.pop()
    }
    fn poll(&self) -> Option<EncStep> {
        lock(&self.inner).done.take()
    }
    fn progress(&self) -> String {
        lock(&self.inner).progress.clone()
    }
    fn cancel_move(&self) {
        lock(&self.inner).cancels += 1;
    }
    fn lock(&self) -> Result<String, String> {
        let mut i = lock(&self.inner);
        i.calls.push("lock".into());
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.status.state = EncState::Locked;
        Ok("The encrypted home is locked. It opens again at your next sign-in, or with Open.".into())
    }
    fn set_lock_with_screen(&self, on: bool) -> Result<String, String> {
        let mut i = lock(&self.inner);
        i.calls.push(format!("screen {on}"));
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.status.lock_with_screen = on;
        Ok(if on { "The folder now closes when the screen locks; the lock screen password opens it again.".into() } else { "The folder stays open when the screen locks (it closes at sign-out).".into() })
    }
    fn remove_plain_copy(&self) -> Result<String, String> {
        let mut i = lock(&self.inner);
        i.calls.push("remove_plain".into());
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        i.status.plain_copy = false;
        Ok("The old plain copy was removed.".into())
    }
    fn take_request(&self) -> Option<EncPurpose> {
        lock(&self.inner).request.take()
    }
}
