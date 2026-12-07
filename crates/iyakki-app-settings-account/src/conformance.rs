//! The conformance contract of the PERSON'S OWN VAULT on the Vault page (owner plan "test to beta", lever 2): ONE body of test that states what a person sees of their own secrets,
//! run against `MemVault` here and against `RealVault` (the shell's vault of the person, over a temporary data folder) in `iyakki-apps`. The harness and its rules are in
//! `iyakki_ui_sdk::conformance`. NOT part of the contract: the system vault (it needs an administrator and an unlocked system vault), unlock, reset and the key file.
//! Promises: when the person's vault is open nothing waits for it; a secret is kept under its name and the page lists the NAME, never the value; a second value for a name replaces the
//! first and the name is listed once; a name that is empty or has a control character is refused in words and the value is never repeated; a delete removes that name only and says so;
//! the other secrets stay; folder names, the on/off flag (listed, owner still sees it), a move that takes value and flag along and the refusals in words. When the vault is locked the port refuses a new secret in words (the contract then returns `false`: the secret steps did not run).
//! HOW to remove: delete this file, its `mod` line, the `conformance` feature and the dev-dependency.

use crate::ports::{Secret, VaultPort};
use iyakki_ui_sdk::conformance::assert_sentence;

/// Run the contract. Returns `true` when the secret steps ran (the person's vault was open).
pub fn vault_contract(p: &mut dyn VaultPort) -> bool {
    let value = "Hunter2-Contract-Value";
    if !p.user_unlocked() {
        let e = p.set_secret(false, "conform.locked", &Secret::new(value)).expect_err("a locked vault takes no secret");
        assert_sentence("a secret into a locked vault", &e);
        assert!(!e.contains(value), "a refusal never repeats the value: {e:?}");
        return false;
    }
    assert!(p.waiting_line().is_none() && p.waiting_items().is_empty(), "nothing waits for a vault that is open");
    let before = p.names(false).expect("the names of the person's vault");

    p.set_secret(false, "conform.one", &Secret::new(value)).expect("keep a secret");
    p.set_secret(false, "conform.two", &Secret::new("another-value-77")).expect("keep another");
    let names = p.names(false).expect("names");
    assert_eq!(names.iter().filter(|n| *n == "conform.one").count(), 1, "the name is listed: {names:?}");
    assert!(names.iter().all(|n| !n.contains(value)), "the page lists the name, never the value: {names:?}");
    assert_eq!(names.len(), before.len() + 2, "two secrets added, no more");
    p.set_secret(false, "conform.one", &Secret::new("a-newer-value-1")).expect("replace a secret");
    let names = p.names(false).expect("names");
    assert_eq!(names.iter().filter(|n| *n == "conform.one").count(), 1, "a second value for a name replaces the first, the name is listed once: {names:?}");
    assert_eq!(names.len(), before.len() + 2, "a replace adds no name");

    // a name that is no name is refused in words and the value is not repeated
    for bad in ["", "   ", "tab\there", "Bad Name", "../x"] {
        let e = p.set_secret(false, bad, &Secret::new(value)).expect_err("a bad name is refused");
        assert_sentence("a bad name", &e);
        assert!(!e.contains(value), "a refusal never repeats the value: {e:?}");
    }
    assert_eq!(p.names(false).unwrap().len(), before.len() + 2, "a refused secret adds nothing");

    // the tree: a folder name is kept, a new entry is on, off keeps it listed with the flag, on again, a move takes value and flag along, and nothing here shows a value
    p.set_secret(false, "conform.dir/inner/leaf", &Secret::new(value)).expect("keep a secret in a folder");
    let on = |p: &dyn VaultPort, n: &str| p.entries(false).expect("entries").into_iter().find(|e| e.name == n).map(|e| e.enabled);
    assert_eq!(on(&*p, "conform.dir/inner/leaf"), Some(true), "a new entry is on");
    let said = p.set_enabled(false, "conform.dir/inner/leaf", false).expect("turn off");
    assert!(!said.contains(value), "{said:?}");
    assert_eq!(on(&*p, "conform.dir/inner/leaf"), Some(false), "off: still listed, flag off");
    assert!(p.names(false).unwrap().iter().any(|n| n == "conform.dir/inner/leaf"), "the owner still sees it");
    let e = p.set_enabled(false, "conform.nothing", true).expect_err("an entry that is not there is refused");
    assert_sentence("switching a missing entry", &e);
    let said = p.rename(false, "conform.dir/inner/leaf", "conform.dir/moved").expect("move");
    assert!(!said.contains(value), "{said:?}");
    assert_eq!(on(&*p, "conform.dir/moved"), Some(false), "the flag moves with the entry");
    assert_eq!(on(&*p, "conform.dir/inner/leaf"), None, "the old name is gone");
    for bad in ["a//b", "/a", "a/", "x/../y"] {
        let e = p.rename(false, "conform.dir/moved", bad).expect_err("a bad new name is refused");
        assert_sentence("a bad new name", &e);
    }
    p.set_secret(false, "conform.other", &Secret::new("x-1")).expect("another");
    let e = p.rename(false, "conform.dir/moved", "conform.other").expect_err("a taken name is refused");
    assert!(e.contains("already"), "{e:?}");
    assert_eq!(on(&*p, "conform.dir/moved"), Some(false), "a refused move changes nothing");
    p.set_enabled(false, "conform.dir/moved", true).expect("turn on");
    assert_eq!(on(&*p, "conform.dir/moved"), Some(true));
    p.delete(false, "conform.dir/moved").expect("delete the moved one");
    p.delete(false, "conform.other").expect("delete the other");

    // delete: that name only, said in words
    let said = p.delete(false, "conform.one").expect("delete");
    assert!(said.contains("conform.one") && !said.contains(value), "the port says what it deleted, not the value: {said:?}");
    let names = p.names(false).unwrap();
    assert!(!names.iter().any(|n| n == "conform.one") && names.iter().any(|n| n == "conform.two"), "that name only is gone: {names:?}");
    p.delete(false, "conform.two").expect("delete the other");
    assert_eq!(p.names(false).unwrap().len(), before.len(), "the vault is as it was");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::MemVault;

    /// The contract against the in-memory port (the real run is in `iyakki-apps`: `conformance_real`).
    #[test]
    fn the_vault_contract_holds_for_the_in_memory_port() {
        assert!(vault_contract(&mut MemVault::new(true)), "the in-memory vault is open, so the secret steps run");
    }
}
