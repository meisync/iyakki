//! The Claude Code and GitHub Copilot logins kept in the person's vault, not in plain files (KI-3938, owner decision 2026-12-03).
//! Design and what is and is not verified: `docs/development/AGENT-LOGINS-VAULT.md`.
//!
//! * After a login the credential goes into the vault ([`move_to_vault`]) and the plain file is scrubbed.
//! * Copilot: every start gets the token from the vault in its token variable, for that process only (the existing `agent_vault_token`).
//! * Claude Code: every run gets a private run folder ([`RunFolder`]): mode 0700 on a run folder that is memory-backed on the device, the
//!   credential file inside (0600), everything else of the person's `.claude` folder linked in. It is the program's `CLAUDE_CONFIG_DIR` for that run.
//!   When the run ends the credential is read back into the vault if the program refreshed it, files the program made are kept, and the folder goes.
//! * The vault is reached only through [`CredVault`] (a fake in the tests). Nothing here logs; every sentence returned is fixed text that names
//!   neither a token nor the path of one.
//!
//! To remove: delete this module, its tests and the callers named in the design doc.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use zeroize::Zeroizing;

/// The name of Claude Code's entry in the person's vault: the whole credential file (the OAuth access and refresh token), as the program wrote it.
pub const CLAUDE_VAULT: &str = "claude-code";
/// The person's answer to "keep logins in the vault?" (`yes` / `no`), kept in the vault itself.
pub const CONSENT_VAULT: &str = "agent-logins";
/// The credential file inside Claude Code's config folder.
pub const CRED_FILE: &str = ".credentials.json";
/// A vault entry may hold 64 KiB; a credential file is a few hundred bytes.
const MAX_CRED: u64 = 64 * 1024;

const UNLOCK: &str = "unlock the vault: sign in with your password";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultErr {
    Locked,
    Missing,
    /// Another failure, in plain words (never a value).
    Failed(String),
}

/// The person's vault as far as logins need it. The core's real vault and the tests' fake both come in through this.
pub trait CredVault: Send + Sync {
    fn get(&self, name: &str) -> Result<Zeroizing<String>, VaultErr>;
    fn set(&self, name: &str, value: &str) -> Result<(), VaultErr>;
    fn delete(&self, name: &str) -> Result<(), VaultErr>;
}

/// Where an agent's login is kept now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    Vault,
    PlainFile,
    /// In the vault and a plain file is still there (the scrub failed).
    Both,
    None,
    /// The vault is locked and no plain file is there: nobody can say.
    Locked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    Done,
    /// In the vault, but the plain file could not be cleaned.
    DoneFileKept,
    NothingToMove,
    Locked,
    Failed(String),
}

fn label(agent: &str) -> &'static str {
    if agent == crate::COPILOT {
        "GitHub Copilot"
    } else {
        "Claude Code"
    }
}

/// The vault entry of an agent (`None` for an agent with no kept login).
pub fn vault_name(agent: &str) -> Option<&'static str> {
    match agent {
        crate::CLAUDE_CODE => Some(CLAUDE_VAULT),
        crate::COPILOT => Some(crate::login::COPILOT_VAULT),
        _ => None,
    }
}

fn cred_path(home: &Path) -> PathBuf {
    home.join(".claude").join(CRED_FILE)
}

/// The text of the plain credential file of Claude Code, when it holds one (a size cap; never logged).
fn read_cred(path: &Path) -> Option<Zeroizing<String>> {
    let f = std::fs::File::open(path).ok()?;
    if f.metadata().ok()?.len() > MAX_CRED {
        return None;
    }
    let mut s = String::new();
    std::io::Read::read_to_string(&mut &f, &mut s).ok()?;
    let z = Zeroizing::new(s);
    (!z.trim().is_empty()).then_some(z)
}

fn is_cred_json(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).map(|v| v.as_object().is_some_and(|o| !o.is_empty())).unwrap_or(false)
}

fn plain_present(agent: &str, home: &Path) -> bool {
    match agent {
        crate::CLAUDE_CODE => read_cred(&cred_path(home)).is_some(),
        crate::COPILOT => crate::login::copilot_file_token(home).is_some(),
        _ => false,
    }
}

/// Where the login of `agent` is kept now. Reads no token into the answer.
pub fn storage(agent: &str, vault: &dyn CredVault, home: &Path) -> Storage {
    let Some(name) = vault_name(agent) else { return Storage::None };
    storage_as(agent, name, vault, home)
}

/// [`storage`] for one named vault entry (the entry of another account of the kind, F-SDK-9955a).
pub fn storage_as(agent: &str, name: &str, vault: &dyn CredVault, home: &Path) -> Storage {
    let plain = plain_present(agent, home);
    match vault.get(name) {
        Ok(_) => if plain { Storage::Both } else { Storage::Vault },
        Err(VaultErr::Locked) => if plain { Storage::PlainFile } else { Storage::Locked },
        Err(_) => if plain { Storage::PlainFile } else { Storage::None },
    }
}

/// Overwrite the plain credential file with zeros and remove it; the folder and everything else stay.
fn scrub_cred_file(path: &Path) -> Result<(), ()> {
    let Ok(meta) = std::fs::metadata(path) else { return Ok(()) };
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.write_all(&vec![0u8; meta.len() as usize]);
        let _ = f.sync_all();
    }
    std::fs::remove_file(path).map_err(|_| ())
}

/// Put the login the program just wrote into the vault and take it out of the plain file. The caller has the person's consent.
pub fn move_to_vault(agent: &str, vault: &dyn CredVault, home: &Path) -> Moved {
    let Some(name) = vault_name(agent) else { return Moved::NothingToMove };
    move_to_vault_as(agent, name, vault, home)
}

/// [`move_to_vault`] into one named entry: another account of the kind keeps its login in its own entry (`agentaccounts::vault_entry`) and the home is that account's (F-SDK-9955a).
pub fn move_to_vault_as(agent: &str, name: &str, vault: &dyn CredVault, home: &Path) -> Moved {
    match agent {
        crate::CLAUDE_CODE => {
            let Some(text) = read_cred(&cred_path(home)) else { return Moved::NothingToMove };
            if !is_cred_json(&text) {
                return Moved::Failed("the login file could not be understood".into());
            }
            match vault.set(name, &text) {
                Ok(()) => {}
                Err(VaultErr::Locked) => return Moved::Locked,
                Err(_) => return Moved::Failed("the login could not be put in your vault".into()),
            }
            if scrub_cred_file(&cred_path(home)).is_ok() { Moved::Done } else { Moved::DoneFileKept }
        }
        _ => {
            let Some(found) = crate::login::copilot_file_token(home) else { return Moved::NothingToMove };
            match vault.set(name, &crate::login::vault_entry(&found.login, &found.token)) {
                Ok(()) => {}
                Err(VaultErr::Locked) => return Moved::Locked,
                Err(_) => return Moved::Failed("the login could not be put in your vault".into()),
            }
            if crate::login::scrub_copilot_file(home, false).is_ok() { Moved::Done } else { Moved::DoneFileKept }
        }
    }
}

/// The words for the person after a move, and whether it went well.
pub fn say_moved(agent: &str, m: &Moved) -> (String, bool) {
    let who = label(agent);
    match m {
        Moved::Done => (format!("The {who} login is now in your vault. It was taken out of the plain file; IYAKKI gives it to {who} when it starts it."), true),
        Moved::DoneFileKept => (format!("The {who} login is in your vault, but the plain file could not be cleaned. Sign out and in again, or move it again from Settings → Agents."), false),
        Moved::NothingToMove => (format!("No plain {who} login was found to move into your vault."), false),
        Moved::Locked => (format!("Your vault is locked, so the {who} login stays in a plain file in your home folder. To change that, {UNLOCK}, then move it from Settings → Agents."), false),
        Moved::Failed(why) => (format!("The {who} login could not be moved into your vault ({why}); it stays where it is."), false),
    }
}

/// One line for the state of an agent's login (the chat tool and the screen).
pub fn say_storage(agent: &str, s: Storage) -> String {
    let who = label(agent);
    match s {
        Storage::Vault => format!("{who} login: in the vault"),
        Storage::PlainFile => format!("{who} login: in a plain file in your home folder (not yet in the vault)"),
        Storage::Both => format!("{who} login: in the vault, and a plain copy is still in your home folder"),
        Storage::None => format!("{who} login: none"),
        Storage::Locked => format!("{who} login: not known, your vault is locked ({UNLOCK})"),
    }
}

/// The person's answer to keeping logins in the vault (`None`: never asked).
pub fn consent(vault: &dyn CredVault) -> Option<bool> {
    match vault.get(CONSENT_VAULT).ok()?.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

pub fn set_consent(vault: &dyn CredVault, yes: bool) -> Result<(), VaultErr> {
    vault.set(CONSENT_VAULT, if yes { "yes" } else { "no" })
}

/// Sign out: the plain file goes (always), then the vault entry. A locked vault is said in words (the entry is still there).
pub fn forget(agent: &str, vault: &dyn CredVault, home: &Path) -> Result<(), String> {
    let Some(name) = vault_name(agent) else { return Ok(()) };
    let file = match agent {
        crate::CLAUDE_CODE => scrub_cred_file(&cred_path(home)).map_err(|_| ()),
        _ => crate::login::scrub_copilot_file(home, true).map_err(|_| ()),
    };
    match vault.delete(name) {
        Ok(()) | Err(VaultErr::Missing) => {}
        Err(VaultErr::Locked) => return Err(format!("Your vault is locked, so the {} login in it could not be removed: {}, then sign out again.", label(agent), UNLOCK)),
        Err(_) => return Err(format!("The {} login could not be removed from your vault.", label(agent))),
    }
    file.map_err(|_| format!("The plain {} login file could not be removed.", label(agent)))
}

/// What the vendor-side revoke of a vaulted login came to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Revoked {
    /// The vendor's own logout ran against the vaulted credential; its words.
    Done(String),
    /// The vault holds no login of this agent: there is nothing to revoke from here.
    NotHeld,
    /// It could not be done, in words (a locked vault, the vendor's own failure, no command for Copilot). The vault entry is not touched by this function.
    Failed(String),
}

/// F-SDK-9951: the vendor-side revoke at sign-out. The plain home has no credential once the login is in the vault, so the vendor's `auth logout` would find nothing to sign
/// out. This restores the credential into a private run folder, makes a private home whose `.claude` is that folder, hands the home to `run` (which runs the vendor's logout
/// there; the answer is its words or its failure) and removes both folders. A credential the program refreshed is written back by [`RunFolder::finish`]; the vault ENTRY is
/// never deleted here (the caller does that with [`forget`] after this, so a failed revoke still signs the person out of IYAKKI). Copilot has no command outside its own
/// program: a held Copilot login says so in words and `run` is never called. Nothing here names a token or a path of one.
pub fn revoke_vaulted(agent: &str, vault: Arc<dyn CredVault>, home: &Path, run_root: &Path, run: &dyn Fn(&Path) -> Result<String, String>) -> Revoked {
    if agent == crate::COPILOT {
        return match vault.get(crate::login::COPILOT_VAULT) {
            Ok(_) | Err(VaultErr::Locked) => Revoked::Failed("GitHub Copilot signs out inside the program: start `copilot` and type /logout.".into()),
            Err(_) => Revoked::NotHeld,
        };
    }
    if agent != crate::CLAUDE_CODE {
        return Revoked::NotHeld;
    }
    let mut folder = match RunFolder::prepare_as(vault, &home.join(".claude"), run_root, false) {
        Ok(f) => f,
        Err(e) if e.contains("no Claude Code login") => return Revoked::NotHeld,
        Err(e) => return Revoked::Failed(e),
    };
    let private_home = run_root.join(format!("home-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
    let made = make_private_dir(run_root)
        .and_then(|()| std::fs::DirBuilder::new().mode(0o700).create(&private_home))
        .and_then(|()| std::os::unix::fs::symlink(folder.config_dir(), private_home.join(".claude")));
    let out = match made {
        Ok(()) => match run(&private_home) {
            Ok(words) => Revoked::Done(words),
            Err(e) => Revoked::Failed(e),
        },
        Err(_) => Revoked::Failed("The private folder for Claude Code's logout could not be made.".into()),
    };
    let _ = std::fs::remove_dir_all(&private_home);
    let saved = folder.finish();
    match (out, saved) {
        (Revoked::Done(w), Err(e)) => Revoked::Done(format!("{w} {e}")),
        (o, _) => o,
    }
}

/// Move an existing plain login, once, on the person's answer. `yes == false` changes nothing at all.
pub fn migrate(agent: &str, vault: &dyn CredVault, home: &Path, yes: bool) -> Moved {
    if !yes {
        return Moved::NothingToMove;
    }
    move_to_vault(agent, vault, home)
}

/// The agents whose login is still a plain file (the migration card offers them).
pub fn needs_migration(vault: &dyn CredVault, home: &Path) -> Vec<&'static str> {
    [crate::CLAUDE_CODE, crate::COPILOT].into_iter().filter(|a| matches!(storage(a, vault, home), Storage::PlainFile | Storage::Both)).collect()
}

/// The start of a Claude Code run for the person whose home is `home`: the private folder when the vault holds the login; `None` when it does not
/// (a plain file may still be the login, or there is none and the program says so itself); an `Err` in words when the vault is locked and no plain
/// file is there to fall back on (no half login).
pub fn for_run(vault: Arc<dyn CredVault>, home: &Path, run_root: &Path) -> Result<Option<RunFolder>, String> {
    match vault.get(CLAUDE_VAULT) {
        Ok(_) => RunFolder::prepare(vault, &home.join(".claude"), run_root).map(Some),
        Err(VaultErr::Missing) => Ok(None),
        Err(VaultErr::Locked) if read_cred(&cred_path(home)).is_some() => Ok(None),
        Err(VaultErr::Locked) => Err(format!("Claude Code's login is kept in your vault, and the vault is locked: {UNLOCK}.")),
        Err(VaultErr::Failed(_)) => Err("Claude Code's login could not be read from your vault.".into()),
    }
}

// ------------------------------------------------------------------------------------------------------------------ the run folder

/// Folders of the program's own folder that are made in the person's folder first and linked into every run folder (the conversations).
const ALWAYS_LINKED: [&str; 1] = ["projects"];

static SEQ: AtomicU64 = AtomicU64::new(0);

/// A private config folder for one Claude Code run. Dropping it (the run ended, panicked or returned early) does the same as [`RunFolder::finish`].
pub struct RunFolder {
    dir: PathBuf,
    real: PathBuf,
    vault: Arc<dyn CredVault>,
    loaded: Zeroizing<String>,
    done: bool,
}

impl RunFolder {
    /// Make the folder for a run: the vault's credential in it, the person's other Claude Code files linked in. A locked vault or no login in it
    /// is an `Err` in words, and nothing is made.
    pub fn prepare(vault: Arc<dyn CredVault>, real_cfg: &Path, run_root: &Path) -> Result<RunFolder, String> {
        Self::prepare_as(vault, real_cfg, run_root, true)
    }

    /// [`RunFolder::prepare`]; `sessions` false (a sign-out: no conversation is made) leaves the person's folder as it is, even when it does not exist.
    pub fn prepare_as(vault: Arc<dyn CredVault>, real_cfg: &Path, run_root: &Path, sessions: bool) -> Result<RunFolder, String> {
        let loaded = match vault.get(CLAUDE_VAULT) {
            Ok(v) => v,
            Err(VaultErr::Locked) => return Err(format!("Claude Code's login is kept in your vault, and the vault is locked: {UNLOCK}.")),
            Err(VaultErr::Missing) => return Err("There is no Claude Code login in your vault: sign in to Claude Code first (Settings → Agents).".into()),
            Err(VaultErr::Failed(_)) => return Err("Claude Code's login could not be read from your vault.".into()),
        };
        let bad = || "The private folder for Claude Code's login could not be made.".to_string();
        make_private_dir(run_root).map_err(|_| bad())?;
        let dir = run_root.join(format!("run-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|_| bad())?;
        let me = RunFolder { dir: dir.clone(), real: real_cfg.to_path_buf(), vault, loaded, done: false };
        // from here on, a failure removes the folder through Drop
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dir.join(CRED_FILE)).map_err(|_| bad())?;
        f.write_all(me.loaded.as_bytes()).map_err(|_| bad())?;
        drop(f);
        // KI-32300: the conversations of the program live in `projects/`. That folder exists in the person's own folder BEFORE the run and is linked like the
        // rest, so a session is written straight to the person's folder (never into a folder that is removed, and never depends on the copy-back at the end)
        for keep in ALWAYS_LINKED.iter().filter(|_| sessions) {
            let p = real_cfg.join(keep);
            if std::fs::symlink_metadata(&p).is_err() {
                let _ = std::fs::create_dir_all(&p);
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700));
            }
        }
        if let Ok(rd) = std::fs::read_dir(real_cfg) {
            for e in rd.flatten() {
                let n = e.file_name();
                if n == CRED_FILE {
                    continue;
                }
                std::os::unix::fs::symlink(e.path(), dir.join(&n)).map_err(|_| bad())?;
            }
        }
        Ok(me)
    }

    /// The folder to give the program as `CLAUDE_CONFIG_DIR`.
    pub fn config_dir(&self) -> &Path {
        &self.dir
    }

    /// End the run's folder: a refreshed credential goes back to the vault, files the program made stay in the person's folder, the folder is removed.
    /// Safe to call twice. The folder is removed even when saving fails (the answer says so in words).
    pub fn finish(&mut self) -> Result<(), String> {
        if self.done {
            return Ok(());
        }
        self.done = true;
        let mut problem: Option<String> = None;
        // the credential
        if let Some(now) = read_cred(&self.dir.join(CRED_FILE)) {
            if *now != *self.loaded && is_cred_json(&now) {
                match self.vault.set(CLAUDE_VAULT, &now) {
                    Ok(()) => {}
                    Err(VaultErr::Locked) => problem = Some(format!("Claude Code refreshed its login, but your vault was locked, so the new login could not be saved: {UNLOCK}, then sign in to Claude Code again if it asks.")),
                    Err(_) => problem = Some("Claude Code refreshed its login, but it could not be saved to your vault: sign in to Claude Code again if it asks.".into()),
                }
            }
        }
        // what the program made or rewrote (a link replaced by a file) is the person's: it goes back
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let n = e.file_name();
                let Ok(t) = e.file_type() else { continue };
                if n == CRED_FILE || t.is_symlink() {
                    continue;
                }
                let _ = std::fs::create_dir_all(&self.real);
                if copy_over(&e.path(), &self.real.join(&n)).is_err() && problem.is_none() {
                    problem = Some("Some files Claude Code made in this run could not be kept.".into());
                }
            }
        }
        // the credential file is overwritten before it goes (the folder is memory-backed on the device; this is for any other disk)
        let _ = scrub_cred_file(&self.dir.join(CRED_FILE));
        let _ = std::fs::remove_dir_all(&self.dir);
        problem.map_or(Ok(()), Err)
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn make_private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

/// Copy a file or a folder over `dst` (a file replaces a file; a folder is merged).
fn copy_over(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    if meta.is_dir() {
        if std::fs::symlink_metadata(dst).map(|m| !m.is_dir()).unwrap_or(false) {
            std::fs::remove_file(dst)?;
        }
        std::fs::create_dir_all(dst)?;
        // one entry that cannot be copied does not lose its neighbours (KI-32300): all are tried, the first failure is returned
        let mut first: Option<std::io::Error> = None;
        for e in std::fs::read_dir(src)? {
            let r = e.and_then(|e| copy_over(&e.path(), &dst.join(e.file_name())));
            if let Err(err) = r {
                first.get_or_insert(err);
            }
        }
        first.map_or(Ok(()), Err)
    } else if meta.is_file() {
        let tmp = dst.with_extension("iyakki-new");
        std::fs::copy(src, &tmp)?;
        std::fs::rename(&tmp, dst)
    } else {
        Ok(())
    }
}

/// At start: remove run folders left by a program that died (a crash or a power cut). A folder is stale when its program is not this one and
/// is not running.
pub fn sweep_stale(run_root: &Path, keep_pid: u32) {
    let Ok(rd) = std::fs::read_dir(run_root) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("run-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid != keep_pid && !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = scrub_cred_file(&e.path().join(CRED_FILE));
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
