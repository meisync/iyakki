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
    fn append(&self, path: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        let p = self.at(path)?;
        if std::fs::metadata(&p).map_or(0, |m| m.len()) != offset {
            return Err("the part is not where the piece starts".into());
        }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())
    }
    fn rename_new(&self, from: &str, to: &str) -> Result<(), String> {
        let t = self.at(to)?;
        if t.exists() {
            return Err("that name already exists".into());
        }
        std::fs::rename(self.at(from)?, t).map_err(|e| e.to_string())
    }
    fn remove(&self, path: &str) -> Result<(), String> {
        std::fs::remove_file(self.at(path)?).map_err(|e| e.to_string())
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

#[test]
fn a_big_file_is_saved_in_pieces_into_the_real_offered_folder_after_the_cores_card_and_the_audit_holds_names_only() {
    let (core, svc, d) = core_in("append");
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = lines.clone();
    svc.browser.set_audit(Arc::new(move |u: &str, e: &str, dt: &str| l2.lock().unwrap().push(format!("{u} {e} {dt}"))));
    let conn = window_folder(&d);
    open_door(&core, conn.clone());
    let piece = |off: u64, b: &[u8]| DoorReq::Append { path: "movie.bin".into(), offset: off, total: 8, b64: b64_encode(b) };
    let DoorReply::Card { call, words } = door(&core, piece(0, b"")).unwrap() else { panic!() };
    assert!(words.contains("movie.bin"), "{words}");
    assert!(!conn.root.join("movie.bin.part").exists(), "nothing before the yes");
    door(&core, DoorReq::AppendAnswer { call, approve: true }).unwrap();
    door(&core, piece(0, b"PRIV")).unwrap();
    door(&core, piece(4, b"ATE!")).unwrap();
    door(&core, DoorReq::Finish { path: "movie.bin".into() }).unwrap();
    assert_eq!(std::fs::read(conn.root.join("movie.bin")).unwrap(), b"PRIVATE!");
    assert!(!conn.root.join("movie.bin.part").exists());
    let all = lines.lock().unwrap().join("\n");
    assert!(all.contains("door.append.done movie.bin 8 bytes") && !all.contains("PRIV"), "{all}");
}

/// F-SDK-9977 (test first): with no Files window ticking, the core's own pump carries a copy of the real home and the real folder to the end, and an admin who switched the door off stops it.
#[test]
fn the_cores_pump_carries_a_copy_to_the_end_with_no_window_and_a_switched_off_door_stops_it() {
    let (core, _svc, d) = core_in("pump");
    let conn = window_folder(&d);
    open_door(&core, conn.clone());
    let DoorReply::Card { call, .. } = door(&core, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["trip".into(), "notes.txt".into()], dest: "Uploads".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    door(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    assert!(core.files().read_bytes("admin", "Uploads/notes.txt", 100).is_err(), "nothing moved before the pump runs");
    let mut turns = 0;
    while core.hostdoor_pump() > 0 {
        turns += 1;
        assert!(turns < 40, "the pump never finished");
    }
    assert_eq!(core.files().read_bytes("admin", "Uploads/trip/a.jpg", 100).unwrap(), b"AAAA");
    assert_eq!(core.files().read_bytes("admin", "Uploads/notes.txt", 100).unwrap(), b"hello");
    // a second copy, then the administrator's switch: the pump moves nothing
    let DoorReply::Card { call, .. } = door(&core, DoorReq::CopyAsk { direction: Direction::Out, paths: vec!["Uploads/notes.txt".into()], dest: "out".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    door(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    std::fs::write(core.data_root().join(crate::hostdoor_real::OFF_MARKER), "off").unwrap();
    assert_eq!(core.hostdoor_pump(), 0);
    assert!(!conn.root.join("out/notes.txt").exists());
}

/// F-SDK-9977: the same copy as above, but the connector's answers cross a REAL loopback socket as JSON lines: the connector's `serve_lines` over its real no-follow `Door` on one end, the core's
/// `LineConnector` over a `StreamLink` on the other. No TLS yet (the pinned link is the caller's); this proves the wire, the handle check and the end of the stream.
#[test]
fn a_copy_in_and_out_runs_over_a_real_socket_in_json_lines_and_a_closed_link_is_said_in_words() {
    use std::io::BufReader;
    use std::net::{TcpListener, TcpStream};
    let (core, _svc, d) = core_in("line-socket");
    let root = d.join("window-docs");
    std::fs::create_dir_all(root.join("trip")).unwrap();
    std::fs::write(root.join("trip/a.jpg"), "AAAA").unwrap();
    std::fs::write(root.join("notes.txt"), "hello").unwrap();
    std::fs::write(root.join("id_rsa"), "PRIVATE").unwrap();
    let door = Arc::new(iyakki_connect::door::Door::new());
    let offer = door.grant(&root, "Ann's laptop").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    // the connector's end: it connected out to the core in real life; here the core's end listens and the connector dials
    let dd = door.clone();
    let connector = std::thread::spawn(move || {
        let s = TcpStream::connect(addr).unwrap();
        iyakki_connect::door::serve_lines(&dd, BufReader::new(s.try_clone().unwrap()), s)
    });
    let (sock, _) = listener.accept().unwrap();
    sock.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
    let link = iyakki_core_api::hostdoor_line::StreamLink::new(BufReader::new(sock.try_clone().unwrap()), sock.try_clone().unwrap());
    let conn = Arc::new(iyakki_core_api::hostdoor_line::LineConnector::new(Box::new(link), &offer.handle));
    let DoorReply::Card { call, .. } = core.hostdoor_offer("admin", &offer.computer, &offer.folder, &offer.handle, conn).unwrap() else { panic!() };
    assert_eq!(door.opens(), 0, "an offer opens nothing");
    door_call(&core, DoorReq::OfferAnswer { call, approve: true }).unwrap();
    let DoorReply::Listing { entries, .. } = door_call(&core, DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    // the connector already left the key out of the listing (the wire's `skipped` count is not carried by `DoorConnector::list`)
    assert!(entries.iter().any(|e| e.name == "notes.txt") && entries.iter().all(|e| e.name != "id_rsa"));
    let DoorReply::Card { call, .. } = door_call(&core, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["trip".into(), "notes.txt".into()], dest: "Uploads".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    door_call(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    let jobs = run_to_end(&core);
    assert_eq!(jobs[0].state, JobState::Done, "{jobs:?}");
    assert_eq!(core.files().read_bytes("admin", "Uploads/trip/a.jpg", 100).unwrap(), b"AAAA");
    let DoorReply::Card { call, .. } = door_call(&core, DoorReq::CopyAsk { direction: Direction::Out, paths: vec!["Uploads/notes.txt".into()], dest: "from-iyakki".into(), exists: Exists::Fail }).unwrap() else { panic!() };
    door_call(&core, DoorReq::CopyAnswer { call, approve: true }).unwrap();
    assert_eq!(run_to_end(&core).last().unwrap().state, JobState::Done);
    assert_eq!(std::fs::read_to_string(root.join("from-iyakki/notes.txt")).unwrap(), "hello");
    // the person closes the page: the connector lets go; the core's next call says so in words
    door.revoke();
    assert!(door_call(&core, DoorReq::List { dir: String::new() }).unwrap_err().contains("No folder is offered"));
    // the link itself drops: the connector's loop ends, and the core says the computer did not answer
    sock.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(connector.join().unwrap().is_ok(), "the connector's loop ends quietly at the end of the stream");
    let e = door_call(&core, DoorReq::List { dir: String::new() }).unwrap_err();
    assert!(e.contains("did not answer") || e.contains("ended"), "the dead link is said: {e}");
}

fn door_call(core: &AgentCore, req: DoorReq) -> Result<DoorReply, String> {
    core.files().host_door("admin", "files", &req)
}
