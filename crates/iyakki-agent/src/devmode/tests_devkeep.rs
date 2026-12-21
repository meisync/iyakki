//! KI-28700 (owner report 2026-12-16): "After a few hours or a day a test computer is not reachable (dev port closed / our key refused).
//! It becomes reachable again only after the person clicks Grant all diagnostic scopes and switches the Trusted dev computer off and on."
//! A computer the person chose to keep trusted ("Keep until I switch it off") must lose nothing by itself: no sign-out, no switch-off timer,
//! no restart, no clock jump may close the port, drop the key or its scopes, or end the trust. The firewall must follow its address.
//! docs/development/DEV-ACCESS-EXPIRY-2026-12-16.md has the table of every expiry.

use std::sync::atomic::Ordering;

use iyakki_sec::policy::Role;

use super::grants::ShellStatus;
use super::scopes::Scope;
use super::tests_adb::{key, rig, Rig};
use super::trusted::{TrustFor, TrustLevel};
use super::DevMode;

fn put_keys(r: &Rig) {
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power, Scope::Debug, Scope::Files])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
}

#[test]
fn a_kept_trusted_computer_survives_sign_out_the_four_hour_timer_and_a_restart_with_its_key_and_scopes() {
    let r = rig("dk-kept");
    put_keys(&r);
    let adm = Role::Admin.template();
    // the owner's set-up: developer mode on for 8 hours first, then "Keep until I switch it off" and the Trusted dev computer switch
    r.dm.enable(&adm, "root", 8).unwrap();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    assert_eq!(r.dm.state().until, 0, "keeping it clears the automatic switch-off");
    let scopes_before = r.dm.keys()[0].scopes.clone();
    // the person signs out in the evening: the kept switch is not an end of anything
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 0, "a kept trusted computer stays trusted after sign-out");
    assert_eq!(r.dm.state().until, 0, "no switch-off time comes back (it used to be 4 hours)");
    assert!(r.dm.trusted_active("laptop"));
    // a day and a night later
    r.clock.fetch_add(30 * 3600, Ordering::SeqCst);
    assert!(r.dm.is_on(), "the port is still open");
    assert!(r.dm.trusted_for("laptop", "shell").is_some() && r.dm.trusted_for("laptop", "power").is_some());
    assert_eq!(r.dm.keys().len(), 1);
    assert_eq!(r.dm.keys()[0].scopes, scopes_before, "its scopes are untouched");
    assert!(matches!(r.dm.grant_request(&r.dm.keys()[0], "shell", false, 5, "").unwrap(), ShellStatus::Granted(_)), "a shell request is answered without the person");
    // a restart: a fresh process on the same folder
    let clock = r.clock.clone();
    let again = DevMode::open(&r.dir).with_clock(std::sync::Arc::new(move || clock.load(Ordering::SeqCst)));
    again.fw_start_reset();
    assert!(again.is_on() && again.trusted_active("laptop") && again.keys()[0].scopes == scopes_before);
    // only the person ends it
    again.trusted_off(&adm, "root", "laptop").unwrap();
    assert!(again.state().until > 0, "ending it by hand brings the default switch-off back");
}

#[test]
fn a_kept_app_trust_survives_sign_out_too_and_a_timed_one_still_ends_there() {
    let r = rig("dk-app");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::App, TrustFor::Kept).unwrap();
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 0);
    assert!(r.dm.trusted_for("laptop", "app").is_some());
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Hours(4)).unwrap();
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 1, "a switch with a time ends at sign-out as before");
}

#[test]
fn the_firewall_wants_the_whole_network_of_a_kept_trusted_computer_and_only_the_address_of_the_others() {
    let r = rig("dk-fw");
    let adm = Role::Admin.template();
    let v = vec![key("laptop", "root", &[Scope::Shell, Scope::Power]), key("ci", "root", &[Scope::Install, Scope::Shell])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    r.dm.note_key_addr(&v[0].key, "192.168.52.111");
    r.dm.note_key_addr(&v[1].key, "192.168.52.50");
    let w = r.dm.fw_want();
    assert!(w.wide.is_empty() && w.peers.len() == 2, "{w:?}");
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    let w = r.dm.fw_want();
    assert_eq!(w.wide, vec!["192.168.52.111".to_string()], "{w:?}");
    // a timed switch is not "kept": the narrow rule
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Hours(4)).unwrap();
    assert!(r.dm.fw_want().wide.is_empty());
}

#[test]
fn the_soonest_end_of_a_timed_switch_is_known_for_the_doctor_and_a_kept_one_has_none() {
    let r = rig("dk-soon");
    put_keys(&r);
    let adm = Role::Admin.template();
    assert_eq!(r.dm.soonest_grant_end(), 0);
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Hours(4)).unwrap();
    assert_eq!(r.dm.soonest_grant_end(), r.clock.load(Ordering::SeqCst) + 4 * 3600);
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    assert_eq!(r.dm.soonest_grant_end(), 0);
}

// ---------------------------------------------------------------------------------------------------- the access audit trail (owner, 2026-12-16)

use super::auth::AuthError;
use super::tests_adb::call;

fn actions(r: &Rig) -> Vec<String> {
    r.dm.access_log(200).into_iter().map(|a| format!("{} {}", a.action, a.detail)).collect()
}

#[test]
fn every_change_of_dev_access_is_one_line_of_the_persistent_log_and_the_access_view_keeps_only_those() {
    let r = rig("dk-log");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.enable(&adm, "root", 8).unwrap();
    r.dm.grant_diagnostic(&adm, "root", "laptop").unwrap();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    r.dm.log("laptop", "root", "dev.install", "some app", true);
    let a = actions(&r);
    assert!(a.iter().any(|l| l.starts_with("devmode.on") && l.contains("until")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("devmode.scope.grant")) && a.iter().any(|l| l.starts_with("devmode.trusted.on")), "{a:?}");
    assert!(!a.iter().any(|l| l.starts_with("dev.install")), "an app install is not a change of access: {a:?}");
    // it survives a restart (a file on the data volume) and is newest first
    let clock = r.clock.clone();
    let again = DevMode::open(&r.dir).with_clock(std::sync::Arc::new(move || clock.load(Ordering::SeqCst)));
    let b = again.access_log(200);
    assert_eq!(b.len(), a.len());
    assert!(b[0].time >= b[b.len() - 1].time);
}

#[test]
fn the_automatic_switch_off_says_when_it_was_due_and_what_it_closed() {
    let r = rig("dk-off");
    let adm = Role::Admin.template();
    r.dm.enable(&adm, "root", 1).unwrap();
    r.clock.fetch_add(3601, Ordering::SeqCst);
    assert!(!r.dm.is_on());
    let a = actions(&r);
    assert!(a.iter().any(|l| l.starts_with("devmode.off") && l.contains("timer") && l.contains("until ")), "{a:?}");
}

#[test]
fn a_new_address_of_a_paired_computer_is_logged_once_with_the_old_one_and_never_a_key() {
    let r = rig("dk-addr");
    put_keys(&r);
    let k = r.dm.keys()[0].clone();
    r.dm.note_key_addr(&k.key, "192.168.52.111");
    r.dm.note_key_addr(&k.key, "192.168.52.111");
    r.dm.note_key_addr(&k.key, "192.168.52.109");
    let a: Vec<String> = actions(&r).into_iter().filter(|l| l.starts_with("devmode.addr")).collect();
    assert_eq!(a.len(), 2, "first sight and one change, not the repeat: {a:?}");
    assert!(a[0].contains("192.168.52.111") && a[0].contains("192.168.52.109") && a[0].contains("laptop"), "{a:?}");
    assert!(a.iter().all(|l| !l.contains(&k.key)), "no key in the log");
}

#[test]
fn the_port_opening_and_closing_boot_and_a_clock_step_are_logged_with_their_reason() {
    let r = rig("dk-port");
    r.dm.note_listener(true, "developer mode is on");
    r.dm.note_listener(false, "developer mode switched off");
    r.dm.note_boot();
    r.dm.note_clock_step(30);
    r.dm.note_clock_step(-4000);
    let a = actions(&r);
    assert!(a.iter().any(|l| l.starts_with("devmode.port.open") && l.contains("developer mode is on")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("devmode.port.closed") && l.contains("switched off")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("devmode.boot") && l.contains("on") && l.contains("switch-off")), "{a:?}");
    assert_eq!(a.iter().filter(|l| l.starts_with("devmode.clock.step")).count(), 1, "a step of 30 s is noise: {a:?}");
    assert!(a.iter().any(|l| l.starts_with("devmode.clock.step") && l.contains("-4000")));
}

#[test]
fn a_refusal_names_its_reason_in_one_word() {
    use super::auth::reason_word;
    assert_eq!(reason_word(&AuthError::Clock), "clock");
    assert_eq!(reason_word(&AuthError::UnknownKey), "unknown-key");
    assert_eq!(reason_word(&AuthError::BadSignature), "bad-signature");
    assert_eq!(reason_word(&AuthError::Replay), "replay");
    assert_eq!(reason_word(&AuthError::Missing), "unsigned");
}

#[test]
fn a_computer_with_the_debug_scope_reads_the_access_log_and_one_without_it_does_not() {
    let r = rig("dk-route");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.enable(&adm, "root", 8).unwrap();
    let k = r.dm.keys()[0].clone();
    let o = call(&r, &k, &adm, "GET", "/v1/dev/access-log", &[], b"").unwrap();
    assert_eq!(o.status, 200);
    let text = String::from_utf8_lossy(&o.body).to_string();
    assert!(text.contains("devmode.on"), "{text}");
    let mut plain = k.clone();
    plain.scopes = vec!["install".into()];
    assert_eq!(call(&r, &plain, &adm, "GET", "/v1/dev/access-log", &[], b"").unwrap().status, 403);
}
