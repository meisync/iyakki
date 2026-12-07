//! Share a folder of a developer volume claim, read-only (F-SHARE-15): the rules at start, the pages it serves, and the switch-off when
//! a pod can write the claim or the claim or its namespace is gone. The cluster is a fake that answers the folder behind a claim; the
//! server is the real in-house one (asked for pages without a socket).

use std::cell::RefCell;
use std::net::IpAddr;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::Value;

use crate::devmode::kubedev::{KubeErr, KubeRunner};
use crate::devmode::DevMode;
use crate::sharedsite::{Env, Req};
use crate::sharevol::{Req as Ask, VolShares, CHECK_EVERY, MAX_SHARES};

struct Fake {
    dir: RefCell<Result<PathBuf, String>>,
    asked: RefCell<Vec<String>>,
}

impl KubeRunner for Fake {
    fn installed(&self) -> bool {
        true
    }
    fn namespace(&self, _ns: &str) -> Result<Option<Value>, KubeErr> {
        unreachable!()
    }
    fn apply_core(&self, _o: &[Value]) -> Result<(), KubeErr> {
        unreachable!()
    }
    fn delete_namespace(&self, _ns: &str) -> Result<(), KubeErr> {
        unreachable!()
    }
    fn apply(&self, _ns: &str, _o: &[Value], _c: bool) -> Result<Vec<String>, KubeErr> {
        unreachable!()
    }
    fn delete(&self, _ns: &str, _k: &str, _n: &str) -> Result<String, KubeErr> {
        unreachable!()
    }
    fn get(&self, _ns: &str, _k: &str, _n: Option<&str>) -> Result<Value, KubeErr> {
        unreachable!()
    }
    fn logs(&self, _ns: &str, _t: &str, _c: Option<&str>, _tail: u32) -> Result<String, KubeErr> {
        unreachable!()
    }
    fn wait(&self, _ns: &str, _k: &str, _n: &str, _c: &str, _s: u32) -> Result<String, KubeErr> {
        unreachable!()
    }
    fn pvc_dir(&self, _ns: &str, _pvc: &str) -> Result<PathBuf, KubeErr> {
        unreachable!("a share never asks for the writer's view of the volume")
    }
    fn pvc_dir_ro(&self, ns: &str, pvc: &str) -> Result<PathBuf, KubeErr> {
        self.asked.borrow_mut().push(format!("{ns}/{pvc}"));
        self.dir.borrow().clone().map_err(KubeErr::Other)
    }
}

struct Fx {
    data: PathBuf,
    vol: PathBuf,
    dm: DevMode,
    cl: Fake,
    clock: Arc<AtomicI64>,
    log: Arc<Mutex<Vec<String>>>,
    shares: VolShares,
}

fn record(dm: &DevMode, ns: &str, retiring: bool) {
    std::fs::create_dir_all(dm.dir()).unwrap();
    let rec = serde_json::json!({ "next": 1, "approvals": [], "namespaces": [{ "computer": ns.trim_start_matches("dev-"), "ns": ns, "key": "ab", "created": 1, "retiring": retiring }] });
    std::fs::write(dm.dir().join("kubeappr.json"), rec.to_string()).unwrap();
}

fn fx(tag: &str) -> Fx {
    let data = std::env::temp_dir().join(format!("iyakki-sharevol-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let vol = data.join("volume");
    std::fs::create_dir_all(vol.join("out/tiles")).unwrap();
    std::fs::write(vol.join("out/tiles/app.wasm"), b"\0asm").unwrap();
    std::fs::write(vol.join("out/build.log"), b"finished\n").unwrap();
    std::fs::create_dir_all(vol.join("src")).unwrap();
    std::fs::write(vol.join("src/secret.rs"), b"fn private() {}").unwrap();
    symlink("/etc", vol.join("escape")).unwrap();
    let dm = DevMode::open(&data);
    record(&dm, "dev-mach", false);
    let clock = Arc::new(AtomicI64::new(1_800_000_000));
    let log = Arc::new(Mutex::new(Vec::new()));
    let (c, l) = (clock.clone(), log.clone());
    let env = Env { clock: Arc::new(move || c.load(Ordering::SeqCst)), audit: Arc::new(move |e, d| l.lock().unwrap().push(format!("{e} {d}"))), deny: vec![], free_space: Arc::new(|_| Some(1 << 30)) };
    let shares = VolShares::new(env, Arc::new(|| vec!["192.168.7.20".to_string()]));
    Fx { cl: Fake { dir: RefCell::new(Ok(vol.clone())), asked: RefCell::new(vec![]) }, data, vol, dm, clock, log, shares }
}

fn ask(folder: &str) -> Ask {
    Ask { namespace: "dev-mach".into(), claim: "src".into(), folder: folder.into(), ..Default::default() }
}

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

fn page(f: &Fx, id: &str, method: &str, path: &str, peer: &str) -> (u16, String) {
    let site = f.shares.site_of(id).expect("the share runs");
    let r = site.respond(&Req::get(path).method(method).with("host", "127.0.0.1:1"), peer.parse::<IpAddr>().unwrap());
    let raw = r.to_vec(false);
    (r.status, String::from_utf8_lossy(&raw).into_owned())
}

fn log(f: &Fx) -> String {
    f.log.lock().unwrap().join("\n") + "\n" + &f.dm.activity(100).iter().map(|a| format!("{} {} {}", a.who, a.action, a.detail)).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_result_folder_is_served_read_only_on_a_secret_link_and_nothing_else_of_the_volume_is() {
    let f = fx("serve");
    let i = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    assert_eq!((i.namespace.as_str(), i.claim.as_str(), i.folder.as_str(), i.access.as_str()), ("dev-mach", "src", "out", "link"));
    assert!(i.urls[0].starts_with("http://192.168.7.20:") && i.urls[0].contains("/s/"), "{:?}", i.urls);
    assert_eq!(i.until - 1_800_000_000, 3600, "one hour by default");
    let path = i.urls[0].split_once(":8").map(|(_, r)| format!("/{}", r.split_once('/').unwrap().1)).unwrap();
    let (st, body) = page(&f, &i.id, "GET", &path, "192.168.7.30");
    assert_eq!(st, 200, "{body}");
    assert!(body.contains("tiles") && body.contains("build.log") && !body.contains("secret.rs"), "{body}");
    let (st, body) = page(&f, &i.id, "GET", &format!("{path}tiles/app.wasm"), "192.168.7.30");
    assert_eq!(st, 200);
    assert!(body.contains("asm"));
    // another folder of the volume, the parent and the link out are not reachable
    for bad in ["../src/secret.rs", "%2e%2e/src/secret.rs"] {
        let (st, body) = page(&f, &i.id, "GET", &format!("{path}{bad}"), "192.168.7.30");
        assert!(st >= 400 && !body.contains("fn private"), "{bad}: {st}");
    }
    // no secret link, no page; no writing in any way
    assert!(page(&f, &i.id, "GET", "/", "192.168.7.30").0 >= 400);
    for m in ["PUT", "POST", "DELETE", "MKCOL", "MOVE"] {
        let (st, _) = page(&f, &i.id, m, &format!("{path}new.txt"), "192.168.7.30");
        assert!(st >= 400, "{m}: {st}");
    }
    assert!(!f.vol.join("out/new.txt").exists());
    f.shares.stop_all();
}

#[test]
fn the_start_is_audited_with_the_namespace_claim_and_folder_and_never_the_secret_address() {
    let f = fx("audit");
    let i = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    let token = i.urls[0].split("/s/").nth(1).unwrap().trim_end_matches('/').to_string();
    let l = log(&f);
    assert!(l.contains("share.volume_start") && l.contains("namespace=dev-mach claim=src folder=out") && l.contains("started: dev-mach/src/out read-only"), "{l}");
    assert!(!l.contains(&token), "the secret link is never written to a log");
    f.shares.stop_all();
}

#[test]
fn the_rules_at_start_an_administrator_a_developer_namespace_a_real_folder_a_name_and_a_limit() {
    let f = fx("rules");
    // a user account
    let e = f.shares.start(&f.dm, &f.cl, &Role::User.template(), "bob", &ask("out")).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    // a namespace that is not a developer namespace of the record, or waits for its deletion
    let mut r = ask("out");
    r.namespace = "kube-system".into();
    assert!(f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap_err().contains("not a developer namespace"));
    record(&f.dm, "dev-mach", true);
    assert!(f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap_err().contains("not a developer namespace"));
    record(&f.dm, "dev-mach", false);
    // odd names, a folder that climbs, is absolute, is a file or goes through a link, a missing one
    let mut r = ask("out");
    r.claim = "Src_1".into();
    assert!(f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap_err().contains("lowercase"));
    for (folder, word) in [("../src", ".."), ("/etc", "absolute"), ("out/build.log", "not a folder"), ("escape", "link"), ("nothing", "no folder"), ("", "empty")] {
        let e = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask(folder)).unwrap_err();
        assert!(e.contains(word), "{folder:?}: {e}");
    }
    let mut r = ask("out");
    r.name = "bad/name".into();
    assert!(f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).is_err());
    let mut r = ask("out");
    r.hours = 1000;
    assert!(f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap_err().contains("at most"));
    assert!(f.shares.list().is_empty(), "no refusal left a server running");
    // the limit
    for n in 0..MAX_SHARES {
        let mut r = ask("out");
        r.name = format!("s{n}");
        r.local_only = true;
        f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap();
    }
    let e = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap_err();
    assert!(e.contains("at most"), "{e}");
    assert_eq!(f.shares.stop_all(), MAX_SHARES);
}

#[test]
fn a_pod_that_can_write_the_claim_stops_the_start_and_a_later_writer_switches_a_running_share_off() {
    let f = fx("writer");
    *f.cl.dir.borrow_mut() = Err("the pod b1 can write the claim src".into());
    let e = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap_err();
    assert!(e.contains("can write the claim"), "{e}");
    *f.cl.dir.borrow_mut() = Ok(f.vol.clone());
    let i = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    // before the gap the claim is not asked again
    let asked = f.cl.asked.borrow().len();
    f.clock.fetch_add(CHECK_EVERY - 1, Ordering::SeqCst);
    assert!(f.shares.tick(&f.dm, &f.cl).is_empty());
    assert_eq!(f.cl.asked.borrow().len(), asked);
    // after it: still fine
    f.clock.fetch_add(2, Ordering::SeqCst);
    assert!(f.shares.tick(&f.dm, &f.cl).is_empty());
    assert_eq!(f.shares.list().len(), 1);
    // a Job starts that writes the volume: the next look switches the share off and says why
    *f.cl.dir.borrow_mut() = Err("the pod build can write the claim src".into());
    f.clock.fetch_add(CHECK_EVERY, Ordering::SeqCst);
    let said = f.shares.tick(&f.dm, &f.cl);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("can write the claim"));
    assert!(f.shares.list().is_empty() && f.shares.site_of(&i.id).is_none());
    assert!(log(&f).contains("share.volume_stop") && log(&f).contains("can write the claim"), "{}", log(&f));
}

#[test]
fn deleting_the_namespace_or_the_claim_switches_the_share_off_and_the_person_can_stop_it() {
    let f = fx("gone");
    let a = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    let mut r = ask("out/tiles");
    r.name = "tiles".into();
    let b = f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap();
    // the namespace goes (unpaired and swept): the record is not in use any more
    record(&f.dm, "dev-mach", true);
    f.clock.fetch_add(CHECK_EVERY, Ordering::SeqCst);
    let said = f.shares.tick(&f.dm, &f.cl);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("not a developer namespace") && f.shares.list().is_empty());
    // an explicit stop and the call the sweep makes right after a deletion
    record(&f.dm, "dev-mach", false);
    let c = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    assert!(f.shares.stop(&c.id) && !f.shares.stop(&c.id));
    let d = f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    assert_eq!(f.shares.stop_namespace("dev-other"), 0);
    assert_eq!(f.shares.stop_namespace("dev-mach"), 1);
    assert!(f.shares.site_of(&d.id).is_none() && f.shares.site_of(&a.id).is_none() && f.shares.site_of(&b.id).is_none());
    assert!(log(&f).contains("the namespace was deleted"));
    // the claim itself goes
    *f.cl.dir.borrow_mut() = Ok(f.vol.clone());
    f.shares.start(&f.dm, &f.cl, &admin(), "root", &ask("out")).unwrap();
    *f.cl.dir.borrow_mut() = Err("PersistentVolumeClaim src not found".into());
    f.clock.fetch_add(CHECK_EVERY, Ordering::SeqCst);
    assert_eq!(f.shares.tick(&f.dm, &f.cl).len(), 1);
    assert!(f.shares.list().is_empty());
    let _ = std::fs::remove_dir_all(&f.data);
}

#[test]
fn a_share_ends_by_itself_when_its_time_is_up() {
    let f = fx("expiry");
    let mut r = ask("out");
    r.hours = 2;
    let i = f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap();
    assert_eq!(i.until - 1_800_000_000, 7200);
    f.clock.fetch_add(7200 + 1, Ordering::SeqCst);
    f.shares.tick(&f.dm, &f.cl);
    assert!(f.shares.list().is_empty() || f.shares.site_of(&i.id).is_none_or(|s| s.expires_at.load(Ordering::Relaxed) > 0));
    assert!(f.shares.site_of(&i.id).is_none(), "the share dropped after its time");
}

#[test]
fn a_share_for_this_machine_only_answers_on_the_loopback_without_a_secret_address() {
    let f = fx("local");
    let mut r = ask("out");
    r.local_only = true;
    let i = f.shares.start(&f.dm, &f.cl, &admin(), "root", &r).unwrap();
    assert_eq!(i.access, "this machine");
    assert!(i.urls[0].starts_with("http://127.0.0.1:") && !i.urls[0].contains("/s/"), "{:?}", i.urls);
    let (st, body) = page(&f, &i.id, "GET", "/", "127.0.0.1");
    assert_eq!(st, 200, "{body}");
    assert!(body.contains("build.log"));
    assert!(page(&f, &i.id, "GET", "/", "192.168.7.30").0 >= 400, "another computer is turned away");
    f.shares.stop_all();
}
