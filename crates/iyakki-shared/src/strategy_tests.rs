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

/// Owner decision 2026-12-16: the chat folder's own writes and deletes are Hands-off's alone (the caller checks the mode); the rule here is the scope.
#[test]
fn the_chat_folder_rule_covers_write_and_delete_inside_it_and_never_vault_key_or_outside_paths() {
    let ws = Path::new("/home/p/work/admin/chat-1-2");
    assert!(chat_folder_action("write_file", &json!({"path": "/home/p/work/admin/chat-1-2/a.md", "content": "x"}), ws));
    assert!(chat_folder_action("delete_file", &json!({"path": "a.md"}), ws));
    assert!(chat_folder_action("delete_file", &json!({"path": "/home/p/work/admin/chat-1-2/sub/a.md"}), ws));
    for bad in ["../a.md", "/home/p/work/admin/chat-1-3/a.md", "/etc/hosts", "", "vault/x", ".ssh/id_rsa", "k.key", "c.pem", "sub/secrets.env"] {
        assert!(!chat_folder_action("delete_file", &json!({"path": bad}), ws), "{bad}");
        assert!(!chat_folder_action("write_file", &json!({"path": bad, "content": "x"}), ws), "{bad}");
    }
    assert!(!chat_folder_action("delete_file", &json!({"path": "a.md"}), Path::new("/home/p/shop")), "not a chat folder");
    assert!(!chat_folder_action("delete_file", &json!({"path": "a.md"}), Path::new("")), "no workspace");
    assert!(!chat_folder_action("k8s_delete", &json!({"path": "a.md"}), ws));
}

#[test]
fn an_app_root_counts_as_the_apps_folder_and_another_apps_root_is_refused() {
    let own = Path::new("/home/p/.data/notes");
    assert!(is_app_folder(own) && is_app_folder(Path::new("/home/p/work/admin/chat-1-2")));
    assert!(!is_app_folder(Path::new("/home/p/.data")) && !is_app_folder(Path::new("/home/p/Documents")) && !is_app_folder(Path::new("/home/p/.data/Bad Id")));
    assert!(chat_folder_action("write_file", &json!({"path": "/home/p/.data/notes/photo/a.png", "content": "x"}), own));
    assert!(!chat_folder_action("write_file", &json!({"path": "/home/p/Documents/a.md", "content": "x"}), own), "a global location asks");
    assert!(other_app_folder("write_file", &json!({"path": "/home/p/.data/tales/s.md"}), own).is_some());
    assert!(other_app_folder("write_file", &json!({"path": "/home/p/.data/notes/a.md"}), own).is_none(), "its own folder");
    assert!(other_app_folder("write_file", &json!({"path": "/home/p/Documents/a.md"}), own).is_none(), "global: asks, not refused");
    assert!(other_app_folder("tales_story_add", &json!({"path": "/home/p/.data/tales/s.md"}), own).is_none(), "the send route has its own card");
}

/// Lenovo 2026-12-17 (KI-32000): the folder the Chat app's agent really runs in is `<data>/assistant-work/<person>/<app>`, defined once by `chat_own_folder`.
#[test]
fn the_one_chat_folder_is_the_folder_the_agent_runs_in_and_answers_the_device_paths() {
    let data = Path::new("/var/lib/iyakki");
    let ws = chat_own_folder(data, "admin", "chat");
    assert_eq!(ws, Path::new("/var/lib/iyakki/assistant-work/admin/chat"));
    assert!(is_app_folder(&ws) && is_chat_folder(&ws));
    assert!(chat_folder_action("write_file", &json!({"path": "/var/lib/iyakki/assistant-work/admin/chat/notes.txt", "content": "x"}), &ws));
    assert!(chat_folder_action("Write", &json!({"file_path": "notes.txt", "content": "x"}), &ws));
    assert!(chat_folder_action("delete_file", &json!({"path": "/var/lib/iyakki/assistant-work/admin/chat/notes.txt"}), &ws));
    for bad in ["/var/lib/iyakki/work/admin/chat-1797507032-3/notes.txt", "/var/lib/iyakki/assistant-work/admin/other/notes.txt", "/var/lib/iyakki/assistant-work/admin/chat/../x.txt", "/var/lib/iyakki/assistant-work/admin/chat/.ssh/id_rsa"] {
        assert!(!chat_folder_action("delete_file", &json!({"path": bad}), &ws), "{bad}");
    }
    // the layout is exactly <data>/assistant-work/<person>/<app>: another depth or name is not an app folder
    for not in ["/var/lib/iyakki/assistant-work", "/var/lib/iyakki/assistant-work/admin", "/var/lib/iyakki/assistant-work/admin/chat/sub", "/var/lib/iyakki/other/admin/chat"] {
        assert!(!is_app_folder(Path::new(not)), "{not}");
    }
}

/// KI-50900 (Pi 5, 2026-12-20): the Write tool refused `work/admin/chat-N/x.md` as outside `assistant-work/admin/chat` while `show_svg` and the terminal used
/// `work/admin/chat-N`. The folder of ONE conversation is `chat_work_folder`: the scratch folder of that conversation when it is a chat's, else the app's own folder.
#[test]
fn one_conversation_has_one_work_folder_that_every_tool_agrees_on() {
    let data = Path::new("/var/lib/iyakki");
    let ws = chat_work_folder(data, "admin", "chat", "chat-1797793949-1");
    assert_eq!(ws, Path::new("/var/lib/iyakki/work/admin/chat-1797793949-1"), "the folder show_svg and the terminal already use");
    assert!(is_chat_folder(&ws) && is_app_folder(&ws));
    assert!(chat_folder_action("Write", &json!({"file_path": "/var/lib/iyakki/work/admin/chat-1797793949-1/milo-and-the-cloud.md", "content": "x"}), &ws));
    assert!(chat_folder_action("write_file", &json!({"path": "notes.md", "content": "x"}), &ws));
    assert!(!chat_folder_action("write_file", &json!({"path": "/var/lib/iyakki/work/admin/chat-1797793949-2/notes.md", "content": "x"}), &ws), "another conversation's folder is not this one");
    // no usable conversation name (empty, a path, not a chat's): the app's own folder as before
    for bad in ["", "../x", "a/b", "notes", "chat-1/.."] {
        assert_eq!(chat_work_folder(data, "admin", "chat", bad), chat_own_folder(data, "admin", "chat"), "{bad:?}");
    }
    // the refusal text names the real folder
    let w = outside_words("/etc/x", &ws);
    assert!(w.contains("`/etc/x`") && w.contains("/var/lib/iyakki/work/admin/chat-1797793949-1") && w.contains("use a path in or under it"), "{w}");
}

/// KI-32800: Claude Code's own `Bash` answers only the plain `rm` of files that can be proven to lie in the app's own folder by the words of the command alone.
#[test]
fn a_bash_rm_is_answered_in_the_own_folder_only_when_the_words_alone_prove_every_file_lies_inside_it() {
    let ws = Path::new("/home/p/work/admin/chat-1-2");
    let bash = |c: &str| chat_folder_action("Bash", &json!({"command": c}), ws);
    for good in ["rm notes.txt", "rm -f notes.txt", "rm  a.md   b.md", "rm sub/a.md", "rm /home/p/work/admin/chat-1-2/notes.txt", "rm -f -f notes.txt"] {
        assert!(bash(good), "{good}");
    }
    for bad in [
        "", "rm", "rm -f", "rm -rf notes.txt", "rm -r sub", "rm -fr sub", "rm ../notes.txt", "rm sub/../../x", "rm /etc/hosts", "rm /home/p/work/admin/chat-1-3/a.md", "rm *.txt", "rm n?.txt", "rm [ab].txt", "rm notes.txt; ls", "rm notes.txt && ls", "rm notes.txt | cat",
        "rm notes.txt > x", "rm $HOME/x", "rm `echo x`", "rm $(echo x)", "rm ~/x", "rm 'a b'", "rm \"a\"", "rm a\\ b", "rm {a,b}", "ls", "cat notes.txt", "mv a b", "sudo rm a", "/bin/rm a", "env rm a", "rm -- a", "rm vault/x", "rm .ssh/id_rsa", "rm k.key", "rm a\nrm /etc/hosts", "rm -f", "rm --recursive sub", "rm .", "rm --no-preserve-root a",
    ] {
        assert!(!bash(bad), "{bad:?}");
    }
    assert!(!chat_folder_action("Bash", &json!({"command": "rm notes.txt"}), Path::new("/home/p/shop")), "not an app folder");
    assert!(!chat_folder_action("Bash", &json!({"command": "rm notes.txt"}), Path::new("")), "no workspace");
    assert!(!chat_folder_action("Bash", &json!({}), ws), "no command");
    let too_many = format!("rm {}", (0..20).map(|i| format!("f{i}")).collect::<Vec<_>>().join(" "));
    assert!(!bash(&too_many), "a long list is read by the person");
}
