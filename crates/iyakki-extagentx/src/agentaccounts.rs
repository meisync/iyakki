//! Several accounts of one agent kind (F-SDK-9955; design: docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md, "How the core keeps several
//! accounts"). The plain rules and the list, over the person's vault through [`CredVault`] (a fake in the tests). Nothing here logs, runs a
//! program or touches a file: the caller (the core's facet) does the home folders and the audit lines, and a sentence returned here names no
//! secret.
//!
//! * An account is `(kind, label)`; the kind is `claude-code` or `copilot`. Its id is the kind alone for `default` (today's ids do not change)
//!   and `<kind>@<label>` for any other.
//! * The login of `default` stays in today's vault entry; another account keeps its login in `cloud/agents/<kind>/<label>`.
//! * The list of accounts and the default account are one small JSON entry (`agent-accounts`) in the vault itself: it holds labels only.
//! * Each account has its own home folder under the person's home (`.iyakki/agents/<kind>/<label>`), the program's `HOME` or config folder
//!   for that run; `default` keeps the person's home.
//!
//! To remove: delete this module, its tests and the callers named in the design doc.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::vaultlogin::{vault_name, CredVault, VaultErr};
use crate::{CLAUDE_CODE, COPILOT};

/// The label of the account every kind has from the start (today's login).
pub const DEFAULT: &str = "default";
/// The vault entry holding the list of accounts and the default account (labels only, never a secret).
pub const INDEX_ENTRY: &str = "agent-accounts";
/// The most accounts of one kind, the default included.
pub const MAX_PER_KIND: usize = 8;
const MAX_LABEL: usize = 28;
const UNLOCK: &str = "unlock the vault: sign in with your password";

/// One account as the page and the tools show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub kind: String,
    pub label: String,
    /// `claude-code` for the default account, `claude-code@work` for another.
    pub id: String,
    /// The vault entry that keeps its login.
    pub entry: String,
}

/// The kinds that keep a login in the vault.
pub fn known_kind(kind: &str) -> bool {
    kind == CLAUDE_CODE || kind == COPILOT
}

/// Lowercase letters, digits, `-` and `_`, 1 to 28 characters; `default` is the first account of every kind and cannot be added.
pub fn valid_label(label: &str) -> Result<(), String> {
    if label == DEFAULT {
        return Err(format!("`{DEFAULT}` is the first account of every kind and already exists: choose another name"));
    }
    if label.is_empty() || label.len() > MAX_LABEL || !label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') {
        return Err(format!("an account name is 1 to {MAX_LABEL} characters: lowercase letters, digits, - and _"));
    }
    Ok(())
}

pub fn account_id(kind: &str, label: &str) -> String {
    if label == DEFAULT {
        kind.to_string()
    } else {
        format!("{kind}@{label}")
    }
}

/// `(kind, label)` of an id, `None` for anything that is not one account of a known kind (`custom:x` has no kept login).
pub fn parse_id(id: &str) -> Option<(String, String)> {
    let (kind, label) = match id.split_once('@') {
        None => (id, DEFAULT),
        Some((k, l)) => (k, l),
    };
    if !known_kind(kind) || (label != DEFAULT && valid_label(label).is_err()) || id.ends_with("@default") {
        return None;
    }
    Some((kind.to_string(), label.to_string()))
}

/// Where the login of an account is kept in the vault: today's entry for `default`, the `cloud/agents` tree for another.
pub fn vault_entry(kind: &str, label: &str) -> Option<String> {
    if !known_kind(kind) {
        return None;
    }
    if label == DEFAULT {
        return vault_name(kind).map(str::to_string);
    }
    Some(format!("cloud/agents/{kind}/{label}"))
}

/// The folder an account's program runs in (`HOME`, or the config folder of Claude Code): the person's home for `default`.
pub fn account_home(home: &Path, kind: &str, label: &str) -> PathBuf {
    if label == DEFAULT {
        home.to_path_buf()
    } else {
        home.join(".iyakki").join("agents").join(kind).join(label)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    accounts: Vec<(String, String)>,
    #[serde(default)]
    default: String,
}

pub struct Accounts {
    vault: Arc<dyn CredVault>,
}

fn said(e: VaultErr) -> String {
    match e {
        VaultErr::Locked => UNLOCK.to_string(),
        VaultErr::Missing => "the vault has no such entry".to_string(),
        // the vault's own wording names no value; it is still not passed on
        VaultErr::Failed(_) => "the vault could not be used".to_string(),
    }
}

impl Accounts {
    pub fn new(vault: Arc<dyn CredVault>) -> Accounts {
        Accounts { vault }
    }

    /// The saved index with every bad or repeated entry dropped; a missing or damaged entry is an empty index, a locked vault is an error.
    fn load(&self) -> Result<Index, String> {
        let mut idx: Index = match self.vault.get(INDEX_ENTRY) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
            Err(VaultErr::Missing) => Index::default(),
            Err(e) => return Err(said(e)),
        };
        let mut seen = std::collections::BTreeSet::new();
        idx.accounts.retain(|(k, l)| known_kind(k) && valid_label(l).is_ok() && seen.insert((k.clone(), l.clone())));
        if !self.exists(&idx, &idx.default) {
            idx.default = CLAUDE_CODE.to_string();
        }
        Ok(idx)
    }

    fn exists(&self, idx: &Index, id: &str) -> bool {
        match parse_id(id) {
            Some((_, l)) if l == DEFAULT => true,
            Some((k, l)) => idx.accounts.iter().any(|(ik, il)| *ik == k && *il == l),
            None => false,
        }
    }

    fn save(&self, idx: &Index) -> Result<(), String> {
        let text = serde_json::to_string(idx).map_err(|_| "the account list could not be written".to_string())?;
        self.vault.set(INDEX_ENTRY, &text).map_err(said)
    }

    fn account(kind: &str, label: &str) -> Account {
        Account { kind: kind.to_string(), label: label.to_string(), id: account_id(kind, label), entry: vault_entry(kind, label).unwrap_or_default() }
    }

    /// The accounts of one kind: `default` first, then the others in the order they were added. Writes nothing.
    pub fn list(&self, kind: &str) -> Result<Vec<Account>, String> {
        let idx = self.load()?;
        let mut v = vec![Self::account(kind, DEFAULT)];
        v.extend(idx.accounts.iter().filter(|(k, _)| k == kind).map(|(k, l)| Self::account(k, l)));
        Ok(v)
    }

    /// The id of the account used for new chats when none is chosen.
    pub fn default_id(&self) -> Result<String, String> {
        Ok(self.load()?.default)
    }

    pub fn set_default(&self, id: &str) -> Result<(), String> {
        let mut idx = self.load()?;
        let Some((k, l)) = parse_id(id) else { return Err(format!("`{id}` is not an account (claude-code, claude-code@NAME, copilot, copilot@NAME)")) };
        if !self.exists(&idx, id) {
            return Err(format!("there is no account {l} of {k}"));
        }
        idx.default = account_id(&k, &l);
        self.save(&idx)
    }

    /// Adds an empty account (the login comes next, through the usual sign-in). Refuses a bad or used name, a kind with no kept login and a kind with too many.
    pub fn add(&self, kind: &str, label: &str) -> Result<Account, String> {
        if !known_kind(kind) {
            return Err(format!("`{kind}` has no kept login, so it has no accounts"));
        }
        valid_label(label)?;
        let mut idx = self.load()?;
        if idx.accounts.iter().any(|(k, l)| k == kind && l == label) {
            return Err(format!("{kind} already has an account named {label}"));
        }
        if idx.accounts.iter().filter(|(k, _)| k == kind).count() + 1 >= MAX_PER_KIND {
            return Err(format!("at most {MAX_PER_KIND} accounts of one kind"));
        }
        idx.accounts.push((kind.to_string(), label.to_string()));
        self.save(&idx)?;
        Ok(Self::account(kind, label))
    }

    /// Forgets an account and deletes its login from the vault. `default` stays (to remove its login use the sign-out).
    pub fn remove(&self, kind: &str, label: &str) -> Result<String, String> {
        if label == DEFAULT {
            return Err("the default account of a kind cannot be removed: sign out of it instead".to_string());
        }
        let mut idx = self.load()?;
        if !idx.accounts.iter().any(|(k, l)| k == kind && l == label) {
            return Err(format!("there is no account {label} of {kind}"));
        }
        let was_default = idx.default == account_id(kind, label);
        idx.accounts.retain(|(k, l)| !(k == kind && l == label));
        if was_default {
            idx.default = CLAUDE_CODE.to_string();
        }
        // the list first: an entry left in the vault is harmless, a listed account without its login is not worse than a new one
        self.save(&idx)?;
        match self.vault_entry_delete(kind, label) {
            Ok(()) => Ok(format!("account {label} of {kind} removed, and its login forgotten")),
            Err(e) => Ok(format!("account {label} of {kind} removed; its login could not be deleted from the vault ({e})")),
        }
    }

    fn vault_entry_delete(&self, kind: &str, label: &str) -> Result<(), String> {
        let Some(entry) = vault_entry(kind, label) else { return Ok(()) };
        match self.vault.delete(&entry) {
            Ok(()) | Err(VaultErr::Missing) => Ok(()),
            Err(e) => Err(said(e)),
        }
    }
}

/// A vault that answers one entry name from another entry: the run folder of Claude Code reads and writes the credential under `from` (today's entry); for another account the same code runs over
/// that account's own entry, so the refreshed credential goes back to the account and never to the default's. Every other name passes through.
pub struct EntryAlias {
    inner: Arc<dyn CredVault>,
    from: String,
    to: String,
}

impl EntryAlias {
    pub fn new(inner: Arc<dyn CredVault>, from: &str, to: &str) -> EntryAlias {
        EntryAlias { inner, from: from.to_string(), to: to.to_string() }
    }
    fn name<'a>(&'a self, n: &'a str) -> &'a str {
        if n == self.from {
            &self.to
        } else {
            n
        }
    }
}

impl CredVault for EntryAlias {
    fn get(&self, name: &str) -> Result<zeroize::Zeroizing<String>, VaultErr> {
        self.inner.get(self.name(name))
    }
    fn set(&self, name: &str, value: &str) -> Result<(), VaultErr> {
        self.inner.set(self.name(name), value)
    }
    fn delete(&self, name: &str) -> Result<(), VaultErr> {
        self.inner.delete(self.name(name))
    }
}
