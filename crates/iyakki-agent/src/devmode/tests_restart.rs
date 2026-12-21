//! The standing restart grant: lasts as long as the developer connection, restart and switch-off only, audited, and used again only
//! after the device reported a successful start.

use std::sync::atomic::Ordering;

use iyakki_sec::policy::Role;

use super::restartgrant::{self, FILE};
use super::scopes::Scope;
use super::tests_adb::{call, call_audited, key, rig};
use super::*;

const NOW: i64 = 1_800_000_000;

fn put_keys(r: &super::tests_adb::Rig) {
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Power]), key("plain", "root", &[Scope::Install]), key("shelly", "root", &[Scope::Install, Scope::Shell])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
}

fn acts(r: &super::tests_adb::Rig) -> Vec<String> {
    r.dm.activity(100).into_iter().map(|a| format!("{} {} {}", a.action, a.ok, a.detail)).collect()
}

#[test]
fn schema_spec_is_valid_and_the_file_carries_a_schema_number_and_keeps_unknown_fields() {
    restartgrant::RESTART_SPEC.check().unwrap();
    let r = rig("rg-schema");
    put_keys(&r);
    r.dm.restart_grant_on(&Role::Admin.template(), "root", "laptop").unwrap();
    let p = r.dir.join("devmode").join(FILE);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["schema"], 1);
    v["from_the_future"] = serde_json::json!({"a": 1});
    v["grants"][0]["new_field"] = serde_json::json!(true);
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    r.dm.restart_grant_on(&Role::Admin.template(), "root", "laptop").unwrap();
    let w: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!((w["from_the_future"]["a"].clone(), w["grants"][0]["new_field"].clone()), (serde_json::json!(1), serde_json::json!(true)), "kept");
}

#[test]
fn only_an_administrator_ticks_it_for_a_paired_computer_that_holds_power() {
    let r = rig("rg-who");
    put_keys(&r);
    let adm = Role::Admin.template();
    assert!(r.dm.restart_grant_on(&Role::User.template(), "bob", "laptop").is_err());
    assert!(r.dm.restart_grant_on(&adm, "root", "plain").unwrap_err().contains("power"));
    assert!(r.dm.restart_grant_on(&adm, "root", "nobody").is_err());
    assert!(r.dm.restart_grant_list().is_empty());
    r.dm.restart_grant_on(&adm, "root", "shelly").unwrap();
    assert!(r.dm.restart_grant_active("shelly"), "shell implies power");
    assert!(r.dm.restart_grant_off(&Role::User.template(), "bob", "shelly").is_err());
    r.dm.restart_grant_off(&adm, "root", "shelly").unwrap();
    assert!(!r.dm.restart_grant_active("shelly"));
}

#[test]
fn it_lasts_exactly_as_long_as_the_developer_connection_and_ends_with_it() {
    let r = rig("rg-time");
    put_keys(&r);
    let adm = Role::Admin.template();
    // the developer connection switches off after 2 hours
    r.dm.enable(&adm, "root", 2).unwrap();
    let v = r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    assert_eq!(v.until, NOW + 7200, "the grant's end is the connection's end");
    // extending the connection extends the grant; there is no time of its own
    r.dm.extend(&adm, "root", 4).unwrap();
    r.clock.store(NOW + 7201, Ordering::SeqCst);
    assert!(r.dm.restart_grant_active("laptop"));
    assert_eq!(r.dm.restart_grant_list()[0].until, NOW + 6 * 3600);
    // time is up: the connection and the grant are gone, and stay gone when developer mode is switched on again
    r.clock.store(NOW + 6 * 3600, Ordering::SeqCst);
    assert!(!r.dm.restart_grant_active("laptop"));
    assert!(r.dm.restart_grant_use("laptop", "restart").is_err());
    r.dm.enable(&adm, "root", 0).unwrap();
    assert!(!r.dm.restart_grant_active("laptop"), "a new connection needs the box ticked again");
    // switching off by hand, and revoking the computer, end it too
    r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    r.dm.disable(&adm, "root").unwrap();
    r.dm.enable(&adm, "root", 0).unwrap();
    assert!(!r.dm.restart_grant_active("laptop"));
    r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    r.dm.revoke(&adm, "root", "laptop").unwrap();
    assert!(r.dm.restart_grant_list().is_empty());
    assert!(r.dm.restart_grant_on(&adm, "root", "laptop").is_err(), "no longer paired");
    assert!(r.dm.restart_grant_on(&adm, "root", "shelly").is_ok());
    // losing the power scope ends it as well
    r.dm.set_scope(&adm, "root", "shelly", Scope::Shell, false).unwrap();
    assert!(!r.dm.restart_grant_active("shelly"));
    // off: refused to tick
    r.dm.disable(&adm, "root").unwrap();
    assert!(r.dm.restart_grant_on(&adm, "root", "shelly").is_err());
}

#[test]
fn a_second_restart_waits_for_a_reported_successful_start_and_every_use_is_audited() {
    let r = rig("rg-start");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    assert_eq!(r.dm.restart_grant_use("laptop", "restart").unwrap(), "root");
    let e = r.dm.restart_grant_use("laptop", "restart").unwrap_err();
    assert!(e.contains("successful start"), "{e}");
    assert!(r.dm.restart_grant_list()[0].awaiting_start);
    // the state is on disk: a new DevMode (the next boot) still waits until the start is reported
    assert!(DevMode::open(&r.dir).with_clock(std::sync::Arc::new(|| NOW)).restart_grant_use("laptop", "restart").is_err());
    r.dm.restart_started();
    assert!(!r.dm.restart_grant_list()[0].awaiting_start);
    r.dm.restart_grant_use("laptop", "switch off").unwrap();
    let a = acts(&r);
    assert_eq!(a.iter().filter(|l| l.starts_with("devmode.restart.use true")).count(), 2, "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("devmode.restart.refused false")) && a.iter().any(|l| l.starts_with("devmode.restart.grant_on true")) && a.iter().any(|l| l.starts_with("devmode.restart.started true")), "{a:?}");
    // a computer without a grant is refused and logged
    assert!(r.dm.restart_grant_use("plain", "restart").is_err());
}

#[test]
fn the_power_route_uses_the_grant_without_a_card_only_for_restart_and_switch_off_and_is_audited() {
    let r = rig("rg-route");
    put_keys(&r);
    let adm = Role::Admin.template();
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    // no card, no grant: refused
    assert_eq!(call(&r, &laptop, &adm, "POST", "/v1/dev/power/reboot", &[], b"").unwrap().status, 403);
    r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    // nobody is signed in and no card is open: the grant is enough
    assert!(r.dm.shell_pending().is_empty());
    assert_eq!(call(&r, &laptop, &adm, "POST", "/v1/dev/power/reboot", &[], b"").unwrap().status, 200);
    assert_eq!(call(&r, &laptop, &adm, "POST", "/v1/dev/power/poweroff", &[], b"").unwrap().status, 403, "waits for the reported start");
    r.dm.restart_started();
    assert_eq!(call(&r, &laptop, &adm, "POST", "/v1/dev/power/poweroff", &[], b"").unwrap().status, 200);
    // an account that is not an administrator is refused even with the grant
    r.dm.restart_started();
    assert_eq!(call(&r, &laptop, &Role::User.template(), "POST", "/v1/dev/power/reboot", &[], b"").unwrap().status, 403);
    // the grant opens nothing else: no shell grant appears, no command, no root, no patch
    assert!(r.dm.shell_grant("laptop").is_none());
    assert_eq!(r.dm.grant_request(&laptop, "shell", false, 5, "").unwrap(), super::grants::ShellStatus::Pending);
    assert_eq!(r.dm.grant_request(&laptop, "patch", false, 5, "").unwrap(), super::grants::ShellStatus::Pending);
    assert!(acts(&r).iter().any(|l| l.contains("devmode.restart.use") || l.contains("dev.power.reboot")));
}

#[test]
fn old_files_load_with_persist_off_unknown_fields_are_kept_and_a_kept_grant_survives_a_reload() {
    let r = rig("rg-persist-file");
    put_keys(&r);
    let adm = Role::Admin.template();
    // a file written before the field existed
    let old = serde_json::json!({"schema": 1, "grants": [{"computer": "laptop", "by": "root", "since": 5, "future": 7}]});
    std::fs::write(r.dir.join("devmode").join(FILE), serde_json::to_vec(&old).unwrap()).unwrap();
    r.dm.enable(&adm, "root", 2).unwrap();
    let l = r.dm.restart_grant_list();
    assert!(l.len() == 1 && !l[0].persist && l[0].until == NOW + 7200, "{l:?}");
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(r.dir.join("devmode").join(FILE)).unwrap()).unwrap();
    assert_eq!((v["grants"][0]["persist"].clone(), v["grants"][0]["future"].clone()), (serde_json::json!(true), serde_json::json!(7)));
    // the next boot: a new DevMode over the same folder still has the kept grant, and developer mode has no switch-off time
    let again = DevMode::open(&r.dir).with_clock(std::sync::Arc::new(|| NOW + 30 * 24 * 3600));
    assert!(again.is_on() && again.restart_grant_active("laptop") && again.restart_grant_list()[0].persist);
    assert_eq!(again.restart_grant_use("laptop", "restart").unwrap(), "root");
}

#[test]
fn the_timer_does_not_end_a_kept_grant_but_every_hand_made_ending_does() {
    let adm = Role::Admin.template();
    // ticking clears the switch-off time, the page-visible state says so, and the timer never ends it
    let r = rig("rg-persist-timer");
    put_keys(&r);
    r.dm.enable(&adm, "root", 2).unwrap();
    let v = r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    assert!(v.persist && v.until == 0 && r.dm.state().until == 0);
    r.clock.store(NOW + 40 * 24 * 3600, Ordering::SeqCst);
    assert!(r.dm.is_on() && r.dm.restart_grant_active("laptop"));
    // a switch-off time chosen later (enable again while on) is not set while the kept grant is in force
    r.dm.enable(&adm, "root", 1).unwrap();
    assert_eq!(r.dm.state().until, 0);
    // and a timer that somehow stands (state written by hand) is skipped, not obeyed
    std::fs::write(r.dir.join("devmode/state.json"), serde_json::to_vec(&super::State { until: NOW, ..r.dm.state() }).unwrap()).unwrap();
    assert!(r.dm.is_on() && r.dm.state().until == 0);
    assert!(acts(&r).iter().any(|l| l.starts_with("devmode.timer.kept")));
    // a ticked-but-ordinary grant still ends with the timer
    let r2 = rig("rg-persist-plain");
    put_keys(&r2);
    r2.dm.enable(&adm, "root", 2).unwrap();
    r2.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    r2.clock.store(NOW + 7200, Ordering::SeqCst);
    assert!(!r2.dm.is_on() && !r2.dm.restart_grant_active("laptop"));

    // 1. unticking: developer mode stays on and the default 4 h switch-off time is back
    let r = rig("rg-persist-untick");
    put_keys(&r);
    r.dm.enable(&adm, "root", 0).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    r.dm.restart_grant_off(&adm, "root", "laptop").unwrap();
    assert!(!r.dm.restart_grant_active("laptop") && r.dm.state().until == NOW + 4 * 3600);
    r.clock.store(NOW + 4 * 3600, Ordering::SeqCst);
    assert!(!r.dm.is_on());
    // 2. going back to an ordinary grant
    let r = rig("rg-persist-back");
    put_keys(&r);
    r.dm.enable(&adm, "root", 0).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    let v = r.dm.restart_grant_on(&adm, "root", "laptop").unwrap();
    assert!(!v.persist && v.until == NOW + 4 * 3600);
    // 3. revoking the computer
    let r = rig("rg-persist-revoke");
    put_keys(&r);
    r.dm.enable(&adm, "root", 0).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    r.dm.revoke(&adm, "root", "laptop").unwrap();
    assert!(r.dm.restart_grant_list().is_empty() && r.dm.state().until == NOW + 4 * 3600);
    // 4. losing the power scope (shell implies power)
    let r = rig("rg-persist-scope");
    put_keys(&r);
    r.dm.enable(&adm, "root", 0).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "shelly").unwrap();
    r.dm.set_scope(&adm, "root", "shelly", Scope::Shell, false).unwrap();
    assert!(!r.dm.restart_grant_active("shelly") && r.dm.state().until == NOW + 4 * 3600);
    assert!(acts(&r).iter().any(|l| l.starts_with("devmode.restart.grant_ended")));
    // 5. developer mode switched off by hand forgets it for good
    let r = rig("rg-persist-off");
    put_keys(&r);
    r.dm.enable(&adm, "root", 0).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    r.dm.disable(&adm, "root").unwrap();
    r.dm.enable(&adm, "root", 0).unwrap();
    assert!(!r.dm.restart_grant_active("laptop") && r.dm.state().until == 0);
    // only an administrator, and only while developer mode is on
    assert!(r.dm.restart_grant_persist(&Role::User.template(), "bob", "laptop").is_err());
    r.dm.disable(&adm, "root").unwrap();
    assert!(r.dm.restart_grant_persist(&adm, "root", "laptop").is_err());
}

#[test]
fn a_kept_grant_still_guards_restart_loops_is_audited_and_opens_nothing_else() {
    let r = rig("rg-persist-guard");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.enable(&adm, "root", 4).unwrap();
    r.dm.restart_grant_persist(&adm, "root", "laptop").unwrap();
    assert_eq!(r.dm.restart_grant_use("laptop", "restart").unwrap(), "root");
    assert!(r.dm.restart_grant_use("laptop", "restart").unwrap_err().contains("successful start"));
    r.dm.restart_started();
    r.dm.restart_grant_use("laptop", "restart").unwrap();
    assert!(r.dm.restart_grant_use("plain", "restart").is_err());
    let a = acts(&r);
    assert!(a.iter().any(|l| l.starts_with("devmode.restart.grant_persist true") && l.contains("stays on until you switch it off")), "{a:?}");
    assert_eq!(a.iter().filter(|l| l.starts_with("devmode.restart.use true")).count(), 2);
    assert!(a.iter().filter(|l| l.starts_with("devmode.restart.refused false")).count() >= 2);
    assert!(r.dm.shell_grant("laptop").is_none());
}

#[test]
fn a_restart_refused_on_the_card_leaves_one_system_audit_line_and_a_shell_refusal_too() {
    // KI-3963: the denial was only in the developer activity log
    let r = rig("rg-denied-audit");
    put_keys(&r);
    let adm = Role::Admin.template();
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    let lines = std::sync::Mutex::new(Vec::<String>::new());
    let audit = |a: &str, d: &str| lines.lock().unwrap().push(format!("{a} {d}"));
    let ask = |kind: &str| call_audited(&r, &laptop, &adm, &audit, "POST", "/v1/dev/grant/ask", &[], format!(r#"{{"kind":"{kind}"}}"#).as_bytes()).unwrap();
    assert!(String::from_utf8_lossy(&ask("power").body).contains("pending"));
    r.dm.shell_deny(&adm, "root", "laptop").unwrap();
    let a = ask("power");
    assert!(String::from_utf8_lossy(&a.body).contains("denied"));
    let got = lines.lock().unwrap().clone();
    assert_eq!(got.iter().filter(|l| l.starts_with("devmode.power.denied")).count(), 1, "{got:?}");
    assert!(got[0].contains("laptop") && got[0].contains("restart or switch off"), "{got:?}");
    // the denial is reported once: the next ask is a new request, not a second line
    assert!(String::from_utf8_lossy(&ask("power").body).contains("pending"));
    assert_eq!(lines.lock().unwrap().len(), 1);
}

#[test]
fn a_request_the_computer_cancels_leaves_no_card_no_banner_and_no_pending_entry() {
    // KI-28402: the dev client gave up after two minutes but the card, the banner and the entry in shell.json stayed (each poll even renewed them)
    let r = rig("rg-cancel");
    put_keys(&r);
    let adm = Role::Admin.template();
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    let mac = r.dm.keys().into_iter().find(|k| k.name == "shelly").unwrap();
    let audit = |_: &str, _: &str| {};
    let post = |k: &DevKey, path: &str, body: &str| call_audited(&r, k, &adm, &audit, "POST", path, &[], body.as_bytes()).unwrap();
    assert!(String::from_utf8_lossy(&post(&laptop, "/v1/dev/grant/ask", r#"{"kind":"power"}"#).body).contains("pending"));
    assert!(String::from_utf8_lossy(&post(&mac, "/v1/dev/grant/ask", r#"{"kind":"shell"}"#).body).contains("pending"));
    assert_eq!(r.dm.shell_pending().len(), 2);
    // only the computer's own request of that kind goes
    let c = post(&laptop, "/v1/dev/grant/cancel", r#"{"kind":"shell"}"#);
    assert_eq!(c.status, 200);
    assert_eq!(r.dm.shell_pending().len(), 2, "another kind is not cancelled");
    let c = post(&laptop, "/v1/dev/grant/cancel", r#"{"kind":"power"}"#);
    assert_eq!(c.status, 200);
    let left = r.dm.shell_pending();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].computer, "shelly", "the other computer's request stays");
    assert_eq!(r.dm.shell_banner().as_deref(), Some("SHELL REQUEST from shelly"));
    let on_disk = std::fs::read_to_string(r.dir.join("devmode/shell.json")).unwrap();
    assert!(!on_disk.contains("laptop"), "the entry is removed from shell.json too: {on_disk}");
    // nothing to approve any more; a second request after the cancelled one is a new request that can be answered
    assert!(r.dm.shell_approve(&adm, "root", "laptop", 5).unwrap_err().contains("no request waiting"));
    post(&laptop, "/v1/dev/grant/ask", r#"{"kind":"power"}"#);
    assert!(r.dm.shell_approve(&adm, "root", "laptop", 5).is_ok());
    // cancelling when nothing waits is harmless
    assert_eq!(post(&laptop, "/v1/dev/grant/cancel", r#"{"kind":"patch"}"#).status, 200);
}
