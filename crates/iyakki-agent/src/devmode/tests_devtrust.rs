//! D-DEV-TRUST-1: the three trust levels (default, App development trusted, full trust), the warning card of full trust, the end at sign-out
//! and the sender of each queued input event.

use iyakki_sec::policy::Role;
use serde_json::json;

use super::scopes::Scope;
use super::tests_adb::{key, rig, Rig};
use super::trusted::{TrustFor, TrustLevel};
use super::trustedtools::{call, preview, TRUSTED_SET};
use iyakki_shared::devmode_types::trusted::{APP_TRUST_LINE, FULL_TRUST_WARNING};

fn put_keys(r: &Rig) {
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power]), key("other", "root", &[Scope::Install, Scope::Update])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
}

#[test]
fn the_app_level_covers_app_cards_and_patches_but_not_shell_or_restart_and_has_its_own_badge() {
    let r = rig("dt-app");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::App, TrustFor::Kept).unwrap();
    assert!(r.dm.trusted_for("laptop", "app").is_some() && r.dm.trusted_for("laptop", "patch").is_some());
    assert!(r.dm.trusted_for("laptop", "shell").is_none() && r.dm.trusted_for("laptop", "power").is_none() && r.dm.trusted_for("laptop", "card").is_none());
    assert_eq!(r.dm.trusted_banner().as_deref(), Some("APP TRUSTED laptop"));
    r.dm.trusted_on(&adm, "root", "other", TrustLevel::Everything, TrustFor::Kept).unwrap();
    assert!(r.dm.trusted_for("other", "card").is_some());
    assert!(r.dm.trusted_banner().unwrap().starts_with("TRUSTED COMPUTER other"), "full trust shows first: {:?}", r.dm.trusted_banner());
}

#[test]
fn a_computer_without_any_scope_cannot_be_app_trusted() {
    let r = rig("dt-app-scope");
    let v = vec![key("plain", "root", &[Scope::Install])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    assert!(r.dm.trusted_on(&Role::Admin.template(), "root", "plain", TrustLevel::App, TrustFor::Kept).is_err());
}

#[test]
fn sign_out_ends_full_and_app_trust_and_logs_it_but_keeps_patches_without_asking() {
    let r = rig("dt-signout");
    put_keys(&r);
    let adm = Role::Admin.template();
    // a switch with a time ends at sign-out; one kept "until I switch it off" does not (KI-28700, tests_devkeep)
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Hours(12)).unwrap();
    r.dm.trusted_on(&adm, "root", "other", TrustLevel::Patches, TrustFor::Kept).unwrap();
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 1);
    assert!(r.dm.trusted_for("laptop", "card").is_none() && r.dm.trusted_for("other", "patch").is_some());
    assert!(r.dm.activity(50).iter().any(|a| a.action == "devmode.trusted.off" && a.detail.contains("ended at sign-out")));
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 0, "nothing left to end");
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::App, TrustFor::Hours(4)).unwrap();
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 1);
}

#[test]
fn input_events_remember_which_paired_computer_sent_them() {
    use super::input::{push, push_from, take, take_from, InputEv};
    let d = std::env::temp_dir().join(format!("iyakki-dt-input-{}", std::process::id()));
    push_from(&d, "laptop", &[InputEv::Tap(1, 2)]).unwrap();
    push(&d, &[InputEv::Key("Enter".into())]).unwrap();
    push_from(&d, "other", &[InputEv::Tap(3, 4), InputEv::Tap(5, 6)]).unwrap();
    let got = take_from(&d);
    assert_eq!(got.iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>(), ["laptop", "", "other", "other"]);
    assert!(take_from(&d).is_empty() && take(&d).is_empty());
}

#[test]
fn the_chat_tool_always_carries_the_full_trust_warning_and_the_app_level_does_not() {
    let r = rig("dt-tool");
    put_keys(&r);
    for args in [json!({"computer": "laptop", "on": true}), json!({"computer": "laptop", "on": true, "level": "full"}), json!({"computer": "laptop", "on": true, "level": "anything-else"})] {
        let q = preview(&r.dm, TRUSTED_SET, &args);
        assert!(q.contains(FULL_TRUST_WARNING), "never skipped: {q}");
        for w in ["dedicated", "sensitive", "personal", "audit"] {
            assert!(q.to_lowercase().contains(w), "{w}");
        }
    }
    let q = preview(&r.dm, TRUSTED_SET, &json!({"computer": "laptop", "on": true, "level": "app"}));
    assert!(!q.contains("dedicated") && q.contains(APP_TRUST_LINE) && q.contains("Nothing else"), "{q}");
}

#[test]
fn the_chat_tool_switches_the_asked_level_on_and_a_non_admin_cannot() {
    let r = rig("dt-tool-on");
    put_keys(&r);
    let adm = Role::Admin.template();
    let audit = |_: &str, _: &str| {};
    call(&r.dm, &adm, "root", &audit, TRUSTED_SET, &json!({"computer": "laptop", "on": true, "level": "app"})).unwrap();
    assert_eq!(r.dm.trusted_list()[0].level, TrustLevel::App);
    call(&r.dm, &adm, "root", &audit, TRUSTED_SET, &json!({"computer": "laptop", "on": true})).unwrap();
    assert_eq!(r.dm.trusted_list()[0].level, TrustLevel::Everything);
    assert!(call(&r.dm, &Role::User.template(), "bob", &audit, TRUSTED_SET, &json!({"computer": "other", "on": true, "level": "app"})).is_err());
}
