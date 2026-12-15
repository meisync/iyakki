//! D-IDE-STRATEGY-1: the words, the migration of the old toggle, Accept edits, Plan, and the never list under every strategy.
use super::*;
use serde_json::json;

const W: &str = "/home/p/shop";

fn scope() -> HandsOffScope {
    HandsOffScope { secrets: vec!["deploy-key".into(), "vault_unlock".into()], namespace: "shop-dev".into() }
}

fn ticked() -> HandsOffBoxes {
    HandsOffBoxes { toolbox: true, ssh_hosts: vec!["mac-mini".into()], git_remotes: vec!["origin".into()], destructive: true, package_mirrors: vec!["10.43.0.20/32".into()] }
}

#[test]
fn five_strategies_have_plain_words_and_one_line_each() {
    let words: Vec<_> = Strategy::ALL.iter().map(|s| s.label()).collect();
    assert_eq!(words, ["Manual", "Accept edits", "Plan", "Auto", "Hands-off"]);
    for s in Strategy::ALL {
        assert!(s.blurb().len() > 20 && !s.blurb().contains('\n'), "{s:?}");
        assert_eq!(Strategy::from_saved(s.name()), Some(s), "the saved word comes back");
        assert_eq!(Strategy::from_mode(s.mode()), Some(s), "the live mode comes back");
    }
    assert!(Strategy::Manual.blurb().contains("sks before edits and most commands"));
    assert!(Strategy::Plan.blurb().to_lowercase().contains("read-only"));
}

#[test]
fn the_old_approvals_toggle_migrates_ask_to_manual_and_auto_to_auto() {
    for old in ["ask", "Ask first", "ask-first", "approvals: ask"] {
        assert_eq!(Strategy::from_saved(old), Some(Strategy::Manual), "{old}");
    }
    for old in ["auto", "auto-pinned", "pinned", "Auto-approve safe", "Auto-approve safe · kept", "kept", "session"] {
        assert_eq!(Strategy::from_saved(old), Some(Strategy::Auto), "{old}");
    }
    assert_eq!(Strategy::from_saved("hands-off"), Some(Strategy::HandsOff));
    assert_eq!(Strategy::from_saved("handsoff"), Some(Strategy::HandsOff));
    assert_eq!(Strategy::from_saved("something else"), None);
}

#[test]
fn switching_to_auto_or_hands_off_asks_the_others_do_not() {
    assert_eq!(Strategy::ALL.map(Strategy::switch_asks), [false, false, false, true, true]);
}

#[test]
fn accept_edits_runs_file_work_inside_the_workspace_and_asks_for_the_rest() {
    let w = Path::new(W);
    assert_eq!(verdict(Mode::AcceptEdits, "write_file", &json!({"path": "src/a.rs"}), w, false), Verdict::Allow("accept-edits"));
    assert_eq!(verdict(Mode::AcceptEdits, "Edit", &json!({"file_path": "/home/p/shop/src/a.rs"}), w, false), Verdict::Allow("accept-edits"));
    for (name, args) in [("write_file", json!({"path": "../other/a"})), ("write_file", json!({"path": "/etc/passwd"})), ("run_command", json!({"program": "ls"})), ("job_start", json!({"command": "make"})), ("Bash", json!({"command": "ls"}))] {
        assert_eq!(verdict(Mode::AcceptEdits, name, &args, w, false), Verdict::Ask, "{name} {args}");
    }
    assert_eq!(verdict(Mode::Ask, "write_file", &json!({"path": "a"}), w, false), Verdict::Ask, "Manual has no opinion");
}

#[test]
fn plan_is_read_only_until_the_person_accepts() {
    let w = Path::new(W);
    for name in ["write_file", "edit_file", "run_command", "job_start", "Bash", "Edit", "k8s_apply"] {
        match verdict(Mode::Plan, name, &json!({"path": "a", "command": "ls"}), w, false) {
            Verdict::Refuse(s) => assert!(s.contains("Plan") && s.contains("accept"), "{name}: {s}"),
            v => panic!("{name}: {v:?}"),
        }
    }
    assert_eq!(verdict(Mode::Plan, "read_file", &json!({"path": "a"}), w, true), Verdict::Ask, "a read is not touched");
}

#[test]
fn the_never_list_asks_with_hands_off_and_every_box_ticked_and_under_every_strategy() {
    let w = Path::new(W);
    let never = [
        ("licence_accept", json!({"name": "deploy-key"})), ("trusted_computer", json!({"on": true})), ("patch_grant", json!({"on": true})), ("handsoff_set", json!({"on": true})), ("toolbox_map_set", json!({"on": true})),
        ("user_add", json!({})), ("user_set_password", json!({})), ("signin", json!({})), ("vault_unlock", json!({"name": "vault_unlock"})), ("disks_unlock", json!({})), ("disk_erase", json!({})), ("disk_format", json!({})), ("partition_create", json!({})), ("install_to_disk", json!({})), ("secureboot_enroll", json!({})), ("strategy_set", json!({"strategy": "hands-off"})),
    ];
    for (name, args) in &never {
        assert!(never_preapprovable(name, args).is_some(), "{name} is on the never list");
        assert!(!answers(name, args, &scope(), w, &ticked()), "Hands-off with every box ticked still asks: {name}");
        for mode in [Mode::Ask, Mode::AcceptEdits, Mode::Plan, Mode::Auto, Mode::HandsOff] {
            assert!(!matches!(verdict(mode, name, args, w, false), Verdict::Allow(_)), "{name} under {mode:?}");
        }
    }
    for line in ["mkfs.ext4 /dev/sda1", "dd if=/dev/zero of=/dev/sda", "passwd root", "useradd bob", "sudo rm /home/p/shop/x", "rm -rf /home/p/other", "cryptsetup luksOpen /dev/sda1 x", "ssh other-host ls"] {
        assert!(!answers("job_start", &json!({"command": line}), &scope(), w, &ticked()), "{line}");
        assert!(!matches!(verdict(Mode::AcceptEdits, "job_start", &json!({"command": line}), w, false), Verdict::Allow(_)), "{line}");
    }
    // what the boxes do cover still runs, so the test above is not passing for the wrong reason
    assert!(answers("job_start", &json!({"command": "ssh mac-mini uptime"}), &scope(), w, &ticked()));
    assert!(answers("job_start", &json!({"command": "git push origin main"}), &scope(), w, &ticked()));
    assert!(answers("k8s_teardown", &json!({"confirm": "shop-dev"}), &scope(), w, &ticked()));
    assert!(answers("vault_use", &json!({"name": "deploy-key"}), &scope(), w, &ticked()));
    assert!(!answers("vault_use", &json!({"name": "other"}), &scope(), w, &ticked()));
    assert!(!answers("job_start", &json!({"command": "ssh mac-mini uptime"}), &scope(), w, &HandsOffBoxes::default()), "unticked covers nothing");
}

#[test]
fn the_store_keeps_a_strategy_per_workspace_outside_it_and_a_pinned_workspace_stays_auto() {
    use crate::strategy_store::{migrated, StrategyStore};
    let d = std::env::temp_dir().join(format!("iyakki-strat-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let w = d.join("shop");
    std::fs::create_dir_all(&w).unwrap();
    let s = StrategyStore::open(&d);
    assert_eq!(s.get(&w), None);
    assert_eq!(migrated(s.get(&w), false), Strategy::Manual, "no choice and no old pin is Manual");
    assert_eq!(migrated(s.get(&w), true), Strategy::Auto, "an old kept Auto-approve stays Auto");
    s.set("root", &w, Strategy::Plan, 1).unwrap();
    assert_eq!(migrated(s.get(&w), true), Strategy::Plan, "the new choice wins over the old pin");
    s.set("root", &w, Strategy::HandsOff, 2).unwrap();
    assert_eq!(s.teardown(&w), Some(false), "the teardown box starts unticked");
    assert_eq!(s.list().len(), 1);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(d.join(crate::strategy_store::FILE)).unwrap().permissions().mode() & 0o077, 0);
    crate::strategy_store::SPEC.check().unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hands_off_never_answers_vault_request_unlock_export_bind_or_delete() {
    // KI-9103: a ticked entry name must not let Hands-off answer a request to type a new value over it, or any change to the vault
    let s = HandsOffScope { secrets: vec!["deploy-key".into()], namespace: String::new() };
    for tool in ["vault_request", "vault_bind", "vault_unbind", "vault_export", "vault_delete", "vault_unlock", "vault_create"] {
        assert!(!answers(tool, &json!({"name": "deploy-key"}), &s, Path::new(W), &HandsOffBoxes::default()), "{tool}");
        assert!(never_preapprovable(tool, &json!({"name": "deploy-key"})).is_some(), "{tool}");
    }
    // the reading tools of the vault page that only list names are not on the never list
    assert!(never_preapprovable("vault_tokens", &json!({})).is_none() && never_preapprovable("vault_uses", &json!({"name": "x"})).is_none());
}

#[test]
fn hands_off_answers_a_ticked_entry_in_an_http_request_and_asks_for_an_unticked_one() {
    let s = HandsOffScope { secrets: vec!["deploy-key".into()], namespace: String::new() };
    let call = |auth: &str, body: &str| json!({"url": "https://api.example.com/x", "method": "POST", "headers": {"Authorization": auth}, "body": body});
    let ask = |a: Value| answers("http_request", &a, &s, Path::new(W), &HandsOffBoxes::default());
    assert!(ask(call("Bearer {{vault:deploy-key}}", "")));
    assert!(ask(call("x", "{\"k\":\"{{vault:deploy-key|b64}}\"}")));
    assert!(!ask(call("Bearer {{vault:other}}", "")), "an entry nobody ticked still asks");
    assert!(!ask(call("Bearer {{vault:deploy-key}}", "{{vault:other}}")), "one unticked entry in the call asks");
    assert!(!ask(call("Bearer plain", "")), "a call with no token is not answered by the secrets box");
    assert!(!answers("http_request", &call("Bearer {{vault:deploy-key}}", ""), &HandsOffScope::default(), Path::new(W), &HandsOffBoxes::default()));
}
