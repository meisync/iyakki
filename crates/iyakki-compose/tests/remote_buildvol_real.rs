//! The compressed build volume over the UI socket (F-SDK-7413): `CoreBuildVolume` served by the core, `RemoteBuildVolume` as the program's end. The
//! real accounts (`ann` an administrator, `bob` a plain person), the real audit sink and the real UI socket run in the test; the volume itself is a
//! fake handle that records what the core asked of it (the loop device, the mount and the cluster are the machine's and are not touched here).
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AuditApi};
use iyakki_buildvol::BuildVolume;
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteBuildVolume, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The audit sink of the core: every record as (user, event, detail).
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
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect()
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
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

/// The volume of the machine, as a recorder: what the core asked of it, and an answer that can be made to fail.
#[derive(Default)]
struct Volume {
    asked: Mutex<Vec<Option<u64>>>,
    grown: Mutex<Vec<u64>>,
    refuse: bool,
}
impl BuildVolume for Volume {
    fn status_text(&self) -> String {
        "There is no build volume yet (fake).".into()
    }
    fn make_text(&self, gib: Option<u64>) -> Result<String, String> {
        self.asked.lock().unwrap().push(gib);
        if self.refuse {
            Err("the volume could not be mounted: refused".into())
        } else {
            Ok("Made the build volume (fake).".into())
        }
    }
    fn grow_text(&self, gib: u64) -> Result<String, String> {
        self.grown.lock().unwrap().push(gib);
        if self.refuse {
            Err("the loop device did not take the new size: refused".into())
        } else {
            Ok("Made the build volume larger (fake).".into())
        }
    }
}

struct Machine {
    notes: Arc<Notes>,
    volume: Arc<Volume>,
    sock: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str, refuse: bool) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-bv", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let volume = Arc::new(Volume { refuse, ..Volume::default() });
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_build_volume(volume.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, volume, sock, _on: on, dir: d }
}

/// The program's build volume over a connection signed in as `name`.
fn person(m: &Machine, name: &str, pw: &str) -> Arc<RemoteBuildVolume> {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteBuildVolume::connect(&rpc).unwrap()
}

fn nobody(m: &Machine) -> Arc<RemoteBuildVolume> {
    RemoteBuildVolume::connect(&Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap())).unwrap()
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_the_volume_is_not_asked() {
    let m = machine("nobody", false);
    let v = nobody(&m);
    assert!(v.status_text().contains("nobody is signed in"), "{}", v.status_text());
    assert!(v.make_text(Some(60)).unwrap_err().contains("nobody is signed in"));
    assert!(m.volume.asked.lock().unwrap().is_empty());
}

#[test]
fn a_person_who_is_not_an_administrator_may_read_the_state_but_not_make_the_volume() {
    let m = machine("plain", false);
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.status_text().contains("no build volume yet"), "{}", bob.status_text());
    let why = bob.make_text(Some(60)).unwrap_err();
    assert!(why.contains("Only an administrator"), "{why}");
    assert!(m.volume.asked.lock().unwrap().is_empty(), "the core made a volume for a plain person");
    assert!(!m.notes.lines().iter().any(|l| l.contains("buildvol.make")), "a refused call before the core's check is not a make");
}

#[test]
fn an_administrator_makes_the_volume_with_a_size_inside_the_bounds_and_the_audit_names_it() {
    let m = machine("admin", false);
    let ann = person(&m, "ann", "annpass12345");
    assert_eq!(ann.make_text(Some(60)).unwrap(), "Made the build volume (fake).");
    assert_eq!(ann.make_text(None).unwrap(), "Made the build volume (fake).");
    assert_eq!(*m.volume.asked.lock().unwrap(), vec![Some(60), None]);
    let lines = m.notes.lines();
    assert!(lines.iter().any(|l| l.contains("buildvol.make") && l.contains("ann") && l.contains("60 GiB") && l.contains("done")), "{}", lines.join("\n"));
    assert!(lines.iter().any(|l| l.contains("buildvol.make") && l.contains("default size")), "{}", lines.join("\n"));
    let said = lines.iter().filter(|l| l.contains("buildvol.make")).cloned().collect::<Vec<_>>().join("\n");
    assert!(!said.contains("/var/") && !said.contains("btrfs") && !said.contains("kube"), "a path or a cluster word reached the audit:\n{said}");
}

#[test]
fn a_size_outside_the_bounds_is_refused_by_the_core_before_the_volume_is_asked() {
    let m = machine("bounds", false);
    let ann = person(&m, "ann", "annpass12345");
    for bad in [0u64, 3, 1025, u64::MAX] {
        let why = ann.make_text(Some(bad)).unwrap_err();
        assert!(why.contains("from 4 to 1024"), "{bad}: {why}");
    }
    assert!(m.volume.asked.lock().unwrap().is_empty(), "a size outside the bounds reached the volume");
}

#[test]
fn a_refusal_of_the_machine_comes_back_in_words_and_is_audited_as_refused() {
    let m = machine("refused", true);
    let ann = person(&m, "ann", "annpass12345");
    let why = ann.make_text(Some(80)).unwrap_err();
    assert!(why.contains("could not be mounted"), "{why}");
    let lines = m.notes.lines();
    assert!(lines.iter().any(|l| l.contains("buildvol.make") && l.contains("80 GiB") && l.contains("refused")), "{}", lines.join("\n"));
}

#[test]
fn growing_is_for_an_administrator_with_a_size_inside_the_bounds_and_the_audit_names_it() {
    let m = machine("grow", false);
    // nobody signed in, and a plain person: refused in words, the volume is not asked
    assert!(nobody(&m).grow_text(120).unwrap_err().contains("nobody is signed in"));
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.grow_text(120).unwrap_err().contains("Only an administrator"));
    assert!(m.volume.grown.lock().unwrap().is_empty(), "the core grew the volume for a plain person or for nobody");
    // an administrator: a size outside the bounds is refused by the core, a good one reaches the volume
    let ann = person(&m, "ann", "annpass12345");
    for bad in [0u64, 3, 1025, u64::MAX] {
        assert!(ann.grow_text(bad).unwrap_err().contains("from 4 to 1024"), "{bad}");
    }
    assert!(m.volume.grown.lock().unwrap().is_empty(), "a size outside the bounds reached the volume");
    assert_eq!(ann.grow_text(120).unwrap(), "Made the build volume larger (fake).");
    assert_eq!(*m.volume.grown.lock().unwrap(), vec![120]);
    let lines = m.notes.lines();
    assert!(lines.iter().any(|l| l.contains("buildvol.grow") && l.contains("ann") && l.contains("120 GiB") && l.contains("done")), "{}", lines.join("\n"));
    let said = lines.iter().filter(|l| l.contains("buildvol.grow")).cloned().collect::<Vec<_>>().join("\n");
    assert!(!said.contains("/var/") && !said.contains("btrfs") && !said.contains("loop") && !said.contains("kube"), "a path or a machine word reached the audit:\n{said}");
    assert!(!lines.iter().any(|l| l.contains("buildvol.grow") && l.contains("bob")), "a refused call before the core's check is not a grow");
}

#[test]
fn a_refused_grow_comes_back_in_words_and_is_audited_as_refused() {
    let m = machine("grow-refused", true);
    let ann = person(&m, "ann", "annpass12345");
    let why = ann.grow_text(150).unwrap_err();
    assert!(why.contains("did not take the new size"), "{why}");
    let lines = m.notes.lines();
    assert!(lines.iter().any(|l| l.contains("buildvol.grow") && l.contains("150 GiB") && l.contains("refused")), "{}", lines.join("\n"));
}
