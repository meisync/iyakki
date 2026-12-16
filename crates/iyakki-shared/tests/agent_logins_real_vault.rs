//! F-SDK-9920 and F-SDK-9955 against the REAL vault: the agent-login rules of `iyakki-extagentx` (move a login into the vault, a private run folder,
//! write-back, sign-out, several accounts of one kind) run over `iyakki_shared::vault::LocalVault`, the encrypted file the product uses, not over a
//! map. The credentials are recognisable fakes; no real login is read. Unix only (the run folder uses modes and links).
#![cfg(unix)]

use iyakki_extagentx::agentaccounts::{Accounts, DEFAULT};
use iyakki_extagentx::vaultlogin::{forget, move_to_vault, storage, CredVault, Moved, RunFolder, Storage, VaultErr, CLAUDE_VAULT, CRED_FILE};
use iyakki_extagentx::{CLAUDE_CODE, COPILOT};
use iyakki_shared::vault::{LocalVault, VaultError};
use iyakki_testkit::TestRoot;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

const ACCESS: &str = "FAKE-ACCESS-TOKEN-0123456789abcdef";
const REFRESH: &str = "FAKE-REFRESH-TOKEN-fedcba9876543210";
const PASS: &str = "throwaway-pass";

/// The real vault file behind the trait the logins use.
struct Real(Mutex<LocalVault>);

fn map(e: VaultError) -> VaultErr {
    match e {
        VaultError::Locked => VaultErr::Locked,
        VaultError::NotFound(_) => VaultErr::Missing,
        _ => VaultErr::Failed("the vault could not be used".into()),
    }
}
impl CredVault for Real {
    fn get(&self, name: &str) -> Result<Zeroizing<String>, VaultErr> {
        self.0.lock().unwrap().get(name).map_err(map)
    }
    fn set(&self, name: &str, value: &str) -> Result<(), VaultErr> {
        self.0.lock().unwrap().set(name, value).map_err(map)
    }
    fn delete(&self, name: &str) -> Result<(), VaultErr> {
        self.0.lock().unwrap().delete(name).map_err(map)
    }
}

fn vault(root: &TestRoot) -> (PathBuf, Arc<Real>) {
    let p = root.join("v.afv");
    let v = LocalVault::create(&p, "user:root", PASS).unwrap();
    (p, Arc::new(Real(Mutex::new(v))))
}

fn cred(access: &str) -> String {
    format!(r#"{{"claudeAiOauth":{{"accessToken":"{access}","refreshToken":"{REFRESH}","expiresAt":1}}}}"#)
}

fn claude_home(root: &TestRoot) -> PathBuf {
    let home = root.dir("home");
    let d = home.join(".claude");
    std::fs::create_dir_all(d.join("projects")).unwrap();
    std::fs::write(d.join("settings.json"), "{\"theme\":\"dark\"}").unwrap();
    std::fs::write(d.join("projects/s1.jsonl"), "session").unwrap();
    std::fs::write(d.join(CRED_FILE), cred(ACCESS)).unwrap();
    std::fs::set_permissions(d.join(CRED_FILE), std::fs::Permissions::from_mode(0o600)).unwrap();
    home
}

/// Every file under `dir` read as bytes, so a test can say that a secret is nowhere in plain text.
fn holds(dir: &Path, needle: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|e| {
        let p = e.path();
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => holds(&p, needle),
            Ok(m) if m.is_file() => std::fs::read(&p).map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())).unwrap_or(false),
            _ => false,
        }
    })
}

#[test]
fn a_login_moves_into_the_real_vault_and_is_in_no_file_in_plain_text() {
    let root = TestRoot::new("alv1");
    let (vault_path, v) = vault(&root);
    let home = claude_home(&root);
    assert_eq!(storage(CLAUDE_CODE, &*v, &home), Storage::PlainFile);
    assert!(holds(root.path(), ACCESS), "the search finds a plain token when there is one");
    assert_eq!(move_to_vault(CLAUDE_CODE, &*v, &home), Moved::Done);
    assert_eq!(storage(CLAUDE_CODE, &*v, &home), Storage::Vault);
    assert_eq!(&*v.get(CLAUDE_VAULT).unwrap(), &cred(ACCESS));
    assert!(!home.join(".claude").join(CRED_FILE).exists(), "the plain file is scrubbed");
    assert!(!holds(root.path(), ACCESS) && !holds(root.path(), REFRESH), "the vault file on disk is encrypted: no token anywhere in plain text");
    // a second program opening the same file with the password finds the login
    let mut again = LocalVault::open(&vault_path).unwrap();
    again.unlock("user:root", PASS).unwrap();
    assert_eq!(&*again.get(CLAUDE_VAULT).unwrap(), &cred(ACCESS));
}

#[test]
fn a_locked_real_vault_is_said_in_words_and_nothing_is_taken_out_of_the_file() {
    let root = TestRoot::new("alv2");
    let (_, v) = vault(&root);
    let home = claude_home(&root);
    v.0.lock().unwrap().lock();
    let m = move_to_vault(CLAUDE_CODE, &*v, &home);
    assert_eq!(m, Moved::Locked);
    assert!(home.join(".claude").join(CRED_FILE).exists(), "the login stays where it was");
    let run = RunFolder::prepare(v.clone(), &home.join(".claude"), &root.join("run")).err().expect("refused");
    assert!(run.contains("vault is locked") && !run.contains("FAKE"), "{run}");
}

#[test]
fn a_run_folder_over_the_real_vault_is_private_writes_a_refresh_back_and_goes_away() {
    let root = TestRoot::new("alv3");
    let (vault_path, v) = vault(&root);
    let home = claude_home(&root);
    assert_eq!(move_to_vault(CLAUDE_CODE, &*v, &home), Moved::Done);
    let run_root = root.join("run");
    let mut f = RunFolder::prepare(v.clone(), &home.join(".claude"), &run_root).unwrap();
    let dir = f.config_dir().to_path_buf();
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(dir.join(CRED_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_to_string(dir.join(CRED_FILE)).unwrap(), cred(ACCESS));
    assert_eq!(std::fs::read_to_string(dir.join("projects/s1.jsonl")).unwrap(), "session", "the person's other files are reached through links");
    // the program refreshes its token during the run
    std::fs::write(dir.join(CRED_FILE), cred("FAKE-ACCESS-TOKEN-REFRESHED-zzzz")).unwrap();
    f.finish().unwrap();
    assert!(!dir.exists(), "the run folder is removed");
    let mut again = LocalVault::open(&vault_path).unwrap();
    again.unlock("user:root", PASS).unwrap();
    assert_eq!(&*again.get(CLAUDE_VAULT).unwrap(), &cred("FAKE-ACCESS-TOKEN-REFRESHED-zzzz"), "the refreshed login is in the vault file");
    assert!(!holds(root.path(), "FAKE-ACCESS-TOKEN-REFRESHED"), "and in no plain file");
}

#[test]
fn signing_out_removes_the_entry_from_the_real_vault_file_for_both_kinds() {
    let root = TestRoot::new("alv4");
    let (vault_path, v) = vault(&root);
    let home = claude_home(&root);
    v.set("github-copilot", "{\"login\":\"octo\",\"token\":\"FAKE-COPILOT-TOKEN-aaaabbbbccccdddd\"}").unwrap();
    assert_eq!(move_to_vault(CLAUDE_CODE, &*v, &home), Moved::Done);
    forget(CLAUDE_CODE, &*v, &home).unwrap();
    forget(COPILOT, &*v, &home).unwrap();
    let mut again = LocalVault::open(&vault_path).unwrap();
    again.unlock("user:root", PASS).unwrap();
    assert!(again.get(CLAUDE_VAULT).is_err() && again.get("github-copilot").is_err(), "both entries are gone from the file");
    assert!(!home.join(".claude").join(CRED_FILE).exists());
}

#[test]
fn several_accounts_of_one_kind_live_in_the_real_vault_and_survive_a_reopen() {
    let root = TestRoot::new("alv5");
    let (vault_path, v) = vault(&root);
    let acc = Accounts::new(v.clone());
    let work = acc.add(CLAUDE_CODE, "work").unwrap();
    assert_eq!(work.id, "claude-code@work");
    acc.add(COPILOT, "team").unwrap();
    v.set(&work.entry, &cred("FAKE-ACCESS-TOKEN-work-0000")).unwrap();
    acc.set_default("claude-code@work").unwrap();
    // a new object over a freshly opened copy of the same file sees the list, the default and the login
    let mut reopened = LocalVault::open(&vault_path).unwrap();
    reopened.unlock("user:root", PASS).unwrap();
    let second = Accounts::new(Arc::new(Real(Mutex::new(reopened))));
    let labels: Vec<String> = second.list(CLAUDE_CODE).unwrap().into_iter().map(|a| a.label).collect();
    assert_eq!(labels, vec![DEFAULT.to_string(), "work".to_string()]);
    assert_eq!(second.default_id().unwrap(), "claude-code@work");
    assert!(!holds(root.path(), "FAKE-ACCESS-TOKEN-work"), "the account's login is not in plain text on disk");
    // removing the account deletes its login from the real vault; the default can never be removed
    assert!(second.remove(CLAUDE_CODE, "work").unwrap().contains("removed"));
    assert!(second.remove(CLAUDE_CODE, DEFAULT).is_err());
    assert_eq!(second.default_id().unwrap(), CLAUDE_CODE, "the default falls back");
}

#[test]
fn a_locked_real_vault_changes_no_account() {
    let root = TestRoot::new("alv6");
    let (_, v) = vault(&root);
    let acc = Accounts::new(v.clone());
    acc.add(CLAUDE_CODE, "work").unwrap();
    v.0.lock().unwrap().lock();
    let e = acc.add(CLAUDE_CODE, "other").unwrap_err();
    assert!(e.contains("unlock the vault"), "{e}");
    assert!(acc.list(CLAUDE_CODE).is_err());
    assert!(acc.remove(CLAUDE_CODE, "work").is_err());
}
