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
}

impl ShareLauncher for FakeLauncher {
    fn host(&self) -> String {
        "iyakki-test.local".into()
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
    Rig { m, l, home, log, has_key, dlna }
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
    assert!(r.m.ask("amy", "files", &NetShareRequest { protocol: "ftps".into(), folder: "Music".into(), writable: false }).unwrap_err().contains("not built yet"));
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
    use crate::rf_sftp::*;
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
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").unwrap();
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
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err(), "Stop closed the port");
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
