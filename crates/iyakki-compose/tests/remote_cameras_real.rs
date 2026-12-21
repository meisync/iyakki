//! The machine's cameras over the real UI socket (F-SDK-1442, KI-28303): the core serves `CoreCameras` (root call `core_cameras`) held to the account signed
//! in on the connection; the program's end is `RemoteCameras`, whose source the CAMERAS app draws over. Real accounts (`ann` an administrator, `bob` a user).
//! The core's cameras here are a made-up machine with one USB camera (the real hub is covered in the apps' tests); everything else is the real socket.
//! Uncompiled when written (written on a Mac, which cannot run it). Linux only: the UI socket reads the peer's credentials (SO_PEERCRED).
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{CamerasFacet, SharedCameraSource};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_tile_api::cameras::{CamInfo, CameraSource, Frame, Kind, NewCam, ShapeInfo, Status};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteCameras, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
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

/// One USB camera; what was asked is noted. A person without the right to manage gets `can_manage` false (the core decides, not the screen).
struct Machine1 {
    manage: bool,
    zones: Arc<Mutex<Vec<String>>>,
}

impl CameraSource for Machine1 {
    fn can_manage(&self) -> bool {
        self.manage
    }
    fn cameras(&self) -> Vec<CamInfo> {
        vec![CamInfo { id: "usb-video0".into(), name: "HP True Vision FHD Camera".into(), kind: Kind::Usb, address: String::new(), user: String::new(), status: Status::Live, fps: 30.0, size: (4, 2), manage: self.manage, owner: String::new(), allowed: vec![], has_password: false }]
    }
    fn view(&self, _: &str, _: bool) -> Option<Frame> {
        Some(Frame { seq: 3, width: 4, height: 2, rgba: Arc::new((0..32).collect()) })
    }
    fn snapshot(&self, id: &str) -> Result<String, String> {
        Ok(format!("/home/ann/Pictures/camera-{id}.jpg"))
    }
    fn save(&self, _: Option<&str>, _: &NewCam, _: Option<&str>) -> Result<String, String> {
        if self.manage { Ok("saved".into()) } else { Err("Only an administrator may change cameras.".into()) }
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn people(&self) -> Vec<String> {
        vec!["ann".into(), "bob".into()]
    }
    fn motion_shape_set(&self, _: &str, mask: bool, s: &ShapeInfo) -> Result<(), String> {
        self.zones.lock().unwrap().push(format!("{} {}", if mask { "mask" } else { "zone" }, s.name));
        Ok(())
    }
}

struct Served(Arc<Mutex<Vec<String>>>);
impl CamerasFacet for Served {
    fn source_for(&self, _user: &str, policy: &Policy) -> Option<SharedCameraSource> {
        Some(Arc::new(Machine1 { manage: policy.manage_settings, zones: self.0.clone() }))
    }
}

struct World {
    sock: PathBuf,
    dir: PathBuf,
    zones: Arc<Mutex<Vec<String>>>,
    _on: UiServer,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> World {
    iyakki_compose::wire();
    let d = iyakki_agent::testdir::short("iyakki-cam", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let zones: Arc<Mutex<Vec<String>>> = Arc::default();
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_cameras(Arc::new(Served(zones.clone())));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    World { sock: on.path().to_path_buf(), dir: d, zones, _on: on }
}

fn source_of(rpc: &Rpc, who: &str) -> SharedCameraSource {
    RemoteCameras::connect(rpc).unwrap().source_for(who, &Role::User.template()).expect("the core serves the cameras")
}

#[test]
fn an_administrator_lists_the_cores_cameras_sees_a_picture_takes_a_still_and_draws_a_zone() {
    let w = machine("admin");
    let src = source_of(&signed_in(&w.sock, "ann", "annpass12345"), "ann");
    assert!(src.can_manage(), "an administrator manages cameras");
    let list = src.cameras();
    assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["HP True Vision FHD Camera"], "the list stayed empty");
    let f = src.view("usb-video0", false).expect("a picture");
    assert_eq!((f.seq, f.width, f.height, f.rgba.len()), (3, 4, 2, 32));
    assert_eq!(*f.rgba, (0..32).collect::<Vec<u8>>());
    assert_eq!(src.snapshot("usb-video0").as_deref(), Ok("/home/ann/Pictures/camera-usb-video0.jpg"));
    src.motion_shape_set("usb-video0", false, &ShapeInfo { name: "Door".into(), include: true, sensitivity: 50, points: vec![(0.1, 0.1), (0.9, 0.1), (0.5, 0.9)] }).unwrap();
    assert_eq!(*w.zones.lock().unwrap(), vec!["zone Door".to_string()]);
}

#[test]
fn the_cores_rules_for_the_person_decide_and_a_refusal_comes_back_in_the_cores_words() {
    let w = machine("user");
    let src = source_of(&signed_in(&w.sock, "bob", "bobpass12345"), "ann");
    assert!(!src.can_manage(), "the screen cannot claim an administrator's rights");
    let e = src.save(None, &NewCam { name: "Door".into(), address: "rtsp://10.0.0.5/live".into(), user: String::new(), allowed: vec![] }, None).unwrap_err();
    assert!(e.contains("Only an administrator"), "{e}");
}

#[test]
fn nobody_signed_in_is_refused_in_words() {
    let w = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&w.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_cameras", json!([])).unwrap();
    let e = rpc.call::<Value>("CoreCameras", id, "cameras", json!([])).expect_err("nobody is signed in");
    assert!(e.contains("sign in"), "{e}");
}
