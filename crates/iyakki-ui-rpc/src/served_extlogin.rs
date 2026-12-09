//! Signing in to the external coding agents (Claude Code, GitHub Copilot) over the UI socket (F-SDK-6700, KI-1096): the Settings page of the UI program
//! starts the vendor's sign-in and shows its address, code and QR. Until now the program's facade answered the quiet default and the page said
//! "Starting the vendor's sign-in..." for ever. Objects: `CoreExtLogin` (the machine's sign-in, one per connection) and one `CoreLoginSession` per sign-in.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (nobody signed in: refused). A session belongs to the account that started it;
//!   when another account is signed in on the connection every call is refused. Objects are per connection: a connection that ends drops its sessions,
//!   and a dropped session stops the vendor's program (the `LoginSession` of the core cancels on drop).
//! * What: the program names an agent and a method, as words. It never names a program, an argument, a home folder or an environment: the core reads the
//!   program from the machine's own agent settings, the home from the account, and builds the command with `iyakki_extagentx::login::spec`. An agent
//!   that is not Claude Code or Copilot, and a method that is not one of the three words, are refused in words.
//! * The phone relay (a page on this machine that takes the code from a phone) is one per machine: the account that opened it is the only one that may
//!   take, re-arm or finish it; its label is one of the two agent names.
//! * Limits: 2 sign-ins at once per person, a typed code of at most 4096 characters.
//! * Audit: `extlogin.start`, `extlogin.code`, `extlogin.cancel`, `extlogin.end`, `extlogin.logout`, `extlogin.relay` (names of agents and the fact, never
//!   an address, a code or a token).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_agent_api::{ExtLoginFacet, LoginHandle};
use iyakki_extagentx::login::{Method, Snapshot};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreExtLogin";
const IFACE_SESSION: &str = "CoreLoginSession";
/// Sign-ins one person may hold at once.
pub const MAX_LOGINS_PER_PERSON: usize = 2;
const MAX_CODE: usize = 4096;
/// The two names the relay page may carry.
const RELAY_LABELS: [&str; 2] = ["Claude Code", "GitHub Copilot"];

/// The core's end: the real facet as the root object `CoreExtLogin`.
pub(crate) fn serve_ext_login_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_ext_login" => crate::served::ServedParts::need(&root.parts.ext_login, "external agent sign-in").and_then(|facet| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(ExtLoginObj { facet, svc }))))
        }),
        _ => return None,
    })
}

fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("extlogin.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

fn counts() -> &'static Mutex<HashMap<String, usize>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, usize>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Who opened the machine's phone relay (it is one per machine).
fn relay_owner() -> &'static Mutex<Option<String>> {
    static O: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    O.get_or_init(|| Mutex::new(None))
}

/// The two agents the core knows how to sign in, by the id the settings use.
fn known_agent(agent: &str) -> Result<(), String> {
    if agent == iyakki_extagentx::CLAUDE_CODE || agent == iyakki_extagentx::COPILOT {
        Ok(())
    } else {
        Err(format!("signing in is offered for {} and {} only", iyakki_extagentx::CLAUDE_CODE, iyakki_extagentx::COPILOT))
    }
}

/// The person's vault as the login code needs it, over the core's own vault facet (the value only ever goes into the private folder of the revoke).
struct HandleVault {
    vault: Arc<dyn iyakki_agent_api::VaultRead>,
    user: String,
}

fn vault_err(e: iyakki_shared::vault::VaultError) -> iyakki_extagentx::vaultlogin::VaultErr {
    use iyakki_extagentx::vaultlogin::VaultErr;
    match e {
        iyakki_shared::vault::VaultError::Locked => VaultErr::Locked,
        iyakki_shared::vault::VaultError::NotFound(_) => VaultErr::Missing,
        // the vault's own wording is not passed on
        _ => VaultErr::Failed("the vault could not be used".into()),
    }
}

impl iyakki_extagentx::vaultlogin::CredVault for HandleVault {
    fn get(&self, name: &str) -> Result<zeroize::Zeroizing<String>, iyakki_extagentx::vaultlogin::VaultErr> {
        self.vault.user_get(&self.user, name).map_err(vault_err)
    }
    fn set(&self, name: &str, value: &str) -> Result<(), iyakki_extagentx::vaultlogin::VaultErr> {
        self.vault.user_set(&self.user, name, value).map_err(vault_err)
    }
    fn delete(&self, name: &str) -> Result<(), iyakki_extagentx::vaultlogin::VaultErr> {
        self.vault.user_delete(&self.user, name).map_err(vault_err)
    }
}

struct ExtLoginObj {
    facet: Arc<dyn ExtLoginFacet>,
    svc: Arc<dyn iyakki_agent_api::ServicesHandle>,
}

/// The key of the per-person count: the machine's services (one per core; tests keep several cores in one process) and the person.
fn count_key(svc: &Arc<dyn iyakki_agent_api::ServicesHandle>, who: &str) -> String {
    format!("{:x}/{who}", Arc::as_ptr(svc) as *const () as usize)
}

impl ExtLoginObj {
    fn home_of(&self, me: &str) -> PathBuf {
        self.facet.login_home(me, self.svc.dir())
    }

    /// The command of the vendor's sign-in, built here from the agent's name and the method's word: the program is the machine's own setting, the home is
    /// the account's.
    fn spec(&self, me: &str, agent: &str, label: &str, method: &str) -> Result<iyakki_extagentx::login::Spec, String> {
        known_agent(agent)?;
        let method = Method::from_word(method).ok_or_else(|| "that sign-in method is not offered".to_string())?;
        let cfg = self.svc.agents_cfg();
        let program = cfg.agent(agent).ok_or_else(|| "that agent is not set up on this computer".to_string())?.program();
        let home = iyakki_extagentx::agentaccounts::account_home(&self.home_of(me), agent, label);
        iyakki_extagentx::login::spec(agent, &program, method, &home).ok_or_else(|| "that agent cannot sign in from here".to_string())
    }

    /// The accounts of this person: the list lives in THEIR vault.
    fn book(&self, me: &str) -> iyakki_extagentx::agentaccounts::Accounts {
        iyakki_extagentx::agentaccounts::Accounts::new(Arc::new(HandleVault { vault: self.svc.vault_facet(), user: me.to_string() }))
    }

    /// The vendor-side logout of one account's vaulted login, in the account's own home and from its own vault entry. `None`: nothing to say (not Claude Code, the default account, no login held).
    fn vendor_logout(&self, me: &str, kind: &str, label: &str) -> Option<String> {
        if kind != iyakki_extagentx::CLAUDE_CODE || label == iyakki_extagentx::agentaccounts::DEFAULT || !self.book(me).list(kind).is_ok_and(|l| l.iter().any(|a| a.label == label)) {
            return None;
        }
        let entry = iyakki_extagentx::agentaccounts::vault_entry(kind, label)?;
        let cfg = self.svc.agents_cfg();
        let program = cfg.agent(kind)?.program();
        let vault: Arc<dyn iyakki_extagentx::vaultlogin::CredVault> = Arc::new(iyakki_extagentx::agentaccounts::EntryAlias::new(Arc::new(HandleVault { vault: self.svc.vault_facet(), user: me.to_string() }), iyakki_extagentx::vaultlogin::CLAUDE_VAULT, &entry));
        let home = iyakki_extagentx::agentaccounts::account_home(&self.home_of(me), kind, label);
        let facet = self.facet.clone();
        match iyakki_extagentx::vaultlogin::revoke_vaulted(kind, vault, &home, &self.facet.revoke_run_root(), &|private_home| facet.logout(kind, &program, private_home)) {
            iyakki_extagentx::vaultlogin::Revoked::Done(_) => Some("The vendor signed the account out.".to_string()),
            iyakki_extagentx::vaultlogin::Revoked::NotHeld => None,
            iyakki_extagentx::vaultlogin::Revoked::Failed(_) => Some("The vendor could not be told to sign it out.".to_string()),
        }
    }

    fn start(&self, reg: &Registry<'_>, agent: &str, method: &str) -> Result<u64, String> {
        self.start_for(reg, agent, iyakki_extagentx::agentaccounts::DEFAULT, method)
    }

    /// The sign-in of one named account: it must exist (the default always does) before any program runs, and its home is the account's.
    fn start_account(&self, reg: &Registry<'_>, agent: &str, label: &str, method: &str) -> Result<u64, String> {
        let me = acting(reg)?;
        known_agent(agent)?;
        if label != iyakki_extagentx::agentaccounts::DEFAULT && !self.book(&me).list(agent)?.iter().any(|a| a.label == label) {
            return Err(format!("there is no account {label} of {agent}"));
        }
        self.start_for(reg, agent, label, method)
    }

    fn start_for(&self, reg: &Registry<'_>, agent: &str, label: &str, method: &str) -> Result<u64, String> {
        let me = acting(reg)?;
        let spec = self.spec(&me, agent, label, method)?;
        if label != iyakki_extagentx::agentaccounts::DEFAULT {
            // the account's own folder is the core's to make: the vendor's program signs in under it
            std::fs::create_dir_all(iyakki_extagentx::agentaccounts::account_home(&self.home_of(&me), agent, label)).map_err(|_| "the folder of this account could not be made".to_string())?;
        }
        let shown = iyakki_extagentx::agentaccounts::account_id(agent, label);
        {
            let mut c = counts().lock().unwrap_or_else(PoisonError::into_inner);
            let mine = c.entry(count_key(&self.svc, &me)).or_default();
            if *mine >= MAX_LOGINS_PER_PERSON {
                return Err(format!("you already have {MAX_LOGINS_PER_PERSON} sign-ins running: cancel one first"));
            }
            *mine += 1;
        }
        let handle = match self.facet.start(&spec) {
            Some(h) => h,
            None => {
                give(&count_key(&self.svc, &me));
                return Err(format!("{}: this core cannot start the vendor's sign-in", iyakki_agent_api::UNAVAILABLE_S6B));
            }
        };
        let id = reg.add(Obj::Served(Arc::new(SessionObj { owner: me.clone(), agent: shown.clone(), handle, count: count_key(&self.svc, &me), audit: reg.side().audit, ended: AtomicBool::new(false) })));
        if id == 0 {
            // too many objects on the connection: the object was never kept, its drop stopped the program and gave the count back
            return Err("this connection holds too many objects".into());
        }
        audit_line(reg, "start", &me, &format!("the sign-in of {shown} started"));
        Ok(id)
    }

    fn relay_mine(&self, reg: &Registry<'_>) -> Result<String, String> {
        let me = acting(reg)?;
        match relay_owner().lock().unwrap_or_else(PoisonError::into_inner).as_deref() {
            Some(o) if o == me => Ok(me),
            _ => Err("the phone page was not opened by you".into()),
        }
    }
}

fn give(who: &str) {
    let mut c = counts().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(n) = c.get_mut(who) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            c.remove(who);
        }
    }
}

impl Served for ExtLoginObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "login_home" => acting(reg).and_then(|me| ser(&self.home_of(&me).display().to_string())),
            "start" => de::<(String, String)>(a).and_then(|(agent, method)| self.start(reg, &agent, &method).and_then(|id| ser(&id))),
            "logout" => de::<(String,)>(a).and_then(|(agent,)| {
                let me = acting(reg)?;
                let r = known_agent(&agent).and_then(|()| {
                    let cfg = self.svc.agents_cfg();
                    let program = cfg.agent(&agent).ok_or_else(|| "that agent is not set up on this computer".to_string())?.program();
                    self.facet.logout(&agent, &program, &self.home_of(&me))
                });
                audit_line(reg, "logout", &me, &format!("{agent} {}", if r.is_ok() { "signed out" } else { "was not signed out" }));
                ser(&r)
            }),
            // F-SDK-9573: the whole vendor-side revoke is the core's: its vault for the signed-in person, its home for them, its private folders and the program from its own settings. The program names
            // only the agent. The answer is the words the person is told; the audit line holds the fact only (never a token or a path).
            "revoke" => de::<(String,)>(a).and_then(|(agent,)| {
                let me = acting(reg)?;
                known_agent(&agent)?;
                let cfg = self.svc.agents_cfg();
                let program = cfg.agent(&agent).ok_or_else(|| "that agent is not set up on this computer".to_string())?.program();
                let vault: Arc<dyn iyakki_extagentx::vaultlogin::CredVault> = Arc::new(HandleVault { vault: self.svc.vault_facet(), user: me.clone() });
                let facet = self.facet.clone();
                let r = iyakki_extagentx::vaultlogin::revoke_vaulted(&agent, vault, &self.home_of(&me), &self.facet.revoke_run_root(), &|private_home| facet.logout(&agent, &program, private_home));
                let fact = match &r {
                    iyakki_extagentx::vaultlogin::Revoked::Done(_) => "the vendor ended the session",
                    iyakki_extagentx::vaultlogin::Revoked::NotHeld => "no login in the vault",
                    iyakki_extagentx::vaultlogin::Revoked::Failed(_) => "the vendor was not told",
                };
                audit_line(reg, "revoke", &me, &format!("{agent}: {fact}"));
                ser(&r)
            }),
            // F-SDK-9955a: the accounts of one agent kind, over the person's own vault; names only in the audit.
            "accounts" => de::<(String,)>(a).and_then(|(kind,)| {
                let me = acting(reg)?;
                if !iyakki_extagentx::agentaccounts::known_kind(&kind) {
                    return ser(&Err::<Vec<iyakki_extagentx::agentaccounts::Account>, String>(format!("`{kind}` has no kept login, so it has no accounts")));
                }
                ser(&self.book(&me).list(&kind))
            }),
            "add_account" => de::<(String, String)>(a).and_then(|(kind, label)| {
                let me = acting(reg)?;
                let r = self.book(&me).add(&kind, &label);
                audit_line(reg, "account_add", &me, &format!("{kind} {label}: {}", if r.is_ok() { "added" } else { "refused" }));
                ser(&r)
            }),
            "remove_account" => de::<(String, String)>(a).and_then(|(kind, label)| {
                let me = acting(reg)?;
                // the vendor's own logout of THAT account's vaulted login comes first (Claude Code only; Copilot signs out inside its program); a failure does not keep the account
                let vendor = self.vendor_logout(&me, &kind, &label);
                let mut r = self.book(&me).remove(&kind, &label);
                if let (Ok(said), Some(extra)) = (r.as_mut(), vendor.as_ref()) {
                    said.push(' ');
                    said.push_str(extra);
                }
                audit_line(reg, "account_remove", &me, &format!("{kind} {label}: {}", if r.is_ok() { "removed" } else { "refused" }));
                ser(&r)
            }),
            "default_account" => acting(reg).and_then(|me| ser(&self.book(&me).default_id())),
            "set_default_account" => de::<(String,)>(a).and_then(|(id,)| {
                let me = acting(reg)?;
                let r = self.book(&me).set_default(&id);
                audit_line(reg, "account_default", &me, &format!("{id}: {}", if r.is_ok() { "now the default" } else { "refused" }));
                ser(&r)
            }),
            "start_account" => de::<(String, String, String)>(a).and_then(|(agent, label, method)| self.start_account(reg, &agent, &label, &method).and_then(|id| ser(&id))),
            "relay_open" => de::<(String,)>(a).and_then(|(label,)| {
                let me = acting(reg)?;
                if !RELAY_LABELS.contains(&label.as_str()) {
                    return Err("that name is not one of the agents".into());
                }
                let token = self.facet.relay_open(&label);
                if token.is_empty() {
                    *relay_owner().lock().unwrap_or_else(PoisonError::into_inner) = None;
                } else {
                    *relay_owner().lock().unwrap_or_else(PoisonError::into_inner) = Some(me.clone());
                    audit_line(reg, "relay", &me, "the phone page was opened");
                }
                ser(&token)
            }),
            "relay_port" => acting(reg).and_then(|_| ser(&self.facet.relay_port())),
            "relay_take_submitted" => self.relay_mine(reg).and_then(|me| {
                let got = self.facet.relay_take_submitted();
                if got.is_some() {
                    audit_line(reg, "relay", &me, "a code came from the phone");
                }
                ser(&got)
            }),
            "relay_rearm" => self.relay_mine(reg).and_then(|_| {
                self.facet.relay_rearm();
                ser(&true)
            }),
            "relay_finish" => self.relay_mine(reg).and_then(|me| {
                self.facet.relay_finish();
                *relay_owner().lock().unwrap_or_else(PoisonError::into_inner) = None;
                audit_line(reg, "relay", &me, "the phone page was closed");
                ser(&true)
            }),
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

struct SessionObj {
    owner: String,
    agent: String,
    handle: Arc<dyn LoginHandle>,
    /// The key this sign-in is counted under.
    count: String,
    audit: Option<Arc<dyn Fn(&str, &str) + Send + Sync>>,
    ended: AtomicBool,
}

impl SessionObj {
    fn line(&self, call: &str, what: &str) {
        if let Some(f) = &self.audit {
            f(&format!("extlogin.{call}"), &format!("{} via the UI program: {what}", self.owner));
        }
    }
}

impl Drop for SessionObj {
    fn drop(&mut self) {
        // the connection ended or the program let go: the vendor's program stops (the handle cancels on drop; it is also asked, in case another holder keeps it)
        if !self.ended.swap(true, Ordering::SeqCst) {
            self.handle.cancel();
            self.line("end", &format!("the sign-in of {} ended", self.agent));
        }
        give(&self.count);
    }
}

impl Served for SessionObj {
    fn iface(&self) -> &'static str {
        IFACE_SESSION
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        if me != self.owner {
            return Err(format!("{me} is signed in on this connection and this sign-in is not theirs"));
        }
        match method {
            "snapshot" => ser(&self.handle.snapshot()),
            "send_code" => de::<(String,)>(a).and_then(|(text,)| {
                if text.chars().count() > MAX_CODE {
                    return Err("that is too long to be a code".into());
                }
                self.handle.send_line(&text);
                // only the fact: never the code
                self.line("code", &format!("a code was handed to the sign-in of {}", self.agent));
                ser(&true)
            }),
            "cancel" => {
                self.handle.cancel();
                self.line("cancel", &format!("the sign-in of {} was cancelled", self.agent));
                ser(&true)
            }
            other => Err(format!("{IFACE_SESSION} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The sign-in as the program has it: asks the core for everything; names only an agent and a method.
pub struct RemoteExtLogin {
    rpc: Rpc,
    obj: u64,
}

impl RemoteExtLogin {
    /// Ask the core for its sign-in object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteExtLogin>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_ext_login", json!([]))?;
        Ok(Arc::new(RemoteExtLogin { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl ExtLoginFacet for RemoteExtLogin {
    fn login_home(&self, _user: &str, data: &std::path::Path) -> PathBuf {
        self.ask::<String>("login_home", json!([])).map(PathBuf::from).unwrap_or_else(|_| data.to_path_buf())
    }
    /// A spec made in the program is never carried out: the core builds its own. Without the agent and the method this call has nothing to say.
    fn start(&self, _spec: &iyakki_extagentx::login::Spec) -> Option<Arc<dyn LoginHandle>> {
        None
    }
    fn start_named(&self, agent: &str, method: Method, _spec: &iyakki_extagentx::login::Spec) -> Result<Arc<dyn LoginHandle>, String> {
        let obj = self.ask::<u64>("start", json!([agent, method.word()]))?;
        Ok(Arc::new(RemoteLogin { rpc: self.rpc.clone(), obj }))
    }
    fn logout(&self, agent: &str, _program: &str, _home: &std::path::Path) -> Result<String, String> {
        self.ask::<Result<String, String>>("logout", json!([agent]))?
    }
    /// F-SDK-9573: the core does the whole revoke (its vault, its home for the person, its private folders); the program's own `vault`, `program` and `home` are never sent. A core that does not answer
    /// the call (an older core, a lost link) is a facet that did not do it: `None`, and the caller falls back.
    fn revoke_vaulted(&self, agent: &str) -> Option<iyakki_extagentx::vaultlogin::Revoked> {
        self.ask::<iyakki_extagentx::vaultlogin::Revoked>("revoke", json!([agent])).ok()
    }
    fn accounts(&self, kind: &str) -> Result<Vec<iyakki_extagentx::agentaccounts::Account>, String> {
        self.ask::<Result<Vec<iyakki_extagentx::agentaccounts::Account>, String>>("accounts", json!([kind]))?
    }
    fn add_account(&self, kind: &str, label: &str) -> Result<iyakki_extagentx::agentaccounts::Account, String> {
        self.ask::<Result<iyakki_extagentx::agentaccounts::Account, String>>("add_account", json!([kind, label]))?
    }
    fn remove_account(&self, kind: &str, label: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("remove_account", json!([kind, label]))?
    }
    fn default_account(&self) -> Result<String, String> {
        self.ask::<Result<String, String>>("default_account", json!([]))?
    }
    fn set_default_account(&self, id: &str) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_default_account", json!([id]))?
    }
    fn start_account_named(&self, agent: &str, label: &str, method: Method, _spec: &iyakki_extagentx::login::Spec) -> Result<Arc<dyn LoginHandle>, String> {
        let obj = self.ask::<u64>("start_account", json!([agent, label, method.word()]))?;
        Ok(Arc::new(RemoteLogin { rpc: self.rpc.clone(), obj }))
    }
    fn relay_open(&self, label: &str) -> String {
        self.ask::<String>("relay_open", json!([label])).unwrap_or_default()
    }
    fn relay_port(&self) -> Option<(u16, bool)> {
        self.ask::<Option<(u16, bool)>>("relay_port", json!([])).unwrap_or(None)
    }
    fn relay_take_submitted(&self) -> Option<String> {
        self.ask::<Option<String>>("relay_take_submitted", json!([])).unwrap_or(None)
    }
    fn relay_rearm(&self) {
        let _ = self.ask::<bool>("relay_rearm", json!([]));
    }
    fn relay_finish(&self) {
        let _ = self.ask::<bool>("relay_finish", json!([]));
    }
}

/// What the program has when the core serves no sign-in: every start is refused with the core's own reason, in words.
pub struct RefusingExtLogin(pub String);

impl ExtLoginFacet for RefusingExtLogin {
    fn start_named(&self, _agent: &str, _method: Method, _spec: &iyakki_extagentx::login::Spec) -> Result<Arc<dyn LoginHandle>, String> {
        Err(self.0.clone())
    }
    fn logout(&self, _agent: &str, _program: &str, _home: &std::path::Path) -> Result<String, String> {
        Err(self.0.clone())
    }
}

/// One sign-in of the core, as a handle: the page polls `snapshot`, types a code with `send_line`, stops it with `cancel`; letting go of the handle
/// stops it too.
struct RemoteLogin {
    rpc: Rpc,
    obj: u64,
}

impl LoginHandle for RemoteLogin {
    fn snapshot(&self) -> Snapshot {
        match self.rpc.call::<Snapshot>(IFACE_SESSION, self.obj, "snapshot", json!([])) {
            Ok(s) => s,
            Err(why) => Snapshot { phase: iyakki_extagentx::login::Phase::Failed(why.clone()), url: None, code: None, wants_input: false, question: None, note: None, line: why },
        }
    }
    fn cancel(&self) {
        let _ = self.rpc.call::<bool>(IFACE_SESSION, self.obj, "cancel", json!([]));
    }
    fn send_line(&self, text: &str) {
        let _ = self.rpc.call::<bool>(IFACE_SESSION, self.obj, "send_code", json!([text]));
    }
}

impl Drop for RemoteLogin {
    fn drop(&mut self) {
        let _ = self.rpc.call::<bool>(IFACE_SESSION, self.obj, "cancel", json!([]));
        self.rpc.release(self.obj);
    }
}
