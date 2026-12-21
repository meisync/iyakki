use super::*;
use crate::cameras::{Env, NoH264, NoUsb, VaultCamSecrets};
use iyakki_rtsp::fakeserver::{Config, FakeCamera};
use std::sync::Mutex;

const JPG: &[u8] = include_bytes!("../../iyakki-rtsp/tests/data/test-48x32.jpg");

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, _: &str, _: &Value) -> Result<String, String> {
        Err("no".into())
    }
    fn describe(&self, n: &str, _: &Value) -> String {
        n.into()
    }
}

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Rig {
    tools: CameraViewTools,
    svc: Arc<Services>,
    audit: Arc<Mutex<Vec<String>>>,
    dir: std::path::PathBuf,
}

fn rig(tag: &str, wait_ms: u64) -> Rig {
    rig_usb(tag, wait_ms, Arc::new(NoUsb))
}

fn rig_usb(tag: &str, wait_ms: u64, usb: Arc<dyn crate::cameras::UsbProvider>) -> Rig {
    let dir = std::fs::canonicalize(crate::testdir::unique("camtools", tag)).unwrap();
    let svc = Services::open(&dir.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    svc.on_login("amy", "amy-pass-123", false);
    let audit = Arc::new(Mutex::new(vec![]));
    let a2 = audit.clone();
    let env = Env {
        data: dir.join("data"),
        secrets: Arc::new(VaultCamSecrets(svc.clone())),
        people: Arc::new(|| vec!["amy".into(), "bob".into()]),
        usb,
        h264: Arc::new(NoH264),
        encode: Arc::new(|_, _, _| vec![0xFF, 0xD8, 0, 0, 0]),
        after_save: Arc::new(|_| {}),
        audit: Arc::new(move |u, e, d| a2.lock().unwrap().push(format!("{u}|{e}|{d}"))),
        backoff_ms: 30,
        idle: Duration::from_secs(5),
    };
    let hub = Arc::new(Hub::new(env));
    let who = Who { user: "amy".into(), manage: false, usb_ok: true, home: dir.join("home/amy"), may_write: Arc::new(|_| true) };
    let tools = CameraViewTools::new(Arc::new(NoTools), hub, who, svc.clone()).with_secret_wait(Duration::from_millis(wait_ms));
    Rig { tools, svc, audit, dir }
}

fn cfg(pw: Option<(&str, &str)>) -> Config {
    Config { user: pw.map(|(u, p)| (u.to_string(), p.to_string())), digest: true, frames: vec![JPG.to_vec()], interval_ms: 15, ..Default::default() }
}

#[test]
fn listing_is_free_and_everything_else_asks_and_snapshots_and_removals_never_get_a_standing_grant() {
    let r = rig("risk", 50);
    let defs = r.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!(risk("cameras_list"), Risk::Safe);
    for n in ["camera_snapshot", "cameras_add", "cameras_remove", "cameras_access"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    assert!(defs.iter().find(|d| d.spec.name == "cameras_list").unwrap().untrusted, "camera names and errors come from devices");
    assert!(r.tools.grant_blocker("camera_snapshot", &json!({"camera": "x"})).is_some());
    assert!(r.tools.grant_blocker("cameras_remove", &json!({"camera": "x"})).is_some());
    assert!(r.tools.grant_blocker("cameras_add", &json!({})).is_none());
    assert!(!r.tools.pre_approved("camera_snapshot") && !r.tools.approved_always("cameras_add"));
}

#[test]
fn a_password_can_never_pass_through_a_tool_neither_as_a_field_nor_inside_the_address() {
    let r = rig("pw", 50);
    for args in [json!({"name": "a", "address": "rtsp://h/x", "password": "hunter2"}), json!({"name": "a", "address": "rtsp://admin:hunter2@h/x"}), json!({"name": "a", "address": "rtsp://admin@h/x"}), json!({"name": "a", "address": "rtsp://h/x", "token": "t"})] {
        let e = r.tools.refusal("cameras_add", &args).expect("refused");
        assert!(!e.contains("hunter2"), "{e}");
    }
    assert!(r.tools.refusal("cameras_add", &json!({"name": "a", "address": "rtsp://h/x", "user": "admin", "password": true})).is_none());
    assert!(r.tools.refusal("cameras_add", &json!({"name": "a"})).is_some());
    assert!(r.tools.refusal("cameras_add", &json!({"name": "a", "address": "ftp://h"})).is_some());
    assert!(r.tools.refusal("camera_snapshot", &json!({})).is_some());
    let card = r.tools.preview("cameras_add", &json!({"name": "Door", "address": "rtsp://10.0.0.5/live", "user": "admin", "password": true, "allowed": ["bob"]})).unwrap();
    assert!(card.contains("masked form") && card.contains("bob") && !card.contains("hunter2"));
}

#[test]
fn adding_with_a_password_opens_the_masked_form_and_the_assistant_only_learns_it_was_stored() {
    let cam = FakeCamera::rtsp(cfg(Some(("admin", "s3cret"))));
    let r = rig("add", 5000);
    let svc = r.svc.clone();
    // the person answers the masked form while the tool waits
    let answerer = std::thread::spawn(move || {
        let t = Instant::now();
        loop {
            if let Some(req) = svc.secret_requests.pending("amy").first().cloned() {
                assert!(req.purpose.contains("Front door") && req.kind == "password");
                svc.answer_secret_request("amy", &req.id, "cam.front", "s3cret").unwrap();
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "no secret request appeared");
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let out = r.tools.call("cameras_add", &json!({"name": "Front door", "address": format!("rtsp://127.0.0.1:{}/live", cam.port), "user": "admin", "password": true})).unwrap();
    answerer.join().unwrap();
    assert!(out.contains("stored in the person's vault") && !out.contains("s3cret"), "{out}");
    assert_eq!(&*r.svc.user_get("amy", "cam.front").unwrap(), "s3cret");
    let record = std::fs::read_to_string(r.dir.join("data/cameras/cameras.json")).unwrap();
    assert!(!record.contains("s3cret") && record.contains("\"secret\": \"cam.front\""), "{record}");
    // the stream signs in with that password: snapshot works (asks happen in the agent loop; the call itself saves one picture)
    let snap = r.tools.call("camera_snapshot", &json!({"camera": "Front door"})).unwrap();
    assert!(snap.contains("IMAGE: ") && snap.contains("/Pictures/camera-front-door-"), "{snap}");
    let list = r.tools.call("cameras_list", &json!({})).unwrap();
    assert!(list.contains("Front door") && list.contains(&format!("rtsp://127.0.0.1:{}/live", cam.port)) && !list.contains("s3cret") && !list.contains("admin:"), "{list}");
    assert!(r.audit.lock().unwrap().iter().all(|l| !l.contains("s3cret")));
    r.tools.hub.stop_all();
}

#[test]
fn cancelling_the_form_or_a_locked_vault_keeps_the_camera_without_a_password_and_says_so() {
    let r = rig("cancel", 5000);
    let svc = r.svc.clone();
    let canceller = std::thread::spawn(move || {
        let t = Instant::now();
        loop {
            if let Some(req) = svc.secret_requests.pending("amy").first().cloned() {
                svc.cancel_secret_request("amy", &req.id).unwrap();
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let out = r.tools.call("cameras_add", &json!({"name": "A", "address": "rtsp://127.0.0.1:1/x", "password": true})).unwrap();
    canceller.join().unwrap();
    assert!(out.contains("chose not to store"), "{out}");
    // no answer in time
    let r2 = rig("timeout", 60);
    let out = r2.tools.call("cameras_add", &json!({"name": "B", "address": "rtsp://127.0.0.1:1/x", "password": true})).unwrap();
    assert!(out.contains("No password was entered in time"), "{out}");
    // a locked vault
    let r3 = rig("locked", 60);
    r3.svc.on_logout("amy", false);
    let out = r3.tools.call("cameras_add", &json!({"name": "C", "address": "rtsp://127.0.0.1:1/x", "password": true})).unwrap();
    assert!(out.contains("NOT stored") && out.contains("vault is locked"), "{out}");
}

#[test]
fn removing_and_sharing_work_by_name_and_respect_ownership() {
    let r = rig("share", 50);
    r.tools.call("cameras_add", &json!({"name": "Yard", "address": "rtsp://127.0.0.1:1/y"})).unwrap();
    let out = r.tools.call("cameras_access", &json!({"camera": "yard", "people": ["bob"]})).unwrap();
    assert!(out.contains("you and bob"));
    assert!(r.tools.call("cameras_access", &json!({"camera": "Yard", "people": ["nobody"]})).unwrap_err().contains("no account"));
    assert!(r.tools.call("cameras_list", &json!({})).unwrap().contains("also watched by bob"));
    let card = r.tools.preview("cameras_remove", &json!({"camera": "Yard"})).unwrap();
    assert!(card.contains("REMOVE") && card.contains("rtsp://127.0.0.1:1/y"));
    r.tools.call("cameras_remove", &json!({"camera": "Yard"})).unwrap();
    assert!(r.tools.call("cameras_list", &json!({})).unwrap().starts_with("No cameras"));
    assert!(r.tools.call("camera_snapshot", &json!({"camera": "Yard"})).unwrap_err().contains("no camera called"));
}

// ------------------------------------------------------------------------------------------------ recording (F-CAM-03)

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn rec_env(secrets: Arc<dyn crate::cameras::CamSecrets>) -> crate::camrec::RecEnv {
    crate::camrec::RecEnv {
        source: Arc::new(crate::camrec::NetSource(secrets)),
        free_space: Arc::new(|_| Some(500_000 * 1024 * 1024)),
        now_ms: Arc::new(now_ms),
        zone: Arc::new(crate::clock::Zone::utc),
        on_active: Arc::new(|_| {}),
        segment_ms: 150,
        retention_every: Duration::from_secs(3600),
        backoff_ms: 20,
        retry_after: Duration::from_millis(60),
    }
}

fn rec_rig(tag: &str) -> (Rig, Arc<crate::camrec::Recorder>, FakeCamera, String) {
    let cam = FakeCamera::rtsp(cfg(Some(("admin", "s3cret"))));
    let r = rig(tag, 50);
    let rec = Arc::new(crate::camrec::Recorder::new(r.tools.hub.clone(), rec_env(Arc::new(VaultCamSecrets(r.svc.clone())))));
    let Rig { tools, svc, audit, dir } = r;
    let tools = tools.with_recorder(rec.clone());
    let r = Rig { tools, svc, audit, dir };
    let id = r.tools.hub.save(&amy_who(&r), None, &crate::cameras::NewSpec { name: "Front door".into(), address: format!("rtsp://127.0.0.1:{}/live", cam.port), user: "admin".into(), allowed: vec!["bob".into()] }, Some("s3cret")).unwrap();
    (r, rec, cam, id)
}

fn amy_who(r: &Rig) -> Who {
    Who { user: "amy".into(), manage: false, usb_ok: true, home: r.dir.join("home/amy"), may_write: Arc::new(|_| true) }
}

#[test]
fn the_recording_tools_exist_only_with_a_recorder_and_the_right_ones_ask_every_time() {
    let r = rig("rec-defs", 50);
    assert!(!r.tools.defs().iter().any(|d| d.spec.name.starts_with("camera_recording") || d.spec.name == "camera_export"), "no recorder, no recording tools");
    let (r, _rec, _cam, _id) = rec_rig("rec-defs2");
    let defs = r.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
    assert_eq!((risk("camera_recording_status"), risk("camera_recordings_list")), (Risk::Safe, Risk::Safe));
    assert_eq!((risk("camera_recording_set"), risk("camera_export")), (Risk::Ask, Risk::Ask));
    for n in ["camera_recording_set", "camera_export"] {
        assert!(r.tools.grant_blocker(n, &json!({"camera": "x"})).is_some(), "{n}: no standing grant");
        assert!(!r.tools.pre_approved(n) && !r.tools.approved_always(n));
    }
    // turning recording ON and exporting are hard asks (Auto mode does not skip them); turning it OFF is not
    assert!(crate::agent::hard_ask("camera_recording_set", &json!({"camera": "x", "mode": "continuous"})).is_some());
    assert!(crate::agent::hard_ask("camera_recording_set", &json!({"camera": "x", "mode": "schedule", "windows": ["daily 22:00-06:00"]})).is_some());
    assert!(crate::agent::hard_ask("camera_recording_set", &json!({"camera": "x", "mode": "off"})).is_none());
    assert!(crate::agent::hard_ask("camera_export", &json!({"camera": "x", "from": "a", "to": "b"})).is_some());
    assert!(PROMPT_RULE.contains("camera_recording_set") && PROMPT_RULE.contains("lost"));
}

#[test]
fn bad_recording_requests_are_refused_before_asking() {
    let (r, _rec, _cam, _id) = rec_rig("rec-bad");
    for args in [json!({"camera": "Front door"}), json!({"camera": "Front door", "mode": "sometimes"}), json!({"camera": "Front door", "mode": "schedule", "windows": ["whenever"]}), json!({"camera": "Front door", "max_days": -3}), json!({"camera": "Front door", "max_gb": "lots"}), json!({"camera": "Front door", "password": "x", "mode": "off"})] {
        assert!(r.tools.refusal("camera_recording_set", &args).is_some(), "{args}");
    }
    assert!(r.tools.refusal("camera_export", &json!({"camera": "Front door", "from": "2026-11-08 10:00"})).is_some());
    assert!(r.tools.refusal("camera_recording_set", &json!({"camera": "Front door", "mode": "off"})).is_none());
    assert!(r.tools.refusal("camera_recording_set", &json!({"camera": "Front door", "windows": ["mon-fri 08:00-18:00"], "max_gb": 2.5, "max_days": 7})).is_none());
}

#[test]
fn the_card_for_turning_recording_on_says_what_is_stored_where_and_what_losing_the_vault_means() {
    let (r, rec, _cam, id) = rec_rig("rec-card");
    let card = r.tools.preview("camera_recording_set", &json!({"camera": "Front door", "mode": "continuous", "max_days": 5, "max_gb": 2})).unwrap();
    for must in ["START RECORDING", "Front door", "encrypted", "vault", "red REC", "one click", "5 days", "2.0 GB", "lose your vault"] {
        assert!(card.contains(must), "{must}: {card}");
    }
    let card = r.tools.preview("camera_recording_set", &json!({"camera": "Front door", "mode": "schedule", "windows": ["mon-fri 08:00-18:00"]})).unwrap();
    assert!(card.contains("only during weekdays 08:00-18:00"), "{card}");
    assert!(r.tools.preview("camera_recording_set", &json!({"camera": "Front door", "mode": "off"})).unwrap().contains("TURN OFF"));
    assert!(r.tools.describe("camera_recording_set", &json!({"camera": "Front door", "mode": "continuous"})).contains("START RECORDING"));
    // nothing was changed by looking at cards
    assert_eq!(rec.settings_of(&id).mode, crate::camrec::Mode::Off);
}

#[test]
fn recording_by_chat_end_to_end_status_set_list_export_and_stop() {
    let (r, rec, _cam, id) = rec_rig("rec-e2e");
    let st = r.tools.call("camera_recording_status", &json!({})).unwrap();
    assert!(st.contains("Front door") && st.contains("not recording") && st.contains("mode off") && st.contains("lose your vault"), "{st}");
    let out = r.tools.call("camera_recording_set", &json!({"camera": "Front door", "mode": "continuous", "max_days": 3, "max_gb": 1})).unwrap();
    assert!(out.contains("Recording is ON") && out.contains("REC sign") && out.contains("Kept 3 days"), "{out}");
    assert!(rec.recording(&id));
    let t = Instant::now();
    while rec.status(&amy_who(&r), &id).unwrap().segments < 1 {
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", rec.status(&amy_who(&r), &id).unwrap().state);
        std::thread::sleep(Duration::from_millis(30));
    }
    let st = r.tools.call("camera_recording_status", &json!({"camera": "Front door"})).unwrap();
    assert!(st.contains("stored:") && st.contains("keeps 3 days"), "{st}");
    let list = r.tools.call("camera_recordings_list", &json!({"camera": "front door"})).unwrap();
    assert!(list.contains("pictures") && list.contains("recorded"), "{list}");
    // export the recorded range
    let days = rec.days(&amy_who(&r), &id).unwrap();
    let (a, b) = days[0].spans[0];
    let args = json!({"camera": "Front door", "from": rec.time_text(a), "to": rec.time_text(b + 1000)});
    let card = r.tools.preview("camera_export", &args).unwrap();
    assert!(card.contains("EXPORT") && card.contains("NOT encrypted"), "{card}");
    let out = r.tools.call("camera_export", &args).unwrap();
    assert!(out.contains("Exported") && out.contains("/Pictures/camera-front-door-"), "{out}");
    let folder = std::path::PathBuf::from(out.split(" to ").nth(1).unwrap().split(". ").next().unwrap().trim_end_matches('.'));
    assert!(std::fs::read(folder.join("frame-000001.jpg")).unwrap().starts_with(&[0xFF, 0xD8]));
    // one call stops it
    let out = r.tools.call("camera_recording_set", &json!({"camera": "Front door", "mode": "off"})).unwrap();
    assert!(out.contains("Recording is OFF"), "{out}");
    assert!(!rec.recording(&id));
    // the log has all of it, without the camera's password
    let log = serde_json::to_string(&rec.audit(&amy_who(&r), &id, 100).unwrap()).unwrap();
    for ev in ["recording.start", "recording.setting", "export", "recording.stop"] {
        assert!(log.contains(ev), "{ev}: {log}");
    }
    assert!(!log.contains("s3cret"));
    rec.shutdown();
    r.tools.hub.stop_all();
}

#[test]
fn a_person_the_camera_is_shared_with_can_see_that_it_records_but_cannot_turn_it_on_list_or_export() {
    let (r, rec, _cam, id) = rec_rig("rec-bob");
    r.tools.call("camera_recording_set", &json!({"camera": "Front door", "mode": "continuous"})).unwrap();
    let bob = Who { user: "bob".into(), manage: false, usb_ok: false, home: r.dir.join("home/bob"), may_write: Arc::new(|_| true) };
    let tools = CameraViewTools::new(Arc::new(NoTools), r.tools.hub.clone(), bob, r.svc.clone()).with_recorder(rec.clone());
    let st = tools.call("camera_recording_status", &json!({})).unwrap();
    assert!(st.contains("recording") && st.contains("owner amy") && !st.contains("stored:"), "{st}");
    assert!(tools.call("camera_recording_set", &json!({"camera": "Front door", "mode": "off"})).is_err(), "not even to switch it off");
    assert!(tools.call("camera_recordings_list", &json!({"camera": "Front door"})).unwrap_err().contains("only the person who added"));
    assert!(tools.call("camera_export", &json!({"camera": "Front door", "from": "2026-01-01 00:00", "to": "2026-01-02 00:00"})).unwrap_err().contains("only the person who added"));
    assert!(rec.recording(&id), "bob changed nothing");
    r.tools.call("camera_recording_set", &json!({"camera": "Front door", "mode": "off"})).unwrap();
    rec.shutdown();
    r.tools.hub.stop_all();
}

#[test]
fn only_an_administrator_changes_the_limits_for_all_cameras_and_the_floor_has_a_minimum() {
    let (r, rec, _cam, _id) = rec_rig("rec-limits");
    assert_eq!(r.tools.defs().iter().find(|d| d.spec.name == "camera_recording_limits").unwrap().risk, Risk::Ask);
    assert!(r.tools.grant_blocker("camera_recording_limits", &json!({})).is_some());
    assert!(r.tools.refusal("camera_recording_limits", &json!({})).is_some());
    assert!(r.tools.refusal("camera_recording_limits", &json!({"total_max_gb": "all"})).is_some());
    let e = r.tools.call("camera_recording_limits", &json!({"total_max_gb": 50})).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    let root = Who { user: "root".into(), manage: true, usb_ok: false, home: r.dir.join("home/root"), may_write: Arc::new(|_| true) };
    let t = CameraViewTools::new(Arc::new(NoTools), r.tools.hub.clone(), root, r.svc.clone()).with_recorder(rec.clone());
    let card = t.preview("camera_recording_limits", &json!({"total_max_gb": 50, "min_free_gb": 2})).unwrap();
    assert!(card.contains("50.0 GB") && card.contains("stops below 2.0 GB"), "{card}");
    let out = t.call("camera_recording_limits", &json!({"total_max_gb": 50, "min_free_gb": 2})).unwrap();
    assert!(out.contains("51200 MB") && out.contains("2048 MB"), "{out}");
    assert_eq!(rec.policy().total_max_mb, 51_200);
    let e = t.call("camera_recording_limits", &json!({"min_free_gb": 0.1})).unwrap_err();
    assert!(e.contains("floor"), "{e}");
    r.tools.hub.stop_all();
}

// ------------------------------------------------------------------------------------------------ motion watching (F-CAM-04)

mod motion_tests {
    use super::*;
    use crate::camdetect::watch::{MotionEnv, MotionService};
    use std::sync::atomic::{AtomicU64, Ordering};

    const T0: u64 = 1_700_000_000_000;
    const W: u32 = 160;
    const H: u32 = 120;

    struct M {
        r: Rig,
        motion: Arc<MotionService>,
        now: Arc<AtomicU64>,
        id: String,
    }

    fn motion_rig(tag: &str) -> M {
        let r = rig(tag, 50);
        let now = Arc::new(AtomicU64::new(T0));
        let n2 = now.clone();
        let motion = Arc::new(MotionService::new(
            r.tools.hub.clone(),
            MotionEnv {
                now_ms: Arc::new(move || n2.load(Ordering::SeqCst)),
                zone: Arc::new(crate::clock::Zone::utc),
                recording: Arc::new(|_| false),
                on_active: Arc::new(|_| {}),
                key_every: Duration::ZERO,
                retention_every: Duration::from_secs(3600),
            },
        ));
        let Rig { tools, svc, audit, dir } = r;
        let tools = tools.with_motion(motion.clone());
        let r = Rig { tools, svc, audit, dir };
        let id = r.tools.hub.save(&amy_who(&r), None, &crate::cameras::NewSpec { name: "Front door".into(), address: "rtsp://127.0.0.1:9/live".into(), user: "admin".into(), allowed: vec!["bob".into()] }, Some("s3cret")).unwrap();
        M { r, motion, now, id }
    }

    fn frame(rect: Option<(u32, u32)>) -> Vec<u8> {
        let mut v = vec![255u8; (W * H * 4) as usize];
        for y in 0..H {
            for x in 0..W {
                let base = 60 + (80 * x / W) + (40 * y / H) + if ((x / 10) + (y / 10)) % 2 == 0 { 25 } else { 0 };
                let o = ((y * W + x) * 4) as usize;
                v[o..o + 3].fill(base as u8);
            }
        }
        if let Some((rx, ry)) = rect {
            for y in ry..(ry + 20).min(H) {
                for x in rx..(rx + 20).min(W) {
                    let o = ((y * W + x) * 4) as usize;
                    v[o..o + 3].fill(250);
                }
            }
        }
        v
    }

    impl M {
        fn feed(&self, f: &[u8]) {
            self.now.fetch_add(200, Ordering::SeqCst);
            self.motion.process(&self.id, W, H, f);
        }
        fn walk(&self) {
            for _ in 0..20 {
                self.feed(&frame(None));
            }
            for k in 0..16u32 {
                self.feed(&frame(Some((10 + k * 5, 80))));
            }
            for _ in 0..30 {
                self.feed(&frame(None));
            }
        }
    }

    #[test]
    fn the_motion_tools_exist_only_with_a_motion_service_and_the_right_ones_ask_every_time() {
        let r = rig("mo-defs", 50);
        assert!(!r.tools.defs().iter().any(|d| d.spec.name.starts_with("camera_motion") || d.spec.name == "camera_zone_set" || d.spec.name == "camera_events_list"));
        let m = motion_rig("mo-defs2");
        let defs = m.r.tools.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
        assert_eq!((risk("camera_motion_status"), risk("camera_events_list")), (Risk::Safe, Risk::Safe));
        assert_eq!((risk("camera_motion_set"), risk("camera_zone_set")), (Risk::Ask, Risk::Ask));
        for n in ["camera_motion_set", "camera_zone_set"] {
            assert!(m.r.tools.grant_blocker(n, &json!({"camera": "x"})).is_some(), "{n}: no standing grant");
            assert!(!m.r.tools.pre_approved(n) && !m.r.tools.approved_always(n));
        }
        for n in ["camera_motion_status", "camera_events_list"] {
            assert!(defs.iter().find(|d| d.spec.name == n).unwrap().untrusted, "{n}: names come from devices and people");
        }
        // turning watching on is a hard ask (Auto mode does not skip it); turning it off and the other changes are not
        for mode in ["watched", "always"] {
            assert!(crate::agent::hard_ask("camera_motion_set", &json!({"camera": "x", "mode": mode})).is_some(), "{mode}");
        }
        assert!(crate::agent::hard_ask("camera_motion_set", &json!({"camera": "x", "mode": "off"})).is_none());
        assert!(crate::agent::hard_ask("camera_motion_set", &json!({"camera": "x", "sensitivity": 7})).is_none());
        for n in ["camera_motion_status", "camera_motion_set", "camera_events_list", "camera_zone_set"] {
            assert!(TOOLS.contains(&n) && MOTION_RULE.contains(n), "{n}");
        }
        assert!(MOTION_RULE.contains("NO person detector"));
    }

    #[test]
    fn bad_motion_requests_are_refused_before_asking() {
        let m = motion_rig("mo-bad");
        let t = &m.r.tools;
        for (name, args) in [
            ("camera_motion_set", json!({"camera": "Front door"})),
            ("camera_motion_set", json!({"camera": "Front door", "mode": "sometimes"})),
            ("camera_motion_set", json!({"camera": "Front door", "sensitivity": 11})),
            ("camera_motion_set", json!({"camera": "Front door", "alerts_enabled": "yes"})),
            ("camera_motion_set", json!({"mode": "off"})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "mask", "name": "x"})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "wall", "name": "x", "rect": [0.1, 0.1, 0.5, 0.5]})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "mask", "name": "x", "rect": [0.1, 0.1, 0.5]})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "mask", "name": "x", "points": [[0.1, 0.1], [0.9, 0.9], [0.9, 0.1], [0.1, 0.9]]})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "mask", "name": "x", "points": [[0.1, 0.1], [0.5, 0.5]]})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "mask", "name": "x", "points": [[0.1, 1.5], [0.5, 0.5], [0.2, 0.9]]})),
            ("camera_zone_set", json!({"camera": "Front door", "kind": "zone", "name": "x", "rect": [0.1, 0.1, 0.5, 0.5], "sensitivity": 0})),
        ] {
            assert!(t.refusal(name, &args).is_some(), "{name} {args}");
        }
        assert!(t.refusal("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "x", "rect": [0.1, 0.1, 0.5, 0.5]})).is_none());
        assert!(t.refusal("camera_zone_set", &json!({"camera": "Front door", "kind": "zone", "name": "x", "action": "remove"})).is_none());
        // the assistant cannot watch this computer's own camera
        assert!(t.call("camera_motion_set", &json!({"camera": "usb:video0", "mode": "always"})).is_err());
    }

    #[test]
    fn the_cards_say_what_is_analysed_what_is_stored_and_that_a_red_sign_shows() {
        let m = motion_rig("mo-card");
        let t = &m.r.tools;
        let on = t.preview("camera_motion_set", &json!({"camera": "Front door", "mode": "always", "alerts_enabled": true, "quiet_hours": "22:00-06:30"})).unwrap();
        for want in ["START WATCHING", "Front door", "ALL THE TIME", "nothing leaves it", "red sign", "encrypted", "key in your vault", "no person detector", "quiet hours 22:00-06:30"] {
            assert!(on.contains(want), "{want}: {on}");
        }
        let off = t.preview("camera_motion_set", &json!({"camera": "Front door", "mode": "off"})).unwrap();
        assert!(off.contains("TURN OFF") && !off.contains("START"));
        let watched = t.preview("camera_motion_set", &json!({"camera": "Front door", "mode": "watched"})).unwrap();
        assert!(watched.contains("only while its picture is on a screen or it is being recorded"));
        let mask = t.preview("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "Street", "rect": [0.5, 0.0, 1.0, 0.5]})).unwrap();
        assert!(mask.contains("PRIVACY MASK") && mask.contains("Street") && mask.contains("4 corners"), "{mask}");
        let store = t.preview("camera_motion_set", &json!({"camera": "Front door", "mask_storage": false})).unwrap();
        assert!(store.contains("STOP blacking out"), "{store}");
        assert!(t.describe("camera_motion_set", &json!({"camera": "Front door", "mode": "always"})).starts_with("START WATCHING"));
    }

    #[test]
    fn motion_by_chat_end_to_end_zones_masks_watch_events_and_status() {
        let m = motion_rig("mo-e2e");
        let t = &m.r.tools;
        // nothing is watched until the owner says so
        let st = t.call("camera_motion_status", &json!({})).unwrap();
        assert!(st.contains("Front door") && st.contains("off"), "{st}");
        assert!(t.call("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "Street", "rect": [0.5, 0.0, 1.0, 0.4]})).unwrap().contains("privacy mask"));
        assert!(t.call("camera_zone_set", &json!({"camera": "Front door", "kind": "zone", "name": "Porch", "points": [[0.0, 0.3], [1.0, 0.3], [1.0, 1.0], [0.0, 1.0]], "sensitivity": 6})).unwrap().contains("the zone"));
        let on = t.call("camera_motion_set", &json!({"camera": "Front door", "mode": "always", "alerts_enabled": true, "alerts_max_per_hour": 3})).unwrap();
        assert!(on.contains("ON") && on.contains("red sign") && on.contains("cannot tell a person"), "{on}");
        m.walk();
        let list = t.call("camera_events_list", &json!({"camera": "Front door", "hours": 1})).unwrap();
        assert!(list.contains("1 motion event") && list.contains("Porch") && list.contains("strength"), "{list}");
        assert!(!list.contains("person detector said"), "no guess: {list}");
        let none = t.call("camera_events_list", &json!({"camera": "Front door", "day": "2001-01-01"})).unwrap();
        assert!(none.contains("No motion events"), "{none}");
        let st = t.call("camera_motion_status", &json!({"camera": "Front door"})).unwrap();
        assert!(st.contains("Watching all the time") && st.contains("Porch") && st.contains("Street") && st.contains("Alerts: on, at most 3 an hour") && st.contains("Person detection is not available"), "{st}");
        // removing a shape, and the camera audit trail
        assert!(t.call("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "street", "action": "remove"})).unwrap().contains("Removed"));
        assert!(t.call("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "street", "action": "remove"})).is_err());
        let log = std::fs::read_to_string(m.r.dir.join("data/cameras/recordings").join(&m.id).join("audit.log")).unwrap();
        assert!(log.contains("motion.shape") && log.contains("motion.setting") && log.contains("motion.start"));
        // the person it is shared with: sees that it is watched, nothing else, and cannot turn anything
        let bob = Who { user: "bob".into(), manage: false, usb_ok: false, home: m.r.dir.join("home/bob"), may_write: Arc::new(|_| true) };
        let bt = CameraViewTools::new(Arc::new(NoTools), t.hub.clone(), bob, m.r.svc.clone()).with_motion(m.motion.clone());
        let st = bt.call("camera_motion_status", &json!({"camera": "Front door"})).unwrap();
        assert!(st.contains("Watching all the time") && !st.contains("Porch") && st.contains("only the owner sees the details"), "{st}");
        assert!(bt.call("camera_events_list", &json!({"camera": "Front door"})).unwrap_err().contains("only the person who added"));
        assert!(bt.call("camera_motion_set", &json!({"camera": "Front door", "mode": "off"})).is_err(), "only the owner (or an administrator) can switch it off");
        assert!(bt.call("camera_zone_set", &json!({"camera": "Front door", "kind": "mask", "name": "x", "rect": [0.1, 0.1, 0.5, 0.5]})).is_err());
        // off again
        assert!(t.call("camera_motion_set", &json!({"camera": "Front door", "mode": "off"})).unwrap().contains("OFF"));
        m.motion.shutdown();
        t.hub.stop_all();
    }
}

struct OneWebcam;
impl crate::cameras::UsbProvider for OneWebcam {
    fn list(&self) -> Vec<crate::cameras::UsbCam> {
        vec![crate::cameras::UsbCam { id: "video0".into(), name: "HD Webcam".into(), builtin: false }]
    }
    fn open(&self, _: &str) -> Result<Box<dyn crate::cameras::Feed>, crate::cameras::FeedErr> {
        Err(crate::cameras::FeedErr::Lost("not opened in this test".into()))
    }
}

/// A USB camera whose opens and releases are counted: the red "in use" sign of the shell follows the device being open.
struct CountingUsb {
    opened: Arc<std::sync::atomic::AtomicUsize>,
    open_now: Arc<std::sync::atomic::AtomicIsize>,
}

struct CountingFeed(Arc<std::sync::atomic::AtomicIsize>);

impl Drop for CountingFeed {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl crate::cameras::Feed for CountingFeed {
    fn next(&mut self) -> Result<crate::cameras::Picture, crate::cameras::FeedErr> {
        std::thread::sleep(Duration::from_millis(10));
        Ok(crate::cameras::Picture::Jpeg(JPG.to_vec()))
    }
}

impl crate::cameras::UsbProvider for CountingUsb {
    fn list(&self) -> Vec<crate::cameras::UsbCam> {
        vec![crate::cameras::UsbCam { id: "usb:video0".into(), name: "Built-in camera".into(), builtin: true }]
    }
    fn open(&self, _: &str) -> Result<Box<dyn crate::cameras::Feed>, crate::cameras::FeedErr> {
        self.opened.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.open_now.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Box::new(CountingFeed(self.open_now.clone())))
    }
}

#[test]
fn the_card_for_a_snapshot_from_this_computers_camera_says_a_red_sign_shows_and_one_for_a_network_camera_does_not() {
    let cam = FakeCamera::rtsp(cfg(None));
    let r = rig_usb("usbcard", 50, Arc::new(OneWebcam));
    let amy = Who { user: "amy".into(), manage: false, usb_ok: true, home: r.dir.join("home/amy"), may_write: Arc::new(|_| true) };
    let id = r.tools.hub.save(&amy, None, &crate::cameras::NewSpec { name: "Porch".into(), address: format!("rtsp://127.0.0.1:{}/live", cam.port), user: String::new(), allowed: vec![] }, None).unwrap();
    let usb = r.tools.preview("camera_snapshot", &json!({"camera": "HD Webcam"})).expect("a card for the USB camera");
    assert!(usb.contains("HD Webcam") && usb.contains("red sign shows"), "{usb}");
    let net = r.tools.preview("camera_snapshot", &json!({"camera": id})).expect("a card for the network camera");
    assert!(net.contains("Porch") && !net.contains("red sign"), "{net}");
}

#[test]
fn a_usb_snapshot_says_on_its_card_that_the_red_sign_shows_and_the_camera_is_open_only_while_it_works() {
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
    let dir = std::fs::canonicalize(crate::testdir::unique("camtools", "usbsign")).unwrap();
    let svc = Services::open(&dir.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    svc.on_login("amy", "amy-pass-123", false);
    let (opened, open_now) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicIsize::new(0)));
    let env = Env {
        data: dir.join("data"),
        secrets: Arc::new(VaultCamSecrets(svc.clone())),
        people: Arc::new(|| vec!["amy".into()]),
        usb: Arc::new(CountingUsb { opened: opened.clone(), open_now: open_now.clone() }),
        h264: Arc::new(NoH264),
        encode: Arc::new(|_, _, _| vec![0xFF, 0xD8, 0, 0, 0]),
        after_save: Arc::new(|_| {}),
        audit: Arc::new(|_, _, _| {}),
        backoff_ms: 30,
        idle: Duration::from_millis(300),
    };
    let hub = Arc::new(Hub::new(env));
    let who = Who { user: "amy".into(), manage: false, usb_ok: true, home: dir.join("home/amy"), may_write: Arc::new(|_| true) };
    let tools = CameraViewTools::new(Arc::new(NoTools), hub.clone(), who, svc.clone());
    // the card says it: a red sign shows while the computer's own camera works
    let card = tools.preview("camera_snapshot", &json!({"camera": "Built-in camera"})).unwrap_or_else(|| panic!("no card: {}", tools.describe("camera_snapshot", &json!({"camera": "Built-in camera"}))));
    assert!(card.contains("Built-in camera") && card.contains("This uses this computer's camera; a red sign shows while it works."), "{card}");
    assert_eq!(opened.load(Ordering::SeqCst), 0, "the card alone never opens the camera");
    // a network camera's card has no such sentence
    let cam = FakeCamera::rtsp(cfg(None));
    tools.call("cameras_add", &json!({"name": "Yard", "address": format!("rtsp://127.0.0.1:{}/live", cam.port)})).unwrap();
    assert!(!tools.preview("camera_snapshot", &json!({"camera": "Yard"})).unwrap().contains("red sign"));
    // the snapshot opens the device (the sign is on), saves one picture, and the device is let go of again (the sign goes out)
    let out = tools.call("camera_snapshot", &json!({"camera": "Built-in camera"})).unwrap();
    assert!(out.contains("IMAGE: ") && out.contains("/Pictures/camera-"), "{out}");
    assert!(opened.load(Ordering::SeqCst) >= 1);
    let t = Instant::now();
    while open_now.load(Ordering::SeqCst) > 0 {
        assert!(t.elapsed() < Duration::from_secs(10), "the camera is still open after the idle time");
        std::thread::sleep(Duration::from_millis(50));
    }
    hub.stop_all();
    assert_eq!(open_now.load(Ordering::SeqCst), 0);
}

/// A camera on the ONVIF side that remembers what it was told.
#[derive(Clone, Default)]
struct MoveFake(Arc<Mutex<Vec<String>>>);
impl crate::onvif::Transport for MoveFake {
    fn post(&self, _: &str, action: &str, body: &str) -> Result<String, String> {
        self.0.lock().unwrap().push(format!("{} {}", action.rsplit('/').next().unwrap_or(""), if body.contains("<PresetToken>") { "preset" } else { "" }).trim().to_string());
        Ok(if action.ends_with("GetCapabilities") {
            "<a><tt:Media><tt:XAddr>http://c/media</tt:XAddr></tt:Media><tt:PTZ><tt:XAddr>http://c/ptz</tt:XAddr></tt:PTZ></a>".into()
        } else if action.ends_with("GetProfiles") {
            "<a><trt:Profiles token=\"t1\"><tt:PTZConfiguration/></trt:Profiles></a>".into()
        } else if action.ends_with("GetPresets") {
            "<a><tptz:Preset token=\"3\"><tt:Name>Driveway</tt:Name></tptz:Preset></a>".into()
        } else {
            "<a/>".into()
        })
    }
}
struct MoveSource;
impl crate::onvif::Source for MoveSource {
    fn created(&self) -> String {
        "2026-11-18T00:00:00Z".into()
    }
    fn nonce(&self) -> [u8; 16] {
        [7; 16]
    }
}

#[test]
fn a_chat_tool_turns_a_network_camera_for_a_moment_then_stops_it_and_never_for_a_camera_that_cannot() {
    let r = rig("move", 50);
    let fake = MoveFake::default();
    let (f2, waited) = (fake.clone(), Arc::new(Mutex::new(Vec::<Duration>::new())));
    let w2 = waited.clone();
    let tools = CameraViewTools { ..r.tools }.with_ptz(
        Arc::new(move |_, addr, user, pass| {
            assert!(addr.starts_with("rtsp://10.0.0.5") && user == "admin" && pass.is_empty());
            crate::onvif::PtzCamera::probe(crate::onvif::Onvif::new(Box::new(f2.clone()), Box::new(MoveSource), user, pass), "http://c/device_service")
        }),
        Arc::new(move |d| w2.lock().unwrap().push(d)),
    );
    tools.hub.save(&tools.who, None, &NewSpec { name: "Yard".into(), address: "rtsp://10.0.0.5/live".into(), user: "admin".into(), allowed: vec![] }, None).unwrap();
    assert_eq!(tools.defs().iter().find(|d| d.spec.name == "camera_move").unwrap().risk, Risk::Ask);
    assert!(tools.grant_blocker("camera_move", &json!({})).is_some(), "never a standing grant");
    let card = tools.preview("camera_move", &json!({"camera": "Yard", "action": "left", "seconds": 2})).unwrap();
    assert!(card.contains("Yard") && card.contains("left") && card.contains("2.0 seconds") && card.contains("physically"), "{card}");
    let out = tools.call("camera_move", &json!({"camera": "Yard", "action": "left", "seconds": 2})).unwrap();
    assert!(out.contains("stopped"), "{out}");
    assert_eq!(*waited.lock().unwrap(), [Duration::from_secs(2)]);
    let log = fake.0.lock().unwrap().clone();
    let tail: Vec<&str> = log.iter().rev().take(2).map(String::as_str).collect();
    assert_eq!(tail, ["Stop", "ContinuousMove"], "the stop follows the move: {log:?}");
    assert!(tools.call("camera_move", &json!({"camera": "Yard", "action": "positions"})).unwrap().contains("Driveway"));
    assert!(tools.call("camera_move", &json!({"camera": "Yard", "action": "go_to", "position": "driveway"})).unwrap().contains("Driveway"));
    assert!(fake.0.lock().unwrap().iter().any(|l| l == "GotoPreset preset"));
    assert!(tools.call("camera_move", &json!({"camera": "Yard", "action": "go_to", "position": "moon"})).unwrap_err().contains("no saved position"));
    // a place across the camera's range: asked first, sent as one absolute move, never outside the range
    let card = tools.preview("camera_move", &json!({"camera": "Yard", "action": "to", "pan": 0.25, "tilt": -0.5, "zoom": 1.0})).unwrap();
    assert!(card.contains("pan 0.25") && card.contains("physically"), "{card}");
    assert!(tools.call("camera_move", &json!({"camera": "Yard", "action": "to", "pan": 0.25, "tilt": -0.5, "zoom": 1.0})).unwrap().contains("pan 0.25"));
    assert!(fake.0.lock().unwrap().iter().any(|l| l == "AbsoluteMove"));
    assert!(tools.refusal("camera_move", &json!({"camera": "Yard", "action": "to", "pan": 2.0})).is_some());
    for bad in [json!({"camera": "Yard", "action": "spin"}), json!({"camera": "Yard", "action": "left", "seconds": 60}), json!({"camera": "Yard", "action": "go_to"}), json!({"action": "stop"})] {
        assert!(tools.refusal("camera_move", &bad).is_some(), "{bad}");
    }
    let audit = r.audit.lock().unwrap().clone();
    assert!(audit.iter().any(|l| l.contains("camera.move") && l.contains("Yard: left")) && audit.iter().filter(|l| l.contains("camera.move")).all(|l| !l.contains("10.0.0.5")), "{audit:?}");
    // a camera whose probe finds nothing to move is a plain sentence
    let still = CameraViewTools { ..tools }.with_ptz(Arc::new(|_, _, _, _| Ok(None)), Arc::new(|_| {}));
    assert!(still.call("camera_move", &json!({"camera": "Yard", "action": "stop"})).unwrap_err().contains("no pan, tilt or zoom"));
}

struct SinkRoute(crate::mixer::Mixer);
impl crate::camsource::SoundRoute for SinkRoute {
    fn open(&self, rate: u32, label: &str) -> Result<crate::mixer::SourceWriter, String> {
        self.0.open_source_with(crate::mixer::SourceKind::Media, rate, 1, label, false).map_err(|e| e.to_string())
    }
}
struct NoMixer;
impl crate::camsource::SoundRoute for NoMixer {
    fn ready(&self) -> Result<(), String> {
        Err("Camera sound plays through IYAKKI's mixer; switch it on in Settings, Sound.".into())
    }
    fn open(&self, _: u32, _: &str) -> Result<crate::mixer::SourceWriter, String> {
        Err("no".into())
    }
}

#[test]
fn camera_listen_asks_every_time_is_checked_in_words_and_stop_with_nothing_running_says_so() {
    let r = rig("listen-card", 50);
    let defs = r.tools.defs();
    assert_eq!(defs.iter().find(|d| d.spec.name == "camera_listen").unwrap().risk, Risk::Ask);
    assert!(r.tools.grant_blocker("camera_listen", &json!({"camera": "x"})).is_some(), "no standing grant for a camera's microphone");
    assert!(!r.tools.pre_approved("camera_listen"));
    assert!(r.tools.refusal("camera_listen", &json!({"camera": "x", "seconds": 2})).is_some());
    assert!(r.tools.refusal("camera_listen", &json!({"camera": "x", "seconds": 5000})).is_some());
    assert!(r.tools.refusal("camera_listen", &json!({"camera": "x", "action": "sideways"})).unwrap().contains("start or stop"));
    assert!(r.tools.refusal("camera_listen", &json!({})).unwrap().contains("camera"), "a start names the camera");
    assert!(r.tools.refusal("camera_listen", &json!({"action": "stop"})).is_none(), "a stop needs no name");
    assert!(r.tools.call("camera_listen", &json!({"camera": "nowhere"})).is_err());
    assert!(r.tools.call("camera_listen", &json!({"action": "stop"})).unwrap().contains("No camera sound"));
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_chat_started_camera_sound_plays_on_its_own_thread_ends_on_stop_and_is_refused_with_the_mixer_off() {
    let _rt = crate::mixer::rt_serial();
    let sink = crate::mixer::FakeSink::new();
    let mixer = crate::mixer::Mixer::start(crate::mixer::MixerCfg::default(), Box::new(sink.clone()));
    let r = rig_usb("listen-run", 50, Arc::new(crate::cameras::tests::MicUsb));
    let tools = r.tools.with_sound_route(Arc::new(SinkRoute(mixer)));
    let card = tools.preview("camera_listen", &json!({"camera": "HD Webcam", "seconds": 30})).unwrap();
    assert!(card.contains("SOUND") && card.contains("HD Webcam") && card.contains("30 seconds") && card.contains("nothing is recorded"), "{card}");
    let said = tools.call("camera_listen", &json!({"camera": "HD Webcam", "seconds": 30})).unwrap();
    assert!(said.contains("Playing the sound of") && said.contains("Nothing is recorded"), "{said}");
    iyakki_testkit::wait::wait_for_state(Duration::from_secs(30), || if sink.lock().opens >= 1 && !sink.lock().samples.is_empty() { Ok(()) } else { Err("the speaker has no sound yet".to_string()) });
    assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("amy|camera.listen|HD Webcam: started from the chat")));
    assert!(tools.call("camera_listen", &json!({"action": "stop"})).unwrap().contains("Stopped the sound of"));
    assert!(tools.call("camera_listen", &json!({"action": "stop"})).unwrap().contains("No camera sound"));
    // a new start ends the old one; with the mixer off a start is refused before any thread begins
    let off = tools.with_sound_route(Arc::new(NoMixer));
    assert!(off.call("camera_listen", &json!({"camera": "HD Webcam"})).unwrap_err().contains("mixer"));
    off.hub.stop_all();
}

// owner 2026-12-04 (Lenovo: "it has to save the config"): everything reachable by chat. The saved choice of the Cameras app is read and set with two
// tools that change only the person's own preference, so neither asks. Written before the code.
#[test]
fn the_saved_camera_view_is_read_by_names_set_by_names_or_ids_cleared_and_never_holds_what_the_person_may_not_watch() {
    let r = rig("savedview", 50);
    let add = |name: &str| r.tools.call("cameras_add", &json!({"name": name, "address": "rtsp://127.0.0.1:9/live"})).unwrap();
    add("Front door");
    add("Yard");
    // a camera of bob's that amy may not watch
    let bob = Who { user: "bob".into(), manage: false, usb_ok: false, home: r.dir.join("home/bob"), may_write: Arc::new(|_| true) };
    r.tools.hub.save(&bob, None, &NewSpec { name: "Bob garage".into(), address: "rtsp://127.0.0.1:9/live".into(), user: String::new(), allowed: vec![] }, None).unwrap();
    // offered, free, and not a card: a preference of the person's own
    let defs = r.tools.defs();
    for n in ["cameras_saved_view", "cameras_saved_view_set"] {
        assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} is offered")).risk, Risk::Safe, "{n}");
        assert!(is_camera_view_tool(n));
    }
    assert!(r.tools.call("cameras_saved_view", &json!({})).unwrap().contains("No saved choice"));
    let out = r.tools.call("cameras_saved_view_set", &json!({"cameras": ["Yard", "Front door"]})).unwrap();
    assert!(out.contains("Yard") && out.contains("Front door"), "{out}");
    let shown = r.tools.call("cameras_saved_view", &json!({})).unwrap();
    assert!(shown.starts_with("Saved choice") && shown.find("Yard").unwrap() < shown.find("Front door").unwrap(), "names, in the order saved: {shown}");
    // another person's camera, an unknown name, too many: refused, the choice stays
    assert!(r.tools.call("cameras_saved_view_set", &json!({"cameras": ["Bob garage"]})).is_err());
    assert!(r.tools.call("cameras_saved_view_set", &json!({"cameras": ["nothing"]})).is_err());
    assert!(r.tools.call("cameras_saved_view_set", &json!({"cameras": ["a", "b", "c", "d", "e"]})).is_err());
    assert!(r.tools.refusal("cameras_saved_view_set", &json!({})).is_some(), "`cameras` is needed (an empty list clears)");
    assert!(r.tools.call("cameras_saved_view", &json!({})).unwrap().contains("Yard"));
    // the same file the Cameras app's view reads
    let f = r.dir.join("data/cameras/embed-view-amy.json");
    assert!(std::fs::read_to_string(&f).unwrap().contains("cameras"));
    r.tools.call("cameras_saved_view_set", &json!({"cameras": []})).unwrap();
    assert!(r.tools.call("cameras_saved_view", &json!({})).unwrap().contains("No saved choice"));
    assert!(!f.exists());
    let a = r.audit.lock().unwrap().clone();
    assert!(a.contains(&"amy|cameras.saved|Yard, Front door".to_string()) && a.contains(&"amy|cameras.saved|cleared".to_string()), "{a:?}");
    r.tools.hub.stop_all();
}

// ---------------------------------------------------------------------------------------------- F-STEREO-08 / F-STEREO-09: a series of pictures

/// A rig with one fake network camera "Front door" and a pause that does not wait; `log` gets the line the screen shows at every pause.
fn series_rig(tag: &str) -> (Rig, FakeCamera, Arc<Mutex<Vec<String>>>) {
    let cam = FakeCamera::rtsp(cfg(None));
    let r = rig(tag, 50);
    r.tools.call("cameras_add", &json!({"name": "Front door", "address": format!("rtsp://127.0.0.1:{}/live", cam.port)})).unwrap();
    (r, cam, Arc::new(Mutex::new(vec![])))
}

fn with_line_log(r: Rig, log: &Arc<Mutex<Vec<String>>>) -> Rig {
    let (hub, l2) = (r.tools.hub.clone(), log.clone());
    let Rig { tools, svc, audit, dir } = r;
    let tools = tools.with_series_pause(Arc::new(move |_| l2.lock().unwrap().push(hub.series_line("amy").unwrap_or_else(|| "NO LINE".into()))));
    Rig { tools, svc, audit, dir }
}

fn series_dir(out: &str) -> std::path::PathBuf {
    let from = out.find("/").expect(out);
    let end = out[from..].find(|c: char| c == ' ' || c == '\n' || c == ',').map(|i| from + i).unwrap_or(out.len());
    std::path::PathBuf::from(out[from..end].trim_end_matches('.').trim_end_matches('/'))
}

#[test]
fn a_series_asks_every_time_with_one_card_that_names_the_count_the_camera_and_the_folder() {
    let (r, cam, _) = series_rig("series-card");
    let defs = r.tools.defs();
    let d = defs.iter().find(|d| d.spec.name == "stereo_capture_series").expect("the tool is registered");
    assert_eq!(d.risk, Risk::Ask);
    assert!(r.tools.grant_blocker("stereo_capture_series", &json!({"camera": "Front door"})).is_some(), "no standing grant");
    assert!(!r.tools.pre_approved("stereo_capture_series") && !r.tools.approved_always("stereo_capture_series"));
    let card = r.tools.preview("stereo_capture_series", &json!({"camera": "Front door", "count": 20})).expect("a card");
    assert!(card.starts_with("Save 20 pictures from Front door in Pictures/stereo-calibration-") && card.contains("?"), "{card}");
    let default_card = r.tools.preview("stereo_capture_series", &json!({"camera": "Front door"})).unwrap();
    assert!(default_card.starts_with("Save 25 pictures from Front door in "), "{default_card}");
    assert!(default_card.contains("4 seconds"), "the card says how long the pause is: {default_card}");
    drop(cam);
}

#[test]
fn the_series_limits_are_refused_in_words_before_any_card() {
    let (r, _cam, _) = series_rig("series-limits");
    for (args, word) in [
        (json!({"camera": "Front door", "count": 61}), "60"),
        (json!({"camera": "Front door", "count": 0}), "at least"),
        (json!({"camera": "Front door", "count": "many"}), "number"),
        (json!({"camera": "Front door", "pause_seconds": 1}), "2"),
        (json!({"camera": "Front door", "pause_seconds": 11}), "10"),
        (json!({}), "camera"),
    ] {
        let e = r.tools.refusal("stereo_capture_series", &args).unwrap_or_else(|| panic!("not refused: {args}"));
        assert!(e.contains(word), "{args}: {e}");
        assert!(r.tools.preview("stereo_capture_series", &args).is_none(), "no card for a refused call: {args}");
    }
    assert!(r.tools.refusal("stereo_capture_series", &json!({"camera": "Front door", "count": 60, "pause_seconds": 10})).is_none());
    assert!(r.tools.refusal("stereo_capture_series", &json!({"camera": "Front door", "count": 1, "pause_seconds": 2})).is_none());
}

#[test]
fn a_series_saves_each_picture_exactly_as_the_camera_sent_it_in_a_new_folder_numbered_from_001() {
    let (r, _cam, log) = series_rig("series-save");
    let r = with_line_log(r, &log);
    let out = r.tools.call("stereo_capture_series", &json!({"camera": "Front door", "count": 3, "pause_seconds": 2})).unwrap();
    let dir = series_dir(&out);
    assert!(dir.starts_with(r.dir.join("home/amy/Pictures")) && dir.file_name().unwrap().to_string_lossy().starts_with("stereo-calibration-"), "{out}");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["stereo-001.jpg", "stereo-002.jpg", "stereo-003.jpg"], "{out}");
    // the camera's own picture, byte for byte what a single snapshot of the same camera saves (no shrink, no mirror, no re-encoding)
    let snap = r.tools.call("camera_snapshot", &json!({"camera": "Front door"})).unwrap();
    let one = std::fs::read(snap.lines().last().unwrap().trim_start_matches("IMAGE: ")).unwrap();
    for n in &names {
        let b = std::fs::read(dir.join(n)).unwrap();
        assert_eq!(b, one, "{n} is the camera's own picture: no shrink, no mirror");
        assert!(b.starts_with(&[0xFF, 0xD8]) && b.len() > 500, "{n} is a full JPEG");
    }
    assert!(out.contains("3 pictures") && out.contains("Front door") && out.contains("stereo-calibration-"), "the folder is returned in words: {out}");
    // the person was told which picture comes next at every pause, then the line went away
    assert_eq!(*log.lock().unwrap(), ["Picture 1 of 3 - move the board", "Picture 2 of 3 - move the board", "Picture 3 of 3 - move the board"]);
    assert_eq!(r.tools.hub.series_line("amy"), None);
    // audit by names and counts, never contents
    let a = r.audit.lock().unwrap().join("\n");
    assert!(a.contains("camera.series") && a.contains("3 of 3"), "{a}");
    // a second series on the same day never overwrites the first
    let out2 = r.tools.call("stereo_capture_series", &json!({"camera": "Front door", "count": 1})).unwrap();
    assert_ne!(series_dir(&out2), dir, "{out2}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
    r.tools.hub.stop_all();
}

#[test]
fn a_cancel_stops_the_series_and_says_how_many_pictures_were_kept() {
    let (r, _cam, _) = series_rig("series-cancel");
    let (hub, n) = (r.tools.hub.clone(), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let Rig { tools, svc, audit, dir } = r;
    let tools = tools.with_series_pause(Arc::new(move |_| {
        if n.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
            assert!(hub.series_cancel("amy"), "a series was running");
        }
    }));
    let out = tools.call("stereo_capture_series", &json!({"camera": "Front door", "count": 5})).unwrap();
    assert!(out.contains("stopped") && out.contains("2 of 5"), "{out}");
    assert_eq!(std::fs::read_dir(series_dir(&out)).unwrap().count(), 2);
    assert!(!tools.hub.series_cancel("amy"), "nothing runs now");
    tools.hub.stop_all();
    drop((svc, audit, dir));
}

#[test]
fn a_camera_that_sends_nothing_new_ends_the_series_with_the_pictures_kept_so_far_and_says_why() {
    let (r, cam, _) = series_rig("series-stuck");
    let first = r.tools.call("stereo_capture_series", &json!({"camera": "Front door", "count": 1})).unwrap();
    assert!(first.contains("1 picture"), "{first}");
    drop(cam); // the fake camera goes away: no new picture can come
    let e = r.tools.call("stereo_capture_series", &json!({"camera": "Front door", "count": 3, "pause_seconds": 2})).unwrap_err();
    assert!(e.contains("no new picture") || e.contains("no picture"), "{e}");
    assert_eq!(r.tools.hub.series_line("amy"), None, "the line goes away on failure too");
}

#[test]
fn the_series_tool_is_in_the_pictures_group_and_a_small_window_reaches_it_with_more_tools_camera() {
    use iyakki_shared::toolblock::{group_of, intent_groups, Group};
    assert_eq!(group_of("stereo_capture_series"), Group::Pictures);
    assert_eq!(Group::from_label("camera"), Some(Group::Pictures));
    assert_eq!(Group::from_label("cameras"), Some(Group::Pictures));
    assert!(intent_groups("take 25 pictures for the stereo calibration").contains(&Group::Pictures));
    assert!(iyakki_shared::camerastools::PROMPT_RULE.contains("stereo_capture_series"));
}
