//! The host door over the REAL core (F-SDK-9900): a real `AgentCore` on a temp data folder, the person's real home folder, and an in-process connector over a real folder on the disk. No
//! browser, no network: the connector's own transport is the next slice (see the row).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_core_api::hostdoor::*;
use iyakki_core_api::Core;
use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::corehandle::AgentCore;
use crate::services::Services;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Everyone;
impl iyakki_core_api::PolicySource for Everyone {
    fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
        (user == "admin").then(|| iyakki_sec::policy::Role::Admin.template())
    }
}

/// The offered folder: a real folder on the disk, every path checked to stay inside it (a plain stand-in for the connector's own no-follow walk).
struct RealFolder {
    root: PathBuf,
    opened: Mutex<usize>,
}

impl RealFolder {
    fn at(&self, rel: &str) -> Result<PathBuf, String> {
        if rel.split('/').any(|p| p == ".." || p == ".") || rel.starts_with('/') {
            return Err("outside the folder".into());
        }
        Ok(self.root.join(rel))
    }
}

impl DoorConnector for RealFolder {
    fn list(&self, dir: &str) -> Result<Vec<DoorEntry>, String> {
        *self.opened.lock().unwrap() += 1;
        let mut v = Vec::new();
        for e in std::fs::read_dir(self.at(dir)?).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let m = e.metadata().map_err(|e| e.to_string())?;
            v.push(DoorEntry { name: e.file_name().to_string_lossy().into_owned(), is_dir: m.is_dir(), size: m.len() });
        }
        Ok(v)
    }
    fn read(&self, path: &str, _max: usize) -> Result<Vec<u8>, String> {
        *self.opened.lock().unwrap() += 1;
        std::fs::read(self.at(path)?).map_err(|e| e.to_string())
    }
    fn exists(&self, path: &str) -> Result<bool, String> {
        Ok(self.at(path)?.exists())
    }
    fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<(), String> {
        let p = self.at(path)?;
        if p.exists() && !replace {
            return Err("that name already exists".into());
        }
        std::fs::write(p, bytes).map_err(|e| e.to_string())
    }
    fn mkdir(&self, path: &str) -> Result<(), String> {
        std::fs::create_dir_all(self.at(path)?).map_err(|e| e.to_string())
    }
}

fn core_in(tag: &str) -> (AgentCore, Arc<Services>, PathBuf) {
    let d = crate::testdir::outside_project("hostdoor", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    (AgentCore::new(svc.clone()).with_policies(Arc::new(Everyone)), svc, d)
}

fn window_folder(d: &Path) -> Arc<RealFolder> {
    let root = d.join("window-photos");
    std::fs::create_dir_all(root.join("trip")).unwrap();
    std::fs::write(root.join("trip/a.jpg"), "AAAA").unwrap();
    std::fs::write(root.join("notes.txt"), "hello").unwrap();
    std::fs::write(root.join("id_rsa"), "PRIVATE").unwrap();
    Arc::new(RealFolder { root, opened: Mutex::new(0) })
}

const H: &str = "one-time-handle-00000001";

fn door(core: &AgentCore, req: DoorReq) -> Result<DoorReply, String> {
    core.files().host_door("admin", "files", &req)
}

fn open_door(core: &AgentCore, conn: Arc<RealFolder>) {
    let DoorReply::Card { call, words } = core.hostdoor_offer("admin", "Ann's laptop", "photos", H, conn).unwrap() else { panic!() };
    assert!(words.contains("Ann's laptop") && words.contains("photos"));
    door(core, DoorReq::OfferAnswer { call, approve: true }).unwrap();
}

fn run_to_end(core: &AgentCore) -> Vec<DoorJob> {
    for _ in 0..40 {
        let DoorReply::Queue { jobs } = door(core, DoorReq::Step).unwrap() else { panic!() };
        if jobs.iter().all(|j| j.state.finished()) {
            return jobs;
        }
    }
    panic!("the copies did not finish");
}

#[test]
fn a_known_person_copies_a_folder_from_the_window_into_the_real_home_and_back_out_through_the_queue() {
    let (core, svc, d) = core_in("round-trip");
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = lines.clone();
    svc.browser.set_audit(Arc::new(move |u: &str, e: &str, dt: &str| l2.lock().unwrap().push(format!("{u} {e} {dt}"))));
    // the core's own sink was set before; set_audit above replaced the services' hook, so the door's lines are asked from the door as well
    let conn = window_folder(&d);
    open_door(&core, conn.clone());
    // IN: the folder `trip` and the file `notes.txt` into the person's Uploads
    let DoorReply::Card { call, words } = door(&core, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["trip".into(), "notes.txt".into()], dest: "Uploads".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    assert!(words.contains("2 files") && words.contains("Ann's laptop"), "{words}");
    // nothing is on the disk before the yes
    assert!(core.files().list("admin", "Uploads").is_err() || core.files().list("admin", "Uploads").unwrap().entries.is_empty());
    door(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    let jobs = run_to_end(&core);
    assert_eq!(jobs[0].state, JobState::Done, "{jobs:?}");
    assert_eq!(core.files().read_bytes("admin", "Uploads/trip/a.jpg", 100).unwrap(), b"AAAA");
    assert_eq!(core.files().read_bytes("admin", "Uploads/notes.txt", 100).unwrap(), b"hello");
    // OUT: the person's file into a folder of the window's computer
    let DoorReply::Card { call, .. } = door(&core, DoorReq::CopyAsk { direction: Direction::Out, paths: vec!["Uploads/notes.txt".into()], dest: "from-iyakki".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    door(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    let jobs = run_to_end(&core);
    assert_eq!(jobs.last().unwrap().state, JobState::Done);
    assert_eq!(std::fs::read_to_string(conn.root.join("from-iyakki/notes.txt")).unwrap(), "hello");
    // the audit holds names and sizes, never the contents, and never the private key's name as a copied file
    let all = lines.lock().unwrap().join("\n");
    assert!(!all.contains("hello") && !all.contains("AAAA") && !all.contains("PRIVATE"), "{all}");
}

#[test]
fn the_private_key_in_the_offered_folder_is_never_listed_read_or_copied_and_dotdot_never_leaves_the_folder() {
    let (core, _svc, d) = core_in("secrets");
    let conn = window_folder(&d);
    open_door(&core, conn);
    let DoorReply::Listing { entries, skipped, .. } = door(&core, DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    assert!(entries.iter().all(|e| e.name != "id_rsa") && skipped == 1);
    assert!(door(&core, DoorReq::Read { path: "id_rsa".into(), max: 100 }).unwrap_err().contains("never sent"));
    assert!(door(&core, DoorReq::Read { path: "../secret".into(), max: 100 }).is_err());
    assert!(door(&core, DoorReq::List { dir: "../..".into() }).is_err());
    assert!(door(&core, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["../x".into()], dest: String::new(), exists: Exists::Fail }).is_err());
    assert!(door(&core, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["notes.txt".into()], dest: "../up".into(), exists: Exists::Fail }).is_err());
}

#[test]
fn the_core_serves_only_a_known_person_only_the_files_app_and_an_administrator_can_switch_the_door_off() {
    let (core, _svc, d) = core_in("rules");
    let conn = window_folder(&d);
    assert!(core.hostdoor_offer("nobody", "Mac", "x", H, conn.clone()).unwrap_err().contains("does not know"));
    assert!(core.files().host_door("nobody", "files", &DoorReq::Status).unwrap_err().contains("does not know"));
    assert_eq!(core.files().host_door("admin", "chat", &DoorReq::Status).unwrap_err(), "Only the Files app can use the computer's folder.");
    open_door(&core, conn.clone());
    std::fs::write(core.data_root().join(crate::hostdoor_real::OFF_MARKER), "off").unwrap();
    assert!(door(&core, DoorReq::Status).unwrap_err().contains("administrator"));
    assert!(core.hostdoor_offer("admin", "Mac", "x", "another-one-time-handle-2", conn).unwrap_err().contains("administrator"));
}

#[test]
fn no_background_reading_a_session_with_no_clicks_opens_nothing_on_the_window_computer() {
    let (core, _svc, d) = core_in("quiet");
    let conn = window_folder(&d);
    open_door(&core, conn.clone());
    door(&core, DoorReq::Status).unwrap();
    door(&core, DoorReq::Queue).unwrap();
    door(&core, DoorReq::Step).unwrap();
    assert_eq!(*conn.opened.lock().unwrap(), 0);
    door(&core, DoorReq::List { dir: String::new() }).unwrap();
    assert_eq!(*conn.opened.lock().unwrap(), 1);
}

#[test]
fn the_door_is_the_same_object_for_every_call_and_the_audit_reaches_the_cores_log() {
    let (core, svc, d) = core_in("audit");
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = lines.clone();
    svc.browser.set_audit(Arc::new(move |u: &str, e: &str, dt: &str| l2.lock().unwrap().push(format!("{u} {e} {dt}"))));
    // the door's sink calls `services.browser.audit`, which now reaches the capture
    open_door(&core, window_folder(&d));
    door(&core, DoorReq::Revoke).unwrap();
    let all = lines.lock().unwrap().join("\n");
    assert!(all.contains("admin host_door door.offer") && all.contains("door.granted") && all.contains("door.revoke"), "{all}");
}

/// F-SDK-9571 (test first): the app-data rows of the REAL core refuse an account the core does not know and a wrong word or count BEFORE any folder is read; nothing here reads a home.
#[test]
fn the_app_data_rows_of_the_real_core_refuse_an_unknown_account_and_a_wrong_word_before_reading_anything() {
    let (core, _svc, _d) = core_in("appdata-refuse");
    assert!(core.files().app_data_usage("nobody").unwrap_err().contains("does not know"));
    assert!(core.files().app_data_view("nobody", "pictures", 5).unwrap_err().contains("does not know"));
    let e = core.files().app_data_view("admin", "../etc", 5).unwrap_err();
    assert!(e.contains("pictures, videos, audio or documents"), "{e}");
    assert!(core.files().app_data_view("admin", "pictures", 0).is_err());
    assert!(core.files().app_data_view("admin", "pictures", 100_000).is_err());
}
