//! Tests of the several-accounts model of one agent kind (F-SDK-9955): label rules, ids, vault entries, the per-account home, the list kept in
//! the person's vault, add, remove and the default account. A fake vault, fake tokens, temporary folders.

use super::agentaccounts::*;
use super::vaultlogin::{CredVault, VaultErr};
use super::{CLAUDE_CODE, COPILOT};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

#[derive(Default)]
struct Fake {
    map: Mutex<HashMap<String, String>>,
    locked: Mutex<bool>,
}
impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake::default())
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

#[test]
fn a_label_is_lowercase_letters_digits_dash_and_underscore_one_to_28_and_not_default() {
    for ok in ["work", "a", "my_team-2", &"x".repeat(28)] {
        assert_eq!(valid_label(ok), Ok(()), "{ok}");
    }
    for bad in ["", "Work", "has space", "a/b", "a@b", "..", "ünï", &"x".repeat(29), "default"] {
        assert!(valid_label(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(valid_label("default").unwrap_err().contains("default"), "the refusal names the reserved word");
}

#[test]
fn the_default_account_keeps_todays_id_and_other_accounts_are_kind_at_label() {
    assert_eq!(account_id(CLAUDE_CODE, DEFAULT), "claude-code");
    assert_eq!(account_id(COPILOT, DEFAULT), "copilot");
    assert_eq!(account_id(CLAUDE_CODE, "work"), "claude-code@work");
    assert_eq!(parse_id("claude-code"), Some((CLAUDE_CODE.to_string(), DEFAULT.to_string())));
    assert_eq!(parse_id("copilot@team-b"), Some((COPILOT.to_string(), "team-b".to_string())));
    for bad in ["", "@x", "claude-code@", "claude-code@Bad", "claude-code@default", "nothing@x", "claude-code@a@b", "custom:x"] {
        assert_eq!(parse_id(bad), None, "{bad:?}");
    }
}

#[test]
fn the_vault_entry_of_the_default_is_todays_entry_and_another_account_is_in_the_cloud_agents_tree() {
    assert_eq!(vault_entry(CLAUDE_CODE, DEFAULT).as_deref(), Some("claude-code"));
    assert_eq!(vault_entry(COPILOT, DEFAULT).as_deref(), Some("github-copilot"));
    assert_eq!(vault_entry(CLAUDE_CODE, "work").as_deref(), Some("cloud/agents/claude-code/work"));
    assert_eq!(vault_entry(COPILOT, "b2").as_deref(), Some("cloud/agents/copilot/b2"));
    assert_eq!(vault_entry("custom:x", "work"), None, "a command of your own has no kept login");
}

#[test]
fn each_account_has_its_own_home_and_the_default_keeps_the_persons_home() {
    let home = Path::new("/h/alice");
    assert_eq!(account_home(home, CLAUDE_CODE, DEFAULT), home);
    assert_eq!(account_home(home, CLAUDE_CODE, "work"), Path::new("/h/alice/.iyakki/agents/claude-code/work"));
    assert_ne!(account_home(home, CLAUDE_CODE, "work"), account_home(home, COPILOT, "work"));
    assert_ne!(account_home(home, CLAUDE_CODE, "work"), account_home(home, CLAUDE_CODE, "home"));
}

#[test]
fn a_new_person_has_one_default_account_per_kind_and_it_is_the_default() {
    let v = Fake::new();
    let a = Accounts::new(v.clone());
    let l = a.list(CLAUDE_CODE).unwrap();
    assert_eq!(l.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["claude-code"]);
    assert_eq!(a.default_id().unwrap(), "claude-code", "nothing chosen: Claude Code's own account");
    assert!(v.map.lock().unwrap().is_empty(), "looking writes nothing");
}

#[test]
fn add_keeps_the_account_in_the_vault_and_a_second_object_over_the_same_vault_sees_it() {
    let v = Fake::new();
    let a = Accounts::new(v.clone());
    let w = a.add(CLAUDE_CODE, "work").unwrap();
    assert_eq!((w.id.as_str(), w.entry.as_str()), ("claude-code@work", "cloud/agents/claude-code/work"));
    a.add(CLAUDE_CODE, "home").unwrap();
    a.add(COPILOT, "work").unwrap();
    let again = Accounts::new(v.clone());
    assert_eq!(again.list(CLAUDE_CODE).unwrap().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["claude-code", "claude-code@work", "claude-code@home"]);
    assert_eq!(again.list(COPILOT).unwrap().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["copilot", "copilot@work"]);
}

#[test]
fn add_refuses_a_bad_label_a_used_label_an_unknown_kind_and_too_many() {
    let a = Accounts::new(Fake::new());
    assert!(a.add(CLAUDE_CODE, "Bad Label").is_err());
    assert!(a.add(CLAUDE_CODE, "default").is_err());
    a.add(CLAUDE_CODE, "work").unwrap();
    let e = a.add(CLAUDE_CODE, "work").unwrap_err();
    assert!(e.contains("already"), "{e}");
    assert!(a.add("custom:x", "work").unwrap_err().contains("no kept login"));
    for i in 0..(MAX_PER_KIND - 2) {
        a.add(CLAUDE_CODE, &format!("a{i}")).unwrap();
    }
    assert!(a.add(CLAUDE_CODE, "one-too-many").unwrap_err().contains("at most"));
    a.add(COPILOT, "work").unwrap();
}

#[test]
fn remove_forgets_the_account_and_its_vault_entry_but_never_the_default_and_never_another_kind() {
    let v = Fake::new();
    let a = Accounts::new(v.clone());
    a.add(CLAUDE_CODE, "work").unwrap();
    a.add(COPILOT, "work").unwrap();
    v.set("cloud/agents/claude-code/work", "FAKE-TOKEN-work").unwrap();
    v.set("cloud/agents/copilot/work", "FAKE-TOKEN-copilot").unwrap();
    let said = a.remove(CLAUDE_CODE, "work").unwrap();
    assert!(!said.contains("FAKE-"), "{said}");
    assert!(v.get("cloud/agents/claude-code/work").is_err(), "the credential is gone from the vault");
    assert_eq!(&*v.get("cloud/agents/copilot/work").unwrap(), "FAKE-TOKEN-copilot", "the same label of another kind stays");
    assert_eq!(a.list(CLAUDE_CODE).unwrap().len(), 1);
    assert!(a.remove(CLAUDE_CODE, DEFAULT).unwrap_err().contains("default account"), "the account `default` stays");
    assert!(a.remove(CLAUDE_CODE, "nothere").unwrap_err().contains("no account"));
}

#[test]
fn removing_an_account_with_no_stored_login_still_works() {
    let a = Accounts::new(Fake::new());
    a.add(CLAUDE_CODE, "work").unwrap();
    a.remove(CLAUDE_CODE, "work").unwrap();
    assert_eq!(a.list(CLAUDE_CODE).unwrap().len(), 1);
}

#[test]
fn the_default_account_is_chosen_by_id_must_exist_and_falls_back_when_it_is_removed() {
    let a = Accounts::new(Fake::new());
    a.add(CLAUDE_CODE, "work").unwrap();
    a.set_default("claude-code@work").unwrap();
    assert_eq!(a.default_id().unwrap(), "claude-code@work");
    assert!(a.set_default("claude-code@ghost").unwrap_err().contains("no account"));
    assert!(a.set_default("not an id").is_err());
    assert_eq!(a.default_id().unwrap(), "claude-code@work", "a refused choice changes nothing");
    a.set_default("copilot").unwrap();
    assert_eq!(a.default_id().unwrap(), "copilot");
    a.set_default("claude-code@work").unwrap();
    a.remove(CLAUDE_CODE, "work").unwrap();
    assert_eq!(a.default_id().unwrap(), "claude-code", "the removed default falls back to the kind's own account");
}

#[test]
fn a_locked_vault_is_said_in_words_and_changes_nothing() {
    let v = Fake::new();
    let a = Accounts::new(v.clone());
    a.add(CLAUDE_CODE, "work").unwrap();
    *v.locked.lock().unwrap() = true;
    for e in [a.list(CLAUDE_CODE).map(|_| ()).unwrap_err(), a.add(CLAUDE_CODE, "x").map(|_| ()).unwrap_err(), a.remove(CLAUDE_CODE, "work").map(|_| ()).unwrap_err(), a.set_default("claude-code").unwrap_err()] {
        assert!(e.contains("unlock the vault: sign in with your password"), "{e}");
    }
    *v.locked.lock().unwrap() = false;
    assert_eq!(a.list(CLAUDE_CODE).unwrap().len(), 2, "nothing was lost or added");
}

#[test]
fn a_damaged_index_is_not_trusted_and_does_not_crash() {
    let v = Fake::new();
    v.set(INDEX_ENTRY, "{not json").unwrap();
    let a = Accounts::new(v.clone());
    assert_eq!(a.list(CLAUDE_CODE).unwrap().len(), 1, "only the default account");
    v.set(INDEX_ENTRY, r#"{"accounts":[["claude-code","Bad Label"],["nothing","x"],["claude-code","work"],["claude-code","work"]],"default":"copilot@ghost"}"#).unwrap();
    assert_eq!(a.list(CLAUDE_CODE).unwrap().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["claude-code", "claude-code@work"], "bad and repeated entries are dropped");
    assert_eq!(a.default_id().unwrap(), "claude-code", "a default that does not exist falls back");
}

#[test]
fn the_list_never_holds_a_secret_and_no_sentence_names_one() {
    let v = Fake::new();
    let a = Accounts::new(v.clone());
    a.add(CLAUDE_CODE, "work").unwrap();
    v.set("cloud/agents/claude-code/work", "FAKE-SECRET-1234").unwrap();
    let index = v.get(INDEX_ENTRY).unwrap();
    assert!(!index.contains("FAKE-"), "{}", &*index);
    let all = format!("{:?} {:?} {:?}", a.list(CLAUDE_CODE), a.remove(CLAUDE_CODE, "work"), a.remove(CLAUDE_CODE, "work"));
    assert!(!all.contains("FAKE-"), "{all}");
}
