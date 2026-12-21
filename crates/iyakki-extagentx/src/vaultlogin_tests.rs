//! Tests of the agent logins kept in the person's vault (KI-3938). Fake vault, fake files in temporary folders, recognisable fake tokens
//! only: no test reads a real credential file.

use super::vaultlogin::*;
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

const FAKE_ACCESS: &str = "FAKE-ACCESS-TOKEN-0123456789abcdef";
const FAKE_REFRESH: &str = "FAKE-REFRESH-TOKEN-fedcba9876543210";
const FAKE_COPILOT: &str = "FAKE-COPILOT-TOKEN-aaaabbbbccccdddd";

fn cred(access: &str) -> String {
    format!(r#"{{"claudeAiOauth":{{"accessToken":"{access}","refreshToken":"{FAKE_REFRESH}","expiresAt":1}}}}"#)
}

static N: AtomicUsize = AtomicUsize::new(0);
fn tmp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("iyakki-vl-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A fake vault: a map, a lock switch and a count of writes.
#[derive(Default)]
struct Fake {
    map: Mutex<HashMap<String, String>>,
    locked: Mutex<bool>,
    sets: AtomicUsize,
}
impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake::default())
    }
    fn lock(&self) {
        *self.locked.lock().unwrap() = true;
    }
    fn has(&self, n: &str) -> Option<String> {
        self.map.lock().unwrap().get(n).cloned()
    }
}
impl CredVault for Fake {
    fn get(&self, name: &str) -> Result<Zeroizing<String>, VaultErr> {
        if *self.locked.lock().unwrap() {
            return Err(VaultErr::Locked);
        }
        self.map.lock().unwrap().get(name).map(|v| Zeroizing::new(v.clone())).ok_or(VaultErr::Missing)
    }
    fn set(&self, name: &str, value: &str) -> Result<(), VaultErr> {
        if *self.locked.lock().unwrap() {
            return Err(VaultErr::Locked);
        }
        self.sets.fetch_add(1, Ordering::SeqCst);
        self.map.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), VaultErr> {
        if *self.locked.lock().unwrap() {
            return Err(VaultErr::Locked);
        }
        self.map.lock().unwrap().remove(name).map(|_| ()).ok_or(VaultErr::Missing)
    }
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

/// A home with a Claude Code login file (0600) and some settings next to it.
fn claude_home(access: &str) -> PathBuf {
    let home = tmp();
    let d = home.join(".claude");
    std::fs::create_dir_all(d.join("projects")).unwrap();
    std::fs::write(d.join("settings.json"), "{\"theme\":\"dark\"}").unwrap();
    std::fs::write(d.join("projects/s1.jsonl"), "session").unwrap();
    std::fs::write(d.join(CRED_FILE), cred(access)).unwrap();
    std::fs::set_permissions(d.join(CRED_FILE), std::fs::Permissions::from_mode(0o600)).unwrap();
    home
}

fn copilot_home() -> PathBuf {
    let home = tmp();
    let d = home.join(".copilot");
    std::fs::create_dir_all(&d).unwrap();
    let body = format!("// User settings\n{{\"lastLoggedInUser\":{{\"login\":\"octo\"}},\"authTokens\":{{\"https://github.com:octo\":\"{FAKE_COPILOT}\"}},\"theme\":\"auto\"}}\n");
    std::fs::write(d.join("config.json"), body).unwrap();
    std::fs::set_permissions(d.join("config.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
    home
}

fn has_token(words: &str) -> bool {
    [FAKE_ACCESS, FAKE_REFRESH, FAKE_COPILOT, "FAKE-"].iter().any(|t| words.contains(t))
}

// ---------------------------------------------------------------------------------------------------------------- after a login

#[test]
fn claude_login_is_moved_into_the_vault_and_the_plain_file_is_scrubbed() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    assert_eq!(storage("claude-code", &*v, &home), Storage::PlainFile);
    assert_eq!(move_to_vault("claude-code", &*v, &home), Moved::Done);
    assert_eq!(v.has(CLAUDE_VAULT).as_deref(), Some(cred(FAKE_ACCESS).as_str()), "the whole credential is the vault entry");
    assert!(!home.join(".claude").join(CRED_FILE).exists(), "the plain file is gone");
    // what is not the credential stays where it is
    assert_eq!(std::fs::read_to_string(home.join(".claude/settings.json")).unwrap(), "{\"theme\":\"dark\"}");
    assert!(home.join(".claude/projects/s1.jsonl").exists());
    assert_eq!(storage("claude-code", &*v, &home), Storage::Vault);
}

#[test]
fn copilot_login_is_moved_into_the_vault_and_the_file_keeps_its_mode_and_settings() {
    let home = copilot_home();
    let v = Fake::new();
    assert_eq!(move_to_vault("copilot", &*v, &home), Moved::Done);
    let entry = v.has("github-copilot").unwrap();
    assert!(entry.contains(FAKE_COPILOT) && entry.contains("octo"));
    let file = home.join(".copilot/config.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(FAKE_COPILOT), "the token is out of the file");
    assert!(text.contains("\"theme\"") && text.contains("// User settings"));
    assert_eq!(mode(&file), 0o600);
    assert_eq!(storage("copilot", &*v, &home), Storage::Vault);
}

#[test]
fn a_locked_vault_leaves_the_file_alone_and_says_so_in_words() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    v.lock();
    let m = move_to_vault("claude-code", &*v, &home);
    assert_eq!(m, Moved::Locked);
    assert!(home.join(".claude").join(CRED_FILE).exists(), "nothing was taken out of the file");
    let (words, ok) = say_moved("claude-code", &m);
    assert!(!ok && words.contains("unlock the vault: sign in with your password"), "{words}");
    assert_eq!(storage("claude-code", &*v, &home), Storage::PlainFile);
}

#[test]
fn nothing_to_move_when_there_is_no_file() {
    let home = tmp();
    let v = Fake::new();
    assert_eq!(move_to_vault("claude-code", &*v, &home), Moved::NothingToMove);
    assert_eq!(move_to_vault("copilot", &*v, &home), Moved::NothingToMove);
    assert_eq!(storage("claude-code", &*v, &home), Storage::None);
    assert!(v.has(CLAUDE_VAULT).is_none());
}

#[test]
fn storage_says_locked_only_when_nothing_else_is_known() {
    let home = tmp();
    let v = Fake::new();
    v.lock();
    assert_eq!(storage("claude-code", &*v, &home), Storage::Locked);
}

// ---------------------------------------------------------------------------------------------------------------- a run

#[test]
fn a_run_gets_a_private_folder_with_the_credential_and_the_rest_linked() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    assert_eq!(move_to_vault("claude-code", &*v, &home), Moved::Done);
    let root = tmp().join("run");
    let f = RunFolder::prepare(v.clone(), &home.join(".claude"), &root).unwrap();
    let dir = f.config_dir().to_path_buf();
    assert!(dir.starts_with(&root));
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&root), 0o700);
    assert_eq!(std::fs::read_to_string(dir.join(CRED_FILE)).unwrap(), cred(FAKE_ACCESS));
    assert_eq!(mode(&dir.join(CRED_FILE)), 0o600);
    // settings and sessions are the person's own files, reached through links
    assert_eq!(std::fs::read_to_string(dir.join("settings.json")).unwrap(), "{\"theme\":\"dark\"}");
    assert!(std::fs::symlink_metadata(dir.join("projects")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(dir.join("projects/s1.jsonl")).unwrap(), "session");
    // the credential is not in the home folder
    assert!(!home.join(".claude").join(CRED_FILE).exists());
}

#[test]
fn the_run_folder_is_removed_after_the_run_and_nothing_secret_is_left_in_the_home() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let root = tmp().join("run");
    let mut f = RunFolder::prepare(v.clone(), &home.join(".claude"), &root).unwrap();
    let dir = f.config_dir().to_path_buf();
    f.finish().unwrap();
    assert!(!dir.exists());
    assert!(home.join(".claude/settings.json").exists() && home.join(".claude/projects/s1.jsonl").exists(), "the links were removed, not what they pointed to");
    assert!(!home.join(".claude").join(CRED_FILE).exists());
}

#[test]
fn a_refreshed_credential_is_written_back_to_the_vault() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let before = v.sets.load(Ordering::SeqCst);
    let root = tmp().join("run");
    let mut f = RunFolder::prepare(v.clone(), &home.join(".claude"), &root).unwrap();
    // the program refreshed its token during the run
    std::fs::write(f.config_dir().join(CRED_FILE), cred("FAKE-ACCESS-TOKEN-REFRESHED-zzzz")).unwrap();
    f.finish().unwrap();
    assert_eq!(v.has(CLAUDE_VAULT).unwrap(), cred("FAKE-ACCESS-TOKEN-REFRESHED-zzzz"));
    assert_eq!(v.sets.load(Ordering::SeqCst), before + 1);
}

#[test]
fn an_unchanged_credential_is_not_written_again() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let before = v.sets.load(Ordering::SeqCst);
    let mut f = RunFolder::prepare(v.clone(), &home.join(".claude"), &tmp().join("run")).unwrap();
    f.finish().unwrap();
    assert_eq!(v.sets.load(Ordering::SeqCst), before);
}

#[test]
fn a_damaged_credential_file_never_replaces_the_vault_entry() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let mut f = RunFolder::prepare(v.clone(), &home.join(".claude"), &tmp().join("run")).unwrap();
    std::fs::write(f.config_dir().join(CRED_FILE), "").unwrap();
    f.finish().unwrap();
    assert_eq!(v.has(CLAUDE_VAULT).unwrap(), cred(FAKE_ACCESS));
}

#[test]
fn dropping_the_folder_after_a_crash_of_the_run_still_removes_it() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let dir;
    {
        let f = RunFolder::prepare(v.clone(), &home.join(".claude"), &tmp().join("run")).unwrap();
        dir = f.config_dir().to_path_buf();
        assert!(dir.join(CRED_FILE).exists());
    }
    assert!(!dir.exists(), "dropped = removed (a panic or an early return in the run)");
}

#[test]
fn new_files_the_program_made_in_the_run_folder_are_kept_in_the_real_folder() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let real = home.join(".claude");
    let mut f = RunFolder::prepare(v.clone(), &real, &tmp().join("run")).unwrap();
    // a new file, a new folder with a file, and a settings file rewritten by renaming a new one over the link
    std::fs::write(f.config_dir().join("todo.json"), "new").unwrap();
    std::fs::create_dir_all(f.config_dir().join("newdir")).unwrap();
    std::fs::write(f.config_dir().join("newdir/a.txt"), "deep").unwrap();
    std::fs::remove_file(f.config_dir().join("settings.json")).unwrap();
    std::fs::write(f.config_dir().join("settings.json"), "{\"theme\":\"light\"}").unwrap();
    f.finish().unwrap();
    assert_eq!(std::fs::read_to_string(real.join("todo.json")).unwrap(), "new");
    assert_eq!(std::fs::read_to_string(real.join("newdir/a.txt")).unwrap(), "deep");
    assert_eq!(std::fs::read_to_string(real.join("settings.json")).unwrap(), "{\"theme\":\"light\"}");
    assert!(!real.join(CRED_FILE).exists());
}

// KI-32300: the conversations of Claude Code (`projects/`) must not depend on the copy-back at the end of a run.
#[test]
fn the_sessions_folder_is_made_in_the_real_folder_and_linked_so_a_session_is_kept_even_if_the_run_folder_is_lost() {
    // a first run: the person's folder has no projects folder yet
    let home = tmp();
    let real = home.join(".claude");
    std::fs::create_dir_all(&real).unwrap();
    let v = Fake::new();
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    let f = RunFolder::prepare(v.clone(), &real, &tmp().join("run")).unwrap();
    let dir = f.config_dir().to_path_buf();
    assert!(std::fs::symlink_metadata(dir.join("projects")).unwrap().file_type().is_symlink(), "projects is a link into the real folder from the first run on");
    std::fs::create_dir_all(dir.join("projects/-ws")).unwrap();
    std::fs::write(dir.join("projects/-ws/d8545a72.jsonl"), "the conversation").unwrap();
    // the run folder is lost without the copy-back (memory-backed folder emptied, a kill, a failed copy)
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(std::fs::read_to_string(real.join("projects/-ws/d8545a72.jsonl")).unwrap(), "the conversation");
    drop(f);
    assert_eq!(std::fs::read_to_string(real.join("projects/-ws/d8545a72.jsonl")).unwrap(), "the conversation");
}

#[test]
fn one_file_that_cannot_be_copied_back_does_not_lose_the_others() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    let real = home.join(".claude");
    let mut f = RunFolder::prepare(v.clone(), &real, &tmp().join("run")).unwrap();
    let nd = f.config_dir().join("newdir");
    std::fs::create_dir_all(nd.join("locked")).unwrap();
    std::fs::write(nd.join("locked/x"), "x").unwrap();
    for i in 0..30 {
        std::fs::write(nd.join(format!("f{i:02}.txt")), format!("n{i}")).unwrap();
    }
    std::fs::set_permissions(nd.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = f.finish();
    std::fs::set_permissions(real.join("newdir/locked"), std::fs::Permissions::from_mode(0o700)).ok();
    for i in 0..30 {
        assert_eq!(std::fs::read_to_string(real.join(format!("newdir/f{i:02}.txt"))).unwrap(), format!("n{i}"), "file {i} was lost");
    }
    assert!(r.is_err(), "the failure is still reported in words");
}

#[test]
fn a_locked_vault_refuses_the_run_in_words_and_makes_no_folder() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    v.lock();
    let root = tmp().join("run");
    let e = RunFolder::prepare(v.clone(), &home.join(".claude"), &root).err().expect("refused");
    assert!(e.contains("unlock the vault: sign in with your password"), "{e}");
    assert!(!has_token(&e));
    assert!(std::fs::read_dir(&root).map(|d| d.count() == 0).unwrap_or(true), "no folder was made");
}

#[test]
fn a_missing_entry_refuses_the_run_in_words() {
    let home = tmp();
    let v = Fake::new();
    let e = RunFolder::prepare(v.clone(), &home.join(".claude"), &tmp().join("run")).err().expect("refused");
    assert!(e.contains("sign in"), "{e}");
}

#[test]
fn stale_run_folders_of_a_dead_program_are_swept_at_start() {
    let root = tmp().join("run");
    std::fs::create_dir_all(&root).unwrap();
    let mine = root.join("run-4242-1");
    let dead = root.join("run-3999999999-9");
    for d in [&mine, &dead] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join(CRED_FILE), cred(FAKE_ACCESS)).unwrap();
    }
    sweep_stale(&root, 4242);
    assert!(mine.exists() && !dead.exists());
}

// ---------------------------------------------------------------------------------------------------------------- logout, consent, migration

#[test]
fn logout_removes_the_vault_entry_and_any_plain_file() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    forget("claude-code", &*v, &home).unwrap();
    assert!(v.has(CLAUDE_VAULT).is_none());
    assert!(!home.join(".claude").join(CRED_FILE).exists());
    let h2 = copilot_home();
    v.set("github-copilot", "{\"login\":\"octo\",\"token\":\"FAKE-COPILOT-TOKEN-aaaabbbbccccdddd\"}").unwrap();
    forget("copilot", &*v, &h2).unwrap();
    assert!(v.has("github-copilot").is_none());
    assert!(!std::fs::read_to_string(h2.join(".copilot/config.json")).unwrap().contains(FAKE_COPILOT));
}

#[test]
fn logout_with_a_locked_vault_says_so_but_still_removes_the_plain_file() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    v.lock();
    let e = forget("claude-code", &*v, &home).unwrap_err();
    assert!(e.contains("unlock the vault: sign in with your password") && !has_token(&e), "{e}");
    assert!(!home.join(".claude").join(CRED_FILE).exists());
}

#[test]
fn consent_is_remembered_in_the_vault() {
    let v = Fake::new();
    assert_eq!(consent(&*v), None);
    set_consent(&*v, true).unwrap();
    assert_eq!(consent(&*v), Some(true));
    set_consent(&*v, false).unwrap();
    assert_eq!(consent(&*v), Some(false));
}

#[test]
fn migration_lists_plain_logins_and_does_nothing_on_a_no() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    assert_eq!(needs_migration(&*v, &home), vec!["claude-code"]);
    assert_eq!(migrate("claude-code", &*v, &home, false), Moved::NothingToMove);
    assert!(home.join(".claude").join(CRED_FILE).exists() && v.has(CLAUDE_VAULT).is_none(), "a no changes nothing");
    assert_eq!(migrate("claude-code", &*v, &home, true), Moved::Done);
    assert!(needs_migration(&*v, &home).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------- no token in words

#[test]
fn no_message_contains_a_token_or_the_path_of_one() {
    let mut words: Vec<String> = Vec::new();
    for agent in ["claude-code", "copilot"] {
        for m in [Moved::Done, Moved::DoneFileKept, Moved::NothingToMove, Moved::Locked, Moved::Failed("write".into())] {
            words.push(say_moved(agent, &m).0);
        }
        for s in [Storage::Vault, Storage::PlainFile, Storage::Both, Storage::None, Storage::Locked] {
            words.push(say_storage(agent, s));
        }
    }
    // the real failure paths with fake tokens in play
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    v.lock();
    words.push(RunFolder::prepare(v.clone(), &home.join(".claude"), &tmp().join("run")).err().unwrap());
    words.push(forget("claude-code", &*v, &home).unwrap_err());
    words.push(format!("{:?}", move_to_vault("claude-code", &*v, &home)));
    for w in &words {
        assert!(!has_token(w), "{w}");
        assert!(!w.contains("credentials.json") && !w.contains("config.json") && !w.contains(".copilot/") && !w.contains("/run/") && !w.contains("iyakki-vl"), "{w}");
    }
    assert!(words.iter().any(|w| !w.is_empty()));
}

// ---------------------------------------------------------------------------------------------------------------- the start of a run

#[test]
fn a_start_uses_the_vault_when_it_holds_the_login_and_the_old_way_when_it_does_not() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    let root = tmp().join("run");
    // no entry yet: the plain file is the login, nothing is provisioned (the migration card offers the move)
    assert!(for_run(v.clone(), &home, &root).unwrap().is_none());
    move_to_vault("claude-code", &*v, &home);
    let f = for_run(v.clone(), &home, &root).unwrap().expect("a private folder");
    assert!(f.config_dir().join(CRED_FILE).exists());
}

#[test]
fn a_start_with_a_locked_vault_and_no_plain_file_says_unlock_and_with_a_plain_file_goes_on_the_old_way() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    move_to_vault("claude-code", &*v, &home);
    v.lock();
    let e = for_run(v.clone(), &home, &tmp().join("run")).err().expect("no half login");
    assert!(e.contains("unlock the vault: sign in with your password") && !has_token(&e));
    // a plain file still there (not yet moved): the old way, the vault is not needed
    let h2 = claude_home(FAKE_ACCESS);
    assert!(for_run(v.clone(), &h2, &tmp().join("run")).unwrap().is_none());
}

// ---------------------------------------------------------------------------------------------------------------- F-SDK-9951: the vendor-side revoke at sign-out

#[test]
fn a_vaulted_claude_login_is_given_to_the_vendors_logout_in_a_private_home_and_nothing_is_left() {
    let home = tmp();
    let v = Fake::new();
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    let root = tmp().join("run");
    let seen = Mutex::new(String::new());
    let r = revoke_vaulted("claude-code", v.clone(), &home, &root, &|private_home| {
        let c = private_home.join(".claude").join(CRED_FILE);
        // the vendor's program finds the credential where it looks (CLAUDE_CONFIG_DIR is home/.claude) and removes it, as `claude auth logout` does
        *seen.lock().unwrap() = std::fs::read_to_string(&c).unwrap_or_default();
        std::fs::remove_file(&c).map_err(|e| e.to_string())?;
        Ok("Signed out of Claude Code.".to_string())
    });
    assert_eq!(r, Revoked::Done("Signed out of Claude Code.".into()));
    assert_eq!(*seen.lock().unwrap(), cred(FAKE_ACCESS), "the program saw the vaulted credential");
    assert!(!home.join(".claude").exists(), "nothing was written to the person's plain home");
    assert_eq!(std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0), 0, "no run folder and no private home is left");
    assert_eq!(v.has(CLAUDE_VAULT).as_deref(), Some(cred(FAKE_ACCESS).as_str()), "this function never deletes the vault entry: forget does");
}

#[test]
fn the_revoke_says_a_locked_vault_a_missing_login_and_the_vendors_own_failure_in_words_and_runs_only_when_it_can() {
    let home = tmp();
    let root = tmp().join("run");
    let ran = AtomicUsize::new(0);
    let run = |_: &Path| {
        ran.fetch_add(1, Ordering::SeqCst);
        Err("no session".to_string())
    };
    let v = Fake::new();
    assert_eq!(revoke_vaulted("claude-code", v.clone(), &home, &root, &run), Revoked::NotHeld, "no login in the vault: nothing to revoke here");
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    v.lock();
    match revoke_vaulted("claude-code", v.clone(), &home, &root, &run) {
        Revoked::Failed(w) => assert!(w.contains("locked") && !has_token(&w), "{w}"),
        o => panic!("{o:?}"),
    }
    assert_eq!(ran.load(Ordering::SeqCst), 0, "a locked vault runs nothing");
    let v2 = Fake::new();
    v2.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    assert_eq!(revoke_vaulted("claude-code", v2.clone(), &home, &root, &run), Revoked::Failed("no session".into()));
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0), 0, "a failing vendor command leaves nothing behind");
    // Copilot has no command outside its program
    v2.set(crate::login::COPILOT_VAULT, FAKE_COPILOT).unwrap();
    match revoke_vaulted("copilot", v2, &home, &root, &run) {
        Revoked::Failed(w) => assert!(w.contains("/logout") && !has_token(&w), "{w}"),
        o => panic!("{o:?}"),
    }
    assert_eq!(ran.load(Ordering::SeqCst), 1, "Copilot never runs a command");
}

// F-SDK-9955a: the login of another account of the kind goes to that account's own vault entry and never touches the default entry
#[test]
fn an_accounts_login_goes_to_its_own_vault_entry_and_the_default_entry_stays_empty() {
    let home = copilot_home();
    let v = Fake::new();
    let entry = crate::agentaccounts::vault_entry("copilot", "work").unwrap();
    assert_eq!(move_to_vault_as("copilot", &entry, &*v, &home), Moved::Done);
    let held = v.has(&entry).unwrap();
    assert!(held.contains(FAKE_COPILOT) && held.contains("octo"));
    assert!(v.has("github-copilot").is_none(), "the person's own entry is not written");
    assert_eq!(storage_as("copilot", &entry, &*v, &home), Storage::Vault);
    assert_eq!(storage("copilot", &*v, &home), Storage::None, "the default account holds nothing");
}

#[test]
fn an_account_of_claude_code_keeps_its_credential_in_its_own_entry_too() {
    let home = claude_home(FAKE_ACCESS);
    let v = Fake::new();
    let entry = crate::agentaccounts::vault_entry("claude-code", "work").unwrap();
    assert_eq!(move_to_vault_as("claude-code", &entry, &*v, &home), Moved::Done);
    assert!(v.has(&entry).unwrap().contains(FAKE_ACCESS));
    assert!(v.has("claude-code").is_none(), "the person's own entry is not written");
    assert!(!home.join(".claude").join(CRED_FILE).exists());
}

// ---- lane H (2026-12-11): the vendor's logout run as a REAL child process (a stand-in `claude` script that is really started with the private HOME) ----

#[test]
fn a_real_child_process_started_in_the_private_home_finds_the_vaulted_login_removes_it_and_nothing_is_left() {
    use std::os::unix::fs::PermissionsExt;
    let home = tmp();
    let v = Fake::new();
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    let root = tmp().join("run");
    let work = tmp();
    // the stand-in for `claude auth logout`: reads the credential from $HOME/.claude, copies what it saw out, removes the file, says words
    let script = work.join("claude");
    std::fs::write(&script, format!("#!/bin/sh\ncp \"$HOME/.claude/{CRED_FILE}\" '{0}/seen.json' || exit 3\nrm \"$HOME/.claude/{CRED_FILE}\" || exit 4\necho \"home=$HOME\" > '{0}/home.txt'\necho 'Signed out of Claude Code.'\n", work.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = revoke_vaulted("claude-code", v.clone(), &home, &root, &|private_home| {
        // a program written an instant ago can be "text file busy" while another test's fork lets go: ask again
        let mut last = String::new();
        for _ in 0..50 {
            match std::process::Command::new(&script).env_clear().env("HOME", private_home).env("PATH", "/usr/bin:/bin").stdin(std::process::Stdio::null()).output() {
                Ok(o) if o.status.success() => return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
                Ok(o) => return Err(format!("exit {:?}", o.status.code())),
                Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(e) => last = e.to_string(),
            }
        }
        Err(last)
    });
    assert_eq!(r, Revoked::Done("Signed out of Claude Code.".into()));
    assert_eq!(std::fs::read_to_string(work.join("seen.json")).unwrap(), cred(FAKE_ACCESS), "the child process read the vaulted credential through its own HOME");
    let seen_home = std::fs::read_to_string(work.join("home.txt")).unwrap();
    assert!(seen_home.contains("/run/home-") && !seen_home.contains(home.to_str().unwrap()), "the child ran in the private home, not the person's: {seen_home}");
    assert!(!home.join(".claude").exists(), "nothing was written to the person's plain home");
    assert_eq!(std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0), 0, "no run folder and no private home is left");
    // the child removed the credential, and the run folder is gone with it
    let after = v.has(CLAUDE_VAULT);
    assert!(after.is_some(), "the vault entry is the caller's to forget, not this function's");
}

#[test]
fn a_real_child_process_that_fails_is_told_in_words_and_still_leaves_no_folder_behind() {
    use std::os::unix::fs::PermissionsExt;
    let home = tmp();
    let v = Fake::new();
    v.set(CLAUDE_VAULT, &cred(FAKE_ACCESS)).unwrap();
    let root = tmp().join("run");
    let work = tmp();
    let script = work.join("claude");
    std::fs::write(&script, "#!/bin/sh\necho 'not signed in' >&2\nexit 7\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = revoke_vaulted("claude-code", v.clone(), &home, &root, &|ph| {
        for _ in 0..50 {
            match std::process::Command::new(&script).env("HOME", ph).output() {
                Ok(o) if o.status.success() => return Ok("done".into()),
                Ok(o) => return Err(format!("The vendor's logout ended with code {:?}: {}", o.status.code(), String::from_utf8_lossy(&o.stderr).trim())),
                Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("busy".into())
    });
    match r {
        Revoked::Failed(w) => assert!(w.contains("code Some(7)") && w.contains("not signed in") && !w.contains(FAKE_ACCESS), "{w}"),
        o => panic!("{o:?}"),
    }
    assert_eq!(std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0), 0);
}
