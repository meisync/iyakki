//! D-OSDEV-NO-CARDS-1211: a computer paired with the OS DEV preset holds full trust from the first moment and gets sshd opened for its own
//! key (keys only). The service and the key file are fakes here (the key file is a real file in a temporary folder; the start of dropbear is a
//! fake runner), so nothing here proves a real sshd.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_core_api::devtrust::{may_answer, DevLevel};
use iyakki_sec::policy::Role;

use super::devssh::{authorized_line, dropbear_args, SshRunner, SshTarget};
use super::tests_adb::{rig, Rig};
use super::trusted::TrustLevel;
use super::{auth, DevMode};

#[derive(Default)]
struct Fake {
    started: Mutex<Vec<String>>,
    stops: AtomicUsize,
    fail: Mutex<bool>,
}

impl SshRunner for Fake {
    fn start(&self, t: &SshTarget) -> Result<(), String> {
        if *self.fail.lock().unwrap() {
            return Err("no sshd in this image".into());
        }
        self.started.lock().unwrap().push(std::fs::read_to_string(t.home.join(".ssh/authorized_keys")).map_err(|e| e.to_string())?);
        Ok(())
    }
    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}

fn setup(tag: &str) -> (Rig, Arc<Fake>) {
    let mut r = rig(tag);
    let f = Arc::new(Fake::default());
    let homes = r.dir.join("homes");
    r.dm = r.dm.clone().with_ssh(f.clone()).with_ssh_homes(Arc::new(move |account: &str| {
        if account == "root" {
            return Err("ssh is never opened for root".into());
        }
        Ok(SshTarget { user: account.into(), home: homes.join(account), uid: None, gid: None })
    }));
    (r, f)
}

/// Pair "laptop" through the real code exchange. `os_dev`: the box of the Pair panel was ticked.
fn pair(r: &Rig, os_dev: bool) -> String {
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    if os_dev {
        r.dm.set_pairing_os_dev(&adm, "root", true).unwrap();
        os_scopes(r);
    }
    let fp = "AB:CD:EF:01";
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, fp).unwrap(), fp, &hex, "laptop");
    r.dm.complete_pairing(fp, "laptop", &hex, &proof).unwrap();
    hex
}

/// Pair "laptop" with the OS DEV box ticked and the lifetime picked (None: the box alone, so the default).
fn pair_life(r: &Rig, lifetime: Option<&str>) -> String {
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    r.dm.set_pairing_os_dev(&adm, "root", true).unwrap();
    if let Some(l) = lifetime {
        r.dm.set_pairing_lifetime(&adm, "root", l).unwrap();
    }
    os_scopes(r);
    let fp = "AB:CD:EF:01";
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, fp).unwrap(), fp, &hex, "laptop");
    r.dm.complete_pairing(fp, "laptop", &hex, &proof).unwrap();
    hex
}

fn os_scopes(r: &Rig) {
    let adm = Role::Admin.template();
    // the Pair panel's OS DEV box ticks every scope
    for s in super::scopes::Scope::ALL {
        let _ = r.dm.set_pairing_scope(&adm, "root", s, true);
    }
}

#[test]
fn an_os_dev_pairing_is_fully_trusted_from_the_first_moment_and_audited_without_a_secret() {
    let (r, _f) = setup("osdev-trust");
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    r.dm.set_pairing_os_dev(&adm, "root", true).unwrap();
    os_scopes(&r);
    assert!(r.dm.pairing().unwrap().os_dev, "the open pairing remembers the box");
    assert!(r.dm.trusted_list().is_empty(), "nothing is trusted before the pairing completes");
    let fp = "AB:CD:EF:01";
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, fp).unwrap(), fp, &hex, "laptop");
    r.dm.complete_pairing(fp, "laptop", &hex, &proof).unwrap();
    let l = r.dm.trusted_list();
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].computer.as_str(), l[0].level, l[0].until), ("laptop", TrustLevel::Everything, 0));
    for kind in ["shell", "patch", "power", "kube", "card", "app"] {
        assert!(r.dm.trusted_for("laptop", kind).is_some(), "{kind} asks no card");
    }
    assert!(r.dm.trusted_banner().unwrap().starts_with("TRUSTED COMPUTER laptop"), "{:?}", r.dm.trusted_banner());
    let line = r.dm.activity(50).into_iter().find(|a| a.action == "devmode.trusted.on" && a.detail.contains("OS DEV preset, full trust")).expect("an audit line");
    assert!(line.detail.contains("laptop") && !line.detail.contains(&hex) && !line.detail.contains(&p.code), "{}", line.detail);
}

#[test]
fn app_dev_and_custom_pairings_stay_untrusted_with_no_ssh() {
    let (r, f) = setup("osdev-app");
    pair(&r, false);
    assert!(r.dm.trusted_list().is_empty() && r.dm.trusted_for("laptop", "shell").is_none());
    assert!(f.started.lock().unwrap().is_empty() && r.dm.ssh_status().is_none());
}

#[test]
fn full_trust_of_an_os_dev_pairing_still_never_covers_the_never_list() {
    let (r, _f) = setup("osdev-never");
    pair(&r, true);
    let level = r.dm.trusted_list().into_iter().find(|t| t.computer == "laptop").unwrap().level.dev_level();
    assert_eq!(level, DevLevel::Os);
    for card in ["vault.unlock", "vault.read", "secret.read", "kube.secret.read_back", "password.set", "account.password", "users.add", "licence.accept", "trust.on", "disk.erase", "root.shell", "kube.namespace.delete"] {
        assert!(!may_answer(level, card), "{card} is still refused at OS DEV full trust");
    }
    assert!(may_answer(level, "app.install"));
}

#[test]
fn only_an_administrator_ticks_the_box_and_only_while_a_pairing_is_open() {
    let (r, _f) = setup("osdev-admin");
    assert!(r.dm.set_pairing_os_dev(&Role::Admin.template(), "root", true).is_err(), "no pairing is open");
    r.dm.start_pairing(&Role::Admin.template(), "root").unwrap();
    assert!(r.dm.set_pairing_os_dev(&Role::User.template(), "bob", true).is_err());
    assert!(!r.dm.pairing().unwrap().os_dev);
}

#[test]
fn the_ssh_key_is_the_pairing_key_only_and_the_service_starts_once() {
    let (r, f) = setup("osdev-ssh");
    let hex = pair(&r, true);
    let want = authorized_line(&hex).unwrap();
    let started = f.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    let keys: Vec<&str> = started[0].lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(keys, vec![want.as_str()], "exactly the key of the pairing, nothing else");
    assert!(want.starts_with("ssh-ed25519 "));
    let s = r.dm.ssh_status().unwrap();
    assert_eq!(s.computer, "laptop");
    let file = r.dir.join("homes/alice/.ssh/authorized_keys");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let log = r.dm.activity(50);
    assert!(log.iter().any(|a| a.action == "devmode.ssh.on" && a.detail.contains("laptop") && !a.detail.contains(&hex)), "{log:?}");
}

#[test]
fn a_public_key_that_is_not_ed25519_hex_is_never_written() {
    assert!(authorized_line("zz").is_err() && authorized_line("").is_err());
    assert!(authorized_line(&"a".repeat(63)).is_err());
    assert!(authorized_line(&"A".repeat(64)).is_ok());
}

#[test]
fn dropbear_is_keys_only_no_root_and_listens_on_one_private_address() {
    let a = dropbear_args("192.168.1.7").unwrap();
    for must in ["-s", "-w", "-j", "-k", "-E"] {
        assert!(a.iter().any(|x| x == must), "{must} in {a:?}");
    }
    assert!(a.windows(2).any(|w| w[0] == "-p" && w[1] == "192.168.1.7:22") && !a.iter().any(|x| x == "-D"), "the key lives in the account's own home, never in a shared folder: {a:?}");
    assert!(!a.iter().any(|x| x == "-g" || x == "-B"), "no root password login, no blank passwords: {a:?}");
    assert!(dropbear_args("8.8.8.8").is_err() && dropbear_args("0.0.0.0").is_err() && dropbear_args("").is_err(), "only a private or link-local address");
}

#[test]
fn ssh_ends_with_the_pairing_developer_mode_and_the_sign_out() {
    let adm = Role::Admin.template();
    // revoke
    let (r, f) = setup("osdev-end-revoke");
    pair(&r, true);
    r.dm.revoke(&adm, "root", "laptop").unwrap();
    assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    assert!(f.stops.load(Ordering::SeqCst) >= 1);
    // developer mode off
    let (r, f) = setup("osdev-end-off");
    pair(&r, true);
    r.dm.disable(&adm, "root").unwrap();
    assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists() && f.stops.load(Ordering::SeqCst) >= 1);
    // sign-out: the key goes, the pairing stays
    let (r, f) = setup("osdev-end-signout");
    pair_life(&r, Some("session"));
    r.dm.trusted_end_at_sign_out("root");
    assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists() && f.stops.load(Ordering::SeqCst) >= 1);
    assert_eq!(r.dm.keys().len(), 1, "the pairing itself stays");
    assert!(r.dm.activity(50).iter().any(|a| a.action == "devmode.ssh.off"));
    // the timer ran out
    let (r, f) = setup("osdev-end-timer");
    pair(&r, true);
    // full trust kept developer mode on until switched off; once that is taken away the automatic switch-off can run again
    r.dm.trusted_off(&adm, "root", "laptop").unwrap();
    r.dm.enable(&adm, "root", 1).unwrap();
    r.clock.fetch_add(4000, Ordering::SeqCst);
    assert!(!r.dm.is_on());
    assert!(r.dm.ssh_status().is_none() && f.stops.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_service_that_cannot_start_is_said_plainly_and_leaves_no_key_file_but_the_trust_stays() {
    let (r, f) = setup("osdev-nosshd");
    *f.fail.lock().unwrap() = true;
    pair(&r, true);
    assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    assert!(r.dm.activity(50).iter().any(|a| a.action == "devmode.ssh.on" && !a.ok && a.detail.contains("no sshd")));
    assert!(r.dm.trusted_for("laptop", "shell").is_some(), "the pairing and its trust do not depend on ssh");
}

#[test]
fn the_pair_panel_words_and_the_never_ask_words_are_the_full_trust_words() {
    use iyakki_shared::devmode_types::trusted::FULL_TRUST_WARNING;
    let n = iyakki_shared::devmode_types::os_dev_pair_note();
    assert!(n.contains("will never ask for approval"));
    assert!(n.contains("ssh will be opened"));
    assert!(n.contains(FULL_TRUST_WARNING));
    let _ = DevMode::open;
}

// ---------------------------------------------------------------------------------------------------------------- KI-8481: the key belongs to the account

#[test]
fn the_key_is_in_the_accounts_own_home_and_no_other_home_holds_it() {
    let (r, _f) = setup("ssh-home");
    std::fs::create_dir_all(r.dir.join("homes/bob")).unwrap();
    let hex = pair(&r, true);
    let file = r.dir.join("homes/alice/.ssh/authorized_keys");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains(&authorized_line(&hex).unwrap()) && text.starts_with("# iyakki developer mode"), "{text}");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(r.dir.join("homes/alice/.ssh")).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(!r.dir.join("homes/bob/.ssh").exists(), "another account's home is not touched");
    assert!(!r.dm.dir().join("ssh").exists(), "no shared key folder any more");
}

#[test]
fn ssh_is_never_opened_for_root_and_a_foreign_key_file_is_never_overwritten_or_removed() {
    let adm = Role::Admin.template();
    // root: refused, said in the log, trust unaffected
    let (r, f) = setup("ssh-root");
    let p = r.dm.start_pairing(&adm, "root").unwrap(); // account root
    r.dm.set_pairing_os_dev(&adm, "root", true).unwrap();
    os_scopes(&r);
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, "AB:CD:EF:01").unwrap(), "AB:CD:EF:01", &hex, "laptop");
    r.dm.complete_pairing("AB:CD:EF:01", "laptop", &hex, &proof).unwrap();
    assert!(r.dm.ssh_status().is_none() && f.started.lock().unwrap().is_empty());
    assert!(r.dm.activity(50).iter().any(|a| a.action == "devmode.ssh.on" && !a.ok && a.detail.contains("never opened for root")));
    assert!(r.dm.trusted_for("laptop", "shell").is_some());
    // a key file the person made: left as it is
    let (r, f) = setup("ssh-foreign");
    let ssh = r.dir.join("homes/alice/.ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::write(ssh.join("authorized_keys"), "ssh-ed25519 AAAAmine me\n").unwrap();
    pair(&r, true);
    assert!(r.dm.ssh_status().is_none() && f.started.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(ssh.join("authorized_keys")).unwrap(), "ssh-ed25519 AAAAmine me\n", "never overwritten");
    assert!(r.dm.activity(50).iter().any(|a| a.action == "devmode.ssh.on" && !a.ok && a.detail.contains("already has an authorized_keys")));
    r.dm.ssh_close("test");
    assert!(ssh.join("authorized_keys").exists(), "close never removes what it did not write");
}

// ---------------------------------------------------------------------------------------------------------------- KI-8482: chat tools

#[test]
fn the_chat_tools_show_ssh_free_and_stop_it_with_an_approval_and_an_audit_line() {
    use super::restarttools::RestartTools;
    use crate::agent::{Risk, ToolDef, Tools};
    use serde_json::{json, Value};
    struct Nothing;
    impl Tools for Nothing {
        fn defs(&self) -> Vec<ToolDef> {
            Vec::new()
        }
        fn call(&self, name: &str, _: &Value) -> Result<String, String> {
            Err(format!("inner {name}"))
        }
        fn describe(&self, name: &str, _: &Value) -> String {
            format!("inner {name}")
        }
    }
    let (r, f) = setup("ssh-tools");
    pair(&r, true);
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = lines.clone();
    let t = RestartTools::new(Arc::new(Nothing), r.dm.clone(), Role::Admin.template(), "root", Arc::new(move |a, x| l2.lock().unwrap().push(format!("{a} {x}"))));
    let defs = t.defs();
    assert!(defs.iter().find(|d| d.spec.name == "devmode_pairing_ssh_status").is_some_and(|d| matches!(d.risk, Risk::Safe)));
    assert!(defs.iter().find(|d| d.spec.name == "devmode_pairing_ssh_stop").is_some_and(|d| matches!(d.risk, Risk::Ask)));
    let said = t.call("devmode_pairing_ssh_status", &json!({})).unwrap();
    assert!(said.contains("laptop") && said.contains("alice") && !said.contains("ssh-ed25519"), "{said}");
    assert!(t.preview("devmode_pairing_ssh_stop", &json!({})).unwrap().contains("laptop"));
    t.call("devmode_pairing_ssh_stop", &json!({})).unwrap();
    assert!(r.dm.ssh_status().is_none() && f.stops.load(Ordering::SeqCst) >= 1 && !r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("devmode.ssh.off laptop")), "{:?}", lines.lock().unwrap());
    assert!(r.dm.trusted_for("laptop", "shell").is_some() && r.dm.keys().len() == 1, "stopping ssh leaves the pairing and its trust");
    assert!(t.call("devmode_pairing_ssh_status", &json!({})).unwrap().contains("not open"));
    // a person who is not an administrator changes nothing
    let (r2, _f2) = setup("ssh-tools-user");
    pair(&r2, true);
    let t2 = RestartTools::new(Arc::new(Nothing), r2.dm.clone(), Role::User.template(), "bob", Arc::new(|_, _| {}));
    assert!(t2.refusal("devmode_pairing_ssh_stop", &json!({})).is_some() && t2.call("devmode_pairing_ssh_stop", &json!({})).is_err() && r2.dm.ssh_status().is_some());
}

// ---------------------------------------------------------------------------------------------------------------- restart

#[test]
fn ssh_comes_back_after_a_restart_while_the_pairing_and_developer_mode_exist_and_not_otherwise() {
    let adm = Role::Admin.template();
    let (r, _f) = setup("ssh-resume");
    pair(&r, true);
    // the device restarts: a new process, a new runner, the same data folder
    let f2 = Arc::new(Fake::default());
    let homes = r.dir.join("homes");
    let fresh = |f: Arc<Fake>| {
        let homes = homes.clone();
        DevMode::open(&r.dir).with_clock({ let c = r.clock.clone(); Arc::new(move || c.load(Ordering::SeqCst)) }).with_ssh(f).with_ssh_homes(Arc::new(move |a: &str| Ok(SshTarget { user: a.into(), home: homes.join(a), uid: None, gid: None })))
    };
    let dm2 = fresh(f2.clone());
    dm2.ssh_resume();
    assert_eq!(f2.started.lock().unwrap().len(), 1, "started again");
    assert!(dm2.ssh_status().is_some());
    assert!(dm2.activity(50).iter().any(|a| a.action == "devmode.ssh.on" && a.detail.contains("restart")));
    // developer mode off by hand while the device was down: nothing starts, the key goes
    dm2.disable(&adm, "root").unwrap();
    let f3 = Arc::new(Fake::default());
    fresh(f3.clone()).ssh_resume();
    assert!(f3.started.lock().unwrap().is_empty() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    // pairing removed while the device was down (keys.json edited): closed
    let (r, _f) = setup("ssh-resume-gone");
    pair(&r, true);
    std::fs::write(r.dm.dir().join("keys.json"), "[]").unwrap();
    let f4 = Arc::new(Fake::default());
    let dm4 = r.dm.clone().with_ssh(f4.clone());
    dm4.ssh_resume();
    assert!(f4.started.lock().unwrap().is_empty() && dm4.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    // the key file was changed while the device was down: not trusted, closed
    let (r, _f) = setup("ssh-resume-tamper");
    pair(&r, true);
    std::fs::write(r.dir.join("homes/alice/.ssh/authorized_keys"), "# iyakki developer mode\nssh-ed25519 AAAAother x\n").unwrap();
    let f5 = Arc::new(Fake::default());
    let dm5 = r.dm.clone().with_ssh(f5.clone());
    dm5.ssh_resume();
    assert!(f5.started.lock().unwrap().is_empty() && dm5.ssh_status().is_none());
}

// ---------------------------------------------------------------------------------------------------------------- firewall

#[test]
fn the_firewall_is_asked_for_port_22_only_while_ssh_is_open() {
    let (r, _f) = setup("ssh-fw");
    assert!(!r.dm.fw_want().ssh);
    pair(&r, true);
    assert!(r.dm.fw_want().ssh);
    r.dm.ssh_close("test");
    assert!(!r.dm.fw_want().ssh);
}

// ---------------------------------------------------------------------------------------------------------------- D-OSDEV-TRUST-FOREVER-1211

#[test]
fn forever_is_the_default_lifetime_of_an_os_dev_pairing_and_the_audit_says_so() {
    let (r, _f) = setup("tf-default");
    let adm = Role::Admin.template();
    r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    assert_eq!(r.dm.pairing().unwrap().lifetime, "forever", "an open code starts at forever");
    pair_life(&r, None);
    assert_eq!(r.dm.trusted_lifetime("laptop"), Some("forever"));
    assert!(r.dm.activity(80).iter().any(|a| a.action == "devmode.trusted.on" && a.detail.contains("lifetime forever")), "{:?}", r.dm.activity(80));
}

#[test]
fn only_the_three_lifetimes_exist_and_only_an_administrator_picks_one() {
    let (r, _f) = setup("tf-pick");
    let adm = Role::Admin.template();
    assert!(r.dm.set_pairing_lifetime(&adm, "root", "forever").is_err(), "no pairing is open");
    r.dm.start_pairing(&adm, "root").unwrap();
    assert!(r.dm.set_pairing_lifetime(&Role::User.template(), "bob", "session").is_err());
    for bad in ["", "1h", "FOREVER", "for ever", "4 hours"] {
        assert!(r.dm.set_pairing_lifetime(&adm, "root", bad).is_err(), "{bad:?}");
    }
    for ok in ["session", "4h", "forever"] {
        assert_eq!(r.dm.set_pairing_lifetime(&adm, "root", ok).unwrap(), ok);
        assert_eq!(r.dm.pairing().unwrap().lifetime, ok);
    }
}

#[test]
fn a_forever_grant_survives_sign_out_the_auto_off_timer_and_a_restart_and_says_forever_each_time() {
    let (r, f) = setup("tf-survive");
    let adm = Role::Admin.template();
    pair_life(&r, Some("forever"));
    // sign-out: nothing ends, ssh stays
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 0);
    assert!(r.dm.trusted_for("laptop", "shell").is_some() && r.dm.ssh_status().is_some());
    assert!(r.dir.join("homes/alice/.ssh/authorized_keys").exists());
    assert_eq!(f.stops.load(Ordering::SeqCst), 0, "the server was not stopped");
    // the auto-off timer: even an attempt to set one, and ten days, leave developer mode on
    r.dm.enable(&adm, "root", 1).unwrap();
    r.clock.fetch_add(10 * 86400, Ordering::SeqCst);
    assert!(r.dm.is_on(), "developer mode stays on while a forever grant exists");
    assert!(r.dm.trusted_for("laptop", "patch").is_some());
    assert!(r.dm.trusted_banner().unwrap().contains("forever"), "{:?}", r.dm.trusted_banner());
    // restart: a new process, the same data folder
    let f2 = Arc::new(Fake::default());
    let homes = r.dir.join("homes");
    let dm2 = DevMode::open(&r.dir).with_clock({ let c = r.clock.clone(); Arc::new(move || c.load(Ordering::SeqCst)) }).with_ssh(f2.clone()).with_ssh_homes(Arc::new(move |a: &str| Ok(SshTarget { user: a.into(), home: homes.join(a), uid: None, gid: None })));
    dm2.ssh_resume();
    assert_eq!(f2.started.lock().unwrap().len(), 1, "ssh started again");
    assert!(dm2.trusted_for("laptop", "shell").is_some());
    assert!(dm2.activity(80).iter().any(|a| a.action == "devmode.ssh.on" && a.detail.contains("restart") && a.detail.contains("lifetime forever")), "{:?}", dm2.activity(80));
}

#[test]
fn session_and_four_hour_lifetimes_keep_their_old_ends() {
    let adm = Role::Admin.template();
    let (r, f) = setup("tf-session");
    pair_life(&r, Some("session"));
    assert_eq!(r.dm.trusted_lifetime("laptop"), Some("session"));
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 1);
    assert!(r.dm.trusted_list().is_empty() && r.dm.ssh_status().is_none() && f.stops.load(Ordering::SeqCst) >= 1);
    let (r, f) = setup("tf-4h");
    pair_life(&r, Some("4h"));
    assert_eq!(r.dm.trusted_lifetime("laptop"), Some("4h"));
    let l = r.dm.trusted_list();
    assert_eq!(l[0].until, r.clock.load(Ordering::SeqCst) + 4 * 3600);
    r.clock.fetch_add(4 * 3600 + 1, Ordering::SeqCst);
    assert!(r.dm.trusted_banner().is_none(), "expired");
    assert!(r.dm.trusted_for("laptop", "shell").is_none());
    let _ = (&adm, &f);
    let (r, _f) = setup("tf-4h-signout");
    pair_life(&r, Some("4h"));
    assert_eq!(r.dm.trusted_end_at_sign_out("root"), 1);
}

#[test]
fn revoke_and_switching_trust_off_clear_a_forever_grant_its_ssh_and_the_badge_at_once() {
    let adm = Role::Admin.template();
    for how in ["revoke", "off"] {
        let (r, f) = setup(&format!("tf-end-{how}"));
        pair_life(&r, Some("forever"));
        assert!(r.dm.trusted_banner().is_some());
        if how == "revoke" {
            r.dm.revoke(&adm, "root", "laptop").unwrap();
        } else {
            r.dm.trusted_off(&adm, "root", "laptop").unwrap();
        }
        assert!(r.dm.trusted_list().is_empty() && r.dm.trusted_banner().is_none(), "{how}: grant and badge gone");
        assert_eq!(r.dm.trusted_lifetime("laptop"), None);
        if how == "revoke" {
            assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists() && f.stops.load(Ordering::SeqCst) >= 1);
        }
        let log = r.dm.activity(80);
        assert!(log.iter().any(|a| (a.action == "devmode.trusted.off" || a.action == "devmode.revoke") && a.detail.contains("forever")), "{how}: {log:?}");
        // and the timer works again
        r.dm.enable(&adm, "root", 1).unwrap();
        r.clock.fetch_add(4000, Ordering::SeqCst);
        if how == "revoke" {
            assert!(!r.dm.is_on());
        }
    }
}

#[test]
fn switching_trust_off_closes_the_ssh_of_a_forever_computer_too() {
    let adm = Role::Admin.template();
    let (r, f) = setup("tf-off-ssh");
    pair_life(&r, Some("forever"));
    r.dm.trusted_off(&adm, "root", "laptop").unwrap();
    assert!(r.dm.ssh_status().is_none() && !r.dir.join("homes/alice/.ssh/authorized_keys").exists() && f.stops.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_forever_grant_still_refuses_every_card_of_the_never_list() {
    let (r, _f) = setup("tf-never");
    pair_life(&r, Some("forever"));
    let level = r.dm.trusted_list().into_iter().find(|t| t.computer == "laptop").unwrap().level.dev_level();
    assert_eq!(level, DevLevel::Os);
    let never = ["vault.unlock", "vault.read", "secret.read", "kube.secret.read_back", "password.set", "account.password", "users.add", "licence.accept", "trust.on", "disk.erase", "root.shell", "kube.namespace.delete"];
    assert_eq!(never.len(), 12);
    for card in never {
        assert!(!may_answer(level, card), "{card} is still refused under a forever grant");
    }
}

#[test]
fn the_status_tool_shows_the_lifetime_and_the_pair_note_has_the_forever_sentence() {
    use super::trustedtools;
    let (r, _f) = setup("tf-status");
    pair_life(&r, Some("forever"));
    let said = trustedtools::status(&r.dm, &Role::Admin.template(), trustedtools::TRUSTED_STATUS);
    assert!(said.contains("laptop") && said.contains("forever"), "{said}");
    let n = iyakki_shared::devmode_types::os_dev_pair_note();
    assert!(n.contains("Forever") && n.contains("sign-out") && n.contains("restart") && n.contains("automatic switch-off"), "{n}");
    assert!(n.contains(iyakki_shared::devmode_types::trusted::FULL_TRUST_WARNING));
}

// ---------------------------------------------------------------------------------------------------------------- D-OSDEV-ALL-DIAG-1211

/// Every scope the engine knows, by id. A scope added later changes `Scope::ALL`, so the length check below fails until it is listed here (and an
/// OS DEV pairing holds it, which the loop checks).
const EVERY_SCOPE: [&str; 14] = ["install", "debug", "files", "files:system", "config", "input", "input:password", "shell", "power", "update", "forward", "kube", "kube:write", "work"];

#[test]
fn an_os_dev_pairing_holds_every_diagnostic_scope_without_the_panel_ticking_them_and_a_new_scope_fails_until_listed() {
    use super::scopes::Scope;
    assert_eq!(Scope::ALL.len(), EVERY_SCOPE.len(), "a new scope exists: list it in EVERY_SCOPE, and make sure an OS DEV pairing holds it");
    for s in Scope::ALL {
        assert!(EVERY_SCOPE.contains(&s.id()), "{} is not listed", s.id());
    }
    // logs and screenshot (install), state and system info (debug), files read, shell, kube read, drivers and hardware reads (files:system), the screen (input)
    for s in Scope::DIAGNOSTIC.into_iter().chain([Scope::Install, Scope::FilesSystem]) {
        assert!(EVERY_SCOPE.contains(&s.id()));
    }
    let (r, _f) = setup("tf-alldiag");
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    r.dm.set_pairing_os_dev(&adm, "root", true).unwrap(); // no os_scopes(): the engine itself gives every scope
    let fp = "AB:CD:EF:01";
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, fp).unwrap(), fp, &hex, "laptop");
    let (key, _) = r.dm.complete_pairing(fp, "laptop", &hex, &proof).unwrap();
    for id in EVERY_SCOPE {
        assert!(key.scopes.iter().any(|x| x == id), "{id} missing from {:?}", key.scopes);
    }
    assert!(r.dm.find_key(&hex).unwrap().has(Scope::Shell));
    // the never-list is about cards, not scopes: full trust still refuses it
    let level = r.dm.trusted_list()[0].level.dev_level();
    assert!(!may_answer(level, "vault.read") && !may_answer(level, "kube.secret.read_back") && !may_answer(level, "kube.namespace.delete") && !may_answer(level, "root.shell"));
    // APP DEV keeps its short list
    let (r2, _f2) = setup("tf-alldiag-app");
    pair(&r2, false);
    let k2 = r2.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    assert_eq!(k2.scopes, vec!["install".to_string()], "an ordinary pairing keeps only install");
}

/// D-DEVPAIR-TRUST-1212: the "Trusted dev computer" box of the Pair panel can be unticked: OS DEV then still gives every scope and ssh, but no full trust.
#[test]
fn an_os_dev_pairing_with_the_trusted_box_unticked_holds_every_scope_but_no_full_trust() {
    let (r, _f) = setup("devpair-untrusted");
    let hex = pair_life(&r, Some("none"));
    let k = r.dm.find_key(&hex).unwrap();
    assert_eq!(k.scopes.len(), super::scopes::Scope::ALL.len(), "every scope is still given");
    assert!(r.dm.trusted_list().is_empty(), "no full trust: {:?}", r.dm.trusted_list());
    assert!(!r.dm.trusted_active("laptop"));
}

#[test]
fn the_trusted_box_is_ticked_by_default_for_os_dev_and_none_is_a_fourth_choice() {
    let (r, _f) = setup("devpair-default");
    pair_life(&r, None);
    assert_eq!(r.dm.trusted_list()[0].level, TrustLevel::Everything);
    assert!(r.dm.trusted_active("laptop"));
    let (r2, _f2) = setup("devpair-pick");
    let adm = Role::Admin.template();
    r2.dm.start_pairing(&adm, "root").unwrap();
    assert_eq!(r2.dm.set_pairing_lifetime(&adm, "root", "none").unwrap(), "none");
    assert_eq!(iyakki_shared::devmode_types::lifetime_words("none"), "not at all: every approval still asks");
}

// ---- the dev image trusts a newly paired computer by default (owner 2026-12-14, F-DEV-34) ----

fn complete(r: &Rig, code: &str) {
    let fp = "AB:CD:EF:01";
    let k = crate::pkg::new_signing_key().unwrap();
    let hex = crate::pkg::public_key_hex(&k);
    let proof = auth::pair_proof(&auth::pair_key(code, fp).unwrap(), fp, &hex, "laptop");
    r.dm.complete_pairing(fp, "laptop", &hex, &proof).unwrap();
}

#[test]
fn on_a_dev_image_a_new_pairing_is_os_dev_with_forever_trust_and_one_audit_line() {
    let (mut r, _f) = setup("dev-default");
    r.dm = r.dm.clone().with_dev_image(true);
    let p = r.dm.start_pairing_as(&Role::Admin.template(), "root", "alice").unwrap();
    assert!(p.os_dev && p.lifetime == "forever", "the open code is OS DEV by default");
    complete(&r, &p.code);
    let l = r.dm.trusted_list();
    assert_eq!((l.len(), l[0].level), (1, TrustLevel::Everything));
    for kind in ["shell", "patch", "power", "kube", "card", "app"] {
        assert!(r.dm.trusted_for("laptop", kind).is_some(), "{kind} asks no card");
    }
    let n = r.dm.activity(80).into_iter().filter(|a| a.detail.contains("dev image default, full trust")).count();
    assert_eq!(n, 1, "one audit line");
    let level = l[0].level.dev_level();
    assert!(!may_answer(level, "vault.unlock") && !may_answer(level, "secret.read") && !may_answer(level, "kube.namespace.delete"), "never-list untouched");
}

#[test]
fn on_a_dev_image_the_person_can_untick_and_can_revoke() {
    let (mut r, _f) = setup("dev-untick");
    r.dm = r.dm.clone().with_dev_image(true);
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    r.dm.set_pairing_os_dev(&adm, "root", false).unwrap();
    complete(&r, &p.code);
    assert!(r.dm.trusted_list().is_empty(), "unticked: approvals ask");
    assert!(!r.dm.activity(80).iter().any(|a| a.detail.contains("dev image default")), "no default line when the person opted out");
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    complete(&r, &p.code);
    assert_eq!(r.dm.trusted_list().len(), 1);
    r.dm.trusted_off(&adm, "root", "laptop").unwrap();
    assert!(r.dm.trusted_list().is_empty(), "switch-off still works");
}

#[test]
fn a_release_image_keeps_today_s_behaviour() {
    let (mut r, _f) = setup("rel-default");
    r.dm = r.dm.clone().with_dev_image(false);
    let p = r.dm.start_pairing_as(&Role::Admin.template(), "root", "alice").unwrap();
    assert!(!p.os_dev);
    complete(&r, &p.code);
    assert!(r.dm.trusted_list().is_empty());
    assert!(!r.dm.status_text().contains("trusts newly paired"));
}

#[test]
fn the_status_says_a_dev_image_trusts_new_computers_by_default() {
    let (mut r, _f) = setup("dev-status");
    r.dm = r.dm.clone().with_dev_image(true);
    r.dm.enable(&Role::Admin.template(), "root", 0).unwrap();
    assert!(r.dm.status_text().contains(super::DEV_IMAGE_TRUST_NOTE), "{}", r.dm.status_text());
    assert!(r.dm.dev_image());
}

// ---- F-DEV-35: the dev-image switch for secret-class cards ----

fn trusted_laptop(r: &Rig) {
    let p = r.dm.start_pairing_as(&Role::Admin.template(), "root", "alice").unwrap();
    complete(r, &p.code);
    assert_eq!(r.dm.trusted_list().len(), 1);
}

fn ask_secret(r: &Rig, card: &str) -> bool {
    iyakki_core_api::devtrust::answer_card(&super::appcards::Levels(&r.dm), "laptop", card, "settings")
}

#[test]
fn a_release_image_refuses_the_switch_even_if_the_setting_file_says_on() {
    let (mut r, _f) = setup("sc-release");
    r.dm = r.dm.clone().with_dev_image(false);
    assert!(r.dm.set_secret_class(&Role::Admin.template(), "root", true).is_err(), "cannot be switched on");
    std::fs::create_dir_all(r.dm.dir()).unwrap();
    std::fs::write(r.dm.dir().join("secretclass.json"), r#"{"on":true}"#).unwrap();
    assert!(!r.dm.secret_class_on());
    let adm = Role::Admin.template();
    let p = r.dm.start_pairing_as(&adm, "root", "alice").unwrap();
    r.dm.set_pairing_os_dev(&adm, "root", true).unwrap();
    complete(&r, &p.code);
    assert_eq!(r.dm.trusted_list().len(), 1);
    assert!(!ask_secret(&r, "vault.unlock"), "still asks");
}

#[test]
fn a_dev_image_with_the_switch_off_asks_and_with_it_on_answers_and_audits_the_action() {
    let (mut r, _f) = setup("sc-dev");
    r.dm = r.dm.clone().with_dev_image(true);
    trusted_laptop(&r);
    assert!(!r.dm.secret_class_on(), "off by default");
    assert!(!ask_secret(&r, "vault.unlock"), "off: asks");
    let adm = Role::Admin.template();
    r.dm.set_secret_class(&adm, "root", true).unwrap();
    assert!(r.dm.secret_class_on() && r.dm.access_sign().contains("secrets"), "the sign says so: {}", r.dm.access_sign());
    assert!(ask_secret(&r, "vault.unlock"));
    assert!(!ask_secret(&r, "trust.secret_class"), "the trust switch itself never");
    assert!(r.dm.activity(80).iter().any(|a| a.action == "dev.card.secret_class" && a.detail.contains("vault.unlock")), "audit names the action");
    assert!(r.dm.trusted_banner().unwrap().contains("SECRET-CLASS"), "{:?}", r.dm.trusted_banner());
    r.dm.set_secret_class(&adm, "root", false).unwrap();
    assert!(!ask_secret(&r, "vault.unlock"), "one tap off");
}

#[test]
fn only_an_administrator_flips_the_switch() {
    let (mut r, _f) = setup("sc-admin");
    r.dm = r.dm.clone().with_dev_image(true);
    assert!(r.dm.set_secret_class(&Role::User.template(), "bob", true).is_err());
}
