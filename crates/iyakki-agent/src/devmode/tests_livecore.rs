//! A program pushed without a device restart (docs/development/LIVE-RESTART.md, "Hot push"): the core makes the request itself, the same id repeats,
//! the copy for the next start becomes the copy only after the health report, and every refusal leaves the old program running. No device: the
//! root is a folder, the effects are `FakeLive`, the core is a fake `Host`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::patch::live::{self, Host};
use super::patch::*;
use super::DevMode;

struct FakeHost {
    enabled: bool,
    blocked: Option<String>,
    busy: Option<String>,
    running: PathBuf,
    dir: PathBuf,
    requests: Mutex<Vec<PathBuf>>,
    ui: bool,
    ui_running: Option<PathBuf>,
    ui_restarts: Mutex<Vec<PathBuf>>,
    fail_request: bool,
}

impl Host for FakeHost {
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn blocked(&self) -> Option<String> {
        self.blocked.clone()
    }
    fn busy(&self) -> Option<String> {
        self.busy.clone()
    }
    fn running_program(&self) -> PathBuf {
        self.running.clone()
    }
    fn dir(&self) -> PathBuf {
        self.dir.clone()
    }
    fn request_core(&self, exe: &Path) -> Result<(), String> {
        if self.fail_request {
            return Err("no request file could be written (test)".into());
        }
        self.requests.lock().unwrap().push(exe.to_path_buf());
        Ok(())
    }
    fn ui_supervised(&self) -> bool {
        self.ui
    }
    fn running_ui(&self) -> Option<PathBuf> {
        self.ui_running.clone()
    }
    fn ui_pid(&self) -> Option<u32> {
        self.ui.then_some(4242)
    }
    fn restart_ui(&self, exe: &Path) -> Result<(), String> {
        self.ui_restarts.lock().unwrap().push(exe.to_path_buf());
        Ok(())
    }
    fn uptime_secs(&self) -> f64 {
        1234.5
    }
}

struct Rig {
    dir: PathBuf,
    root: PathBuf,
    data: PathBuf,
    dm: DevMode,
    live: FakeLive,
    host: FakeHost,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn noise(n: usize, seed: u32) -> Vec<u8> {
    (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed.wrapping_mul(97)) >> 13) as u8).collect()
}

/// A program-like file and a version of it with a small change at `at`.
fn version(base: &[u8], at: usize, tag: u8) -> Vec<u8> {
    let mut v = base.to_vec();
    v[at..at + 64].fill(tag);
    v
}

fn write(p: &Path, b: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b.as_ref()).unwrap();
}

fn rig(tag: &str, stock: &[u8]) -> Rig {
    let dir = std::env::temp_dir().join(format!("iyakki-livecore-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (root, data, run) = (dir.join("root"), dir.join("data"), dir.join("run-live"));
    write(&root.join("usr/bin/iyakki"), stock);
    write(&root.join("usr/bin/iyakki-ui"), &noise(200_000, 9));
    write(&data.join("iyakki/root/current"), "n1\nsize=1\n");
    // the running program starts as the stock file (a copy: the real one is /proc/self/exe)
    let running = dir.join("running-core");
    write(&running, stock);
    let dm = DevMode::open(&data);
    let host = FakeHost { enabled: true, blocked: None, busy: None, running, dir: run, requests: Mutex::new(vec![]), ui: true, ui_running: Some(root.join("usr/bin/iyakki-ui")), ui_restarts: Mutex::new(vec![]), fail_request: false };
    Rig { dir, root, data, dm, live: FakeLive::default(), host }
}

impl Rig {
    fn env(&self, wide: bool) -> Env<'_> {
        Env { dm: &self.dm, live: &self.live, root: self.root.clone(), release: "VERSION=0.1.0-alpha.11\n".into(), wide, data_free: &|| 10 << 30 }
    }

    /// A delta pack for `path` against `old`, staged the way the routes do. Returns the manifest.
    fn staged(&self, id: &str, path: &str, old: &[u8], new: &[u8]) -> Manifest {
        let src = self.dir.join(format!("src-{id}"));
        let _ = std::fs::remove_dir_all(&src);
        let from = self.dir.join(format!("old-{id}"));
        write(&from, old);
        write(&src.join("files").join(path.trim_start_matches('/')), new);
        let o = Op { path: path.into(), action: Action::Replace, kind: Kind::File, mode: Some("0755".into()), uid: 0, gid: 0, size: 0, sha256: String::new(), link: None, delta: Some(DeltaSpec::default()) };
        let m = Manifest { format: FORMAT, id: id.into(), title: "t".into(), description: String::new(), created: String::new(), base: "*".into(), obsolete_from: None, ops: vec![o], pre: vec![], post: vec![], layer: None };
        std::fs::write(src.join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
        let pack = decode(&build_with(&src, Some(&from)).unwrap()).unwrap();
        let st = staging_dir(&self.data, id);
        let _ = std::fs::remove_dir_all(&st);
        std::fs::create_dir_all(&st).unwrap();
        for (i, b) in &pack.content {
            std::fs::write(st.join(staged_name(*i)), b).unwrap();
        }
        pack.manifest
    }

    fn push(&self, m: &Manifest) -> Result<serde_json::Value, String> {
        live::push(&self.env(true), &self.host, m, "laptop")
    }

    fn active(&self) -> Vec<String> {
        std::fs::read_to_string(patches_dir(&self.data).join("active")).unwrap_or_default().lines().map(String::from).collect()
    }

    fn requested(&self) -> Vec<PathBuf> {
        self.host.requests.lock().unwrap().clone()
    }
}

#[test]
fn the_same_id_pushes_again_without_the_live_already_refusal_and_runs_the_program_the_core_is_asked_for() {
    let stock = noise(300_000, 1);
    let r = rig("repeat", &stock);
    let a = version(&stock, 100_000, 0xaa);
    let b = version(&a, 200_000, 0xbb);
    // push 1: a delta against the file in the system (which is also the program that runs)
    let m1 = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    let v1 = r.push(&m1).unwrap();
    assert_eq!(v1["mode"], "live-core");
    assert_eq!(v1["program_sha256"], sha256_hex(&a));
    let asked = r.requested();
    assert_eq!(asked.len(), 1);
    assert_eq!(std::fs::read(&asked[0]).unwrap(), a, "the core is asked to run the made program");
    assert_eq!(std::fs::metadata(&asked[0]).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(r.active(), vec!["push-apps-core-a".to_string()], "kept for the next start, not yet THE copy");
    // the core restarted into `a`: the running program is the file it made; the file in the system is still the stock one
    let host2 = FakeHost { running: asked[0].clone(), requests: Mutex::new(vec![]), ..clone_host(&r.host) };
    // push 2 under the SAME id: a delta against the program that runs now, which is not the file in the root
    let m2 = r.staged("push-apps", CORE_PROGRAM_PATH, &a, &b);
    assert_eq!(std::fs::read(r.root.join("usr/bin/iyakki")).unwrap(), stock);
    let v2 = live::push(&r.env(true), &host2, &m2, "laptop").unwrap();
    assert_eq!(v2["program_sha256"], sha256_hex(&b));
    let asked2 = host2.requests.lock().unwrap().clone();
    assert_eq!(std::fs::read(&asked2[0]).unwrap(), b);
    assert_ne!(asked2[0], asked[0], "a new file, the running one is not overwritten");
    assert_eq!(asked2[0].file_name().unwrap(), "iyakki", "the process keeps the name of the program (the kernel names it after the file)");
    assert!(asked[0].exists(), "the program that still runs is kept");
    // the layer for the next start holds the newest program whole
    let layer = patches_dir(&r.data).join("push-apps-core-a/layer/usr/bin/iyakki");
    assert_eq!(std::fs::read(layer).unwrap(), b);
}

use std::os::unix::fs::PermissionsExt;
const CORE_PROGRAM_PATH: &str = "/usr/bin/iyakki";

fn clone_host(h: &FakeHost) -> FakeHost {
    FakeHost { enabled: h.enabled, blocked: h.blocked.clone(), busy: h.busy.clone(), running: h.running.clone(), dir: h.dir.clone(), requests: Mutex::new(vec![]), ui: h.ui, ui_running: h.ui_running.clone(), ui_restarts: Mutex::new(vec![]), fail_request: h.fail_request }
}

#[test]
fn the_copy_for_the_next_start_becomes_the_copy_after_the_health_report_and_a_rollback_drops_it() {
    let stock = noise(300_000, 2);
    let r = rig("commit", &stock);
    let a = version(&stock, 10_000, 1);
    let b = version(&a, 20_000, 2);
    // the plain push-apps patch (the old way) holds the program of the first push
    let first = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    let pack_dir = patches_dir(&r.data).join("push-apps");
    write(&pack_dir.join("layer/usr/bin/iyakki"), &a);
    std::fs::write(pack_dir.join(MANIFEST), serde_json::to_vec(&first).unwrap()).unwrap();
    std::fs::write(patches_dir(&r.data).join("active"), "push-apps\n").unwrap();
    // pushing b: kept as core-a, push-apps still active until the report
    let m = r.staged("push-apps", CORE_PROGRAM_PATH, &a, &b);
    // the base is the running program (a), not the file in the root (stock)
    let host = FakeHost { running: { let p = r.dir.join("running-a"); write(&p, &a); p }, ..clone_host(&r.host) };
    live::push(&r.env(true), &host, &m, "laptop").unwrap();
    assert_eq!(r.active(), vec!["push-apps-core-a".to_string(), "push-apps".to_string()]);
    let run_dir = host.dir();
    assert!(run_dir.join("pending.json").exists());
    // a rollback: the new copy goes, the old one is untouched
    assert_eq!(live::discard(&r.env(true), &run_dir).as_deref(), Some("push-apps-core-a"));
    assert_eq!(r.active(), vec!["push-apps".to_string()]);
    assert!(!patches_dir(&r.data).join("push-apps-core-a").exists());
    assert!(!run_dir.join("pending.json").exists());
    assert_eq!(live::discard(&r.env(true), &run_dir), None, "nothing pending, nothing to drop");
    // again (the pack is sent again: a push that went through used up its staging), and this time it came up healthy
    let m = r.staged("push-apps", CORE_PROGRAM_PATH, &a, &b);
    live::push(&r.env(true), &host, &m, "laptop").unwrap();
    assert_eq!(live::commit(&r.env(true), &run_dir).as_deref(), Some("push-apps-core-a"));
    assert_eq!(r.active(), vec!["push-apps-core-a".to_string()], "the older copy is gone");
    assert!(!patches_dir(&r.data).join("push-apps").exists());
    // after a restart the layer is in use ("booted"): the next push takes the other name, and the old one waits to be deleted at the next start
    write(&patches_dir(&r.data).join("booted"), b"push-apps-core-a\n");
    let c = version(&b, 30_000, 3);
    let m3 = r.staged("push-apps", CORE_PROGRAM_PATH, &b, &c);
    let host3 = FakeHost { running: { let p = r.dir.join("running-b"); write(&p, &b); p }, ..clone_host(&r.host) };
    live::push(&r.env(true), &host3, &m3, "laptop").unwrap();
    assert_eq!(r.active(), vec!["push-apps-core-b".to_string(), "push-apps-core-a".to_string()]);
    live::commit(&r.env(true), &run_dir).unwrap();
    assert_eq!(r.active(), vec!["push-apps-core-b".to_string()]);
    assert!(patches_dir(&r.data).join("push-apps-core-a").exists(), "the layer the system runs from is only marked, deleted at the next start");
}

#[test]
fn every_refusal_leaves_the_old_program_running_and_nothing_stored() {
    let stock = noise(300_000, 3);
    let r = rig("refuse", &stock);
    let a = version(&stock, 5_000, 7);
    let m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    let nothing = |r: &Rig| {
        assert!(r.requested().is_empty(), "no request was made");
        assert!(r.active().is_empty(), "nothing stored for the next start");
        assert!(!patches_dir(&r.data).join("push-apps-core-a").exists());
    };
    // the flag file is absent
    let off = FakeHost { enabled: false, ..clone_host(&r.host) };
    let e = live::push(&r.env(true), &off, &m, "laptop").unwrap_err();
    assert!(e.contains("live restart is off") && e.contains("live-enable"), "{e}");
    // the last live restart rolled back
    let blocked = FakeHost { blocked: Some("the last live restart did not come up and was rolled back".into()), ..clone_host(&r.host) };
    assert!(live::push(&r.env(true), &blocked, &m, "laptop").unwrap_err().contains("restart the device"));
    // a sign-in or a vault operation is half done
    let busy = FakeHost { busy: Some("a sign-in or a vault operation is half done: try again in a moment".into()), ..clone_host(&r.host) };
    assert!(live::push(&r.env(true), &busy, &m, "laptop").unwrap_err().contains("half done"));
    // a program that is not the core or the UI program
    let other = r.staged("push-apps", "/usr/bin/helper", &stock, &a);
    assert!(live::push(&r.env(true), &r.host, &other, "laptop").unwrap_err().contains("cannot be pushed without a restart"));
    // the core program is a PID 1 file: it needs the shell scope and its approval (`wide`), like every other way to change it
    assert!(live::push(&r.env(false), &r.host, &m, "laptop").unwrap_err().contains("outside the places"));
    // a delta against a program that neither the system nor the core holds
    let stranger = version(&stock, 77, 9);
    let wrong = r.staged("push-apps", CORE_PROGRAM_PATH, &stranger, &a);
    assert!(live::push(&r.env(true), &r.host, &wrong, "laptop").unwrap_err().contains("not the version this delta was made against"));
    // nothing was staged: the core is told to run a file that is not there
    let _ = std::fs::remove_dir_all(staging_dir(&r.data, "push-apps"));
    assert!(live::push(&r.env(true), &r.host, &m, "laptop").unwrap_err().contains("was not sent"));
    // the host cannot write the request: the stored copy and the made file are taken away again
    let m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    let failing = FakeHost { fail_request: true, ..clone_host(&r.host) };
    let e = live::push(&r.env(true), &failing, &m, "laptop").unwrap_err();
    assert!(e.contains("old program keeps running"), "{e}");
    nothing(&r);
    let left: Vec<_> = std::fs::read_dir(failing.dir()).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    assert!(left.iter().all(|n| n.starts_with("core-") || n == "pending.json" || n.starts_with('.')), "{left:?}");
    assert_eq!(std::fs::read(r.root.join("usr/bin/iyakki")).unwrap(), stock, "the file in the system never changed");
}

#[test]
fn a_busy_guard_blocks_a_restart_until_it_is_dropped() {
    // other tests of this program sign people in at the same time, so the count is compared with what it was, never with zero
    let before = iyakki_sec::livebusy::count();
    let g = live::busy();
    assert!(live::busy_now().unwrap().contains("half done"));
    assert_eq!(iyakki_sec::livebusy::count(), before + 1);
    drop(g);
    assert_eq!(iyakki_sec::livebusy::count(), before);
}

/// Every step of a sign-in holds the guard while it runs (F-SDK-762): the live restart waits for the opening of the vault, the sign-in itself, a
/// password change and a resume, not only for the unlock and the reset.
#[test]
fn sign_in_password_change_and_resume_each_hold_the_busy_guard_while_they_run() {
    let d = std::env::temp_dir().join(format!("iyakki-busy-steps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    struct Dead;
    impl iyakki_proxy::Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }
    let svc = crate::services::Services::open(&d.join("svc"), std::sync::Arc::new(Dead), std::sync::Arc::new(Dead)).expect("services");
    let steps: Vec<(&str, Box<dyn Fn()>)> = vec![
        ("on_login", Box::new(|| drop(svc.on_login("busyone", "correct horse battery", false)))),
        ("on_resume", Box::new(|| drop(svc.on_resume("busyone", false)))),
        ("on_password_change", Box::new(|| svc.on_password_change("busyone", "correct horse battery", "another long password"))),
        ("unlock_user_vault", Box::new(|| drop(svc.unlock_user_vault("busyone", "another long password")))),
        ("reset_user_vault", Box::new(|| drop(svc.reset_user_vault("busyone")))),
    ];
    for (name, step) in &steps {
        let taken = iyakki_sec::livebusy::taken();
        step();
        assert!(iyakki_sec::livebusy::taken() > taken, "{name} did not hold the busy guard");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_ui_program_is_restarted_by_the_core_alone_and_kept_for_the_next_start_at_once() {
    let stock = noise(300_000, 4);
    let r = rig("ui", &stock);
    let old_ui = noise(200_000, 9);
    let new_ui = version(&old_ui, 50_000, 5);
    let m = r.staged("push-apps", "/usr/bin/iyakki-ui", &old_ui, &new_ui);
    // the UI program is a normal path: the patch card is enough, no shell approval
    let v = live::push(&r.env(false), &r.host, &m, "laptop").unwrap();
    assert_eq!(v["mode"], "live-ui");
    let restarts = r.host.ui_restarts.lock().unwrap().clone();
    assert_eq!(restarts.len(), 1);
    assert_eq!(std::fs::read(&restarts[0]).unwrap(), new_ui);
    assert_eq!(restarts[0].file_name().unwrap(), "iyakki-ui", "the supervisor's child is named after the file: the core finds the UI program by that name");
    assert!(r.requested().is_empty(), "the core program was not touched: no restart of process 1");
    assert_eq!(r.active(), vec!["push-apps-ui-a".to_string()]);
    assert!(!r.host.dir().join("pending.json").exists(), "committed at once: there is no health report for this program");
    // UI as a thread of the core: nothing to restart, nothing stored
    let thread = FakeHost { ui: false, ..clone_host(&r.host) };
    let r2 = rig("ui-thread", &stock);
    let m2 = r2.staged("push-apps", "/usr/bin/iyakki-ui", &old_ui, &new_ui);
    let e = live::push(&r2.env(false), &thread, &m2, "laptop").unwrap_err();
    assert!(e.contains("iyakki.ui=thread"), "{e}");
    assert!(r2.active().is_empty());
}

#[test]
fn a_delta_against_the_program_that_runs_is_accepted_by_the_plan_only_where_live_restart_is_on() {
    let stock = noise(300_000, 5);
    let r = rig("plan", &stock);
    let a = version(&stock, 1_000, 3);
    let b = version(&a, 9_000, 4);
    let m = r.staged("push-apps", CORE_PROGRAM_PATH, &a, &b);
    // the running program is `a`; the file in the system is still `stock`
    write(&r.host.running, &a);
    let d = m.ops[0].delta.clone().unwrap();
    assert!(live::accepts_base_with(&r.env(true), &r.host, CORE_PROGRAM_PATH, &d));
    let off = FakeHost { enabled: false, ..clone_host(&r.host) };
    assert!(!live::accepts_base_with(&r.env(true), &off, CORE_PROGRAM_PATH, &d), "without the flag the plain rule stands");
    // the file in the system does not count here: plan has its own check for it
    let same = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    assert!(!live::accepts_base_with(&r.env(true), &r.host, CORE_PROGRAM_PATH, &same.ops[0].delta.clone().unwrap()));
}

#[test]
fn the_status_names_the_process_and_the_program_that_runs() {
    let stock = noise(120_000, 6);
    let r = rig("status", &stock);
    let s = live::status(&r.host);
    assert_eq!(s["enabled"], true);
    assert_eq!(s["pid"], std::process::id());
    assert_eq!(s["uptime_secs"], 1234.5);
    assert_eq!(s["program_sha256"], sha256_hex(&stock));
    assert!(s["build_note"].as_str().unwrap().starts_with("iyakki-build-note="));
    assert_eq!(s["ui_pid"], 4242);
    assert!(s["ui_program_sha256"].is_string());
}

#[test]
fn the_route_needs_the_update_scope_the_patch_card_and_the_core_must_have_live_restart() {
    use super::grants::ShellStatus;
    use super::scopes::Scope;
    use super::tests_adb as t;
    // two accounts: one holds the update scope, one does not
    let rg = t::rig("live-route");
    let adm = iyakki_sec::policy::Role::Admin.template();
    let weak = t::key("weak", "root", &[Scope::Install]);
    let strong = t::key("laptop", "root", &[Scope::Install, Scope::Update]);
    std::fs::create_dir_all(rg.dir.join("devmode")).unwrap();
    std::fs::write(rg.dir.join("devmode/keys.json"), serde_json::to_string(&vec![weak.clone(), strong.clone()]).unwrap()).unwrap();
    let code = |o: Option<super::api::Out>| o.unwrap().status;
    // the scope decides first
    assert_eq!(code(t::call(&rg, &weak, &adm, "POST", "/v1/dev/patch/live", &[("id", "push-apps")], b"")), 403, "no update scope");
    assert_eq!(code(t::call(&rg, &weak, &adm, "GET", "/v1/dev/patch/live/status", &[], b"")), 403);
    // the card next
    let o = t::call(&rg, &strong, &adm, "POST", "/v1/dev/patch/live", &[("id", "push-apps")], b"").unwrap();
    assert_eq!(o.status, 403);
    assert!(String::from_utf8_lossy(&o.body).contains("not approved"));
    // no root is granted: a patch card carries no root, a request for the shell as root still asks
    let laptop = rg.dm.keys().into_iter().find(|k| k.name == "laptop").unwrap();
    assert_eq!(rg.dm.grant_request(&laptop, "patch", false, 10, "live").unwrap(), ShellStatus::Pending);
    rg.dm.shell_approve(&adm, "root", "laptop", 10).unwrap();
    // with the card: a program without a host answers "no live restart" (404), nothing is applied
    let o = t::call(&rg, &strong, &adm, "POST", "/v1/dev/patch/live", &[("id", "push-apps")], b"").unwrap();
    assert!(o.status == 404 || o.status == 409, "{} {}", o.status, String::from_utf8_lossy(&o.body));
    // nothing was staged: even with a host the route says so and changes nothing
    live::set_host(Box::new(FakeHost { enabled: false, blocked: None, busy: None, running: PathBuf::from("/nonexistent"), dir: rg.dir.join("run-live"), requests: Mutex::new(vec![]), ui: false, ui_running: None, ui_restarts: Mutex::new(vec![]), fail_request: false }));
    let o = t::call(&rg, &strong, &adm, "POST", "/v1/dev/patch/live", &[("id", "push-apps")], b"").unwrap();
    assert_eq!(o.status, 409);
    assert!(String::from_utf8_lossy(&o.body).contains("no patch is being prepared"));
    let st = t::call(&rg, &strong, &adm, "GET", "/v1/dev/patch/live/status", &[], b"").unwrap();
    assert!(st.status == 200 || st.status == 404);
    // the refusals are in the activity log
    assert!(rg.dm.activity(20).iter().any(|a| a.action.contains("patch") && !a.ok));
}

// ---- layer versions on the live push (F-UPD-33, F-UPD-34, F-UPD-35) ------------------------------------------------------

use super::tests_layerver::{claim, full, image_records, put as put_text};
use iyakki_shared::layerhistory as lh;
use iyakki_shared::layerrecord as lr;

fn with_records(r: &Rig) {
    put_text(&r.root.join("etc/iyakki/layers.json"), &lr::write(&image_records()));
}

#[test]
fn a_live_push_built_against_another_base_record_is_refused_before_any_program_is_made_or_requested() {
    let stock = noise(300_000, 21);
    let r = rig("live-base", &stock);
    with_records(&r);
    let a = version(&stock, 100_000, 0xaa);
    let mut m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    let mut c = claim("core");
    c.base.as_mut().unwrap().commit = full("0ddba11");
    m.layer = Some(c);
    let e = r.push(&m).unwrap_err();
    assert!(e.contains("base record differs in the field commit") && e.contains("0ddba11"), "{e}");
    assert!(r.requested().is_empty(), "the core was not asked to run anything");
    assert!(r.active().is_empty(), "nothing was stored for the next start");
    assert!(!r.host.dir().join(".new-program").exists());
}

/// The daily loop of the lead (dev patch build ... --delta-from, then apply --live --shell; dev push-apps with no --record) carries no layer claim: with or
/// without a layer record on the device it is applied exactly as before, with no question and no new flag.
#[test]
fn a_live_push_with_no_layer_claim_is_applied_as_before_with_or_without_a_record_on_the_device() {
    for (tag, records, seed) in [("live-noclaim-norecord", false, 31u32), ("live-noclaim-record", true, 32u32)] {
        let stock = noise(300_000, seed);
        let r = rig(tag, &stock);
        if records {
            with_records(&r);
        }
        let a = version(&stock, 100_000, 0xaa);
        let m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
        assert!(m.layer.is_none());
        r.push(&m).unwrap_or_else(|e| panic!("{tag}: a push with no claim must go ahead as before: {e}"));
        assert!(!r.active().is_empty(), "{tag}: the program was stored for the next start");
    }
}

#[test]
fn a_live_push_of_the_core_program_with_a_record_for_another_layer_is_refused() {
    let stock = noise(300_000, 22);
    let r = rig("live-layer", &stock);
    with_records(&r);
    let a = version(&stock, 100_000, 0xaa);
    let mut m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    m.layer = Some(claim("ui"));
    let e = r.push(&m).unwrap_err();
    assert!(e.contains("core layer") && e.contains("layer ui"), "{e}");
}

#[test]
fn a_live_push_keeps_the_record_with_the_stored_copy_and_the_watchdog_names_the_version_it_went_back_to() {
    let stock = noise(300_000, 23);
    let r = rig("live-watchdog", &stock);
    with_records(&r);
    let a = version(&stock, 100_000, 0xaa);
    let mut m = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    m.layer = Some(claim("core"));
    r.push(&m).unwrap();
    let eff = effective_layers(&r.env(true)).unwrap();
    let core = eff.layers.iter().find(|l| l.layer == "core").unwrap();
    assert_eq!(core.version, "0.1.0-alpha.15");
    assert_eq!(core.via, lr::Via::Patch { name: "push-apps-core-a".into() });
    assert_eq!(core.previous.as_ref().unwrap().commit, full("1a2b3c4"));
    // the new program did not report healthy within 20 s: the copy goes, the old program comes back
    let run_dir = r.host.dir();
    assert_eq!(live::discard(&r.env(true), &run_dir).as_deref(), Some("push-apps-core-a"));
    let back = effective_layers(&r.env(true)).unwrap();
    assert_eq!(back.layers.iter().find(|l| l.layer == "core").unwrap().version, "0.1.0-alpha.14", "the record went back with the program");
    let note = rollback_note(&r.data).expect("the watchdog's rollback is remembered");
    assert!(note.contains("core went back to 0.1.0-alpha.14 @ 1a2b3c4") && note.contains("did not report healthy in 20 s"), "{note}");
    let h = lh::read(&history_path(&r.data)).unwrap();
    let kinds: Vec<(lh::Kind, String)> = lh::known(&h).iter().map(|e| (e.kind, e.by.clone())).collect();
    assert_eq!(kinds, vec![(lh::Kind::Changed, "laptop".to_string()), (lh::Kind::RolledBack, "watchdog".to_string())]);
}

#[test]
fn a_repeated_live_push_built_against_the_image_again_is_accepted_and_its_previous_is_the_image() {
    let stock = noise(300_000, 24);
    let r = rig("live-repeat", &stock);
    with_records(&r);
    let a = version(&stock, 100_000, 0xaa);
    let b = version(&a, 200_000, 0xbb);
    let mut m1 = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    m1.layer = Some(claim("core"));
    r.push(&m1).unwrap();
    let asked = r.requested();
    let host2 = FakeHost { running: asked[0].clone(), requests: Mutex::new(vec![]), ..clone_host(&r.host) };
    let mut m2 = r.staged("push-apps", CORE_PROGRAM_PATH, &a, &b);
    let mut c2 = claim("core");
    c2.record.sha256 = "e".repeat(64);
    m2.layer = Some(c2);
    live::push(&r.env(true), &host2, &m2, "laptop").expect("built against the same image again");
    let eff = effective_layers(&r.env(true)).unwrap();
    let core = eff.layers.iter().find(|l| l.layer == "core").unwrap();
    assert_eq!(core.sha256, "e".repeat(64));
    assert_eq!(core.previous.as_ref().unwrap().commit, full("1a2b3c4"), "the push it replaces is not the record to go back to");
}

/// Pushes with the running system started from both names (a start with a commit still pending), and with a name whose folder cannot be
/// cleared: the third push of a session failed on the device with "Directory not empty" (the new folder was renamed onto the old one).
#[test]
fn patch_live_a_name_in_use_by_the_start_or_stuck_is_skipped_and_never_renamed_onto() {
    let stock = noise(300_000, 4);
    let r = rig("patch-live-names", &stock);
    let a = version(&stock, 10_000, 1);
    let b = version(&a, 20_000, 2);
    let c = version(&b, 30_000, 3);
    let d = version(&c, 40_000, 4);
    let pd = patches_dir(&r.data);
    // red before: both names were started from, the old copy of `b` stays (marked, not deleted) and the rename onto it failed with ENOTEMPTY
    for n in ["push-apps-core-a", "push-apps-core-b"] {
        write(&pd.join(n).join("layer/usr/bin/iyakki"), &stock);
        let m = r.staged(n, CORE_PROGRAM_PATH, &stock, &a);
        std::fs::write(pd.join(n).join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
    }
    write(&pd.join("booted"), b"push-apps-core-a\npush-apps-core-b\n");
    write(&pd.join("active"), b"push-apps-core-b\npush-apps-core-a\n");
    let m1 = r.staged("push-apps", CORE_PROGRAM_PATH, &stock, &a);
    r.push(&m1).unwrap();
    assert_eq!(r.active()[0], "push-apps-core-c", "a third name, the two the system started from are not touched");
    assert_eq!(std::fs::read(pd.join("push-apps-core-c/layer/usr/bin/iyakki")).unwrap(), a);
    // a stuck folder (a file that cannot be removed) is skipped too
    let r2 = rig("patch-live-stuck", &stock);
    let pd2 = patches_dir(&r2.data);
    write(&pd2.join("push-apps-core-a/layer/usr/bin/iyakki"), &stock);
    let ma = r2.staged("push-apps-core-a", CORE_PROGRAM_PATH, &stock, &a);
    std::fs::write(pd2.join("push-apps-core-a").join(MANIFEST), serde_json::to_vec(&ma).unwrap()).unwrap();
    let stuck = pd2.join("push-apps-core-a/layer/usr/bin");
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o500)).unwrap();
    let cannot = std::fs::remove_file(stuck.join("iyakki")).is_err();
    let m2 = r2.staged("push-apps", CORE_PROGRAM_PATH, &stock, &b);
    let res = r2.push(&m2);
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o755)).unwrap();
    res.unwrap();
    if cannot {
        assert_eq!(r2.active()[0], "push-apps-core-b", "the stuck name is skipped, not renamed onto");
    }
    let _ = (c, d);
}
