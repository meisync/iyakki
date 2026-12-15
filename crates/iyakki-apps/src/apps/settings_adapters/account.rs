//! The real ports of the `account` Settings area (Account, Vault, Secret providers, Encrypted home): the area crate's traits over the account store,
//! the vault, the secret-provider list of the settings and the encrypted-home engine, through the same old port objects and functions the classic pages
//! use. The panel writes the audit line of what the person did (the old provider port audits the vault entry it writes, as it did before).
//!
//! A password, a vault value, a token and a recovery key travel only as a [`Secret`](p::Secret): the adapter passes it straight to the one old call that
//! needs it (`expose()` is read there and nowhere else) and never formats it, logs it, stores it or puts it into an audit line, a sentence or a `Debug`
//! text. Jobs (a provider test, a step of the encrypted home) start with one call on a [`Worker`](super::jobs::Worker) and are polled.
//!
//! Not moved: the roles of the people list and the cloud access are another area's; the hardware key of the administrator slot is the engine's.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_app_settings_account::ports::{self as p, AccountFacts, EncPurpose, EncState, EncStatus, EncStep, ProviderKind, ProviderSpec, Secret};
use iyakki_enchome::form::{self as ef, Ctx, Flow, Purpose, Request};
use iyakki_enchome::{migrate, EncHome, State};
use iyakki_shared::vault::{ProviderConfig, VaultError};

use super::jobs::Worker;
use super::Env;

/// The real ports of the area (the vault three times: the Vault page, the Vault state page and the Google Drive page each hold one), for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::AccountPort>, Box<dyn p::VaultPort>, Box<dyn p::VaultPort>, Box<dyn p::SecretProvidersPort>, Box<dyn p::EncHomePort>, Box<dyn p::VaultPort>, Box<dyn p::VaultPort>) {
    (Box::new(RealAccount { env: env.clone() }), Box::new(RealVault { env: env.clone() }), Box::new(RealVault { env: env.clone() }), Box::new(RealProviders::new(env)), Box::new(RealEncHome::new(env)), Box::new(RealVault { env: env.clone() }), Box::new(RealVault { env: env.clone() }))
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- Account ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAccount {
    env: Env,
}

area_port!(RealAccount);

impl p::AccountPort for RealAccount {
    fn facts(&self) -> AccountFacts {
        let f = self.env.account.account_facts();
        AccountFacts { user: self.env.user.clone(), role: f.role, vfs_quota_mb: f.vfs_quota_mb, max_memory_mb: f.max_memory_mb, apps: f.apps }
    }
    fn change_password(&self, current: &Secret, new: &Secret) -> Result<String, String> {
        let user = self.env.user.clone();
        let r = {
            let mut s = self.env.users.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.set_password(&self.env.session, &user, Some(current.expose()), new.expose()).map_err(|e| match e {
                iyakki_accounts::AccountError::Forbidden => "The current password is wrong.".to_string(),
                other => other.to_string(),
            })
        };
        r?;
        self.env.svc.on_password_change(&user, current.expose(), new.expose());
        Ok("Password changed. Your personal vault keeps working with the new one.".to_string())
    }
}

// ---- Vault ------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealVault {
    env: Env,
}

area_port!(RealVault);

impl p::VaultPort for RealVault {
    fn names(&self, system: bool) -> Result<Vec<String>, String> {
        self.env.vault_p.vault_names(system).map_err(|e| e.to_string())
    }
    fn system_state(&self) -> (bool, bool) {
        self.env.vault_p.system_vault_state()
    }
    fn slots(&self) -> Vec<String> {
        self.env.vault_p.system_slots()
    }
    fn lock_system(&self) {
        if self.env.admin {
            self.env.vault_p.lock_system_vault();
        }
    }
    fn user_unlocked(&self) -> bool {
        self.env.vault_p.user_vault_unlocked()
    }
    fn waiting_line(&self) -> Option<String> {
        self.env.vault_p.vault_waiting_line(self.env.vault_p.user_vault_unlocked())
    }
    fn waiting_items(&self) -> Vec<String> {
        self.env.vault_p.vault_waiting_items(self.env.vault_p.user_vault_unlocked())
    }
    fn set_secret(&self, system: bool, name: &str, value: &Secret) -> Result<(), String> {
        if system {
            self.env.need_admin()?;
        }
        let r = if system { self.env.vault.system_set(name, value.expose()) } else { self.env.vault.user_set(&self.env.user, name, value.expose()) };
        r.map_err(|e| match e {
            VaultError::Locked if system => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
            VaultError::Locked => "Your personal vault is locked (it could not be opened at sign-in).".to_string(),
            other => other.to_string(),
        })
    }
    fn delete(&self, system: bool, name: &str) -> Result<String, String> {
        if system {
            self.env.need_admin()?;
        }
        let r = if system { self.env.vault.system_delete(name) } else { self.env.vault.user_delete(&self.env.user, name) };
        r.map(|_| format!("Deleted secret `{name}`.")).map_err(|e| e.to_string())
    }
    fn entries(&self, system: bool) -> Result<Vec<p::EntryInfo>, String> {
        let r = if system { self.env.vault.system_entries() } else { self.env.vault.user_entries(&self.env.user) };
        r.map_err(|e| e.to_string())
    }
    fn set_enabled(&self, system: bool, name: &str, on: bool) -> Result<String, String> {
        if system {
            self.env.need_admin()?;
        }
        let r = if system { self.env.vault.system_set_enabled(name, on) } else { self.env.vault.user_set_enabled(&self.env.user, name, on) };
        r.map(|_| format!("Secret `{name}` is now {}.", if on { "on" } else { "turned off (it stays here; whatever uses it is told it is off)" })).map_err(|e| e.to_string())
    }
    fn rename(&self, system: bool, old: &str, new: &str) -> Result<String, String> {
        if system {
            self.env.need_admin()?;
        }
        let r = if system { self.env.vault.system_rename(old, new) } else { self.env.vault.user_rename(&self.env.user, old, new) };
        r.map(|_| format!("Moved `{old}` to `{new}`.")).map_err(|e| e.to_string())
    }
    fn unlock_user(&self, password: &Secret) -> Result<String, String> {
        // through the core contract: `vault.unlock` takes the local seat, which only a person at the machine can make
        use iyakki_core_api::contract::{CallContext, CallError, ErrorCode, LocalSeat};
        let ctx = CallContext::local(&self.env.user, self.env.policy.manage_settings);
        match LocalSeat::claim(&ctx).and_then(|seat| match self.env.svc.contract_local().vault() {
            Some(v) => v.unlock(&seat, password.expose()),
            None => Err(CallError::new(ErrorCode::Denied, "vault.unavailable", "this core does not serve the vault")),
        }) {
            Ok(_) => Ok("Your vault is open. Passwords that were waiting for it are being saved.".to_string()),
            Err(e) if e.code == ErrorCode::NotFound => Err("you have no personal vault yet; it is created when you sign in with your password".to_string()),
            Err(_) => Err("that password does not open your vault".to_string()),
        }
    }
    fn reset_user(&self) -> Result<String, String> {
        self.env.vault.reset_user_vault(&self.env.user).map(|_| "Personal vault removed; a new empty one is created at your next sign-in.".to_string()).map_err(|e| e.to_string())
    }
    fn enable_keyfile(&self, path: &str) -> Result<(), String> {
        self.env.need_admin()?;
        self.env.svc.enable_keyfile(path)
    }
    fn default_keyfile(&self) -> String {
        self.env.dir.join("vault.key").display().to_string()
    }
}

// ---- Secret providers -------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealProviders {
    env: Env,
    work: Worker<(String, Result<(), String>)>,
}

area_port!(RealProviders);

fn spec_from(alias: &str, c: &ProviderConfig) -> ProviderSpec {
    match c {
        ProviderConfig::Hashicorp { addr, mount, namespace, token_ref } => ProviderSpec { alias: alias.to_string(), kind: ProviderKind::Hashicorp, addr: addr.clone(), mount: mount.clone(), namespace: namespace.clone(), token_ref: token_ref.clone() },
        ProviderConfig::Onepassword { addr, token_ref } => ProviderSpec { alias: alias.to_string(), kind: ProviderKind::Onepassword, addr: addr.clone(), mount: String::new(), namespace: None, token_ref: token_ref.clone() },
    }
}

fn config_from(s: &ProviderSpec) -> ProviderConfig {
    match s.kind {
        ProviderKind::Hashicorp => ProviderConfig::Hashicorp { addr: s.addr.clone(), mount: if s.mount.is_empty() { "secret".into() } else { s.mount.clone() }, namespace: s.namespace.clone(), token_ref: s.token_ref.clone() },
        ProviderKind::Onepassword => ProviderConfig::Onepassword { addr: s.addr.clone(), token_ref: s.token_ref.clone() },
    }
}

impl RealProviders {
    pub(crate) fn new(env: &Env) -> RealProviders {
        RealProviders { env: env.clone(), work: Worker::default() }
    }
}

impl p::SecretProvidersPort for RealProviders {
    fn providers(&self) -> Vec<ProviderSpec> {
        self.env.providers.secret_providers().iter().map(|(a, c)| spec_from(a, c)).collect()
    }
    fn check(&self, spec: &ProviderSpec) -> Result<(), String> {
        self.env.providers.check_provider(&spec.alias, &config_from(spec))
    }
    fn store_token(&self, name: &str, token: &Secret) -> Result<(), String> {
        self.env.need_admin()?;
        self.env.providers.store_system_secret(name, token.expose())
    }
    fn save(&self, spec: &ProviderSpec) -> Result<(), String> {
        self.env.need_admin()?;
        self.env.providers.save_provider(&spec.alias, config_from(spec))
    }
    fn remove(&self, alias: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let r = self.env.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove_secret_provider(alias).map(|_| format!("Removed `{alias}`.")).map_err(|e| e.to_string());
        self.env.svc.refresh_secret_providers();
        r
    }
    fn start_test(&self, alias: &str) -> Result<(), String> {
        let (job, alias) = (self.env.providers.provider_test_job(alias), alias.to_string());
        self.work.start("Testing the provider", move || (alias, job()))
    }
    fn poll_test(&self) -> Option<(String, Result<(), String>)> {
        self.work.take().map(|r| match r {
            Ok(x) => x,
            Err(e) => (String::new(), Err(e)),
        })
    }
}

// ---- Encrypted home ---------------------------------------------------------------------------------------------------------------------

/// How a background step gets its lifecycle: the real one when `None`; a test hands in a made-up machine.
pub(crate) type EnvFactory = Arc<dyn Fn() -> EncHome + Send + Sync>;

pub(crate) struct RealEncHome {
    env: Env,
    form: RefCell<ef::Form>,
    work: Worker<ef::Form>,
    progress: Arc<Mutex<String>>,
    cancel: Arc<AtomicBool>,
    factory: Option<EnvFactory>,
    /// The running step is the move itself.
    moving: Cell<bool>,
    /// The banner the engine left for this person (it hands it over once; the page keeps it).
    banner: RefCell<Option<String>>,
}

area_port!(RealEncHome);

fn purpose_to(p: EncPurpose) -> Purpose {
    match p {
        EncPurpose::Create => Purpose::Create,
        EncPurpose::Unlock => Purpose::Unlock,
        EncPurpose::UnlockWithRecovery => Purpose::UnlockWithRecovery,
        EncPurpose::ChangeRecovery => Purpose::ChangeRecovery,
        EncPurpose::AdminSlot { enable } => Purpose::AdminSlot { enable },
        EncPurpose::Export => Purpose::Export,
        EncPurpose::Migrate => Purpose::Migrate,
    }
}

fn purpose_from(p: Purpose) -> EncPurpose {
    match p {
        Purpose::Create => EncPurpose::Create,
        Purpose::Unlock => EncPurpose::Unlock,
        Purpose::UnlockWithRecovery => EncPurpose::UnlockWithRecovery,
        Purpose::ChangeRecovery => EncPurpose::ChangeRecovery,
        Purpose::AdminSlot { enable } => EncPurpose::AdminSlot { enable },
        Purpose::Export => EncPurpose::Export,
        Purpose::Migrate => EncPurpose::Migrate,
    }
}

impl RealEncHome {
    pub(crate) fn new(env: &Env) -> RealEncHome {
        RealEncHome { env: env.clone(), form: RefCell::new(ef::Form::default()), work: Worker::default(), progress: Arc::default(), cancel: Arc::default(), factory: None, moving: Cell::new(false), banner: RefCell::new(None) }
    }

    #[cfg(test)]
    pub(crate) fn with_factory(mut self, f: EnvFactory) -> RealEncHome {
        self.factory = Some(f);
        self
    }

    fn real_env(&self) -> EncHome {
        match &self.factory {
            Some(f) => f(),
            None => EncHome::real(&self.env.dir),
        }
    }

    /// Where the logic is now, as the area crate's step.
    fn step(&self) -> EncStep {
        let f = self.form.borrow();
        let note = f.notice.clone().filter(|_| !f.failed);
        let error = f.notice.clone().filter(|_| f.failed);
        match &f.flow {
            Flow::Ask { purpose, stage, .. } => EncStep::Ask { purpose: purpose_from(*purpose), stage: *stage, note, error },
            Flow::MigratePlan { plan, .. } => EncStep::MigratePlan { text: plan.describe(), error },
            Flow::ShowRecovery { text, .. } => EncStep::ShowRecovery { key: Secret::new(text), note, error },
            Flow::Idle | Flow::Done => EncStep::Done { ok: !f.failed, text: f.notice.clone().unwrap_or_default() },
        }
    }

    /// Hand the form to the job: Argon2id (about a second, 256 MiB), the container and the copy run off the screen's thread. The form goes into the
    /// thread whole (its passwords are zeroized when it ends) and comes back with the result.
    fn spawn(&self) -> EncStep {
        let is_move = self.form.borrow().is_move();
        let mut form = std::mem::take(&mut *self.form.borrow_mut());
        let (progress, cancel) = (self.progress.clone(), self.cancel.clone());
        let (verifier, user) = (self.env.enchome.verifier(), self.env.user.clone());
        let env = self.factory.clone();
        let dir = self.env.dir.clone();
        cancel.store(false, Ordering::SeqCst);
        *lock(&progress) = if is_move { "Checking the plan again".into() } else { String::new() };
        self.moving.set(is_move);
        let words = if is_move { "Moving your files into the encrypted home" } else { "Working on your encrypted home" };
        let started = self.work.start(words, move || {
            let run = std::panic::AssertUnwindSafe(|| {
                let home = match &env {
                    Some(f) => f(),
                    None => EncHome::real(&dir),
                };
                let verify = |pw: &str| verifier(&user, pw);
                let ctx = Ctx { env: &home, user: &user, verify_signin: &verify };
                form.submit_with_cancel(
                    &ctx,
                    &mut |st| {
                        *lock(&progress) = ef::step_words(st);
                        true
                    },
                    &|| cancel.load(Ordering::SeqCst),
                );
            });
            if std::panic::catch_unwind(run).is_err() {
                form = ef::Form::default();
                form.failed = true;
                form.notice = Some("Something went wrong while working on the encrypted home. Nothing was changed that could not be undone; look at its state on this page.".into());
            }
            form
        });
        match started {
            Ok(()) => EncStep::Working { words: words.to_string(), is_move },
            Err(e) => EncStep::Done { ok: false, text: e },
        }
    }
}

impl p::EncHomePort for RealEncHome {
    fn status(&self) -> EncStatus {
        let user = &self.env.user;
        let st = EncHome::for_status(&self.env.dir).status(user);
        let open = EncHome::for_status(&self.env.dir).is_open(user);
        if let Some(b) = iyakki_enchome::take_banner(user) {
            *self.banner.borrow_mut() = Some(b);
        }
        EncStatus {
            state: match st.state {
                State::NotSetUp => EncState::NotSetUp,
                State::Locked => EncState::Locked,
                State::Open => EncState::Open,
                State::Damaged => EncState::Damaged,
            },
            describe: iyakki_enchome::describe_status(&st, open),
            banner: self.banner.borrow().clone(),
            container: st.size_bytes.map(|sz| format!("{} (a file on the data drive, up to {} of files; the file is sparse, so it only takes the space you use).", st.container.display(), iyakki_enchome::human(sz))),
            has_admin_slot: st.has_admin_slot(),
            lock_with_screen: st.meta.lock_with_screen,
            plain_copy: st.plain_copy.is_some(),
        }
    }
    fn begin(&self, purpose: EncPurpose) -> EncStep {
        if self.work.busy().is_some() {
            return EncStep::Done { ok: false, text: "Another operation is still running. Wait for it to finish.".into() };
        }
        let env = self.real_env();
        let user = self.env.user.clone();
        let verify = |pw: &str| self.env.enchome.verify_sign_in(&user, pw);
        let ctx = Ctx { env: &env, user: &user, verify_signin: &verify };
        self.form.borrow_mut().start(purpose_to(purpose), &ctx);
        self.step()
    }
    fn submit(&self, answers: &[Secret]) -> EncStep {
        let ask_two = matches!(&self.form.borrow().flow, Flow::Ask { purpose: Purpose::AdminSlot { enable: true }, stage: 1, .. });
        match &self.form.borrow().flow {
            Flow::Ask { .. } | Flow::ShowRecovery { .. } => {}
            _ => return self.step(),
        }
        if ask_two && (answers.len() < 2 || answers[0].expose() != answers[1].expose() || answers[0].is_empty()) {
            let EncStep::Ask { purpose, stage, note, .. } = self.step() else { return self.step() };
            return EncStep::Ask { purpose, stage, note, error: Some("The two passwords are not the same (or empty).".into()) };
        }
        if self.form.borrow().needs_background() && self.work.busy().is_some() {
            let EncStep::Ask { purpose, stage, note, .. } = self.step() else { return self.step() };
            return EncStep::Ask { purpose, stage, note, error: Some("Another operation is still running. Wait for it to finish, then try again.".into()) };
        }
        let first = answers.first().map(|s| s.expose().to_string()).unwrap_or_default();
        self.form.borrow_mut().type_owned(first);
        if self.form.borrow().needs_background() {
            return self.spawn();
        }
        // typing the recovery key back is quick: it stays on the screen's thread
        let env = self.real_env();
        let user = self.env.user.clone();
        let verify = |pw: &str| self.env.enchome.verify_sign_in(&user, pw);
        let ctx = Ctx { env: &env, user: &user, verify_signin: &verify };
        self.form.borrow_mut().submit(&ctx);
        self.step()
    }
    fn confirm_move(&self) -> EncStep {
        if self.work.busy().is_some() {
            return EncStep::Done { ok: false, text: "Another operation is still running. Wait for it to finish, then press Move again.".into() };
        }
        self.spawn()
    }
    fn poll(&self) -> Option<EncStep> {
        let r = self.work.take()?;
        self.moving.set(false);
        match r {
            Ok(f) => *self.form.borrow_mut() = f,
            Err(e) => {
                *self.form.borrow_mut() = ef::Form { flow: Flow::Idle, notice: Some(e), failed: true };
            }
        }
        Some(self.step())
    }
    fn progress(&self) -> String {
        lock(&self.progress).clone()
    }
    fn cancel_move(&self) {
        if self.moving.get() {
            self.cancel.store(true, Ordering::SeqCst);
        }
    }
    fn lock(&self) -> Result<String, String> {
        EncHome::real(&self.env.dir).lock(&self.env.user).map(|_| "The encrypted home is locked. It opens again at your next sign-in, or with Open.".to_string()).map_err(|e| e.to_string())
    }
    fn set_lock_with_screen(&self, on: bool) -> Result<String, String> {
        EncHome::for_status(&self.env.dir).set_lock_with_screen(&self.env.user, on).map_err(|e| e.to_string())?;
        Ok(if on { "The folder now closes when the screen locks; the lock screen password opens it again." } else { "The folder stays open when the screen locks (it closes at sign-out)." }.to_string())
    }
    fn remove_plain_copy(&self) -> Result<String, String> {
        migrate::remove_plain_copy(&EncHome::real(&self.env.dir), &self.env.user).map_err(|e| e.to_string())
    }
    fn take_request(&self) -> Option<EncPurpose> {
        let r = ef::take_request(&self.env.dir, &self.env.user)?;
        Some(match r {
            Request::Create => EncPurpose::Create,
            Request::Unlock => EncPurpose::Unlock,
            Request::ChangeRecovery => EncPurpose::ChangeRecovery,
            Request::AdminSlotOn => EncPurpose::AdminSlot { enable: true },
            Request::AdminSlotOff => EncPurpose::AdminSlot { enable: false },
            Request::Migrate => EncPurpose::Migrate,
            Request::Export => EncPurpose::Export,
        })
    }
}
