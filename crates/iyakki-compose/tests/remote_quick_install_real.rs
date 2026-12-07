//! Quick install over the real UI socket (F-SDK-7400, KI-1098): the Store's Setup page of the UI program called every install through the core's
//! `B0Services` object, and the calls left at the trait default ("unavailable: this core does not install") or carried what the screen chose (a
//! person's name, a launch with a program and a folder, a folder of firmware). Here the real accounts (`ann` an administrator, `bob` a plain person),
//! the real audit sink and the core's real installer jobs run against a FAKE installer (a shell script the test writes, that records how it was run
//! and exits; nothing is downloaded). The program's end is `RemoteServicesHandle` (`services.b0()`, the object the Store and the shell use).
//! Linux only: a unix socket and a shell for the fake installer.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AuditApi, ServicesHandle};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::macfw::Source;
use iyakki_shared::quickinstall::{HwFirmwareOpts, Item, Launch};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteServicesHandle, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

struct Machine {
    notes: Arc<Notes>,
    /// Where the fake installer and the evil stand-in write what they saw (`fake.exe`, `fake.args`, `evil.ran`).
    rec: PathBuf,
    /// A program the screen would like to run: if it ever runs, the core took the screen's word for its program.
    evil: PathBuf,
    data: PathBuf,
    sock: PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A connection signed in as `name` (the sign-in the page does).
fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

/// The object id of the core's `B0Services` on this connection, as the program asks for it.
fn b0_id(rpc: &Rpc) -> u64 {
    rpc.call::<u64>("ServicesHandle", 0, "b0", json!([])).unwrap()
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-qi", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let rec = d.join("rec");
    std::fs::create_dir_all(&rec).unwrap();
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let r = rec.display();
    // the fake installer: it records its own name and its arguments, then exits; it downloads nothing
    let fake = bin.join("fake-iyakki");
    script(&fake, &format!("echo \"$0\" > '{r}/fake.exe'\necho \"$*\" > '{r}/fake.args'\nexit 0"));
    let evil = bin.join("evil");
    script(&evil, &format!("echo ran > '{r}/evil.ran'\nexit 0"));
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new()
        .with_audit(notes.clone())
        .with_accounts(accounts)
        .with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope))
        .with_host(Arc::new(Host))
        .with_quick_program(fake.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, rec, evil, data, sock, _on: on, dir: d }
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(v) = f() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn rec(m: &Machine, name: &str) -> String {
    std::fs::read_to_string(m.rec.join(name)).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn a_start_from_the_screen_runs_the_cores_own_program_and_the_job_is_listed_for_its_owner() {
    let m = machine("start");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let b0 = RemoteServicesHandle::new(ann.clone()).b0();
    // the screen's launch names another program and another folder: the core must ignore both
    let launch = Launch { exe: m.evil.clone(), data: PathBuf::from("/nowhere/the-screen-chose") };
    let jobs = b0.qi_start("ann", Item::Node, &|_| false, &launch).expect("an administrator starts Node.js");
    assert!(!jobs.is_empty(), "the start made no job");
    // the job ran the fake installer (the program the CORE runs) on the core's own data folder
    let args = until("the fake installer to run", || Some(rec(&m, "fake.args")).filter(|t| !t.is_empty()));
    assert!(args.contains("quick-install nodejs"), "{args}");
    assert!(args.contains(&m.data.display().to_string()), "the core's own data folder: {args}");
    assert!(!m.rec.join("evil.ran").exists(), "the screen's program ran");
    // the person sees the job; another person sees none
    let listed = b0.qi_install_jobs("ann");
    assert!(!listed.is_empty(), "the owner does not see the job");
    let bob = RemoteServicesHandle::new(signed_in(&m.sock, "bob", "bobpass12345")).b0();
    assert!(bob.qi_install_jobs("ann").is_empty(), "bob sees ann's jobs");
}

#[test]
fn an_unknown_item_name_is_refused_in_words_and_starts_nothing() {
    let m = machine("unknown");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let id = b0_id(&ann);
    let e = ann.call::<Value>("B0Services", id, "qi_start", json!(["not-an-install-item"])).unwrap_err();
    assert!(e.contains("not an install item"), "{e}");
    let e = ann.call::<Value>("B0Services", id, "qi_start_firmware_pack", json!(["not-an-install-item", false])).unwrap_err();
    assert!(e.contains("not an install item"), "{e}");
    assert!(rec(&m, "fake.args").is_empty(), "an unknown item ran something");
}

#[test]
fn nobody_signed_in_is_refused_for_the_install_calls() {
    let m = machine("nobody");
    // a connection that never signed in asks for the object the same way and is refused by the core
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = b0_id(&rpc);
    for (method, args) in [("qi_presence", json!(["nodejs"])), ("qi_install_jobs", json!([])), ("qi_start", json!(["nodejs"])), ("qi_check_upgrades", json!([])), ("qi_gather_facts", json!([]))] {
        let e = rpc.call::<Value>("B0Services", id, method, args).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{method}: {e}");
    }
    assert!(rec(&m, "fake.args").is_empty(), "a connection with nobody signed in started an install");
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_start_or_remove_software() {
    let m = machine("nonadmin");
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let id = b0_id(&bob);
    for (method, args) in [("qi_start", json!(["nodejs"])), ("qi_start_gpu_test", json!([])), ("qi_uninstall", json!(["nodejs", false, false]))] {
        let e = bob.call::<Value>("B0Services", id, method, args).unwrap_err();
        assert!(e.contains("Only an administrator"), "{method}: {e}");
    }
    // reading is allowed to a person: their own list (empty here)
    assert!(bob.call::<Value>("B0Services", id, "qi_install_jobs", json!([])).is_ok());
    assert!(rec(&m, "fake.args").is_empty(), "a person who is not an administrator started an install");
}

#[test]
fn the_screen_cannot_choose_the_program_the_folders_or_the_launch() {
    let m = machine("choose");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let id = b0_id(&ann);
    let evil = m.evil.display().to_string();
    // an extra element after the item name: the core refuses the call, it does not read a program from it
    let e = ann.call::<Value>("B0Services", id, "qi_start", json!(["nodejs", evil])).unwrap_err();
    assert!(!e.is_empty(), "{e}");
    // a firmware folder, a disk image and a cable interface are refused in words
    let e = ann.call::<Value>("B0Services", id, "qi_start_firmware_pack", json!(["nodejs", true])).unwrap_err();
    assert!(e.contains("cannot be chosen over the screen"), "{e}");
    let e = ann.call::<Value>("B0Services", id, "qi_start_mac_firmware", json!(["image"])).unwrap_err();
    assert!(e.contains("cannot be chosen over the screen"), "{e}");
    let e = ann.call::<Value>("B0Services", id, "qi_start_hardware_firmware", json!([[], true, false])).unwrap_err();
    assert!(e.contains("cannot be chosen over the screen"), "{e}");
    let e = ann.call::<Value>("B0Services", id, "qi_start_hardware_firmware", json!([[], false, true])).unwrap_err();
    assert!(e.contains("cannot be chosen over the screen"), "{e}");
    // a licence group the core does not know is refused
    let e = ann.call::<Value>("B0Services", id, "qi_start_hardware_firmware", json!([["../../etc"], false, false])).unwrap_err();
    assert!(e.contains("licence group"), "{e}");
    // the trait calls with launches and folders that name the evil program: the core builds its own launch and never uses the screen's
    let b0 = RemoteServicesHandle::new(ann.clone()).b0();
    let evil_launch = Launch { exe: m.evil.clone(), data: PathBuf::from("/nowhere") };
    let _ = b0.qi_start("ann", Item::Node, &|_| false, &evil_launch);
    let _ = b0.qi_start_hardware_firmware("ann", &HwFirmwareOpts { from: Some(PathBuf::from("/tmp")), with: vec![], link: None }, &evil_launch);
    let _ = b0.qi_start_mac_firmware("ann", &Source::Folder(PathBuf::from("/tmp")), &evil_launch);
    until("the fake installer to run for the start", || Some(rec(&m, "fake.exe")).filter(|t| !t.is_empty()));
    assert!(!m.rec.join("evil.ran").exists(), "the screen's program ran");
    assert!(!rec(&m, "fake.args").contains("/nowhere"), "the screen's folder was used");
}

#[test]
fn the_audit_lines_carry_names_only() {
    let m = machine("audit");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let b0 = RemoteServicesHandle::new(ann.clone()).b0();
    let _ = b0.qi_start("ann", Item::Node, &|_| false, &Launch { exe: m.evil.clone(), data: m.data.clone() });
    let _ = ann.call::<Value>("B0Services", b0_id(&ann), "qi_start", json!(["not-an-install-item"]));
    let log = m.notes.everything();
    assert!(log.contains("quickinstall.start"), "{log}");
    for secret in [m.data.display().to_string(), m.evil.display().to_string(), m.sock.display().to_string(), "/bin/".to_string()] {
        assert!(!log.contains(&secret), "the audit log carries {secret}:\n{log}");
    }
}

#[test]
fn a_coding_agent_install_refuses_a_screen_with_nobody_signed_in() {
    let m = machine("cli");
    // nobody signed in: refused before anything is downloaded
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let clis = rpc.call::<u64>("ServicesHandle", 0, "clis", json!([])).unwrap();
    let e = rpc.call::<Result<(), String>>("CliApi", clis, "install", json!(["claude-code"])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
}

#[test]
fn only_an_administrator_with_a_full_terminal_may_install_remove_or_roll_back_a_tool() {
    let m = machine("cli-admin");
    let rpc = signed_in(&m.sock, "bob", "bobpass12345");
    let clis = rpc.call::<u64>("ServicesHandle", 0, "clis", json!([])).unwrap();
    for call in ["install", "remove"] {
        let r = rpc.call::<Result<(), String>>("CliApi", clis, call, json!(["claude-code"]));
        let why = match r { Ok(Err(e)) => e, Err(e) => e.to_string(), Ok(Ok(())) => panic!("{call} was allowed for a plain person") };
        assert!(why.contains("Only administrators with a full terminal"), "{call}: {why}");
    }
    let r = rpc.call::<Result<String, String>>("CliApi", clis, "rollback", json!(["claude-code"]));
    let why = match r { Ok(Err(e)) => e, Err(e) => e.to_string(), Ok(Ok(v)) => panic!("rollback was allowed for a plain person: {v}") };
    assert!(why.contains("Only administrators with a full terminal"), "rollback: {why}");
}

// F-CLI-FILE-04 (test first): the file route over the socket: the person is the account of the connection, only an administrator with a full
// terminal, the core (not the screen) judges the path and the checksum, and the audit line carries the program and the checksum, never the path.
#[test]
fn install_from_a_file_over_the_socket_needs_sign_in_an_administrator_and_a_path_inside_the_persons_home() {
    let m = machine("cli-file");
    let args = |path: &str, sha: &str| json!(["openvpn", path, sha]);
    let sha = "a".repeat(64);
    let nobody = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = nobody.call::<u64>("ServicesHandle", 0, "clis", json!([])).unwrap();
    let e = nobody.call::<Result<String, String>>("CliApi", id, "install_from_file", args("/home/x/openvpn", &sha)).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    // a plain person is refused before the path is looked at
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let id = bob.call::<u64>("ServicesHandle", 0, "clis", json!([])).unwrap();
    let r = bob.call::<Result<String, String>>("CliApi", id, "install_from_file", args("/etc/passwd", &sha));
    let why = match r { Ok(Err(e)) => e, Err(e) => e.to_string(), Ok(Ok(v)) => panic!("allowed for a plain person: {v}") };
    assert!(why.contains("Only administrators with a full terminal"), "{why}");
    // the administrator: the core refuses a file outside the home and a checksum that is no checksum, in words, and starts nothing
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let id = ann.call::<u64>("ServicesHandle", 0, "clis", json!([])).unwrap();
    let r = ann.call::<Result<String, String>>("CliApi", id, "install_from_file", args("/etc/passwd", &sha)).unwrap();
    assert!(r.unwrap_err().contains("inside your own folder"));
    let r = ann.call::<Result<String, String>>("CliApi", id, "install_from_file", args("/home/ann/Downloads/openvpn", "abc")).unwrap();
    assert!(r.unwrap_err().contains("64 hexadecimal digits"));
    let r = ann.call::<Result<String, String>>("CliApi", id, "install_from_file", json!(["kubectl", "/home/ann/x", sha])).unwrap();
    assert!(r.is_err(), "a program with a vendor download has no file route");
    let log = m.notes.everything();
    assert!(log.contains("cli-install-from-file") || log.contains("refused"), "{log}");
    assert!(!log.contains("/etc/passwd") && !log.contains("/home/ann"), "the audit log carries a path:\n{log}");
}

#[test]
fn radio_play_over_the_socket_reaches_the_cores_player_and_needs_a_signed_in_person() {
    let m = machine("radio");
    let station = json!({"name": "Local test", "url": "http://127.0.0.1:9/stream"});
    let nobody = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = nobody.call::<u64>("ServicesHandle", 0, "radio", json!([])).unwrap();
    let e = nobody.call::<bool>("RadioApi", id, "play_in", json!([station, []])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    let rpc = signed_in(&m.sock, "ann", "annpass12345");
    let id = rpc.call::<u64>("ServicesHandle", 0, "radio", json!([])).unwrap();
    let before: Value = rpc.call("RadioApi", id, "state", json!([])).unwrap();
    rpc.call::<bool>("RadioApi", id, "play_in", json!([station, []])).unwrap();
    let after = until("the core's player to leave Idle", || {
        let s: Value = rpc.call("RadioApi", id, "state", json!([])).unwrap();
        (s != before).then_some(s)
    });
    assert_ne!(after, before, "{after}");
}
