//! The `adb` side of developer mode without a network: scopes (granting, dependencies, old key files, who may grant), the
//! scope matrix over every route, the debug reads against a made-up machine, files (sandbox, links, secrets, chunks, resume,
//! limits), input, sessions and the shell grant. The same routes run over TLS in `crates/iyakki-remote/tests/devmode_adb.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::api::{self, Ctx, Out, ROUTES};
use super::debug::Paths;
use super::input::InputEv;
use super::grants::ShellStatus;
use super::scopes::{self, Scope};
use super::*;

const NOW: i64 = 1_800_000_000;

pub(super) struct Rig {
    pub dir: PathBuf,
    pub dm: DevMode,
    pub paths: Paths,
    pub clock: Arc<AtomicI64>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wr(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A device: data folder, switched-on developer mode, and a made-up /proc and /sys.
pub(super) fn rig(tag: &str) -> Rig {
    let m = crate::sysinfo::tests::machine(&format!("adb-{tag}"));
    let dir = std::env::temp_dir().join(format!("iyakki-adb-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = Arc::new(AtomicI64::new(NOW));
    let c = clock.clone();
    let dm = DevMode::open(&dir).with_clock(Arc::new(move || c.load(Ordering::SeqCst)));
    dm.enable(&Role::Admin.template(), "root", 0).unwrap();
    let (proc, sys) = (m.proc.clone(), m.sys.clone());
    wr(&sys.join("class/dmi/id/sys_vendor"), "Apple Inc.\n");
    wr(&sys.join("class/dmi/id/product_name"), "MacBookPro14,1\n");
    wr(&sys.join("class/dmi/id/bios_version"), "MBP141.88Z\n");
    wr(&proc.join("modules"), "snd_hda_intel 1 0 - Live 0x0\nbrcmfmac 2 0 - Live 0x0\ni915 3 1 - Live 0x0\n");
    wr(&proc.join("sys/kernel/tainted"), "4097\n");
    wr(&proc.join("sys/kernel/osrelease"), "6.12.1-iyakki\n");
    wr(&proc.join("version"), "Linux version 6.12.1-iyakki (build@host) #1 SMP\n");
    wr(&proc.join("cmdline"), "quiet root=/dev/sda2 ro\n");
    wr(&proc.join("asound/cards"), " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xdf240000\n");
    wr(&proc.join("mounts"), "/dev/sda2 / ext4 rw 0 0\nproc /proc proc rw 0 0\n/dev/sda1 /boot vfat ro 0 0\n");
    wr(&sys.join("block/sda/size"), "125000000\n");
    wr(&sys.join("block/sda/device/model"), "USB SanDisk 3.2\n");
    wr(&sys.join("block/sda/removable"), "1\n");
    wr(&sys.join("block/loop0/size"), "8\n");
    wr(&sys.join("class/drm/card0/device/vendor"), "0x8086\n");
    wr(&sys.join("class/drm/card0/device/device"), "0x5916\n");
    wr(&sys.join("class/drm/card0-eDP-1/status"), "connected\n");
    wr(&sys.join("class/drm/card0-HDMI-A-1/status"), "disconnected\n");
    std::fs::create_dir_all(sys.join("firmware/efi")).unwrap();
    wr(&dir.join("kmsg"), "6,1,1000,-;Linux version 6.12.1-iyakki\n6,2,2000,-;[iyakki INFO ] shell started\n  SUBSYSTEM=x\n4,3,3000,-;brcmfmac 0000:03:00.0: Direct firmware load for brcm/brcmfmac43602-pcie.bin failed with error -2\n6,4,4000,-;[iyakki WARN ] token=ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD leaked\n6,5,5000,-;usb 1-1: new high-speed USB device\n");
    wr(&dir.join("boot.log"), "splash: fb0 1920x1200\nsplash: stopped\n");
    wr(&dir.join("release"), "VERSION=0.1.0-alpha.1\nVARIANT=macweb\nBUILD_DATE=2026-10-21\nGIT_DESCRIBE=v0.1.0-alpha.1-3-gabc\n");
    let paths = Paths { sys: crate::sysinfo::SysRoots { proc, sys, passwd: m.passwd.clone() }, kmsg: dir.join("kmsg"), boot_log: dir.join("boot.log"), release: dir.join("release"), touch_file: dir.join("touch-devices.json"), phone_probe: Arc::new(|_, _| vec!["fake phone line".into()]), touch_probe: Arc::new(|secs| iyakki_core_local::touchdiag::Report { seconds: secs, verdict: "fake verdict".into(), lines: vec!["fake line".into()], ..Default::default() }), addrs: Arc::new(|| vec![("eth0".into(), "192.0.2.10".into())]) };
    Rig { dir, dm, paths, clock }
}

pub(super) fn key(name: &str, account: &str, scopes: &[Scope]) -> DevKey {
    DevKey { name: name.into(), key: format!("{:0>64}", name.len()), account: account.into(), added: NOW, added_by: "root".into(), last_used: 0, scopes: scopes.iter().map(|s| s.id().to_string()).collect() }
}

pub(super) fn call(r: &Rig, k: &DevKey, policy: &iyakki_sec::policy::Policy, method: &str, path: &str, q: &[(&str, &str)], body: &[u8]) -> Option<Out> {
    call_audited(r, k, policy, &|_: &str, _: &str| {}, method, path, q, body)
}

/// `call` with the system audit sink given (the plain `call` drops the lines).
#[allow(clippy::too_many_arguments)]
pub(super) fn call_audited(r: &Rig, k: &DevKey, policy: &iyakki_sec::policy::Policy, audit: &dyn Fn(&str, &str), method: &str, path: &str, q: &[(&str, &str)], body: &[u8]) -> Option<Out> {
    let tail = |n: usize| vec!["1 root login ok".to_string(); n.min(3)];
    let cx = Ctx { dm: &r.dm, key: k, policy, role: policy_role(policy), hostname: "iyakki-test", paths: &r.paths, audit_tail: &tail, audit, firewall_file: r.dir.join("firewall.json"), home: Some({ let h = r.dir.join("acct-home"); std::fs::create_dir_all(&h).unwrap(); h }), svc: None, ext: None, own_port: 7979, power: &|_| {}, boot: None, release: "", volatile: false, data_free: None, kube: None, kubew: None };
    let qs = |n: &str| q.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string()).unwrap_or_default();
    api::handle(&cx, method, path, &qs, body)
}

fn policy_role(p: &iyakki_sec::policy::Policy) -> &'static str {
    if p.manage_settings { "admin" } else { "user" }
}

fn jv(o: &Out) -> Value {
    serde_json::from_slice(&o.body).unwrap_or(Value::Null)
}

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

fn userp() -> iyakki_sec::policy::Policy {
    Role::User.template()
}

#[test]
fn scopes_are_granted_per_computer_by_an_administrator_with_their_dependencies_and_old_keys_hold_only_install() {
    let r = rig("scopes");
    let adm = admin();
    // a key file written before scopes existed
    wr(&r.dir.join("devmode/keys.json"), r#"[{"name":"old","key":"aa","account":"root","added":1,"added_by":"root"}]"#);
    assert_eq!(r.dm.keys()[0].scopes, vec!["install"], "an old key holds only the default scope");
    assert_eq!(r.dm.scopes_of("old").unwrap(), vec![Scope::Install]);
    assert!(r.dm.set_scope(&userp(), "bob", "old", Scope::Debug, true).is_err(), "only administrators grant");
    assert!(r.dm.set_scope(&adm, "root", "nobody", Scope::Debug, true).is_err());
    assert!(r.dm.set_scope(&adm, "root", "old", Scope::FilesSystem, true).unwrap_err().contains("files first"));
    r.dm.set_scope(&adm, "root", "old", Scope::Files, true).unwrap();
    r.dm.set_scope(&adm, "root", "old", Scope::FilesSystem, true).unwrap();
    let k = r.dm.set_scope(&adm, "root", "old", Scope::Debug, true).unwrap();
    assert_eq!(k.scope_text(), "install, debug, files, files:system");
    // taking files away takes what depends on it away too
    let k = r.dm.set_scope(&adm, "root", "old", Scope::Files, false).unwrap();
    assert_eq!(k.scope_text(), "install, debug");
    assert!(r.dm.activity(20).iter().any(|a| a.action == "devmode.scope.grant" && a.detail.contains("old files")));
    assert_eq!(Scope::parse("Files:System"), Some(Scope::FilesSystem));
    assert_eq!(Scope::parse("root"), None);
    // shell includes power
    assert!(key("x", "root", &[Scope::Shell]).has(Scope::Power) && !key("x", "root", &[Scope::Power]).has(Scope::Shell));
    // the pairing card: scopes chosen while the code is open end up on the new key
    let p = r.dm.start_pairing(&adm, "root").unwrap();
    assert_eq!(p.scopes, vec!["install"]);
    assert!(r.dm.set_pairing_scope(&userp(), "bob", Scope::Debug, true).is_err());
    assert_eq!(r.dm.set_pairing_scope(&adm, "root", Scope::Debug, true).unwrap(), vec!["install", "debug"]);
    let fp = "AB:CD";
    let sk = crate::pkg::new_signing_key().unwrap();
    let pubhex = crate::pkg::public_key_hex(&sk);
    let proof = auth::pair_proof(&auth::pair_key(&p.code, fp).unwrap(), fp, &pubhex, "laptop");
    let (nk, _) = r.dm.complete_pairing(fp, "laptop", &pubhex, &proof).unwrap();
    assert_eq!(nk.scopes, vec!["install", "debug"]);
    assert!(r.dm.activity(5).iter().any(|a| a.action == "devmode.pair" && a.detail.contains("scopes: install, debug")), "the pairing line says what was granted");
}

/// Every route x every scope: refused (403, naming the scope) without it, not refused with it.
#[test]
fn the_scope_matrix_every_route_is_refused_without_its_scope_and_allowed_with_it() {
    let r = rig("matrix");
    let a = admin();
    let mut checked = 0;
    for (m, p, need) in ROUTES {
        let Some(need) = need else { continue };
        for s in Scope::ALL {
            // the other scopes alone (and every scope but this route's own): denied
            let mut held: Vec<Scope> = vec![s];
            if s == Scope::FilesSystem {
                held.push(Scope::Files);
            }
            if s == Scope::InputPassword {
                held.push(Scope::Input);
            }
            let k = key("laptop", "root", &held);
            let o = call(&r, &k, &a, m, p, &[], b"{}");
            let allowed = held.iter().any(|h| h == need || (*need == Scope::Power && *h == Scope::Shell));
            match (&o, allowed) {
                (Some(o), false) => {
                    assert_eq!(o.status, 403, "{m} {p} with only {}: {}", s.id(), String::from_utf8_lossy(&o.body));
                    assert!(String::from_utf8_lossy(&o.body).contains(need.id()), "{m} {p}: the refusal names the scope: {}", String::from_utf8_lossy(&o.body));
                }
                (None, false) => panic!("{m} {p} must refuse a computer without {}", need.id()),
                (Some(o), true) => assert!(!(o.status == 403 && String::from_utf8_lossy(&o.body).contains("scope")), "{m} {p} with {}: {}", s.id(), String::from_utf8_lossy(&o.body)),
                (None, true) => {} // a route served by the listener itself (install, uninstall...)
            }
            checked += 1;
        }
        // no scope at all
        let none = key("laptop", "root", &[]);
        match call(&r, &none, &a, m, p, &[], b"{}") {
            Some(o) => assert_eq!(o.status, 403, "{m} {p} with no scope"),
            None => panic!("{m} {p} must refuse a computer with no scope"),
        }
    }
    assert!(checked >= ROUTES.len() * 5);
    // routes that do not exist are not mine
    assert!(call(&r, &key("l", "root", &Scope::ALL), &a, "GET", "/v1/dev/nothing", &[], b"").is_none());
    assert!(api::scope_of("GET", "/v1/dev/whoami") == Some(None) && api::scope_of("DELETE", "/v1/dev/info").is_none());
    // every refusal was logged as refused
    let _ = call(&r, &key("laptop", "root", &[]), &a, "GET", "/v1/dev/info", &[], b"");
    assert!(r.dm.activity(5).iter().any(|x| !x.ok && x.action == "dev.info" && x.detail.contains("debug")));
}

#[test]
fn a_user_account_cannot_do_what_only_administrators_may_even_with_the_scope() {
    let r = rig("roles");
    let u = userp();
    let k = key("laptop", "bob", &Scope::ALL);
    for p in ["/v1/dev/dmesg", "/v1/dev/syslog"] {
        let o = call(&r, &k, &u, "GET", p, &[], b"").unwrap();
        assert_eq!(o.status, 403, "{p}");
    }
    // the processes are only its own
    let o = call(&r, &k, &u, "GET", "/v1/dev/ps", &[], b"").unwrap();
    assert_eq!(o.status, 200);
    assert_eq!(jv(&o)["all"], json!(false));
    assert!(jv(&o)["processes"].as_array().unwrap().is_empty(), "bob owns no process on the made-up machine");
    let o = call(&r, &key("laptop", "root", &Scope::ALL), &admin(), "GET", "/v1/dev/ps", &[], b"").unwrap();
    assert_eq!(jv(&o)["processes"].as_array().unwrap().len(), 2);
    // scopes that need an administrator account
    for s in [Scope::Shell, Scope::Update, Scope::Forward, Scope::Power, Scope::FilesSystem] {
        assert!(scopes::check(&key("l", "bob", &Scope::ALL), &u, s).unwrap_err().contains("administrator"), "{}", s.id());
        assert!(scopes::check(&key("l", "root", &Scope::ALL), &admin(), s).is_ok());
    }
    assert!(scopes::check(&key("l", "bob", &[Scope::Debug]), &u, Scope::Debug).is_ok());
    assert!(scopes::check(&key("l", "bob", &[Scope::Debug]), &u, Scope::Files).is_err());
}

#[test]
fn info_ps_dmesg_logs_and_status_read_the_made_up_machine_and_hide_credentials() {
    let r = rig("debug");
    let k = key("laptop", "root", &[Scope::Debug]);
    let a = admin();
    let v = jv(&call(&r, &k, &a, "GET", "/v1/dev/info", &[], b"").unwrap());
    assert_eq!(v["device"]["product"], "MacBookPro14,1");
    assert_eq!(v["device"]["vendor"], "Apple Inc.");
    assert_eq!(v["image"]["variant"], "macweb");
    assert_eq!(v["image"]["version"], "0.1.0-alpha.1");
    assert_eq!(v["kernel"]["release"], "6.12.1-iyakki");
    assert_eq!(v["kernel"]["modules"], 3);
    assert_eq!(v["kernel"]["tainted"], 4097);
    assert_eq!(v["kernel"]["taint"], json!(["proprietary module loaded", "out-of-tree module loaded"]));
    assert_eq!(v["uptime_secs"], 93784);
    assert_eq!(v["memory"]["total"], 8_000_000u64 * 1024);
    assert_eq!(v["firmware"]["uefi"], true);
    assert_eq!(v["firmware"]["missing_files"], json!(["brcm/brcmfmac43602-pcie.bin"]), "the missing WiFi firmware is named");
    assert_eq!(v["disks"].as_array().unwrap().len(), 1, "loop devices are not disks");
    assert_eq!(v["disks"][0]["bytes"], 125_000_000u64 * 512);
    assert_eq!(v["disks"][0]["removable"], true);
    assert_eq!(v["mounts"].as_array().unwrap().len(), 2, "only real file systems");
    assert_eq!(v["mounts"][1]["ro"], true);
    assert_eq!(v["network"][0]["address"], "192.0.2.10");
    assert_eq!(v["gpu"][0]["connected"], json!(["card0-eDP-1"]));
    assert!(v["sound"][0].as_str().unwrap().contains("HDA-Intel"));
    assert_eq!(v["hostname"], "iyakki-test");
    // KI-4045: the touch devices the shell found; no report file yet says so plainly
    assert_eq!((v["touch"]["reported"].as_bool(), v["touch"]["found"].as_bool()), (Some(false), Some(false)));
    assert!(v["touch"]["lines"][0].as_str().unwrap().starts_with("no report from the shell"), "{}", v["touch"]);
    let now = iyakki_core_local::touchfacts::unix_now();
    iyakki_core_local::touchfacts::write(&r.paths.touch_file, &iyakki_core_local::touchfacts::TouchReport { written_unix: now, devices: vec![], ..Default::default() }).unwrap();
    let v2 = jv(&call(&r, &k, &a, "GET", "/v1/dev/info", &[], b"").unwrap());
    assert_eq!((v2["touch"]["reported"].as_bool(), v2["touch"]["found"].as_bool()), (Some(true), Some(false)));
    assert!(v2["touch"]["lines"][0].as_str().unwrap().starts_with("no touch device found by the shell"), "{}", v2["touch"]);
    let fact = iyakki_core_local::touchfacts::TouchFact { name: "ELAN2513:00 04F3:42B4".into(), id: "04f3:42b4".into(), bus: "I2C".into(), display: Some("eDP-1".into()), how: "auto: built-in panel".into(), events: 7, opened_unix: now.saturating_sub(100), last_event_unix: Some(now.saturating_sub(3)) };
    iyakki_core_local::touchfacts::write(&r.paths.touch_file, &iyakki_core_local::touchfacts::TouchReport { written_unix: now, devices: vec![fact], ..Default::default() }).unwrap();
    let v3 = jv(&call(&r, &k, &a, "GET", "/v1/dev/info", &[], b"").unwrap());
    assert_eq!(v3["touch"]["found"], true);
    assert_eq!((v3["touch"]["devices"][0]["bus"].as_str(), v3["touch"]["devices"][0]["display"].as_str(), v3["touch"]["devices"][0]["events"].as_u64()), (Some("I2C"), Some("eDP-1"), Some(7)));
    assert!(v3["touch"]["lines"][0].as_str().unwrap().contains("ELAN2513:00 04F3:42B4 (I2C) -> eDP-1"), "{}", v3["touch"]);
    // the compat report (F-CORE-19): the versions that meet here, in lines and as data
    let lines: Vec<&str> = v["compat"]["lines"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect();
    assert!(lines[0].starts_with("core ") && lines[0].contains("contract 0.3") && lines[0].contains("client protocol"), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("deprecated other stream.chunk.data_as_numbers since 0.1.0-alpha.3")), "the table row shows: {lines:?}");
    assert_eq!(v["compat"]["report"]["contract"].as_str().map(|c| c.starts_with("0.3")), Some(true));
    // kernel log: all, since, grep, newest kept, no continuation lines
    let d = jv(&call(&r, &k, &a, "GET", "/v1/dev/dmesg", &[], b"").unwrap());
    assert_eq!(d["records"].as_array().unwrap().len(), 5);
    assert_eq!(d["next"], 5);
    let d = jv(&call(&r, &k, &a, "GET", "/v1/dev/dmesg", &[("since", "3")], b"").unwrap());
    assert_eq!(d["records"].as_array().unwrap().len(), 2);
    let d = jv(&call(&r, &k, &a, "GET", "/v1/dev/dmesg", &[("grep", "USB")], b"").unwrap());
    assert_eq!(d["records"].as_array().unwrap().len(), 1);
    let d = jv(&call(&r, &k, &a, "GET", "/v1/dev/dmesg", &[("max", "2")], b"").unwrap());
    assert_eq!(d["records"][0]["seq"], 4, "the newest records are kept");
    let all = String::from_utf8_lossy(&call(&r, &k, &a, "GET", "/v1/dev/dmesg", &[], b"").unwrap().body).to_string();
    assert!(!all.contains("ghp_"), "a credential in the log is hidden: {all}");
    assert!(all.contains("hidden"));
    // system logs
    let s = jv(&call(&r, &k, &a, "GET", "/v1/dev/syslog", &[("src", "shell")], b"").unwrap());
    assert!(s["text"].as_str().unwrap().contains("shell started") && !s["text"].as_str().unwrap().contains("ghp_") && !s["text"].as_str().unwrap().contains("Linux version"));
    let b = jv(&call(&r, &k, &a, "GET", "/v1/dev/syslog", &[("src", "boot")], b"").unwrap());
    assert!(b["text"].as_str().unwrap().contains("splash: stopped"));
    let au = jv(&call(&r, &k, &a, "GET", "/v1/dev/syslog", &[("src", "audit")], b"").unwrap());
    assert!(au["text"].as_str().unwrap().contains("login ok"));
    assert_eq!(call(&r, &k, &a, "GET", "/v1/dev/syslog", &[("src", "../../etc/shadow")], b"").unwrap().status, 422);
    // services table
    let st = jv(&call(&r, &k, &a, "GET", "/v1/dev/status", &[], b"").unwrap());
    let names: Vec<&str> = st["services"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    for n in ["k3s (dev cluster)", "Lemonade (local models)", "Firewall", "Shared folders", "Sound", "Graphics"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    assert_eq!(st["services"].as_array().unwrap().iter().find(|x| x["name"] == "Sound").unwrap()["state"], "ready");
    // nothing here wrote anything but the activity log
    assert!(r.dm.activity(20).iter().any(|x| x.action == "dev.info" && x.ok));
    // a missing machine does not crash anything
    let mut empty = r.paths.clone();
    empty.sys.proc = r.dir.join("nope");
    empty.kmsg = r.dir.join("nokmsg");
    let _ = super::debug::info(&empty, "x");
    assert!(super::debug::kmsg(&empty, 0, "", 10).is_empty());
}

fn sb(r: &Rig) -> (files::Sandbox, PathBuf, PathBuf) {
    let home = std::fs::canonicalize(&r.dir).unwrap().join("h/home");
    let work = std::fs::canonicalize(&r.dir).unwrap().join("h/ws");
    let sys = std::fs::canonicalize(&r.dir).unwrap().join("h/etc");
    let data = std::fs::canonicalize(&r.dir).unwrap().join("h/data");
    for d in [&home, &work, &sys, &data, &data.join("vault"), &data.join("devmode")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(sys.join("hostname"), "iyakki\n").unwrap();
    std::fs::write(sys.join("shadow"), "root:$6$hash::\n").unwrap();
    std::fs::write(sys.join("ssh_host_ed25519_key"), "PRIVATE").unwrap();
    std::fs::write(data.join("vault/system.afv"), "secret").unwrap();
    std::fs::write(data.join("devmode/keys.json"), "[]").unwrap();
    std::fs::write(data.join("settings.json"), "{}").unwrap();
    (files::Sandbox::with_roots(&home, &[home.clone(), work.clone()], &[sys.clone(), data.clone()], &[data.join("vault"), data.join("devmode")]), home, sys)
}

fn push(sb: &files::Sandbox, path: &str, data: &[u8], force: bool) -> Result<Value, (u16, Value)> {
    files::put(sb, path, 0, data.len() as u64, &auth::sha256_hex(data), force, None, data)
}

#[test]
fn files_stay_inside_the_sandbox_links_and_dot_dot_do_not_escape_and_secrets_are_never_readable() {
    let r = rig("files");
    let (s, home, sys) = sb(&r);
    // inside: push, list, stat, pull, remove
    assert!(push(&s, "notes/a.txt", b"hello", false).unwrap()["done"].as_bool().unwrap());
    {
        // KI-095: the home folder is 0700 and the granted `files` scope (served by the agent as the owner) still works through it
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(crate::scope::tighten_home(&home).unwrap());
        assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(files::get(&s, "~/notes/a.txt", 0, 100).unwrap(), b"hello");
        assert!(push(&s, "notes/b.txt", b"ok", false).unwrap()["done"].as_bool().unwrap());
        assert_eq!(std::fs::metadata(home.join("notes/b.txt")).unwrap().permissions().mode() & 0o777, 0o600, "a pushed file is 0600");
        assert!(files::ls(&s, "notes").is_ok());
    }
    assert_eq!(std::fs::read(home.join("notes/a.txt")).unwrap(), b"hello");
    assert_eq!(files::get(&s, "~/notes/a.txt", 0, 100).unwrap(), b"hello");
    assert_eq!(files::get(&s, "notes/a.txt", 2, 100).unwrap(), b"llo", "a chunk from an offset");
    let l = files::ls(&s, "notes").unwrap();
    assert_eq!(l["entries"][0]["name"], "a.txt");
    assert_eq!(files::stat(&s, "notes/a.txt", true).unwrap()["sha256"], auth::sha256_hex(b"hello"));
    // an existing file needs force
    assert_eq!(push(&s, "notes/a.txt", b"two", false).unwrap_err().0, 409);
    assert!(push(&s, "notes/a.txt", b"two", true).is_ok());
    assert_eq!(std::fs::read(home.join("notes/a.txt")).unwrap(), b"two");
    // escapes
    for bad in ["../../etc/passwd", "/etc/passwd", "notes/../../../x", "/", "~/../ws2/x"] {
        assert!(files::get(&s, bad, 0, 10).is_err(), "{bad}");
        assert!(push(&s, bad, b"x", true).is_err(), "{bad}");
        assert!(files::rm(&s, bad, true).is_err(), "{bad}");
        assert!(files::mkdir(&s, bad).is_err(), "{bad}");
    }
    assert!(!home.parent().unwrap().join("x").exists());
    // a link to the outside is followed before the check, so reading and writing through it is refused
    let outside = r.dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("f"), "outside").unwrap();
    std::os::unix::fs::symlink(&outside, home.join("link")).unwrap();
    assert!(files::get(&s, "link/f", 0, 10).is_err());
    assert!(files::ls(&s, "link").is_err());
    assert!(push(&s, "link/new", b"x", true).is_err());
    assert!(!outside.join("new").exists());
    // a dangling link must not let a write create its target
    std::os::unix::fs::symlink(outside.join("created"), home.join("dangling")).unwrap();
    assert!(push(&s, "dangling", b"x", true).is_err());
    assert!(!outside.join("created").exists(), "nothing was created through the link");
    // a link to a file inside is fine to read, never written through
    std::os::unix::fs::symlink(home.join("notes/a.txt"), home.join("inside")).unwrap();
    assert_eq!(files::get(&s, "inside", 0, 10).unwrap(), b"two");
    // the sandbox roots themselves are not removed; a folder needs -r
    assert!(files::rm(&s, "~", true).is_err());
    assert!(files::rm(&s, "notes", false).is_err());
    assert!(files::rm(&s, "notes", true).is_ok() && !home.join("notes").exists());
    assert!(std::fs::symlink_metadata(home.join("link")).is_ok(), "removing a folder removes links as links");
    files::rm(&s, "link", false).unwrap();
    assert!(outside.join("f").exists(), "the target of a link survives its removal");
    // system places: readable, never writable, secrets hidden
    assert_eq!(files::get(&s, &format!("{}/hostname", sys.display()), 0, 100).unwrap(), b"iyakki\n");
    assert!(push(&s, &format!("{}/hostname", sys.display()), b"x", true).unwrap_err().1["error"].as_str().unwrap().contains("read-only"));
    assert!(files::rm(&s, &format!("{}/hostname", sys.display()), false).is_err());
    for secret in ["shadow", "ssh_host_ed25519_key"] {
        let e = files::get(&s, &format!("{}/{secret}", sys.display()), 0, 100).unwrap_err();
        assert!(e.contains("secrets"), "{secret}: {e}");
    }
    let listing = files::ls(&s, &sys.display().to_string()).unwrap().to_string();
    assert!(listing.contains("hostname") && !listing.contains("shadow") && !listing.contains("ssh_host"), "{listing}");
    let data = sys.parent().unwrap().join("data");
    assert!(files::get(&s, &format!("{}/settings.json", data.display()), 0, 10).is_ok());
    for secret in ["vault/system.afv", "devmode/keys.json"] {
        assert!(files::get(&s, &format!("{}/{secret}", data.display()), 0, 10).unwrap_err().contains("secrets"), "{secret}");
    }
    // a secret by name inside the home is hidden too
    std::fs::write(home.join("id_ed25519"), "k").unwrap();
    assert!(files::get(&s, "id_ed25519", 0, 10).is_err());
    assert!(!files::ls(&s, "~").unwrap().to_string().contains("id_ed25519"));
    // without the system scope the sandbox has no read-only places at all
    let plain = files::Sandbox::with_roots(&home, &[home.clone()], &[], &[]);
    assert!(files::get(&plain, &format!("{}/hostname", sys.display()), 0, 10).is_err());
}

#[test]
fn transfers_are_chunked_checked_resumable_and_bounded() {
    let r = rig("chunks");
    let (s, home, _) = sb(&r);
    let data: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let sha = auth::sha256_hex(&data);
    let put = |off: u64, chunk: &[u8], sha: &str| files::put(&s, "big.bin", off, data.len() as u64, sha, false, Some(0o640), chunk);
    // first chunk
    assert_eq!(put(0, &data[..40_000], &sha).unwrap()["have"], 40_000);
    assert!(!home.join("big.bin").exists(), "nothing appears under the real name before the end");
    assert_eq!(files::stat(&s, "big.bin", false).unwrap()["part_size"], 40_000, "the device says how much it kept: that is the resume point");
    // wrong offsets are refused and say where to continue
    let (code, v) = put(10_000, &data[10_000..20_000], &sha).unwrap_err();
    assert_eq!((code, v["have"].clone()), (409, json!(40_000)));
    // resume
    assert_eq!(put(40_000, &data[40_000..90_000], &sha).unwrap()["have"], 90_000);
    let done = put(90_000, &data[90_000..], &sha).unwrap();
    assert_eq!(done["done"], true);
    assert_eq!(std::fs::read(home.join("big.bin")).unwrap(), data);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(home.join("big.bin")).unwrap().permissions().mode() & 0o777, 0o640);
    assert!(!home.join("big.bin.iyakki-part").exists());
    // a wrong checksum drops the partial file and leaves an existing file alone
    std::fs::write(home.join("keep.bin"), "old").unwrap();
    let (code, v) = files::put(&s, "keep.bin", 0, 3, &auth::sha256_hex(b"zzz"), true, None, b"new").unwrap_err();
    assert_eq!(code, 422);
    assert!(v["error"].as_str().unwrap().contains("checksum"));
    assert_eq!(std::fs::read(home.join("keep.bin")).unwrap(), b"old");
    assert!(!home.join("keep.bin.iyakki-part").exists());
    // limits
    assert!(files::put(&s, "x", 0, files::MAX_FILE + 1, &sha, false, None, b"").unwrap_err().1["error"].as_str().unwrap().contains("more than"));
    assert!(files::put(&s, "x", 0, 10, &sha, false, None, &vec![0u8; 11]).is_err(), "more than announced");
    assert!(files::put(&s, "x", 0, (files::MAX_CHUNK + 1) as u64, &sha, false, None, &vec![0u8; files::MAX_CHUNK + 1]).is_err(), "chunk too big");
    assert!(files::put(&s, "x", 0, 1, "nothex", false, None, b"a").is_err());
    assert!(files::put(&s, "x", 0, 1, &"g".repeat(64), false, None, b"a").is_err());
    assert_eq!(files::get(&s, "big.bin", 0, usize::MAX).unwrap().len(), 100_000, "a pull returns at most a chunk and here the whole file");
    let huge = vec![7u8; files::MAX_CHUNK + 1000];
    std::fs::write(home.join("huge.bin"), &huge).unwrap();
    assert_eq!(files::get(&s, "huge.bin", 0, usize::MAX).unwrap().len(), files::MAX_CHUNK);
    // a folder is not a file; a leftover partial file is never listed
    std::fs::create_dir_all(home.join("d")).unwrap();
    assert_eq!(push(&s, "d", b"x", true).unwrap_err().0, 409);
    assert!(files::get(&s, "d", 0, 10).is_err());
    files::put(&s, "half.bin", 0, 10, &sha, false, None, b"12345").unwrap();
    assert!(!files::ls(&s, "~").unwrap().to_string().contains("iyakki-part"));
}

#[test]
fn files_over_the_api_need_the_scope_log_what_they_did_and_never_put_contents_in_the_log() {
    let r = rig("filesapi");
    let a = admin();
    let k = key("laptop", "fileacct", &[Scope::Files]);
    let body = b"top secret payload";
    let sha = auth::sha256_hex(body);
    let o = call(&r, &k, &a, "POST", "/v1/dev/files/put", &[("path", "~/dev-test/a.txt"), ("offset", "0"), ("total", &body.len().to_string()), ("sha256", &sha)], body).unwrap();
    assert_eq!(o.status, 200, "{}", String::from_utf8_lossy(&o.body));
    let path = jv(&o)["path"].as_str().unwrap().to_string();
    let got = call(&r, &k, &a, "GET", "/v1/dev/files/get", &[("path", &path)], b"").unwrap();
    assert_eq!(got.body, body);
    assert_eq!(call(&r, &k, &a, "GET", "/v1/dev/files/get", &[("path", "/etc/hostname")], b"").unwrap().status, 403, "system files need files:system");
    assert_eq!(call(&r, &k, &a, "POST", "/v1/dev/files/rm", &[("path", "~/dev-test"), ("recursive", "1")], b"").unwrap().status, 200);
    let log: String = r.dm.activity(50).iter().map(|x| x.line()).collect::<Vec<_>>().join("\n");
    assert!(log.contains("dev.files.put") && log.contains("push ") && log.contains("remove ") && log.contains("pull "), "{log}");
    assert!(!log.contains("top secret"), "contents are never logged");
    assert!(log.contains("NO ") && log.contains("refused"), "the refusal is logged: {log}");
    // files:system adds read-only access to /etc for an administrator account
    let k2 = key("laptop2", "fileacct", &[Scope::Files, Scope::FilesSystem]);
    assert_eq!(call(&r, &k2, &a, "GET", "/v1/dev/files/get", &[("path", "/etc/hostname")], b"").unwrap().status, if Path::new("/etc/hostname").exists() { 200 } else { 403 });
    assert_eq!(call(&r, &k2, &a, "GET", "/v1/dev/files/get", &[("path", "/etc/shadow")], b"").unwrap().status, 403, "never the shadow file");
    assert_eq!(call(&r, &k2, &a, "POST", "/v1/dev/files/mkdir", &[("path", "/etc/iyakki-dev-test")], b"").unwrap().status, 403, "system places are read-only");
    // a user account with files:system gets nothing extra
    let k3 = key("laptop3", "fileacct", &[Scope::Files, Scope::FilesSystem]);
    assert_eq!(call(&r, &k3, &userp(), "GET", "/v1/dev/files/get", &[("path", "/etc/hostname")], b"").unwrap().status, 403);
}

#[test]
fn input_events_are_validated_queued_in_order_bounded_and_refused_on_a_password_field() {
    let r = rig("input");
    let a = admin();
    let k = key("laptop", "root", &[Scope::Input]);
    let send = |k: &DevKey, b: Value| call(&r, k, &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    assert_eq!(send(&k, json!({"kind":"tap","x":100,"y":200})).status, 200);
    assert_eq!(send(&k, json!({"kind":"key","name":"Enter"})).status, 200);
    assert_eq!(send(&k, json!({"kind":"text","text":"hunter2 and more"})).status, 200);
    assert_eq!(send(&k, json!({"kind":"swipe","x1":1,"y1":2,"x2":3,"y2":4,"ms":200})).status, 200);
    assert_eq!(input::take(&r.dir), vec![InputEv::Tap(100, 200), InputEv::Key("Enter".into()), InputEv::Text("hunter2 and more".into()), InputEv::Swipe(1, 2, 3, 4, 200)]);
    assert!(input::take(&r.dir).is_empty());
    for bad in [json!({"kind":"tap","x":-1,"y":2}), json!({"kind":"tap","x":99999,"y":2}), json!({"kind":"tap"}), json!({"kind":"key","name":"Ctrl+Alt+Del"}), json!({"kind":"key","name":""}), json!({"kind":"text","text":""}), json!({"kind":"text","text":"x".repeat(4097)}), json!({"kind":"mouse"}), json!({"kind":"swipe","x1":1,"y1":1,"x2":2,"y2":2,"ms":0})] {
        assert_eq!(send(&k, bad.clone()).status, 422, "{bad}");
    }
    assert_eq!(call(&r, &k, &a, "POST", "/v1/dev/input", &[], b"not json").unwrap().status, 400);
    assert!(input::take(&r.dir).is_empty(), "nothing invalid was queued");
    // the queue is bounded
    for _ in 0..input::MAX_QUEUE {
        assert_eq!(send(&k, json!({"kind":"key","name":"a"})).status, 200);
    }
    assert_eq!(send(&k, json!({"kind":"key","name":"a"})).status, 429);
    input::take(&r.dir);
    // a password field has focus: refused unless input:password
    input::set_secret_focus(&r.dir, true);
    let o = send(&k, json!({"kind":"text","text":"x"}));
    assert_eq!(o.status, 403);
    assert!(String::from_utf8_lossy(&o.body).contains("password"));
    assert!(input::take(&r.dir).is_empty());
    let kp = key("laptop", "root", &[Scope::Input, Scope::InputPassword]);
    assert_eq!(send(&kp, json!({"kind":"text","text":"x"})).status, 200);
    input::set_secret_focus(&r.dir, false);
    input::take(&r.dir);
    // an approval or power card is up: refused with the sentence, even with every scope (answer it on the device's own screen)
    input::set_approval_card(&r.dir, true);
    for body in [json!({"kind":"key","name":"a"}), json!({"kind":"text","text":"y"}), json!({"kind":"tap","x":5,"y":5})] {
        let o = send(&kp, body);
        assert_eq!(o.status, 403);
        assert!(String::from_utf8_lossy(&o.body).contains("device's own screen"), "{}", String::from_utf8_lossy(&o.body));
    }
    assert!(input::take(&r.dir).is_empty());
    input::set_approval_card(&r.dir, false);
    assert_eq!(send(&kp, json!({"kind":"key","name":"a"})).status, 200);
    input::take(&r.dir);
    assert_eq!(send(&k, json!({"kind":"key","name":"Ctrl+c"})).status, 200);
    // typed text is logged by length only
    let log: String = r.dm.activity(600).iter().map(|x| x.line()).collect::<Vec<_>>().join("\n");
    assert!(!log.contains("hunter2") && log.contains("text of 16 characters") && log.contains("tap 100 200"), "{log}");
}

#[test]
fn sessions_end_when_a_computer_is_revoked_a_scope_is_taken_away_or_developer_mode_goes_off() {
    let r = rig("sessions");
    let adm = admin();
    wr(&r.dir.join("devmode/keys.json"), &serde_json::to_string(&vec![key("laptop", "root", &[Scope::Install, Scope::Forward, Scope::Shell]), key("mac", "root", &[Scope::Install, Scope::Forward])]).unwrap());
    let now = r.dm.now();
    let a = sessions::open(&r.dir, "laptop", "root", Scope::Forward, "forward 6443", now).unwrap();
    let b = sessions::open(&r.dir, "laptop", "root", Scope::Shell, "shell", now).unwrap();
    let c = sessions::open(&r.dir, "mac", "root", Scope::Forward, "forward 13305", now).unwrap();
    assert_eq!(sessions::list(&r.dir).len(), 3);
    assert!(!a.ended() && !b.ended() && !c.ended());
    // taking the forward scope away ends that computer's forwards only
    r.dm.set_scope(&adm, "root", "laptop", Scope::Forward, false).unwrap();
    assert!(a.ended() && !b.ended() && !c.ended());
    // revoking ends everything of the computer at once
    r.dm.revoke(&adm, "root", "laptop").unwrap();
    assert!(b.ended() && !c.ended());
    // an administrator disconnects one session from the list
    let id = sessions::list(&r.dir).iter().find(|s| s.computer == "mac").unwrap().id;
    assert!(sessions::end(&r.dir, id) && c.ended() && !sessions::end(&r.dir, 999_999));
    drop((a, b, c));
    assert!(sessions::list(&r.dir).is_empty(), "closed sessions leave the list");
    // switching developer mode off ends them all
    let d = sessions::open(&r.dir, "mac", "root", Scope::Forward, "forward 1", now).unwrap();
    r.dm.disable(&adm, "root").unwrap();
    assert!(d.ended());
    drop(d);
    // bounded per computer
    r.dm.enable(&adm, "root", 0).unwrap();
    let held: Vec<_> = (0..sessions::MAX_PER_COMPUTER).map(|i| sessions::open(&r.dir, "mac", "root", Scope::Forward, &format!("f{i}"), now).unwrap()).collect();
    assert!(sessions::open(&r.dir, "mac", "root", Scope::Forward, "one too many", now).is_err());
    drop(held);
}

#[test]
fn automatic_approval_is_chosen_by_an_administrator_for_hours_and_never_covers_root_power_or_a_revoked_computer() {
    let r = rig("autoshell");
    let adm = admin();
    wr(&r.dir.join("devmode/keys.json"), &serde_json::to_string(&vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Power]), key("mac", "bob", &[Scope::Install, Scope::Shell]), key("plain", "root", &[Scope::Install])]).unwrap());
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    let mac = r.dm.keys().into_iter().find(|k| k.name == "mac").unwrap();
    // off by default: a request waits for the person at the screen
    assert_eq!(r.dm.shell_request(&mac, false, 5, "").unwrap(), ShellStatus::Pending);
    // only an administrator switches it on, and only for a computer that holds the shell scope
    assert!(r.dm.shell_auto_on(&userp(), "bob", "mac", 4).is_err());
    assert!(r.dm.shell_auto_on(&adm, "root", "plain", 4).is_err());
    assert!(r.dm.shell_auto_on(&adm, "root", "nobody", 4).is_err());
    let a = r.dm.shell_auto_on(&adm, "root", "mac", 100_000).unwrap();
    assert_eq!(a.until - r.dm.now(), grants::AUTO_MAX_HOURS as i64 * 3600, "capped");
    // the next request is granted at once, as a plain shell, for the minutes asked
    match r.dm.shell_request(&mac, false, 7, "").unwrap() {
        ShellStatus::Granted(g) => assert_eq!((g.as_root, g.once, g.expires - r.dm.now(), g.by.as_str()), (false, false, 420, "automatic approval")),
        s => panic!("expected a grant, got {s:?}"),
    }
    assert!(r.dm.shell_pending().is_empty(), "no card is left waiting");
    // root is always asked, whoever the account is; the other computers are unaffected
    r.dm.shell_auto_on(&adm, "root", "laptop", 4).unwrap();
    r.dm.shell_end(&adm, "root", "laptop").unwrap();
    match r.dm.shell_request(&laptop, true, 5, "").unwrap() {
        ShellStatus::Pending => {}
        s => panic!("a root request must wait for approval, got {s:?}"),
    }
    assert!(r.dm.shell_pending()[0].as_root);
    // power is never covered
    r.dm.shell_end(&adm, "root", "laptop").unwrap();
    assert_eq!(r.dm.grant_request(&laptop, "power", false, 5, "").unwrap(), ShellStatus::Pending);
    // it ends by itself
    r.clock.store(NOW + 4 * 3600 + 1, Ordering::SeqCst);
    assert!(!r.dm.shell_auto_active("laptop") && r.dm.shell_auto_list().iter().any(|x| x.computer == "mac"));
    r.clock.store(NOW + grants::AUTO_MAX_HOURS as i64 * 3600, Ordering::SeqCst);
    assert!(r.dm.shell_auto_list().is_empty());
    // the administrator switches it off, a revoke forgets it, and developer mode off stops it
    r.clock.store(NOW, Ordering::SeqCst);
    r.dm.shell_auto_on(&adm, "root", "mac", 4).unwrap();
    r.dm.shell_auto_off(&adm, "root", "mac").unwrap();
    assert!(!r.dm.shell_auto_active("mac"));
    r.dm.shell_auto_on(&adm, "root", "mac", 4).unwrap();
    r.dm.revoke(&adm, "root", "mac").unwrap();
    assert!(!r.dm.shell_auto_list().iter().any(|x| x.computer == "mac"), "a revoked computer is forgotten");
    r.dm.shell_auto_on(&adm, "root", "laptop", 4).unwrap();
    r.dm.disable(&adm, "root").unwrap();
    assert!(!r.dm.shell_auto_active("laptop"), "developer mode off: asked again");
}

/// A patch of a system path (`/usr/bin/iyakki`) needs the patch card AND a shell grant at the same time. Found 2026-11-07 on the Mac
/// mini: approving the patch card replaced the computer's shell grant, so such a patch could never be applied. One grant per computer
/// and kind now; a grant of one kind never stands in for another.
#[test]
fn a_patch_approval_keeps_the_shell_grant_and_one_kind_never_stands_in_for_another() {
    let r = rig("grant-kinds");
    let adm = admin();
    wr(&r.dir.join("devmode/keys.json"), &serde_json::to_string(&vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update])]).unwrap());
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    // the shell grant first
    assert_eq!(r.dm.grant_request(&laptop, "shell", false, 10, "patch touch-mouse-mode").unwrap(), ShellStatus::Pending);
    r.dm.shell_approve(&adm, "root", "laptop", 10).unwrap();
    assert!(r.dm.shell_grant_kind("laptop", "shell").is_some());
    // a shell grant is not a patch approval: the patch request is a new, pending one
    assert_eq!(r.dm.grant_request(&laptop, "patch", false, 10, "patch touch-mouse-mode").unwrap(), ShellStatus::Pending);
    assert!(matches!(r.dm.shell_status_kind("laptop", "patch"), ShellStatus::Pending));
    assert!(r.dm.shell_grant_kind("laptop", "patch").is_none());
    // approving the patch card keeps the shell grant: both are in force
    let g = r.dm.shell_approve(&adm, "root", "laptop", 10).unwrap();
    assert_eq!(g.kind, "patch");
    assert!(r.dm.shell_grant_kind("laptop", "shell").is_some(), "the shell grant survives the patch approval");
    assert!(r.dm.shell_grant_kind("laptop", "patch").is_some());
    assert_eq!(r.dm.shell_grants().len(), 2);
    // a repeat of either request reports the grant it already has, not the other one
    assert!(matches!(r.dm.grant_request(&laptop, "shell", false, 10, "").unwrap(), ShellStatus::Granted(g) if g.kind == "shell"));
    assert!(matches!(r.dm.grant_request(&laptop, "patch", false, 10, "").unwrap(), ShellStatus::Granted(g) if g.kind == "patch"));
    // forgetting the computer drops every kind
    r.dm.shell_forget("laptop");
    assert!(r.dm.shell_grants().is_empty(), "forgetting drops every kind");
}

#[test]
fn the_shell_grant_is_asked_for_approved_for_minutes_or_one_session_denied_expired_and_shown_in_the_bar() {
    let r = rig("grant");
    let adm = admin();
    wr(&r.dir.join("devmode/keys.json"), &serde_json::to_string(&vec![key("laptop", "root", &[Scope::Install, Scope::Shell]), key("mac", "bob", &[Scope::Install, Scope::Shell]), key("plain", "root", &[Scope::Install])]).unwrap());
    let laptop = r.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    assert_eq!(r.dm.shell_status("laptop"), ShellStatus::None);
    assert!(r.dm.shell_banner().is_none());
    // a request is pending; nobody can run anything yet
    assert_eq!(r.dm.shell_request(&laptop, true, 30, "debug the audio\nchain").unwrap(), ShellStatus::Pending);
    assert_eq!(r.dm.shell_status("laptop"), ShellStatus::Pending);
    assert_eq!(r.dm.shell_pending()[0].why, "debug the audio chain");
    assert_eq!(r.dm.shell_banner().as_deref(), Some("SHELL REQUEST from laptop"));
    assert!(r.dm.shell_grant("laptop").is_none());
    // only an administrator approves; a computer without the scope cannot be approved
    assert!(r.dm.shell_approve(&userp(), "bob", "laptop", 10).is_err());
    assert!(r.dm.shell_approve(&adm, "root", "nobody", 10).is_err());
    let g = r.dm.shell_approve(&adm, "root", "laptop", 10).unwrap();
    assert_eq!((g.as_root, g.once, g.expires), (true, false, NOW + 600), "asked as root by the root account: the grant says so");
    assert_eq!(r.dm.shell_banner().as_deref(), Some("SHELL ACCESS by laptop"));
    assert!(r.dm.shell_pending().is_empty());
    // it expires
    r.clock.store(NOW + 599, Ordering::SeqCst);
    assert!(r.dm.shell_grant("laptop").is_some());
    r.clock.store(NOW + 600, Ordering::SeqCst);
    assert!(r.dm.shell_grant("laptop").is_none() && r.dm.shell_banner().is_none(), "expired: no grant, no banner");
    // as root is only for the root account, whatever is asked
    let mac = r.dm.keys().into_iter().find(|k| k.name == "mac").unwrap();
    r.dm.shell_request(&mac, true, 5, "").unwrap();
    assert!(!r.dm.shell_pending()[0].as_root, "a non-root account never gets root");
    // deny
    r.dm.shell_deny(&adm, "root", "mac").unwrap();
    assert_eq!(r.dm.shell_status("mac"), ShellStatus::Denied);
    assert!(r.dm.shell_approve(&adm, "root", "mac", 5).is_err(), "a denied request is gone");
    // a request that nobody answers times out
    r.dm.shell_request(&mac, false, 5, "").unwrap();
    r.clock.fetch_add(grants::REQUEST_SECS, Ordering::SeqCst);
    assert_eq!(r.dm.shell_status("mac"), ShellStatus::None);
    assert!(r.dm.shell_approve(&adm, "root", "mac", 5).unwrap_err().contains("no request waiting"));
    // one session: lasts until its session closes
    r.dm.shell_request(&mac, false, 5, "").unwrap();
    let g = r.dm.shell_approve(&adm, "root", "mac", 0).unwrap();
    assert!(g.once);
    r.dm.shell_session_closed("mac");
    assert!(r.dm.shell_grant("mac").is_none(), "the grant ended with the session");
    // minutes are capped; ending early kills the sessions; revoke and switching off remove grants
    r.dm.shell_request(&laptop, false, 100_000, "").unwrap();
    assert_eq!(r.dm.shell_pending()[0].minutes, grants::MAX_MINUTES);
    let g = r.dm.shell_approve(&adm, "root", "laptop", 100_000).unwrap();
    assert_eq!(g.expires - r.dm.now(), grants::MAX_MINUTES as i64 * 60);
    let sess = sessions::open(&r.dir, "laptop", "root", Scope::Shell, "shell", r.dm.now()).unwrap();
    r.dm.shell_end(&adm, "root", "laptop").unwrap();
    assert!(sess.ended() && r.dm.shell_grant("laptop").is_none());
    r.dm.shell_request(&laptop, false, 5, "").unwrap();
    r.dm.shell_approve(&adm, "root", "laptop", 5).unwrap();
    r.dm.revoke(&adm, "root", "laptop").unwrap();
    assert!(r.dm.shell_grant("laptop").is_none());
    r.dm.shell_request(&mac, false, 5, "").unwrap();
    r.dm.shell_approve(&adm, "root", "mac", 5).unwrap();
    r.dm.disable(&adm, "root").unwrap();
    assert!(r.dm.shell_grants().is_empty() && r.dm.shell_banner().is_none());
    let log: String = r.dm.activity(100).iter().map(|x| x.line()).collect::<Vec<_>>().join("\n");
    assert!(log.contains("dev.shell.request") && log.contains("devmode.shell.grant") && log.contains("devmode.shell.deny") && log.contains("devmode.shell.end"));
}

#[test]
fn commands_run_as_the_accounts_own_system_user_and_root_only_for_the_root_account_with_an_as_root_grant() {
    use super::shellexec::identity;
    let passwd = "root:x:0:0:root:/root:/bin/sh\nalice:x:1001:1001::/home/alice:/bin/sh\n# comment\nbob:x:1002:1002::/home/bob:/bin/sh\n";
    let tmp = Path::new("/tmp/h");
    // root, with the grant saying so
    let i = identity("root", true, passwd, 0, tmp).unwrap();
    assert!(i.root && i.uid.is_none());
    // root without it: refused; another account asking "as root" never gets it
    assert!(identity("root", false, passwd, 0, tmp).unwrap_err().contains("as root"));
    let i = identity("alice", true, passwd, 0, tmp).unwrap();
    assert!(!i.root && i.uid == Some(1001) && i.gid == Some(1001) && i.home == Path::new("/home/alice"), "{i:?}");
    // a process that is not root cannot change user: it stays itself
    assert_eq!(identity("alice", false, passwd, 1000, tmp).unwrap().uid, None);
    // an account with no system user gets the least-privileged one when the process is root, never root
    let i = identity("carol", true, passwd, 0, tmp).unwrap();
    assert!(!i.root && i.uid == Some(65534) && i.user == "nobody", "{i:?}");
    // a broken passwd line is not a user
    assert!(identity("alice", false, "alice:x:abc:1::/h:/bin/sh\n", 0, tmp).is_err());
}

#[test]
fn an_account_without_a_system_user_runs_as_the_owner_of_its_home_when_that_is_a_real_user_else_as_nobody_in_a_home_of_its_own() {
    use super::shellexec::{identity_with_owner, FALLBACK_HOME};
    let passwd = "root:x:0:0:root:/root:/bin/sh\n";
    let home = Path::new("/home/admin");
    // a root-owned home says nothing about a user: nobody, and a home of its own (never the root-owned one)
    for owner in [None, Some((0, 0))] {
        let i = identity_with_owner("admin", false, passwd, 0, home, owner).unwrap();
        assert!(!i.root && i.uid == Some(65534) && i.gid == Some(65534) && i.user == "nobody" && i.home == Path::new(FALLBACK_HOME), "{i:?}");
    }
    // a home owned by a real user: commands run as that user, in that home
    let i = identity_with_owner("admin", false, passwd, 0, home, Some((1000, 1000))).unwrap();
    assert!(i.uid == Some(1000) && i.gid == Some(1000) && i.user == "admin" && i.home == home && !i.root, "{i:?}");
    // a passwd entry beats the owner of the folder
    let i = identity_with_owner("admin", false, "admin:x:1234:1234::/home/admin:/bin/sh\n", 0, home, Some((1000, 1000))).unwrap();
    assert_eq!(i.uid, Some(1234));
    // a process that is not root runs everything as itself whatever the owner says
    assert_eq!(identity_with_owner("admin", false, passwd, 1000, home, Some((5, 5))).unwrap().uid, None);
}

#[test]
fn a_folder_is_entered_as_the_identity_not_as_this_process_and_a_home_nobody_cannot_enter_is_replaced_by_its_own() {
    use super::shellexec::{enterable_as, may_enter, start_dir, DirStat, Identity, FALLBACK_HOME};
    // the Lenovo case: /home is open, /home/admin is root:root 0700, the fallback home belongs to nobody
    let table: std::collections::HashMap<&str, DirStat> = [
        ("/", (0, 0, 0o755, true)),
        ("/home", (0, 0, 0o755, true)),
        ("/home/admin", (0, 0, 0o700, true)),
        ("/home/open", (0, 0, 0o755, true)),
        ("/home/mine", (1000, 1000, 0o750, true)),
        ("/home/file", (0, 0, 0o755, false)),
        ("/tmp", (0, 0, 0o1777, true)),
        (FALLBACK_HOME, (65534, 65534, 0o700, true)),
    ]
    .into_iter()
    .collect();
    let stat = |p: &Path| table.get(p.to_str().unwrap()).copied();
    assert!(may_enter((0, 0, 0o700, true), 0, 0), "root enters anything");
    assert!(!may_enter((0, 0, 0o700, true), 65534, 65534));
    assert!(may_enter((0, 0, 0o701, true), 65534, 65534), "the others' execute bit");
    assert!(may_enter((1000, 1000, 0o750, true), 5, 1000), "the group's execute bit");
    assert!(!may_enter((1000, 1000, 0o750, true), 5, 6) && !may_enter((1000, 1000, 0o644, true), 1000, 1000) && !may_enter((0, 0, 0o755, false), 7, 7));
    assert!(enterable_as(Path::new("/home/open"), 65534, 65534, &stat));
    assert!(!enterable_as(Path::new("/home/admin"), 65534, 65534, &stat));
    assert!(!enterable_as(Path::new("/home/missing"), 65534, 65534, &stat) && !enterable_as(Path::new("relative"), 0, 0, &stat));
    let nobody = Identity { uid: Some(65534), gid: Some(65534), home: PathBuf::from(FALLBACK_HOME), user: "nobody".into(), root: false };
    // the session started in the account's root-owned home: it starts in nobody's own home instead
    assert_eq!(start_dir(&nobody, Path::new("/home/admin"), &stat), Path::new(FALLBACK_HOME));
    // a folder nobody can enter, a file and a missing folder all give the same
    assert_eq!(start_dir(&nobody, Path::new("/home/mine"), &stat), Path::new(FALLBACK_HOME));
    assert_eq!(start_dir(&nobody, Path::new("/home/file"), &stat), Path::new(FALLBACK_HOME));
    assert_eq!(start_dir(&nobody, Path::new("/home/gone"), &stat), Path::new(FALLBACK_HOME));
    // a folder it can enter stays
    assert_eq!(start_dir(&nobody, Path::new("/home/open"), &stat), Path::new("/home/open"));
    // even its own home gone: the top folder, never a failed start
    let none = |p: &Path| table.get(p.to_str().unwrap()).copied().filter(|_| p != Path::new(FALLBACK_HOME));
    assert_eq!(start_dir(&nobody, Path::new("/home/admin"), &none), Path::new("/"));
    // the account's own user in its own 0750 home
    let me = Identity { uid: Some(1000), gid: Some(1000), home: PathBuf::from("/home/mine"), user: "admin".into(), root: false };
    assert_eq!(start_dir(&me, Path::new("/home/mine"), &stat), Path::new("/home/mine"));
    // a process that is not root: its own user, a folder that exists
    let itself = Identity { uid: None, gid: None, home: PathBuf::from("/home/open"), user: "x".into(), root: false };
    assert_eq!(start_dir(&itself, Path::new("/home/gone"), &stat), Path::new("/home/open"));
}

#[test]
fn doctor_returns_the_report_for_administrators_only_and_says_when_the_live_state_was_not_read() {
    let r = rig("doctor");
    let k = key("laptop", "root", &[Scope::Debug]);
    // an account that is not an administrator is refused, and nothing is gathered
    let o = call(&r, &k, &userp(), "GET", "/v1/dev/doctor", &[], b"").unwrap();
    assert_eq!(o.status, 403);
    // an administrator gets text, a code and the flag that says whether the running system's own state was included (not in this rig)
    let o = call(&r, &k, &admin(), "GET", "/v1/dev/doctor", &[("detail", "1")], b"").unwrap();
    assert_eq!(o.status, 200);
    let v = jv(&o);
    assert_eq!(v["live"], false, "the rig has no services, so the live reads are absent and the answer says so");
    assert!(v["text"].as_str().unwrap().contains("Not looked at from the command line"), "{v}");
    assert!(matches!(v["code"].as_i64(), Some(0 | 1)));
    // the scope is the debug scope: a key without it is refused before the route runs
    let weak = key("phone", "root", &[Scope::Install]);
    assert!(call(&r, &weak, &admin(), "GET", "/v1/dev/doctor", &[], b"").unwrap().status >= 400);
}

#[test]
fn doctor_with_the_devices_own_services_reads_the_running_systems_state_and_leaves_out_the_command_line_note() {
    struct Dead;
    impl iyakki_proxy::Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }
    let r = rig("doctor-svc");
    let svc = crate::services::Services::open(&r.dir.join("svc"), std::sync::Arc::new(Dead), std::sync::Arc::new(Dead)).unwrap();
    let k = key("laptop", "root", &[Scope::Debug]);
    let policy = admin();
    let audit = |_: &str, _: &str| {};
    let tail = |n: usize| vec!["1 root login ok".to_string(); n.min(3)];
    let cx = Ctx { dm: &r.dm, key: &k, policy: &policy, role: "admin", hostname: "iyakki-test", paths: &r.paths, audit_tail: &tail, audit: &audit, firewall_file: r.dir.join("firewall.json"), home: None, svc: Some(&svc), ext: None, own_port: 7979, power: &|_| {}, boot: None, release: "", volatile: false, data_free: None, kube: None, kubew: None };
    let qs = |n: &str| if n == "detail" { "1".to_string() } else { String::new() };
    let o = api::handle(&cx, "GET", "/v1/dev/doctor", &qs, b"").unwrap();
    assert_eq!(o.status, 200);
    let v = jv(&o);
    assert_eq!(v["live"], true, "the device's own services were there: the live reads (dev cluster, vault, VPN light) were included");
    let text = v["text"].as_str().unwrap();
    assert!(!text.contains("Not looked at from the command line"), "{text}");
    assert!(matches!(v["code"].as_i64(), Some(0 | 1)));
    // the same call by an account without administrator rights is refused whatever the services are
    let weak = userp();
    let cx2 = Ctx { policy: &weak, role: "user", ..cx };
    assert_eq!(api::handle(&cx2, "GET", "/v1/dev/doctor", &qs, b"").unwrap().status, 403);
}

#[test]
fn typed_text_up_to_four_thousand_ninety_six_characters_is_accepted_and_one_more_is_refused() {
    use super::input::{validate, MAX_TEXT};
    assert_eq!(MAX_TEXT, 4096, "one call must carry a 2300-character service-account key");
    assert!(validate(&InputEv::Text("k".repeat(2293))).is_ok(), "a service-account key goes in one call");
    assert!(validate(&InputEv::Text("x".repeat(MAX_TEXT))).is_ok());
    assert!(validate(&InputEv::Text("x".repeat(MAX_TEXT + 1))).is_err());
    assert!(validate(&InputEv::Text(String::new())).is_err());
}

/// KI-4045: `GET /v1/dev/acpi/table` lists and hands over the firmware's code tables (DSDT, SSDTn) and nothing else: scope debug, administrator
/// accounts only, read only; the activity log keeps the name and size.
#[test]
fn acpi_tables_are_listed_and_read_by_an_administrator_only_and_only_the_code_tables() {
    let r = rig("acpitables");
    let t = r.paths.sys.sys.join("firmware/acpi/tables");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(t.join("DSDT"), b"DSDT\x01\x02").unwrap();
    std::fs::write(t.join("SSDT3"), b"SSDT").unwrap();
    std::fs::write(t.join("MSDM"), b"a licence key").unwrap();
    let a = admin();
    let with = key("laptop", "root", &[Scope::Debug]);
    assert_eq!(call(&r, &key("laptop", "root", &[Scope::Install]), &a, "GET", "/v1/dev/acpi/table", &[], b"").unwrap().status, 403);
    assert!(api::scope_of("POST", "/v1/dev/acpi/table").is_none(), "read only: no POST");
    assert_eq!(call(&r, &key("laptop", "maria", &[Scope::Debug]), &userp(), "GET", "/v1/dev/acpi/table", &[], b"").unwrap().status, 403, "not for a user account");
    let v = jv(&call(&r, &with, &a, "GET", "/v1/dev/acpi/table", &[], b"").unwrap());
    let names: Vec<&str> = v["tables"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["DSDT", "SSDT3"], "the licence table is not offered");
    let v = jv(&call(&r, &with, &a, "GET", "/v1/dev/acpi/table", &[("name", "DSDT")], b"").unwrap());
    assert_eq!((v["bytes"].as_u64(), v["hex"].as_str()), (Some(6), Some("445344540102")));
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/acpi/table", &[("name", "MSDM")], b"").unwrap().status, 404);
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/acpi/table", &[("name", "../../etc/shadow")], b"").unwrap().status, 404);
    let log: Vec<String> = r.dm.activity(30).iter().filter(|x| x.action == "dev.acpi.table").map(|x| x.detail.clone()).collect();
    assert!(log.iter().any(|l| l == "DSDT, 6 bytes"), "{log:?}");
    // the pin lists: the same rule (administrator, debug, read only), and plain words when debugfs is not there
    assert_eq!(call(&r, &key("laptop", "maria", &[Scope::Debug]), &userp(), "GET", "/v1/dev/pads", &[], b"").unwrap().status, 403);
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/pads", &[], b"").unwrap().status, 500, "no debugfs in this made-up tree yet");
    let d = r.paths.sys.sys.join("kernel/debug");
    std::fs::create_dir_all(d.join("pinctrl/INTC1083:00")).unwrap();
    std::fs::write(d.join("gpio"), "gpiochip0: GPIOs 512-974\n").unwrap();
    std::fs::write(d.join("pinctrl/INTC1083:00/pins"), "pin 139 (GPP_E_17) 0x44000102\n").unwrap();
    let v = jv(&call(&r, &with, &a, "GET", "/v1/dev/pads", &[], b"").unwrap());
    assert_eq!(v["files"][1]["name"], "pinctrl/INTC1083:00/pins");
    assert!(v["files"][1]["text"].as_str().unwrap().contains("GPP_E_17"));
    assert!(api::scope_of("POST", "/v1/dev/pads").is_none());
}

/// KI-4810: `GET /v1/dev/pad/trace` hands over the sweep trace the shell wrote beside its touch report: scope debug, read only, and the
/// activity log keeps the count, never a line of it.
#[test]
fn pad_trace_needs_debug_reads_the_shells_file_and_says_when_there_is_none() {
    use iyakki_core_local::padtrace as pt;
    let r = rig("padtrace");
    let a = admin();
    let with = key("laptop", "root", &[Scope::Debug]);
    let without = key("laptop", "root", &[Scope::Install]);
    let o = call(&r, &without, &a, "GET", "/v1/dev/pad/trace", &[], b"").unwrap();
    assert_eq!(o.status, 403);
    assert_eq!(api::scope_of("GET", "/v1/dev/pad/trace"), Some(Some(Scope::Debug)));
    assert!(api::scope_of("POST", "/v1/dev/pad/trace").is_none(), "read only: no POST");
    // no file: the shell wrote none
    let v = jv(&call(&r, &with, &a, "GET", "/v1/dev/pad/trace", &[], b"").unwrap());
    assert_eq!(v["reported"], false);
    assert!(v["lines"][0].as_str().unwrap().starts_with("no sweep trace from the shell"), "{v}");
    // the shell's file, beside the touch report
    let d = |outcome: &str, right: bool| pt::PadDecision { unix: 7 * 3600 + 12 * 60 + 3, source: "fingers".into(), fingers: 3, right: Some(right), travel_pct: 22, states: vec!["idle".into(), "swiping".into()], outcome: outcome.into() };
    pt::write(&pt::beside(&r.paths.touch_file), &pt::PadTrace { written_unix: 1, decisions: vec![d(pt::TURNED, true), d("ignored: a right-click menu is open", false)] }).unwrap();
    let o = call(&r, &with, &a, "GET", "/v1/dev/pad/trace", &[], b"").unwrap();
    assert_eq!(o.status, 200, "{}", String::from_utf8_lossy(&o.body));
    let v = jv(&o);
    assert_eq!(v["reported"], true);
    assert_eq!(v["decisions"].as_array().unwrap().len(), 2);
    assert_eq!(v["lines"][1], "07:12:03 3 fingers right, 22% of the pad: turned the page (idle -> swiping)");
    assert_eq!(v["lines"][2], "07:12:03 3 fingers left, 22% of the pad: ignored: a right-click menu is open (idle -> swiping)");
    let log: Vec<String> = r.dm.activity(30).iter().filter(|x| x.action == "dev.pad.trace").map(|x| format!("{} {}", x.ok, x.detail)).collect();
    assert!(log.iter().any(|l| l == "true 2 decision(s)"), "{log:?}");
}

/// KI-4045: `GET /v1/dev/touch/probe` makes the core count what a touch panel sends; scope debug, read only, 1 to 30 seconds (10 by default).
#[test]
fn touch_probe_needs_debug_clamps_the_seconds_hands_over_the_report_and_logs_no_contents() {
    use std::sync::Mutex;
    let mut r = rig("touchprobe");
    let asked: Arc<Mutex<Vec<u64>>> = Default::default();
    let a2 = asked.clone();
    r.paths.touch_probe = Arc::new(move |secs| {
        a2.lock().unwrap().push(secs);
        let mut rep = iyakki_core_local::touchdiag::Report { seconds: secs, verdict: "No report reached hidraw and no event reached evdev in 10 s.".into(), lines: vec!["hidraw0 ELAN2513:00 04F3:42B4 (I2C) multi-touch".into()], ..Default::default() };
        rep.other_evdev.push(iyakki_core_local::touchdiag::EvNode { node: "event6".into(), name: "ELAN".into(), multitouch: true, inhibited: None, events: 0, opened: true, error: None });
        rep
    });
    let a = admin();
    let with = key("laptop", "root", &[Scope::Debug]);
    let without = key("laptop", "root", &[Scope::Install]);
    let o = call(&r, &without, &a, "GET", "/v1/dev/touch/probe", &[], b"").unwrap();
    assert_eq!(o.status, 403);
    assert!(String::from_utf8_lossy(&o.body).contains("debug"));
    assert!(asked.lock().unwrap().is_empty(), "a refused computer starts nothing on the core");
    assert_eq!(api::scope_of("GET", "/v1/dev/touch/probe"), Some(Some(Scope::Debug)));
    assert!(api::scope_of("POST", "/v1/dev/touch/probe").is_none(), "read only: no POST");

    let o = call(&r, &with, &a, "GET", "/v1/dev/touch/probe", &[], b"").unwrap();
    assert_eq!(o.status, 200, "{}", String::from_utf8_lossy(&o.body));
    let v = jv(&o);
    assert_eq!(v["seconds"], 10);
    assert!(v["verdict"].as_str().unwrap().starts_with("No report reached hidraw"));
    assert_eq!(v["lines"][0], "hidraw0 ELAN2513:00 04F3:42B4 (I2C) multi-touch");
    for (q, want) in [("3", 3), ("99", 30), ("0", 1)] {
        assert_eq!(jv(&call(&r, &with, &a, "GET", "/v1/dev/touch/probe", &[("seconds", q)], b"").unwrap())["seconds"], want, "seconds={q}");
    }
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/touch/probe", &[("seconds", "abc")], b"").unwrap().status, 422);
    assert_eq!(*asked.lock().unwrap(), vec![10, 3, 30, 1]);
    // a user account may probe too (it is read only), and the activity log says it ran, never what the panel sent
    let log: Vec<String> = r.dm.activity(30).iter().filter(|x| x.action == "dev.touch.probe").map(|x| format!("{} {}", x.ok, x.detail)).collect();
    assert!(log.iter().any(|l| l.starts_with("true") && l.contains("10 s")), "{log:?}");
}

/// F-NET-37: `GET /v1/dev/phone/probe` makes the core ask a paired phone what it offers; scope debug, read only, nothing but the report lines.
#[test]
fn phone_probe_needs_debug_hands_over_the_lines_and_logs_the_tally_only() {
    use std::sync::Mutex;
    let mut r = rig("phoneprobe");
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let a2 = asked.clone();
    r.paths.phone_probe = Arc::new(move |phone, _audit| {
        a2.lock().unwrap().push(phone.to_string());
        vec!["Phone: Pixel (AA:BB:CC:DD:EE:FF)".into(), "MAP: FAILED. the phone says this is not allowed (allow message or contact access on the phone)".into(), "Result: 0 of 1 offered profiles worked.".into()]
    });
    let a = admin();
    let with = key("laptop", "root", &[Scope::Debug]);
    let without = key("laptop", "root", &[Scope::Install]);
    assert_eq!(call(&r, &without, &a, "GET", "/v1/dev/phone/probe", &[], b"").unwrap().status, 403);
    assert!(asked.lock().unwrap().is_empty(), "a refused computer starts nothing on the core");
    assert_eq!(api::scope_of("GET", "/v1/dev/phone/probe"), Some(Some(Scope::Debug)));
    assert!(api::scope_of("POST", "/v1/dev/phone/probe").is_none(), "read only: no POST");
    let o = call(&r, &with, &a, "GET", "/v1/dev/phone/probe", &[("phone", " Pixel ")], b"").unwrap();
    assert_eq!(o.status, 200, "{}", String::from_utf8_lossy(&o.body));
    assert_eq!(jv(&o)["lines"][0], "Phone: Pixel (AA:BB:CC:DD:EE:FF)");
    assert_eq!(*asked.lock().unwrap(), vec!["Pixel".to_string()]);
    // a name with a control character or an absurd length is refused before the core is asked
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/phone/probe", &[("phone", "a\nb")], b"").unwrap().status, 422);
    assert_eq!(call(&r, &with, &a, "GET", "/v1/dev/phone/probe", &[("phone", &"x".repeat(61))], b"").unwrap().status, 422);
    assert_eq!(asked.lock().unwrap().len(), 1);
    // the activity log keeps the tally line and that it failed, never anything the phone said beyond it
    let log: Vec<String> = r.dm.activity(30).iter().filter(|x| x.action == "dev.phone.probe").map(|x| format!("{} {}", x.ok, x.detail)).collect();
    assert!(log.iter().any(|l| l.starts_with("false") && l.contains("Result: 0 of 1")), "{log:?}");
}

// ---------------------------------------------------------------- the persistent system log by day (F-SYS-04): `dev logs --kernel`

fn put_day(r: &Rig, name: &str, text: &str) {
    wr(&r.dir.join("log").join(name), text);
}

#[test]
fn the_persistent_log_is_read_through_the_core_by_day_bounded_scrubbed_and_for_administrators_only() {
    let r = rig("kernellog");
    let a = admin();
    let k = key("laptop", "root", &[Scope::Install, Scope::Debug]);
    // nothing kept yet: a plain answer
    let none = call(&r, &k, &a, "GET", "/v1/dev/kernellog", &[], b"").unwrap();
    assert_eq!(none.status, 404, "{}", String::from_utf8_lossy(&none.body));
    assert!(String::from_utf8_lossy(&none.body).contains("no persistent system log"));
    put_day(&r, "system-2026-12-15.log", "=== boot aaaa0001 started 2026-12-15 20:00:00 (+00:00) ===\n2026-12-15 23:58:00 [ 100.000000] <6> usb 1-1: reset\n2026-12-15 23:59:00 [ 160.000000] <6> vitals: load 9.00 8.00 7.00 memavail 100 MB psi10 cpu 80.00 mem 50.00 io 99.00 up 160 s\n");
    put_day(&r, "system-2026-12-16.log", "=== boot bbbb0002 started 2026-12-16 06:20:00 (+00:00) ===\n2026-12-16 06:20:01 [    1.000000] <6> hello today\n2026-12-16 06:21:00 [    2.000000] <6> token=ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD leaked\n");
    wr(&r.dir.join("log/unclean.json"), r#"{"boot_id":"aaaa0001","started":1,"last_line":"x","uptime_s":160,"file":"system-2026-12-15.log","audited":true,"seen":false,"marker":false}"#);
    // the default: the unclean day and today, in that order
    let seen = std::cell::RefCell::new(Vec::new());
    let o = call_audited(&r, &k, &a, &|e: &str, d: &str| seen.borrow_mut().push(format!("{e} {d}")), "GET", "/v1/dev/kernellog", &[], b"").unwrap();
    assert_eq!(o.status, 200, "{}", String::from_utf8_lossy(&o.body));
    let v = jv(&o);
    assert_eq!(v["files"], json!(["system-2026-12-15.log", "system-2026-12-16.log"]));
    let t = v["text"].as_str().unwrap();
    assert!(t.contains("usb 1-1: reset") && t.contains("psi10 cpu 80.00") && t.contains("hello today"), "{t}");
    assert!(t.find("usb 1-1").unwrap() < t.find("hello today").unwrap());
    assert!(!t.contains("ghp_") && t.contains("hidden"), "a credential in the log is hidden: {t}");
    assert!(r.dm.activity(20).iter().any(|x| x.action == "dev.kernellog" && x.ok), "the read is logged");
    // one day, last lines only
    let v = jv(&call(&r, &k, &a, "GET", "/v1/dev/kernellog", &[("day", "2026-12-15"), ("tail", "1")], b"").unwrap());
    assert_eq!(v["files"], json!(["system-2026-12-15.log"]));
    assert!(v["text"].as_str().unwrap().contains("vitals") && !v["text"].as_str().unwrap().contains("usb 1-1"), "{v}");
    assert_eq!(v["truncated"], json!(true));
    // a day without a log, and a name that is not a day
    assert_eq!(call(&r, &k, &a, "GET", "/v1/dev/kernellog", &[("day", "2026-12-01")], b"").unwrap().status, 404);
    for bad in ["../../etc/shadow", "yesterday", "2026-12-1"] {
        assert_eq!(call(&r, &k, &a, "GET", "/v1/dev/kernellog", &[("day", bad)], b"").unwrap().status, 422, "{bad}");
    }
    // not for a plain account, and not without the debug scope
    let u = userp();
    let refused = call(&r, &k, &u, "GET", "/v1/dev/kernellog", &[], b"").unwrap();
    assert_eq!(refused.status, 403);
    let no_debug = key("phone", "root", &[Scope::Install]);
    let o = call(&r, &no_debug, &a, "GET", "/v1/dev/kernellog", &[], b"").unwrap();
    assert_eq!(o.status, 403, "{}", String::from_utf8_lossy(&o.body));
    assert!(String::from_utf8_lossy(&o.body).contains("debug"));
}

// ---- `iyakki dev info` and the firmware the kernel cannot load (KI-45501)

#[test]
fn dev_info_names_the_firmware_that_is_still_missing_with_the_click_that_gets_it() {
    use iyakki_shared::fwneed::{Gap, Source};
    let name = "nvidia/595.99.02/gsp_ga10x.bin";
    let staged = Gap { name: name.into(), driver: "nvidia".into(), source: Source::NvidiaDriver { version: "595.99.02".into() }, staged_at: Some(PathBuf::from("/var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware").join(name)) };
    let g = super::debug::firmware_gaps_json(std::slice::from_ref(&staged));
    assert_eq!(g[0]["name"], name);
    assert_eq!(g[0]["item"], "gpu-nvidia");
    assert_eq!(g[0]["on_this_computer"], true);
    assert!(g[0]["advice"].as_str().unwrap().contains("NVIDIA GPU driver (CUDA)"));
    let mut v = json!({"firmware": {"uefi": true, "missing_files": [name], "gaps": g}});
    let lines = super::cli_adb::firmware_lines(&v);
    assert!(lines[0].contains("UEFI") && lines[0].contains("1 firmware file(s) the kernel cannot load") && lines[0].contains(name), "{lines:?}");
    assert!(lines.len() == 2 && lines[1].contains("press Install") && lines[1].contains("is on this computer"), "{lines:?}");
    // the early line stays in the log after the kernel was told where the file is: not "missing" any more
    v["firmware"]["gaps"] = json!([]);
    let lines = super::cli_adb::firmware_lines(&v);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("no firmware file is missing now") && lines[0].contains("1 asked for earlier"), "{lines:?}");
    // a device that does not send the gaps yet keeps the old wording
    let old = json!({"firmware": {"uefi": false, "missing_files": [name]}});
    assert!(super::cli_adb::firmware_lines(&old)[0].contains("1 firmware file(s) the kernel could not load"));
    assert!(super::cli_adb::firmware_lines(&json!({"firmware": {"uefi": true, "missing_files": [], "gaps": []}}))[0].contains("no missing firmware files in the kernel log"));
}

#[test]
fn dev_info_forgets_the_firmware_lines_before_the_install_marker() {
    use super::debug::{missing_firmware, Kmsg};
    let rec = |seq: u64, msg: &str| Kmsg { seq, level: 6, us: seq * 1000, msg: msg.into() };
    let ask = "nvidia 0000:02:00.0: Direct firmware load for nvidia/595.99.02/gsp_ga10x.bin failed with error -2";
    let marker = format!("{}: /var/lib/iyakki/gpu/nvidia/595.99.02/stage/firmware", iyakki_shared::fwneed::INSTALL_MARKER);
    assert_eq!(missing_firmware(&[rec(1, ask)]), ["nvidia/595.99.02/gsp_ga10x.bin"]);
    assert!(missing_firmware(&[rec(1, ask), rec(2, &marker)]).is_empty(), "the boot-time line is history after the install");
    assert_eq!(missing_firmware(&[rec(1, ask), rec(2, &marker), rec(3, ask)]).len(), 1, "a new failure after the marker counts");
}
