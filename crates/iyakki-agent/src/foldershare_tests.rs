//! F-SDK-9966 (written first): the core's network share of ONE folder. The manager is tested with a made-up launcher (no socket) for the rules: a card in words, nothing before a yes, one folder,
//! read only unless ticked, the caps, Stop, the end with the folder, the sign-out and the audit lines; and once for real over loopback with the crate's own SSH client: the share shows the folder
//! and nothing above it, a wrong key is refused, read only refuses a write, and Stop closes the port.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_core_api::files::{NetShareRequest, MAX_NET_SHARES_ASKED, MAX_NET_SHARES_RUNNING};

use crate::foldershare::*;

struct Live {
    alive: Arc<AtomicBool>,
    connected: Arc<Mutex<Vec<String>>>,
}

impl LiveShare for Live {
    fn connected(&self) -> Vec<String> {
        self.connected.lock().unwrap().clone()
    }
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    fn stop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

/// A launcher that opens nothing: it records what it was asked to start and hands out live handles a test can read.
#[derive(Default)]
struct FakeLauncher {
    started: Mutex<Vec<(String, PathBuf, bool, u16)>>,
    handles: Mutex<Vec<(Arc<AtomicBool>, Arc<Mutex<Vec<String>>>)>>,
    fail: AtomicBool,
    next_port: Mutex<u16>,
    /// F-SDK-9986: the launcher is not ready (no sign-in to check passwords with).
    not_ready: Mutex<Option<String>>,
}

impl ShareLauncher for FakeLauncher {
    fn host(&self) -> String {
        "iyakki-test.local".into()
    }
    fn identity(&self) -> Result<Option<String>, String> {
        match self.not_ready.lock().unwrap().clone() {
            Some(why) => Err(why),
            None => Ok(Some("SHA256:fakefingerprint".into())),
        }
    }
    fn pick_port(&self) -> Result<u16, String> {
        let mut p = self.next_port.lock().unwrap();
        *p += 1;
        Ok(2200 + *p)
    }
    fn start(&self, spec: &LaunchSpec) -> Result<Box<dyn LiveShare>, String> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("that port is taken".into());
        }
        self.started.lock().unwrap().push((spec.owner.clone(), spec.folder.clone(), spec.writable, spec.port));
        let (alive, connected) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
        self.handles.lock().unwrap().push((alive.clone(), connected.clone()));
        Ok(Box::new(Live { alive, connected }))
    }
}

struct Rig {
    m: FolderShares,
    l: Arc<FakeLauncher>,
    home: PathBuf,
    log: Arc<Mutex<Vec<String>>>,
    has_key: Arc<AtomicBool>,
    dlna: Arc<FakeLauncher>,
    ftps: Arc<FakeLauncher>,
}

fn tmp(tag: &str) -> PathBuf {
    std::fs::canonicalize(crate::testdir::unique("fshare-mgr", tag)).unwrap()
}

fn rig(tag: &str) -> Rig {
    let root = tmp(tag);
    let home = root.join("home");
    for d in ["Music/album", "Documents", ".ssh"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    std::fs::write(home.join("Music/song.mp3"), "la").unwrap();
    std::fs::write(home.join("Documents/tax.txt"), "secret").unwrap();
    std::fs::write(home.join("file.txt"), "x").unwrap();
    let l = Arc::new(FakeLauncher::default());
    let log = Arc::new(Mutex::new(Vec::new()));
    let (lg, h2) = (log.clone(), home.clone());
    let has_key = Arc::new(AtomicBool::new(true));
    let hk = has_key.clone();
    let dlna = Arc::new(FakeLauncher::default());
    let m = FolderShares::new(l.clone(), Arc::new(move |_user: &str| h2.clone()), Arc::new(move |_user: &str| hk.load(Ordering::SeqCst)), Arc::new(move |user: &str, event: &str, detail: &str| lg.lock().unwrap().push(format!("{user} {event} {detail}")))).with_dlna(dlna.clone());
    let ftps = Arc::new(FakeLauncher::default());
    let m = m.with_ftps(ftps.clone());
    Rig { m, l, home, log, has_key, dlna, ftps }
}

fn req(folder: &str, writable: bool) -> NetShareRequest {
    NetShareRequest { protocol: "sftp".into(), folder: folder.into(), writable }
}

fn start(r: &Rig, user: &str, folder: &str, writable: bool) -> iyakki_core_api::files::NetShareInfo {
    let a = r.m.ask(user, "files", &req(folder, writable)).unwrap();
    r.m.answer(user, &a.call, true).unwrap().unwrap()
}

#[test]
fn a_card_in_words_comes_first_and_one_folder_starts_only_after_a_yes() {
    let r = rig("card");
    let a = r.m.ask("amy", "files", &req("Music", false)).unwrap();
    for word in ["SFTP", "Music", "iyakki-test.local:", "read only", "public key"] {
        assert!(a.card.contains(word), "the card names `{word}`: {}", a.card);
    }
    assert!(!a.card.contains("Documents") && !a.card.contains(r.home.to_str().unwrap()), "the card never shows where the home is: {}", a.card);
    assert!(r.l.started.lock().unwrap().is_empty(), "asking opened nothing");
    let info = r.m.answer("amy", &a.call, true).unwrap().unwrap();
    assert_eq!((info.folder.as_str(), info.writable, info.running), ("Music", false, true));
    let started = r.l.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].0, "amy");
    assert_eq!(started[0].1, std::fs::canonicalize(r.home.join("Music")).unwrap(), "only the chosen folder is served");
    assert!(!started[0].2, "read only unless ticked");
    assert!(info.address.starts_with("iyakki-test.local:") && info.address.ends_with(&started[0].3.to_string()), "{}", info.address);
}

#[test]
fn changes_need_the_tick_and_the_card_says_so() {
    let r = rig("rw");
    let a = r.m.ask("amy", "files", &req("Documents", true)).unwrap();
    assert!(a.card.contains("CHANGE") && !a.card.contains("read only"), "{}", a.card);
    r.m.answer("amy", &a.call, true).unwrap();
    assert!(r.l.started.lock().unwrap()[0].2);
}

#[test]
fn a_no_starts_nothing_a_card_answers_once_and_only_for_the_person_asked() {
    let r = rig("no");
    let a = r.m.ask("amy", "files", &req("Music", false)).unwrap();
    assert!(r.m.answer("bob", &a.call, true).is_err());
    assert_eq!(r.m.answer("amy", &a.call, false).unwrap(), None);
    assert!(r.m.answer("amy", &a.call, true).is_err(), "answered once");
    assert!(r.l.started.lock().unwrap().is_empty() && r.m.list("amy").unwrap().is_empty());
    let log = r.log.lock().unwrap().join("\n");
    assert!(log.contains("amy net_share.asked") && log.contains("net_share.denied"), "{log}");
}

#[test]
fn no_key_means_no_share_and_the_sentence_says_what_to_do() {
    let r = rig("nokey");
    r.has_key.store(false, Ordering::SeqCst);
    let e = r.m.ask("amy", "files", &req("Music", false)).unwrap_err();
    assert!(e.contains("public key") && e.contains("Remote access"), "{e}");
}

#[test]
fn only_a_real_folder_inside_the_home_can_be_shared_never_through_a_link() {
    let r = rig("rules");
    let outside = tmp("rules-outside");
    std::fs::write(outside.join("o.txt"), "o").unwrap();
    std::os::unix::fs::symlink(&outside, r.home.join("LinkOut")).unwrap();
    std::os::unix::fs::symlink(r.home.join("Music"), r.home.join("LinkIn")).unwrap();
    std::os::unix::fs::symlink(&outside, r.home.join("Music/inner_out")).unwrap();
    for bad in ["", "..", "../x", "/etc", ".ssh", "Nothing", "file.txt", "LinkOut", "LinkIn", "Music/inner_out", "Music/../Documents"] {
        assert!(r.m.ask("amy", "files", &req(bad, false)).is_err(), "{bad:?} must be refused");
    }
    assert!(r.m.ask("amy", "files", &NetShareRequest { protocol: "ftps".into(), folder: "Music".into(), writable: false }).is_ok(), "FTPS is built since F-SDK-9986");
    assert!(r.m.ask("amy", "files", &NetShareRequest { protocol: "ftp".into(), folder: "Music".into(), writable: false }).unwrap_err().contains("plain FTP"));
    assert!(r.m.ask("amy", "files", &req("Music/album", false)).is_ok(), "a folder below the home is fine");
    assert!(r.l.started.lock().unwrap().is_empty());
}

#[test]
fn the_cards_and_the_running_shares_are_capped_per_person() {
    let r = rig("caps");
    for _ in 0..MAX_NET_SHARES_ASKED {
        r.m.ask("amy", "files", &req("Music", false)).unwrap();
    }
    assert!(r.m.ask("amy", "files", &req("Music", false)).unwrap_err().contains("waiting"));
    assert!(r.m.ask("bob", "files", &req("Music", false)).is_ok(), "another person's cards are their own");
    let r = rig("caps2");
    for i in 0..MAX_NET_SHARES_RUNNING {
        std::fs::create_dir_all(r.home.join(format!("D{i}"))).unwrap();
        start(&r, "amy", &format!("D{i}"), false);
    }
    let a = r.m.ask("amy", "files", &req("Music", false)).unwrap();
    assert!(r.m.answer("amy", &a.call, true).unwrap_err().contains("at most"));
    assert_eq!(r.l.started.lock().unwrap().len(), MAX_NET_SHARES_RUNNING);
}

#[test]
fn stop_ends_one_share_lists_who_is_connected_and_audits_by_names_only() {
    let r = rig("stop");
    let music = start(&r, "amy", "Music", false);
    let docs = start(&r, "amy", "Documents", false);
    r.l.handles.lock().unwrap()[0].1.lock().unwrap().push("amy from 192.168.1.20".into());
    let l = r.m.list("amy").unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(l.iter().find(|i| i.id == music.id).unwrap().connected, ["amy from 192.168.1.20"]);
    assert!(r.m.stop("bob", &music.id).is_err(), "another person cannot stop it");
    r.m.stop("amy", &music.id).unwrap();
    assert!(!r.l.handles.lock().unwrap()[0].0.load(Ordering::SeqCst), "the server of that share stopped");
    assert!(r.l.handles.lock().unwrap()[1].0.load(Ordering::SeqCst), "the other share runs on");
    assert_eq!(r.m.list("amy").unwrap().iter().map(|i| i.id.clone()).collect::<Vec<_>>(), [docs.id.clone()]);
    assert!(r.m.stop("amy", &music.id).is_err());
    let log = r.log.lock().unwrap().join("\n");
    for e in ["net_share.asked", "net_share.started", "net_share.stopped"] {
        assert!(log.contains(e), "{e} in {log}");
    }
    assert!(!log.contains("secret") && !log.contains("-----"), "{log}");
}

#[test]
fn a_share_ends_once_with_its_folder_or_its_drive_and_says_why() {
    let r = rig("gone");
    let docs = start(&r, "amy", "Documents", false);
    start(&r, "amy", "Music", false);
    std::fs::remove_dir_all(r.home.join("Documents")).unwrap();
    let l = r.m.list("amy").unwrap();
    assert_eq!(l.len(), 2, "one running and one ended: {l:?}");
    let ended = l.iter().find(|i| !i.running).unwrap();
    assert!(ended.id == docs.id && ended.note.contains("folder is gone"), "{ended:?}");
    assert!(!r.l.handles.lock().unwrap()[0].0.load(Ordering::SeqCst), "its server stopped");
    assert_eq!(r.m.list("amy").unwrap().len(), 1, "the ending is said once");
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.ended"));
    // a server that stops by itself ends the share the same way
    r.l.handles.lock().unwrap()[1].0.store(false, Ordering::SeqCst);
    let l = r.m.list("amy").unwrap();
    assert!(l.len() == 1 && !l[0].running, "{l:?}");
}

#[test]
fn a_sign_out_ends_that_persons_shares_and_cards_and_no_one_elses() {
    let r = rig("signout");
    start(&r, "amy", "Music", false);
    start(&r, "bob", "Documents", false);
    let pending = r.m.ask("amy", "files", &req("Music", false)).unwrap();
    r.m.end_user("amy");
    assert!(!r.l.handles.lock().unwrap()[0].0.load(Ordering::SeqCst));
    assert!(r.l.handles.lock().unwrap()[1].0.load(Ordering::SeqCst), "another person's share runs on");
    assert!(r.m.answer("amy", &pending.call, true).is_err(), "a waiting card went with the sign-out");
    assert!(r.m.list("amy").unwrap().iter().all(|i| !i.running));
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.signed_out"));
}

#[test]
fn a_server_that_cannot_start_leaves_nothing_running_and_says_why() {
    let r = rig("fail");
    r.l.fail.store(true, Ordering::SeqCst);
    let a = r.m.ask("amy", "files", &req("Music", false)).unwrap();
    let e = r.m.answer("amy", &a.call, true).unwrap_err();
    assert!(e.contains("port is taken"), "{e}");
    assert!(r.m.list("amy").unwrap().is_empty());
}

// ------------------------------------------------------------------ the real server over loopback

struct NoFirewall(Mutex<Vec<String>>);

impl SharePorts for NoFirewall {
    fn open(&self, port: u16) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("open {port}"));
        Ok(())
    }
    fn close(&self, port: u16) {
        self.0.lock().unwrap().push(format!("close {port}"));
    }
}

fn client(port: u16, user: &str, key: &crate::sshkey::KeyPair) -> Result<crate::rf_sftp::SftpFs<crate::rf_ssh::Ssh<std::net::TcpStream>>, String> {
    let s = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let ssh = crate::rf_ssh::connect(s, user, None, Some(key), &|_k, _fp| true, stop).map_err(|e| format!("{e:?}"))?;
    crate::rf_sftp::SftpFs::start(ssh)
}

/// The REAL launcher: a socket on loopback, the in-house SSH server and the folder jail. A client with the person's key sees the folder as `/`; the neighbours and the home do not exist; a wrong key is
/// refused; read only refuses a write; Stop closes the port.
#[test]
fn the_real_share_serves_one_folder_over_ssh_and_nothing_above_it_and_stop_closes_the_port() {
    use iyakki_sshfs::remotefs::RemoteFs;
    let root = tmp("real");
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(home.join("Music/album")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Music/song.mp3"), "la la").unwrap();
    std::fs::write(home.join("Music/.hidden"), "h").unwrap();
    std::fs::write(home.join("Documents/tax.txt"), "TOP SECRET").unwrap();
    std::fs::write(home.join("top.txt"), "above").unwrap();
    std::os::unix::fs::symlink(home.join("Documents"), home.join("Music/link_out")).unwrap();
    let owner = crate::sshkey::KeyPair::from_seed([7; 32], "amy-laptop");
    crate::sftp::add_key(&data, "amy", &owner.public_line()).unwrap();
    let stranger = crate::sshkey::KeyPair::from_seed([9; 32], "stranger");
    let fw = Arc::new(NoFirewall(Mutex::new(Vec::new())));
    let launcher = Arc::new(SftpFolderLauncher::new(&data, fw.clone(), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_host("127.0.0.1"));
    let (h2, d2) = (home.clone(), data.clone());
    let m = FolderShares::new(launcher, Arc::new(move |_u: &str| h2.clone()), Arc::new(move |u: &str| !crate::sftp::user_keys(&d2, u).is_empty()), Arc::new(|_u: &str, _e: &str, _d: &str| {}));
    let a = m.ask("amy", "files", &req("Music", false)).unwrap();
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    assert!(fw.0.lock().unwrap().iter().any(|l| l == &format!("open {port}")), "the firewall opened this port only while shared");
    let mut c = client(port, "amy", &owner).expect("the owner's key logs in");
    let (_, list) = c.list("/").unwrap();
    let names: Vec<String> = list.iter().map(|e| e.name.clone()).collect();
    assert!(names.contains(&"song.mp3".to_string()) && names.contains(&"album".to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with('.') || n == "link_out" || n == "Documents" || n == "top.txt"), "{names:?}");
    let mut out = Vec::new();
    c.download("/song.mp3", 0, &mut out, &mut |_| true).unwrap();
    assert_eq!(out, b"la la");
    for bad in ["/../top.txt", "/../Documents/tax.txt", "/link_out/tax.txt", "/.hidden"] {
        let mut o = Vec::new();
        assert!(c.download(bad, 0, &mut o, &mut |_| true).is_err() && o.is_empty(), "{bad}");
    }
    assert!(c.mkdir("/made").is_err() && !home.join("Music/made").exists(), "read only refuses a change");
    assert!(c.remove_file("/song.mp3").is_err() && home.join("Music/song.mp3").exists());
    assert!(client(port, "amy", &stranger).is_err(), "a key that is not the person's is refused");
    assert!(client(port, "bob", &owner).is_err(), "only the person who started the share logs in");
    drop(c);
    m.stop("amy", &info.id).unwrap();
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err() || client(port, "amy", &owner).is_err(), "Stop closed the port");
    assert!(fw.0.lock().unwrap().iter().any(|l| l == &format!("close {port}")), "the firewall closed again");
    let _ = Path::new("");
}

// ------------------------------------------------------------------ DLNA, the second protocol of the same switch (F-SDK-9966)

fn dreq(folder: &str) -> NetShareRequest {
    NetShareRequest { protocol: "dlna".into(), folder: folder.into(), writable: false }
}

#[test]
fn a_dlna_card_says_who_can_see_it_needs_no_key_and_nothing_starts_before_a_yes() {
    let r = rig("dlna-card");
    r.has_key.store(false, Ordering::SeqCst);
    let a = r.m.ask("amy", "files", &dreq("Music")).unwrap();
    for word in ["DLNA", "Music", "iyakki-test.local:", "read only", "local network", "no sign-in"] {
        assert!(a.card.contains(word), "the card names `{word}`: {}", a.card);
    }
    assert!(!a.card.contains("public key") && !a.card.contains(r.home.to_str().unwrap()), "{}", a.card);
    assert!(r.dlna.started.lock().unwrap().is_empty() && r.l.started.lock().unwrap().is_empty(), "asking opened nothing");
    let info = r.m.answer("amy", &a.call, true).unwrap().unwrap();
    assert_eq!((info.protocol.as_str(), info.writable, info.running), ("dlna", false, true));
    assert_eq!(r.dlna.started.lock().unwrap().len(), 1, "the media launcher served it");
    assert!(r.l.started.lock().unwrap().is_empty(), "the SSH launcher did not");
    assert_eq!(r.dlna.started.lock().unwrap()[0].1, std::fs::canonicalize(r.home.join("Music")).unwrap());
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.started dlna Music"));
}

#[test]
fn a_dlna_share_is_never_writable_and_a_core_without_the_media_launcher_says_so() {
    let r = rig("dlna-rw");
    let e = r.m.ask("amy", "files", &NetShareRequest { writable: true, ..dreq("Music") }).unwrap_err();
    assert!(e.contains("read only"), "{e}");
    let bare = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(|_u: &str| PathBuf::new()), Arc::new(|_u: &str| true), Arc::new(|_u: &str, _e: &str, _d: &str| {}));
    let e = bare.ask("amy", "files", &dreq("Music")).unwrap_err();
    assert!(e.contains("media server") && e.contains("SFTP"), "{e}");
}

#[test]
fn a_dlna_share_is_listed_as_dlna_stops_on_stop_and_ends_with_its_folder() {
    let r = rig("dlna-life");
    let info = {
        let a = r.m.ask("amy", "files", &dreq("Music")).unwrap();
        r.m.answer("amy", &a.call, true).unwrap().unwrap()
    };
    let sftp = start(&r, "amy", "Documents", false);
    let listed = r.m.list("amy").unwrap();
    assert_eq!(listed.iter().map(|i| i.protocol.as_str()).collect::<Vec<_>>(), ["dlna", "sftp"]);
    r.dlna.handles.lock().unwrap()[0].1.lock().unwrap().push("a TV".into());
    assert_eq!(r.m.list("amy").unwrap()[0].connected, ["a TV"]);
    r.m.stop("amy", &info.id).unwrap();
    assert!(!r.dlna.handles.lock().unwrap()[0].0.load(Ordering::SeqCst) && r.l.handles.lock().unwrap()[0].0.load(Ordering::SeqCst), "Stop ended only the media share");
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.stopped dlna Music"));
    let a = r.m.ask("amy", "files", &dreq("Music")).unwrap();
    r.m.answer("amy", &a.call, true).unwrap();
    std::fs::remove_dir_all(r.home.join("Music")).unwrap();
    let gone: Vec<_> = r.m.list("amy").unwrap().into_iter().filter(|i| !i.running).collect();
    assert_eq!((gone.len(), gone[0].protocol.as_str()), (1, "dlna"));
    assert!(gone[0].note.contains("folder is gone"), "{}", gone[0].note);
    let _ = sftp;
}

fn http_get(port: u16, path: &str) -> (u16, Vec<u8>) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    // one write (`write!` on a bare socket sends the pieces one by one)
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw.len(), |i| i + 4);
    let status = String::from_utf8_lossy(&raw[..at]).split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, raw[at..].to_vec())
}

/// The REAL media launcher over loopback: players get the pages and the files of the ONE folder, nothing of its neighbours, and Stop closes the port.
#[test]
fn the_real_dlna_share_serves_the_media_of_one_folder_only_and_stop_closes_the_port() {
    let root = tmp("dlna-real");
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(home.join("Music")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Music/song.mp3"), "la la").unwrap();
    std::fs::write(home.join("Documents/other.mp3"), "NOT SHARED").unwrap();
    let fw = Arc::new(NoFirewall(Mutex::new(Vec::new())));
    let dlna = Arc::new(DlnaFolderLauncher::new(&data, fw.clone(), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_host("127.0.0.1").on_loopback_for_tests());
    let (h2, d2) = (home.clone(), data.clone());
    let m = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(move |_u: &str| h2.clone()), Arc::new(move |u: &str| !crate::sftp::user_keys(&d2, u).is_empty()), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_dlna(dlna);
    let a = m.ask("amy", "files", &dreq("Music")).unwrap();
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    assert!(fw.0.lock().unwrap().iter().any(|l| l == &format!("open {port}")), "the firewall opened this port while shared");
    assert_eq!(http_get(port, "/upnp/device.xml").0, 200);
    let (code, body) = http_get(port, "/upnp/media/a0");
    assert_eq!((code, body.as_slice()), (200, b"la la".as_slice()), "the song of the folder");
    assert_eq!(http_get(port, "/upnp/media/a1").0, 404, "there is no second item: the neighbour folder is not served");
    m.stop("amy", &info.id).unwrap();
    // Stop joins the listener thread, so the listener is closed when it returns. The port NUMBER may be taken again at once by another parallel test (the launcher picks it with bind(0), frees it, and the
    // other tests do the same): a connect that works then reaches THAT listener, not ours. So the check is "our server no longer answers", not "nothing listens".
    let ours = |p: u16| match std::net::TcpStream::connect(("127.0.0.1", p)) {
        Err(_) => false,
        Ok(_) => {
            let (code, body) = http_get(p, "/upnp/device.xml");
            code == 200 && String::from_utf8_lossy(&body).contains("IYAKKI (amy)")
        }
    };
    assert!(!ours(port), "Stop closed the port: our media server still answers");
    assert!(fw.0.lock().unwrap().iter().any(|l| l == &format!("close {port}")), "the firewall closed again");
}

/// F-SDK-9966: a player that only asks for pages and files (never subscribes to changes) is a connected player too, for a while, and the list names it once.
#[test]
fn a_player_that_only_fetches_is_listed_as_connected_once_and_not_after_it_has_gone_quiet() {
    let root = tmp("dlna-seen");
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(home.join("Music")).unwrap();
    std::fs::write(home.join("Music/song.mp3"), "la la").unwrap();
    let fw = Arc::new(NoFirewall(Mutex::new(Vec::new())));
    let dlna = Arc::new(DlnaFolderLauncher::new(&data, fw.clone(), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_host("127.0.0.1").on_loopback_for_tests());
    let (h2, d2) = (home.clone(), data.clone());
    let m = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(move |_u: &str| h2.clone()), Arc::new(move |u: &str| !crate::sftp::user_keys(&d2, u).is_empty()), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_dlna(dlna);
    let a = m.ask("amy", "files", &dreq("Music")).unwrap();
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    assert!(m.list("amy").unwrap().iter().all(|i| i.connected.is_empty()), "nobody has asked yet");
    assert_eq!(http_get(port, "/upnp/media/a0").0, 200);
    assert_eq!(http_get(port, "/upnp/device.xml").0, 200);
    let seen = m.list("amy").unwrap().into_iter().find(|i| i.id == info.id).unwrap().connected;
    assert_eq!(seen, vec!["player at 127.0.0.1".to_string()], "one line for one player however many requests");
    m.stop("amy", &info.id).unwrap();
}

// ------------------------------------------------------------------ FTPS, the third protocol of the same switch (F-SDK-9986)

fn freq(folder: &str, writable: bool) -> NetShareRequest {
    NetShareRequest { protocol: "ftps".into(), folder: folder.into(), writable }
}

#[test]
fn an_ftps_card_says_the_share_has_its_own_password_and_the_fingerprint_needs_no_key_and_nothing_starts_before_a_yes() {
    let r = rig("ftps-card");
    r.has_key.store(false, Ordering::SeqCst);
    let a = r.m.ask("amy", "files", &freq("Music", false)).unwrap();
    for word in ["FTPS", "Music", "iyakki-test.local:", "read only", "password", "SHA256:fakefingerprint", "local network"] {
        assert!(a.card.contains(word), "the card names `{word}`: {}", a.card);
    }
    assert!(!a.card.contains("public key") && !a.card.contains(r.home.to_str().unwrap()), "{}", a.card);
    assert!(!a.card.contains("your own account name and password") && !a.card.contains("as you with your password"), "the account password is never asked for: {}", a.card);
    assert!(a.card.contains("password of its own"), "{}", a.card);
    assert!(r.ftps.started.lock().unwrap().is_empty(), "asking opened nothing");
    let info = r.m.answer("amy", &a.call, true).unwrap().unwrap();
    assert_eq!((info.protocol.as_str(), info.writable, info.running), ("ftps", false, true));
    // the share's own random password is on the card of the running share (and in the list), never the account's
    assert!(info.password.len() >= 16 && info.password.chars().all(|c| c.is_ascii_alphanumeric()), "{:?}", info.password);
    assert_eq!(r.m.list("amy").unwrap().into_iter().find(|i| i.id == info.id).unwrap().password, info.password);
    let second = { let a2 = r.m.ask("amy", "files", &freq("Documents", false)).unwrap(); r.m.answer("amy", &a2.call, true).unwrap().unwrap() };
    assert_ne!(second.password, info.password, "every share has its own");
    assert!(!r.log.lock().unwrap().join("\n").contains(&info.password), "the password is not in the audit lines");
    assert_eq!(r.ftps.started.lock().unwrap().len(), 2, "the FTPS launcher served both shares");
    assert!(r.l.started.lock().unwrap().is_empty() && r.dlna.started.lock().unwrap().is_empty());
    assert_eq!(r.ftps.started.lock().unwrap()[0].1, std::fs::canonicalize(r.home.join("Music")).unwrap());
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.started ftps Music"));
    // a writable card says so
    let w = r.m.ask("amy", "files", &freq("Documents", true)).unwrap();
    assert!(w.card.contains("CHANGE") && !w.card.contains("read only"), "{}", w.card);
}

#[test]
fn ftps_is_refused_in_words_without_a_launcher_or_a_sign_in_and_plain_ftp_is_never_offered() {
    let r = rig("ftps-no");
    *r.ftps.not_ready.lock().unwrap() = Some("FTPS needs the account sign-in, which is not ready yet".into());
    assert!(r.m.ask("amy", "files", &freq("Music", false)).unwrap_err().contains("sign-in"));
    assert!(r.ftps.started.lock().unwrap().is_empty());
    let e = r.m.ask("amy", "files", &NetShareRequest { protocol: "ftp".into(), folder: "Music".into(), writable: false }).unwrap_err();
    assert!(e.contains("plain FTP") && e.contains("FTPS"), "{e}");
    // a core without the launcher
    let bare = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(|_u: &str| PathBuf::from("/nonexistent")), Arc::new(|_u: &str| true), Arc::new(|_u: &str, _e: &str, _d: &str| {}));
    assert!(bare.ask("amy", "files", &freq("Music", false)).unwrap_err().contains("no FTPS server"));
    assert!(r.log.lock().unwrap().join("\n").contains("net_share.refused"));
}

/// The ports of the firewall as a list a test can read: single ports and ranges, in the order they were asked.
struct RecPorts(Mutex<Vec<String>>);

impl SharePorts for RecPorts {
    fn open(&self, port: u16) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("open {port}"));
        Ok(())
    }
    fn close(&self, port: u16) {
        self.0.lock().unwrap().push(format!("close {port}"));
    }
    fn open_range(&self, lo: u16, hi: u16) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("open {lo}-{hi}"));
        Ok(())
    }
    fn close_range(&self, lo: u16, hi: u16) {
        self.0.lock().unwrap().push(format!("close {lo}-{hi}"));
    }
}

fn pin_of(card: &str) -> String {
    let at = card.find("SHA256:").expect("the card shows the fingerprint");
    card[at..].split(|c: char| c.is_whitespace() || c == '.' && false).next().unwrap().trim_end_matches(['.', ',']).to_string()
}

/// The REAL launcher over loopback with the in-house FTP client as the peer: the person's own password logs in (a wrong one and another account do not), the folder is `/` and nothing above it is
/// reachable, read only refuses a change, the ports (control and the passive range) are in the firewall only while shared, Stop closes them and the port.
#[test]
fn the_real_ftps_share_serves_one_folder_with_the_persons_password_and_the_ports_are_open_only_while_shared() {
    use iyakki_sshfs::remotefs::RemoteFs;
    let root = tmp("ftps-real");
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(home.join("Music/album")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Music/song.mp3"), "la la").unwrap();
    std::fs::write(home.join("Music/.hidden"), "h").unwrap();
    std::fs::write(home.join("Documents/tax.txt"), "TOP SECRET").unwrap();
    std::fs::write(home.join("top.txt"), "above").unwrap();
    std::os::unix::fs::symlink(home.join("Documents"), home.join("Music/link_out")).unwrap();
    let fw = Arc::new(RecPorts(Mutex::new(Vec::new())));
    let audit: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let a2 = audit.clone();
    let launcher = Arc::new(FtpsFolderLauncher::new(fw.clone(), Arc::new(move |u: &str, e: &str, d: &str| a2.lock().unwrap().push(format!("{u} {e} {d}")))).with_host("127.0.0.1").with_private_counters().on_loopback_for_tests());
    let (h2, d2) = (home.clone(), data.clone());
    let m = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(move |_u: &str| h2.clone()), Arc::new(move |u: &str| !crate::sftp::user_keys(&d2, u).is_empty()), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_ftps(launcher);
    let a = m.ask("amy", "files", &freq("Music", false)).unwrap();
    assert!(fw.0.lock().unwrap().is_empty(), "asking opened no port");
    let pin = pin_of(&a.card);
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    let ranges: Vec<String> = fw.0.lock().unwrap().iter().filter(|l| l.starts_with("open ") && l.contains('-')).cloned().collect();
    assert!(fw.0.lock().unwrap().iter().any(|l| l == &format!("open {port}")) && ranges.len() == 1, "{:?}", fw.0.lock().unwrap());
    let connect = |user: &str, pw: &str, pin: &str| {
        let pin = pin.to_string();
        crate::rf_ftp::connect("127.0.0.1", port, user, pw, true, &move |f| f == pin, Arc::new(AtomicBool::new(false)))
    };
    let pw = info.password.clone();
    assert!(connect("amy", "wrong", &pin).is_err(), "a wrong password is refused");
    assert!(connect("amy", "hunter2", &pin).is_err(), "the account's own password is not the share's");
    assert!(connect("bob", &pw, &pin).is_err(), "only the person who started the share logs in");
    assert!(connect("amy", &pw, "SHA256:another").is_err(), "the pinned fingerprint is checked before the password is sent");
    let mut c = connect("amy", &pw, &pin).unwrap_or_else(|e| panic!("{e}"));
    let (_, list) = c.list("/").unwrap();
    let names: Vec<String> = list.iter().map(|e| e.name.clone()).collect();
    assert!(names.contains(&"song.mp3".to_string()) && names.contains(&"album".to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with('.') || n == "link_out" || n == "Documents" || n == "top.txt"), "{names:?}");
    let mut out = Vec::new();
    c.download("/song.mp3", 0, &mut out, &mut |_| true).unwrap();
    assert_eq!(out, b"la la");
    for bad in ["/../top.txt", "/../Documents/tax.txt", "/link_out/tax.txt", "/.hidden"] {
        let mut o = Vec::new();
        assert!(c.download(bad, 0, &mut o, &mut |_| true).is_err() && o.is_empty(), "{bad}");
    }
    assert!(c.mkdir("/made").is_err() && !home.join("Music/made").exists(), "read only refuses a change");
    assert!(c.upload("/up.txt", 0, &mut &b"x"[..], &mut |_| true).is_err() && !home.join("Music/up.txt").exists());
    let who = iyakki_testkit::wait_for_state(std::time::Duration::from_secs(10), || {
        let c = m.list("amy").unwrap().into_iter().find(|i| i.id == info.id).map(|i| i.connected).unwrap_or_default();
        if c.is_empty() { Err("nobody is listed yet".to_string()) } else { Ok(c) }
    });
    assert!(who[0].contains("amy") && who[0].contains("127.0.0.1"), "{who:?}");
    drop(c);
    m.stop("amy", &info.id).unwrap();
    assert!(ftps_share_is_gone(port, "amy", &pw, &pin), "Stop closed the port: our share no longer takes its own login");
    let log = fw.0.lock().unwrap().clone();
    let range = ranges[0].trim_start_matches("open ");
    assert!(log.iter().any(|l| l == &format!("close {port}")) && log.iter().any(|l| l == &format!("close {range}")), "the firewall closed the control port and the range again: {log:?}");
    assert!(audit.lock().unwrap().iter().any(|l| l.contains("ftps.login_failed")), "{:?}", audit.lock().unwrap());
}

/// Too many wrong passwords from one address are throttled: the right password is refused for a while, and nothing about the password reaches the audit lines.
#[test]
fn wrong_passwords_are_throttled_per_address_and_the_audit_never_holds_a_password() {
    let root = tmp("ftps-throttle");
    let home = root.join("home");
    std::fs::create_dir_all(home.join("Music")).unwrap();
    let fw = Arc::new(RecPorts(Mutex::new(Vec::new())));
    let audit: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let a2 = audit.clone();
    let launcher = Arc::new(FtpsFolderLauncher::new(fw, Arc::new(move |u: &str, e: &str, d: &str| a2.lock().unwrap().push(format!("{u} {e} {d}")))).with_host("127.0.0.1").with_private_counters().on_loopback_for_tests());
    let h2 = home.clone();
    let m = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(move |_u: &str| h2.clone()), Arc::new(|_u: &str| true), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_ftps(launcher);
    let a = m.ask("amy", "files", &freq("Music", true)).unwrap();
    let pin = pin_of(&a.card);
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    let connect = |pw: &str| {
        let pin = pin.clone();
        crate::rf_ftp::connect("127.0.0.1", port, "amy", pw, true, &move |f| f == pin, Arc::new(AtomicBool::new(false)))
    };
    for _ in 0..12 {
        let _ = connect("s3cret-guess");
    }
    assert!(connect(&info.password).is_err(), "the address is blocked for a while after many failures");
    assert!(!audit.lock().unwrap().iter().any(|l| l.contains("s3cret-guess") || l.contains(&info.password)), "{:?}", audit.lock().unwrap());
    m.stop("amy", &info.id).unwrap();
}

fn peer(i: u8) -> std::net::IpAddr {
    std::net::Ipv4Addr::new(10, 0, 1, i).into()
}

fn noop_audit() -> AuditTo {
    Arc::new(|_u: &str, _e: &str, _d: &str| {})
}

/// H3: one counter per ACCOUNT for the whole process, shared by every share of that account: five wrong passwords lock it for 30 s, the next five for 60 s, then 120 s ... up to an hour; a right login clears it.
#[test]
fn the_account_counter_locks_for_longer_each_time_and_a_right_login_clears_it() {
    let f = AccountFails::default();
    assert!(!f.blocked("amy", 1000));
    for _ in 0..4 {
        assert_eq!(f.failed("amy", 1000), None, "four wrong ones lock nothing yet");
    }
    assert_eq!(f.failed("amy", 1000), Some(1030), "the fifth locks for 30 seconds");
    assert!(f.blocked("amy", 1029) && !f.blocked("amy", 1030));
    assert!(!f.blocked("bob", 1010), "another account is not touched");
    for _ in 0..4 {
        f.failed("amy", 1100);
    }
    assert_eq!(f.failed("amy", 1100), Some(1160), "the second lock is twice as long");
    for _ in 0..4 {
        f.failed("amy", 2000);
    }
    assert_eq!(f.failed("amy", 2000), Some(2120), "and the third twice again");
    for i in 0..40 {
        f.failed("amy", 10_000 + i);
    }
    let until = f.failed("amy", 20_000).or(Some(0)).unwrap();
    assert!(until == 0 || until - 20_000 <= 3600, "never more than an hour");
    f.cleared("amy");
    assert!(!f.blocked("amy", 20_001));
    assert_eq!(f.failed("amy", 30_000), None, "the count starts again after a right login");
}

/// H3: wrong passwords from many addresses, against ANY share of the account, are counted together; the right password is refused while locked; nothing here asks the screen sign-in (there is none to ask).
#[test]
fn wrong_passwords_from_many_addresses_and_many_shares_lock_the_account_together() {
    use iyakki_sshfs::ftps_server::FtpGate;
    let root = tmp("ftps-acct-cap");
    let fails = Arc::new(AccountFails::default());
    let mk = |secret: &str| FtpsGate::new("amy", &root, false, secret.to_string(), noop_audit(), fails.clone(), None);
    let (one, two) = (mk("share-one-secret"), mk("share-two-secret"));
    for i in 0..3u8 {
        assert!(one.login("amy", "guess", peer(i)).is_none());
    }
    for i in 10..12u8 {
        assert!(two.login("amy", "guess", peer(i)).is_none());
    }
    // five wrong ones in all: the account is locked, so even the right password of a share that saw no failure is refused
    assert!(two.login("amy", "share-two-secret", peer(99)).is_none());
    assert!(one.login("amy", "share-one-secret", peer(98)).is_none());
}

/// A right password logs in on a quiet account, and only the share's own (the secret of another share, or any other text, does not).
#[test]
fn only_the_shares_own_password_logs_in() {
    use iyakki_sshfs::ftps_server::FtpGate;
    let root = tmp("ftps-acct-ok");
    let gate = FtpsGate::new("amy", &root, false, "the-share-secret".into(), noop_audit(), Arc::new(AccountFails::unlimited_for_tests()), None);
    for p in ["", "hunter2", "the-share-secre", "the-share-secret ", "THE-SHARE-SECRET"] {
        assert!(gate.login("amy", p, peer(1)).is_none(), "{p:?}");
    }
    assert!(gate.login("bob", "the-share-secret", peer(1)).is_none(), "only the owner");
    assert!(gate.login("amy", "the-share-secret", peer(1)).is_some());
}

/// H3: the person is told in the inbox (once per kind of event) about wrong passwords, and the share stops by itself after 20 of them, saying so.
#[test]
fn wrong_passwords_leave_an_inbox_notice_and_twenty_stop_the_share() {
    use iyakki_sshfs::ftps_server::FtpGate;
    let root = tmp("ftps-trip");
    let notes: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let n2 = notes.clone();
    let notice: FtpsNotice = Arc::new(move |user: &str, title: &str, body: &str| n2.lock().unwrap().push((user.to_string(), format!("{title}: {body}"))));
    // a fresh counter per address would lock the account at five; this test is about the share's own tally, so the account counter is one nobody shares and the lockout is not the thing under test
    let gate = FtpsGate::new("amy", &root, false, "the-share-secret".into(), noop_audit(), Arc::new(AccountFails::unlimited_for_tests()), Some(notice));
    assert!(!gate.tripped());
    assert!(gate.login("amy", "guess", peer(1)).is_none());
    assert_eq!(notes.lock().unwrap().len(), 1, "the first wrong password is told");
    assert_eq!(notes.lock().unwrap()[0].0, "amy");
    assert!(!notes.lock().unwrap()[0].1.contains("guess") && !notes.lock().unwrap()[0].1.contains("the-share-secret"), "no password in the notice");
    for i in 2..20u8 {
        gate.login("amy", "guess", peer(i));
    }
    assert!(!gate.tripped(), "19 wrong ones");
    gate.login("amy", "guess", peer(30));
    assert!(gate.tripped(), "the twentieth stops the share");
    assert!(notes.lock().unwrap().iter().any(|(_, t)| t.contains("stopped")), "{:?}", notes.lock().unwrap());
    assert!(gate.login("amy", "the-share-secret", peer(31)).is_none(), "a tripped share takes no login, even the right password");
}

/// Is the FTPS share that listened on `port` gone? "Nothing listens on the port" is the wrong question in a parallel test run: the launcher picks a free
/// port number, and when the share stops the number is free for the next test at once (gate 2026-12-15: "the port is closed" failed in parallel, passed alone).
/// So: gone means nothing listens there, or what listens there does not take our share's login with our share's certificate pin.
fn ftps_share_is_gone(port: u16, user: &str, password: &str, pin: &str) -> bool {
    if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        return true;
    }
    let pin = pin.to_string();
    crate::rf_ftp::connect("127.0.0.1", port, user, password, true, &move |f| f == pin, Arc::new(AtomicBool::new(false))).is_err()
}

#[test]
fn a_port_number_taken_again_by_someone_else_is_not_our_share_still_running() {
    // somebody else's listener on the port our share had (what a parallel test does): it accepts and hangs up, it is no FTPS server of ours
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let (s2, l2) = (stop.clone(), other.try_clone().unwrap());
    let t = std::thread::spawn(move || {
        for c in l2.incoming() {
            drop(c);
            if s2.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
        }
    });
    assert!(ftps_share_is_gone(port, "amy", "the-share-password", "SHA256:our-pin"), "a foreign listener on the old port number is not our share");
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = std::net::TcpStream::connect(("127.0.0.1", port)); // wakes the accept loop so the thread ends
    t.join().unwrap();
    drop(other);
    // and a port nobody listens on is gone too
    assert!(ftps_share_is_gone(port, "amy", "the-share-password", "SHA256:our-pin"));
}

/// H3: through the real launcher: twenty wrong passwords stop the running share (the list says why once), and the person has a notice.
#[test]
fn the_real_share_stops_by_itself_after_many_wrong_passwords_and_says_why() {
    let root = tmp("ftps-trip-real");
    let home = root.join("home");
    std::fs::create_dir_all(home.join("Music")).unwrap();
    let fw = Arc::new(RecPorts(Mutex::new(Vec::new())));
    let notes: Arc<Mutex<Vec<String>>> = Arc::default();
    let n2 = notes.clone();
    let launcher = Arc::new(
        FtpsFolderLauncher::new(fw, noop_audit())
            .with_host("127.0.0.1")
            .with_private_counters()
            .with_notice(Arc::new(move |_u: &str, t: &str, b: &str| n2.lock().unwrap().push(format!("{t}: {b}"))))
            .with_max_wrong_for_tests(3)
            .on_loopback_for_tests(),
    );
    let h2 = home.clone();
    let m = FolderShares::new(Arc::new(FakeLauncher::default()), Arc::new(move |_u: &str| h2.clone()), Arc::new(|_u: &str| true), noop_audit()).with_ftps(launcher);
    let a = m.ask("amy", "files", &freq("Music", true)).unwrap();
    let pin = pin_of(&a.card);
    let info = m.answer("amy", &a.call, true).unwrap().unwrap();
    let port: u16 = info.address.rsplit(':').next().unwrap().parse().unwrap();
    for _ in 0..3 {
        let p = pin.clone();
        assert!(crate::rf_ftp::connect("127.0.0.1", port, "amy", "nope", true, &move |f| f == p, Arc::new(AtomicBool::new(false))).is_err());
    }
    let ended = iyakki_testkit::wait_for_state(std::time::Duration::from_secs(15), || {
        let l = m.list("amy").unwrap();
        match l.into_iter().find(|i| i.id == info.id && !i.running) {
            Some(i) => Ok(i),
            None => Err("the share still runs".to_string()),
        }
    });
    assert!(ended.note.contains("wrong password"), "{}", ended.note);
    assert!(notes.lock().unwrap().iter().any(|n| n.contains("stopped")), "{:?}", notes.lock().unwrap());
    assert!(ftps_share_is_gone(port, "amy", &info.password, &pin), "the port is closed: the stopped share no longer takes its own login");
}

/// KI-6150: the certificate is kept in a private file: a second launcher (the core after a restart) shows the same fingerprint; a damaged file is replaced by a new certificate.
#[test]
fn the_ftps_certificate_survives_a_restart_in_a_private_file() {
    use std::os::unix::fs::PermissionsExt;
    let root = tmp("ftps-cert-keep");
    let file = root.join("ftps-share.pem");
    let mk = || FtpsFolderLauncher::new(Arc::new(RecPorts(Mutex::new(Vec::new()))), Arc::new(|_u: &str, _e: &str, _d: &str| {})).with_host("127.0.0.1").with_cert_file(&file);
    let first = mk().identity().unwrap().unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(mk().identity().unwrap().unwrap(), first, "the same fingerprint after a restart");
    std::fs::write(&file, "not a certificate").unwrap();
    let again = mk().identity().unwrap().unwrap();
    assert_ne!(again, first, "a damaged file is replaced");
    assert_eq!(mk().identity().unwrap().unwrap(), again);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
}
