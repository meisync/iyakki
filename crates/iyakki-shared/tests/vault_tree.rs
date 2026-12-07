//! The vault as a tree (lane vault-tree, owner 2026-12-04): folder-style names, listing by prefix, the tree model, the per-entry on/off flag
//! kept inside the encrypted file, the distinct "disabled" answer, atomic rename and the `AccountSwitch` trait. Throwaway values only.

use iyakki_shared::vault::{LocalVault, SecretError, VaultError};
use iyakki_shared::vaulttree::{valid_entry_name, AccountSwitch, EntryInfo, Row, Tree, VaultSwitch};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-vtree-{}-{tag}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn vault(tag: &str) -> (PathBuf, LocalVault) {
    let p = tmp(tag).join("v.afv");
    let v = LocalVault::create(&p, "user:root", "throwaway-pass").unwrap();
    (p, v)
}

fn e(name: &str, enabled: bool) -> EntryInfo {
    EntryInfo { name: name.into(), enabled }
}

// ---- names ----------------------------------------------------------------------------------------------------------------------------

#[test]
fn folder_names_are_accepted_and_every_old_flat_name_stays_valid() {
    for ok in ["github-token", "a", "svc.nas", "0day", "a_b-c.d", "cloud/google-drive/service-account/team-a", "a/b", "x1/y2/z3/a/b/c/d/e"] {
        assert!(valid_entry_name(ok), "{ok}");
    }
    // the old flat rule: a leading lowercase letter or digit, up to 64 characters (a name with two dots inside was valid and stays valid)
    assert!(valid_entry_name("a..b"));
    assert!(valid_entry_name(&"a".repeat(64)));
}

#[test]
fn bad_names_are_refused() {
    let long_part = "a".repeat(65);
    let too_long = format!("{}/{}/{}", "a".repeat(60), "b".repeat(60), "c".repeat(60));
    let nine = ["a"; 9].join("/");
    for bad in ["", "/a", "a/", "a//b", "a/../b", "../a", "./a", "a/./b", "..", ".", "A/b", "a/B", "a b", "a\\b", "a/-b", "a/.b", "a/_b", "a:b", "é/a", &long_part, &format!("x/{long_part}"), &too_long, &nine, "a\0/b", "a/b\n"] {
        assert!(!valid_entry_name(bad), "{bad:?}");
    }
}

#[test]
fn set_takes_a_folder_name_and_refuses_a_bad_one_in_words() {
    let (_, mut v) = vault("setname");
    v.set("cloud/google-drive/service-account/team-a", "throwaway-1").unwrap();
    assert_eq!(&*v.get("cloud/google-drive/service-account/team-a").unwrap(), "throwaway-1");
    for bad in ["a//b", "/a", "a/", "a/../b"] {
        let err = v.set(bad, "x").unwrap_err();
        assert_eq!(err, VaultError::BadName, "{bad}");
        assert!(err.to_string().contains("folders separated by /"), "{err}");
    }
    assert_eq!(v.names().unwrap(), vec!["cloud/google-drive/service-account/team-a"]);
}

// ---- the tree model ---------------------------------------------------------------------------------------------------------------------

fn sample() -> Tree {
    Tree::new(vec![
        e("github-token", true),
        e("cloud/google-drive/service-account/team-a", true),
        e("cloud/google-drive/service-account/team-b", false),
        e("cloud/google-drive/service-account/team-c", true),
        e("cloud/dropbox/app-key", true),
        e("home/nas", true),
    ])
}

#[test]
fn folders_list_every_folder_path_once_sorted() {
    assert_eq!(sample().folders(), vec!["cloud", "cloud/dropbox", "cloud/google-drive", "cloud/google-drive/service-account", "home"]);
}

#[test]
fn list_prefix_lists_the_entries_under_a_folder_and_not_a_name_that_only_starts_with_it() {
    let t = Tree::new(vec![e("cloud/a", true), e("cloud-extra/b", true), e("cloud", true)]);
    let names: Vec<_> = t.list_prefix("cloud").into_iter().map(|x| x.name).collect();
    assert_eq!(names, vec!["cloud/a"], "folder `cloud` holds cloud/a; `cloud-extra/b` and the flat `cloud` are not in it");
    let all: Vec<_> = sample().list_prefix("cloud/google-drive/service-account/").into_iter().map(|x| (x.name, x.enabled)).collect();
    assert_eq!(all.len(), 3);
    assert!(all.contains(&("cloud/google-drive/service-account/team-b".to_string(), false)));
    assert_eq!(sample().list_prefix("").len(), 6, "the empty prefix is everything");
}

#[test]
fn counts_say_how_many_entries_and_how_many_are_on() {
    let t = sample();
    assert_eq!(t.count("cloud"), (4, 3));
    assert_eq!(t.count("cloud/google-drive/service-account"), (3, 2));
    assert_eq!(t.count("nothing"), (0, 0));
}

#[test]
fn closed_folders_show_one_row_and_open_ones_show_their_children_folders_first() {
    let t = sample();
    let closed = t.rows(&BTreeSet::new(), "");
    let desc: Vec<String> = closed.iter().map(|r| r.describe()).collect();
    assert_eq!(desc, vec!["folder cloud (4, 3 on) closed", "folder home (1, 1 on) closed", "entry github-token on"]);
    let open: BTreeSet<String> = ["cloud", "cloud/google-drive", "cloud/google-drive/service-account"].iter().map(|s| s.to_string()).collect();
    let rows = t.rows(&open, "");
    let desc: Vec<String> = rows.iter().map(|r| format!("{}{}", "  ".repeat(r.depth()), r.describe())).collect();
    assert_eq!(
        desc,
        vec![
            "folder cloud (4, 3 on) open",
            "  folder cloud/dropbox (1, 1 on) closed",
            "  folder cloud/google-drive (3, 2 on) open",
            "    folder cloud/google-drive/service-account (3, 2 on) open",
            "      entry cloud/google-drive/service-account/team-a on",
            "      entry cloud/google-drive/service-account/team-b off",
            "      entry cloud/google-drive/service-account/team-c on",
            "folder home (1, 1 on) closed",
            "entry github-token on",
        ]
    );
    assert!(matches!(&rows[4], Row::Entry { leaf, name, .. } if leaf == "team-a" && name.ends_with("/team-a")));
}

#[test]
fn a_filter_shows_matches_with_their_folders_open_and_counts_only_matches() {
    let rows = sample().rows(&BTreeSet::new(), "TEAM-B");
    let desc: Vec<String> = rows.iter().map(|r| r.describe()).collect();
    assert_eq!(desc, vec!["folder cloud (1, 0 on) open", "folder cloud/google-drive (1, 0 on) open", "folder cloud/google-drive/service-account (1, 0 on) open", "entry cloud/google-drive/service-account/team-b off"]);
    assert!(sample().rows(&BTreeSet::new(), "zzz").is_empty());
}

#[test]
fn flat_names_only_make_the_old_flat_list() {
    let t = Tree::new(vec![e("b", true), e("a", false)]);
    let desc: Vec<String> = t.rows(&BTreeSet::new(), "").iter().map(|r| r.describe()).collect();
    assert_eq!(desc, vec!["entry a off", "entry b on"]);
    assert!(t.folders().is_empty());
}

#[test]
fn suggestions_complete_the_folder_being_typed() {
    let t = sample();
    assert_eq!(t.suggest("cl"), vec!["cloud", "cloud/dropbox", "cloud/google-drive", "cloud/google-drive/service-account"]);
    assert_eq!(t.suggest("cloud/g"), vec!["cloud/google-drive", "cloud/google-drive/service-account"]);
    assert_eq!(t.suggest("cloud/google-drive/service-account/"), vec!["cloud/google-drive/service-account"], "typing past the folder still offers it");
    assert_eq!(t.suggest(""), t.folders());
    assert!(t.suggest("zz").is_empty());
}

#[test]
fn parent_and_leaf_split_a_name() {
    assert_eq!(Tree::split("cloud/google-drive/x"), ("cloud/google-drive", "x"));
    assert_eq!(Tree::split("flat"), ("", "flat"));
}

// ---- the on/off flag --------------------------------------------------------------------------------------------------------------------

#[test]
fn a_new_entry_is_on_and_a_disabled_one_answers_disabled_not_missing() {
    let (_, mut v) = vault("flag");
    v.set("cloud/x", "throwaway-2").unwrap();
    assert_eq!(v.is_enabled("cloud/x"), Ok(true));
    v.set_enabled("cloud/x", false).unwrap();
    assert_eq!(v.is_enabled("cloud/x"), Ok(false));
    let err = v.get("cloud/x").unwrap_err();
    assert_eq!(err, VaultError::Disabled("cloud/x".into()));
    assert!(err.to_string().contains("turned off") && !err.to_string().contains("no such"), "{err}");
    assert_eq!(v.get("cloud/missing"), Err(VaultError::NotFound("cloud/missing".into())));
    assert_eq!(v.names().unwrap(), vec!["cloud/x"], "the owner still sees a disabled entry");
    assert_eq!(v.entries().unwrap(), vec![e("cloud/x", false)]);
    v.set_enabled("cloud/x", true).unwrap();
    assert_eq!(&*v.get("cloud/x").unwrap(), "throwaway-2", "turning it on again gives the same value back");
    assert_eq!(v.set_enabled("nope", false), Err(VaultError::NotFound("nope".into())));
}

#[test]
fn the_secret_error_for_a_reference_says_disabled_in_words() {
    let err: SecretError = VaultError::Disabled("cloud/x".into()).into();
    assert_eq!(err, SecretError::Disabled("cloud/x".into()));
    assert!(err.to_string().contains("turned off"));
}

#[test]
fn the_flag_survives_lock_unlock_reopen_and_a_password_change() {
    let (p, mut v) = vault("survive");
    v.set("a/one", "throwaway-3").unwrap();
    v.set("a/two", "throwaway-4").unwrap();
    v.set_enabled("a/two", false).unwrap();
    v.lock();
    assert_eq!(v.entries(), Err(VaultError::Locked));
    v.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(v.is_enabled("a/two"), Ok(false));
    v.change_password("user:root", "throwaway-pass", "throwaway-new").unwrap();
    let mut again = LocalVault::open(&p).unwrap();
    again.unlock("user:root", "throwaway-new").unwrap();
    assert_eq!(again.entries().unwrap(), vec![e("a/one", true), e("a/two", false)]);
    // a second slot (another person of the system vault) sees the same flag
    again.add_slot("user:second", "throwaway-two").unwrap();
    let mut other = LocalVault::open(&p).unwrap();
    other.unlock("user:second", "throwaway-two").unwrap();
    assert_eq!(other.is_enabled("a/two"), Ok(false));
}

#[test]
fn a_backup_copy_of_the_file_restores_the_flag_too() {
    let (p, mut v) = vault("backup");
    v.set("k", "throwaway-5").unwrap();
    v.set_enabled("k", false).unwrap();
    let copy = p.with_file_name("restored.afv");
    std::fs::copy(&p, &copy).unwrap();
    let mut r = LocalVault::open(&copy).unwrap();
    r.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(r.is_enabled("k"), Ok(false));
    assert_eq!(r.get("k"), Err(VaultError::Disabled("k".into())));
}

#[test]
fn the_flag_is_not_readable_from_the_file_and_no_value_leaks() {
    let (p, mut v) = vault("opaque");
    v.set("cloud/google-drive/service-account/team-a", "TOP-SECRET-VALUE").unwrap();
    v.set_enabled("cloud/google-drive/service-account/team-a", false).unwrap();
    let raw = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).to_string();
    assert!(!raw.contains("TOP-SECRET-VALUE") && !raw.contains("team-a") && !raw.contains("disabled"), "names and flags are inside the encryption");
}

#[test]
fn an_old_vault_file_opens_unchanged_and_stays_in_the_old_layout_until_something_is_turned_off() {
    let (p, mut v) = vault("old");
    v.set("old-key", "throwaway-6").unwrap();
    // what a program of the old layout wrote: unlock it with the new code, nothing is disabled
    let mut o = LocalVault::open(&p).unwrap();
    o.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(o.entries().unwrap(), vec![e("old-key", true)]);
    assert_eq!(&*o.get("old-key").unwrap(), "throwaway-6");
    o.set("folder/new-key", "throwaway-7").unwrap();
    // still the old layout: the data key opens it as a plain name -> string map
    let material = o.unlock_material().unwrap();
    assert!(legacy_map(&p, &material).is_some(), "nothing disabled: the file is still a plain map an older program reads");
    o.set_enabled("old-key", false).unwrap();
    assert!(legacy_map(&p, &material).is_none(), "something is off: the wider layout");
    o.set_enabled("old-key", true).unwrap();
    assert!(legacy_map(&p, &material).is_some(), "all on again: back to the plain map");
    // a secret that happens to be called `secrets` or `disabled` is not mistaken for the wide layout
    o.set("secrets", "throwaway-8").unwrap();
    o.set("disabled", "throwaway-9").unwrap();
    let mut r = LocalVault::open(&p).unwrap();
    r.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(&*r.get("secrets").unwrap(), "throwaway-8");
    assert_eq!(&*r.get("disabled").unwrap(), "throwaway-9");
}

/// Decrypt the file with the data key and say whether it is a plain `name -> string` map.
fn legacy_map(path: &std::path::Path, dek: &[u8; 32]) -> Option<serde_json::Map<String, serde_json::Value>> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
    let f: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let unhex = |s: &str| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect::<Vec<u8>>();
    let (n, d) = (unhex(f["nonce"].as_str().unwrap()), unhex(f["data"].as_str().unwrap()));
    let plain = XChaCha20Poly1305::new(Key::from_slice(dek)).decrypt(XNonce::from_slice(&n), Payload { msg: &d, aad: b"iyakki-vault-data-v1" }).unwrap();
    let m: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&plain).unwrap();
    m.values().all(|v| v.is_string()).then_some(m)
}

#[test]
fn deleting_an_entry_forgets_its_flag_so_a_new_one_of_that_name_is_on() {
    let (_, mut v) = vault("delflag");
    v.set("k", "throwaway-10").unwrap();
    v.set_enabled("k", false).unwrap();
    v.delete("k").unwrap();
    v.set("k", "throwaway-11").unwrap();
    assert_eq!(v.is_enabled("k"), Ok(true));
}

#[test]
fn setting_a_new_value_keeps_an_entry_off() {
    let (_, mut v) = vault("setoff");
    v.set("k", "throwaway-12").unwrap();
    v.set_enabled("k", false).unwrap();
    v.set("k", "throwaway-13").unwrap();
    assert_eq!(v.is_enabled("k"), Ok(false), "replacing a value is not a decision to switch it on");
}

// ---- rename / move ----------------------------------------------------------------------------------------------------------------------

#[test]
fn rename_moves_value_and_flag_in_one_step() {
    let (p, mut v) = vault("rename");
    v.set("old-name", "throwaway-14").unwrap();
    v.set_enabled("old-name", false).unwrap();
    v.rename("old-name", "cloud/google-drive/service-account/team-a").unwrap();
    assert_eq!(v.names().unwrap(), vec!["cloud/google-drive/service-account/team-a"]);
    assert_eq!(v.is_enabled("cloud/google-drive/service-account/team-a"), Ok(false), "the flag moves with it");
    let mut r = LocalVault::open(&p).unwrap();
    r.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(r.names().unwrap(), vec!["cloud/google-drive/service-account/team-a"], "saved");
    r.set_enabled("cloud/google-drive/service-account/team-a", true).unwrap();
    assert_eq!(&*r.get("cloud/google-drive/service-account/team-a").unwrap(), "throwaway-14");
}

#[test]
fn rename_refuses_in_words_and_changes_nothing() {
    let (_, mut v) = vault("renamebad");
    v.set("a", "throwaway-15").unwrap();
    v.set("b", "throwaway-16").unwrap();
    assert_eq!(v.rename("a", "b"), Err(VaultError::Exists("b".into())));
    assert!(VaultError::Exists("b".into()).to_string().contains("already exists"));
    assert_eq!(v.rename("a", "x//y"), Err(VaultError::BadName));
    assert_eq!(v.rename("zz", "c"), Err(VaultError::NotFound("zz".into())));
    assert_eq!(v.rename("a", "a"), Ok(()));
    assert_eq!(v.names().unwrap(), vec!["a", "b"]);
    assert_eq!(&*v.get("a").unwrap(), "throwaway-15");
    v.lock();
    assert_eq!(v.rename("a", "c"), Err(VaultError::Locked));
}

// ---- AccountSwitch ----------------------------------------------------------------------------------------------------------------------

#[test]
fn account_switch_reads_and_writes_the_real_flag() {
    let (p, mut v) = vault("switch");
    v.set("cloud/google-drive/service-account/team-a", "throwaway-17").unwrap();
    {
        let mut sw = VaultSwitch::new(&mut v);
        assert!(sw.enabled("cloud/google-drive/service-account/team-a"));
        assert!(!sw.enabled("cloud/google-drive/service-account/nobody"), "an account that does not exist is not enabled");
        sw.set_enabled("cloud/google-drive/service-account/team-a", false).unwrap();
        assert!(!sw.enabled("cloud/google-drive/service-account/team-a"));
        assert!(sw.set_enabled("cloud/nobody", true).is_err(), "no such entry: refused, not ignored");
    }
    let mut r = LocalVault::open(&p).unwrap();
    r.unlock("user:root", "throwaway-pass").unwrap();
    assert_eq!(r.is_enabled("cloud/google-drive/service-account/team-a"), Ok(false));
    v.lock();
    let sw = VaultSwitch::new(&mut v);
    assert!(!sw.enabled("cloud/google-drive/service-account/team-a"), "a locked vault enables nothing");
}

#[test]
fn account_switch_works_as_a_trait_object_over_a_fake_too() {
    struct Mem(Vec<(String, bool)>);
    impl AccountSwitch for Mem {
        fn enabled(&self, name: &str) -> bool {
            self.0.iter().any(|(n, on)| n == name && *on)
        }
        fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), VaultError> {
            self.0.iter_mut().find(|(n, _)| n == name).map(|x| x.1 = on).ok_or_else(|| VaultError::NotFound(name.into()))
        }
    }
    let mut m: Box<dyn AccountSwitch> = Box::new(Mem(vec![("a".into(), true)]));
    m.set_enabled("a", false).unwrap();
    assert!(!m.enabled("a"));
}
