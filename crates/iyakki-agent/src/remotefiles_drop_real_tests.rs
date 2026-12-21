//! F-SDK-2471 against the real thing: the REMOTE FILES app (`iyakki-app-remotefiles`) over the real port (`ServicesRemote` over the person's `Manager` and the
//! in-house SSH/SFTP client over a real TCP socket) talking to a REAL OpenSSH `sshd` started as the current user (see `sshtunnel_real_tests`). Files are dropped on the
//! app (`UiApp::drop_paths`, the route the shell uses) and the bytes are looked for in the server's folder on the real disk. Not covered: the window of a device and a
//! real pointer dragging a file onto it (the shell's `SdkAppTile::on_drop` is F-SDK-2701), FTPS, a server on another computer.

use super::*;
use crate::facets_b6::RemoteKitReal;
use crate::sshtunnel_real_tests::{find, start_sshd, temp};
use crate::webservice::tileremote::ServicesRemote;
use iyakki_app_remotefiles::RemoteFilesApp;
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

#[derive(Default)]
struct KeepSecrets(Mutex<BTreeMap<String, String>>);

impl Secrets for KeepSecrets {
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().cloned().collect()
    }
    fn get(&self, n: &str) -> Result<Zeroizing<String>, String> {
        self.0.lock().unwrap().get(n).map(|s| Zeroizing::new(s.clone())).ok_or_else(|| format!("no secret {n}"))
    }
    fn set(&self, n: &str, v: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(n.into(), v.into());
        Ok(())
    }
    fn delete(&self, n: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(n);
        Ok(())
    }
}

fn pattern(n: usize, salt: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + i / 251 + salt) % 251) as u8).collect()
}

fn tick(h: &mut Host<RemoteFilesApp>) {
    h.event(&UiEvent::Tick);
}

/// Ticks (the app polls the real port on its heartbeat) until `ok` holds.
fn until(h: &mut Host<RemoteFilesApp>, what: &str, ok: impl Fn(&RemoteFilesApp) -> bool) {
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        tick(h);
        if ok(&h.app) && !h.app.is_waiting() {
            Ok(())
        } else {
            Err(format!("{what}: screen `{}` path `{}` note {:?} items {:?}", h.app.screen_title(), h.app.path(), h.app.note(), h.app.items()))
        }
    })
}

fn files_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    v
}

#[test]
fn a_file_dropped_on_the_app_goes_over_a_real_sftp_connection_into_the_open_folder_and_the_replace_question_decides_what_the_server_holds() {
    for t in ["sshd", "ssh-keygen"] {
        if !iyakki_testkit::require_or_skip(t, find(t).is_some()) {
            return;
        }
    }
    let dir = temp("rfdrop");
    let key = dir.join("client_key");
    assert!(Command::new(find("ssh-keygen").unwrap()).args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap().success());
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let srv = start_sshd(&dir, public.trim());
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let serve = dir.join("serve");
    let host_files = dir.join("host-files");
    std::fs::create_dir_all(&serve).unwrap();
    std::fs::create_dir_all(&host_files).unwrap();
    std::fs::write(serve.join("old.txt"), b"already here").unwrap();
    let secrets = Arc::new(KeepSecrets::default());
    secrets.set("ssh.k1", &std::fs::read_to_string(&key).unwrap()).unwrap();
    let all = dir.clone();
    let local: LocalCheck = Arc::new(move |p: &str, write: bool| {
        let pb = PathBuf::from(p);
        let probe = if write { pb.parent().map(|x| x.to_path_buf()).unwrap_or_default() } else { pb.clone() };
        let real = std::fs::canonicalize(&probe).map_err(|_| "not found or not allowed".to_string())?;
        if !real.starts_with(&all) {
            return Err("outside the folders your account may use".into());
        }
        Ok(if write { real.join(pb.file_name().ok_or("no name")?) } else { real })
    });
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let a2 = audit.clone();
    let m = Arc::new(Manager::new(&dir.join("data"), "amy", Arc::new(NetConnector), secrets, local, Arc::new(move |e, d| a2.lock().unwrap().push(format!("{e} {d}"))), dir.join("Downloads").to_str().unwrap()));
    m.save(&Conn { name: "box".into(), host: "127.0.0.1".into(), port: srv.port, user: srv.user.clone(), proto: Proto::Sftp, auth: Auth::Key, key: "ssh.k1".into(), ..Conn::default() }, None, None).unwrap();

    let port = ServicesRemote::over(Arc::new(RemoteKitReal(m.clone())));
    let app = RemoteFilesApp::new(Box::new(port));
    let id = app.id();
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[id])), Box::new(MemWallpaper::default()));
    tick(&mut h);

    // no server open: the app says so and nothing leaves the computer
    let up = host_files.join("new.bin");
    std::fs::write(&up, pattern(200_000, 0)).unwrap();
    let note = h.app.drop_paths(&[up.display().to_string()]).expect("the app takes drops");
    assert!(note.contains("Open a server"), "{note}");
    assert_eq!(files_in(&serve), ["old.txt"]);

    // first contact: the card with the real host key; the person trusts it; the app connects over the real socket
    h.event(&UiEvent::Key(UiKey::Enter));
    until(&mut h, "the identity card", |a| a.on_card().is_some());
    let fp = h.app.on_card().unwrap().fingerprint.clone();
    assert!(fp.starts_with("SHA256:"), "{fp}");
    assert!(h.app.press_button("Trust"), "the card has its Trust button: {:?}", h.app.dialog_buttons());
    until(&mut h, "the browser", |a| a.in_browser() && a.connected());

    // walk down to the served folder, folder by folder, with the app's own list
    let rel: Vec<String> = serve.strip_prefix("/").unwrap().components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    for seg in rel {
        let want = h.app.items().into_iter().find(|i| i.trim_end_matches('/') == seg || i.starts_with(&format!("{seg}/")) || i.starts_with(&seg)).unwrap_or_else(|| panic!("no folder {seg} in {:?} at {}", h.app.items(), h.app.path()));
        assert!(h.app.press(&want), "press {want}");
        until(&mut h, "the folder", |a| a.path().ends_with(&format!("/{seg}")));
    }
    assert_eq!(h.app.path(), serve.display().to_string());
    assert!(h.app.names().contains(&"old.txt".to_string()), "{:?}", h.app.names());

    // a new file is dropped: it lands whole in the real folder, under its own name
    assert_eq!(h.app.drop_paths(&[up.display().to_string()]), Some(String::new()));
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        tick(&mut h);
        if serve.join("new.bin").exists() && m.transfers().iter().all(|t| t.state.finished()) { Ok(()) } else { Err(format!("not there yet: {:?}", m.transfers())) }
    });
    assert_eq!(std::fs::read(serve.join("new.bin")).unwrap(), pattern(200_000, 0));
    assert!(m.transfers().iter().all(|t| t.state == crate::remotefiles::State::Done), "{:?}", m.transfers());

    // the app reads the folder again by itself when the upload is done: the file is in its list
    until(&mut h, "the new file in the list", |a| a.names().contains(&"new.bin".to_string()));

    // the same name again (other bytes): the app asks first; No leaves the server's file as it was
    std::fs::write(&up, pattern(5_000, 7)).unwrap();
    let before = m.transfers().len();
    let note = h.app.drop_paths(&[up.display().to_string()]).unwrap();
    assert!(note.is_empty(), "{note}");
    // the listing the app holds must know the file is there (it was refreshed after the first upload) or the question is not asked
    assert!(h.app.screen_title().contains("Replace"), "the app should ask before replacing: screen `{}` items {:?}", h.app.screen_title(), h.app.names());
    assert!(h.app.press_button("Cancel"));
    tick(&mut h);
    assert_eq!(m.transfers().len(), before, "nothing was queued by the refused replace");
    assert_eq!(std::fs::read(serve.join("new.bin")).unwrap(), pattern(200_000, 0));

    // Yes replaces: the real file now holds the new bytes
    h.app.drop_paths(&[up.display().to_string()]);
    assert!(h.app.press_button("Replace"));
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        tick(&mut h);
        if std::fs::read(serve.join("new.bin")).map(|b| b == pattern(5_000, 7)).unwrap_or(false) { Ok(()) } else { Err("not replaced yet".to_string()) }
    });

    // several new files at once all land under their own names
    let (b, c) = (host_files.join("b.dat"), host_files.join("c.dat"));
    std::fs::write(&b, pattern(1_234, 1)).unwrap();
    std::fs::write(&c, pattern(4_321, 2)).unwrap();
    h.app.drop_paths(&[b.display().to_string(), c.display().to_string()]);
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        tick(&mut h);
        if serve.join("b.dat").exists() && serve.join("c.dat").exists() && std::fs::metadata(serve.join("c.dat")).map(|x| x.len() == 4_321).unwrap_or(false) { Ok(()) } else { Err("not there yet".to_string()) }
    });
    assert_eq!(std::fs::read(serve.join("b.dat")).unwrap(), pattern(1_234, 1));
    assert_eq!(std::fs::read(serve.join("c.dat")).unwrap(), pattern(4_321, 2));

    // a file that does not exist on this computer never reaches the server and the person is told
    h.app.drop_paths(&[host_files.join("ghost.bin").display().to_string()]);
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        tick(&mut h);
        if m.transfers().iter().any(|t| t.local.ends_with("ghost.bin") && t.state.finished()) || h.app.note().is_some_and(|(_, ok)| !ok) { Ok(()) } else { Err("no answer for the missing file".to_string()) }
    });
    assert!(!serve.join("ghost.bin").exists());
    assert!(audit.lock().unwrap().join("\n").contains("remotefiles.upload"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// F-SDK-5903 against the real thing (2026-12-20): the SFTP server as a PLACE of the one Files app (`iyakki_ui_sdk::remoteplace::RemotePlace`) over the real port
/// (`ServicesRemote` over the real `Manager`, the in-house SSH and SFTP client, a real TCP socket) to a REAL OpenSSH `sshd` started as the current user. Browse only:
/// nothing before the yes, an unpinned server refused in words with its REAL host-key fingerprint, then (pinned in the Remote files way) the real folder listed folders
/// first, a file brought into the downloads folder by the core's queue with the right bytes, the same file fetched again never replaces the first, a read of the bytes refused. Only the second
/// computer is missing (the server is on this one). To remove: delete this test.
#[test]
fn a_real_sftp_server_is_a_place_that_lists_its_real_folders_after_the_pin_and_brings_a_file_through_the_queue() {
    use iyakki_ui_sdk::places::{PlaceConnector, PlaceError};
    use iyakki_ui_sdk::remoteplace::RemotePlace;
    for t in ["sshd", "ssh-keygen"] {
        if !iyakki_testkit::require_or_skip(t, find(t).is_some()) {
            return;
        }
    }
    let dir = temp("rfplace");
    let key = dir.join("client_key");
    assert!(Command::new(find("ssh-keygen").unwrap()).args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap().success());
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let srv = start_sshd(&dir, public.trim());
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let serve = dir.join("serve");
    let downloads = dir.join("Downloads");
    std::fs::create_dir_all(serve.join("docs")).unwrap();
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(serve.join("docs").join("readme.md"), b"# read me").unwrap();
    std::fs::write(serve.join("alpha.bin"), pattern(300_000, 3)).unwrap();
    std::fs::write(serve.join("Beta.txt"), b"beta").unwrap();
    let secrets = Arc::new(KeepSecrets::default());
    secrets.set("ssh.k1", &std::fs::read_to_string(&key).unwrap()).unwrap();
    let all = dir.clone();
    let local: LocalCheck = Arc::new(move |p: &str, write: bool| {
        let pb = PathBuf::from(p);
        let probe = if write { pb.parent().map(|x| x.to_path_buf()).unwrap_or_default() } else { pb.clone() };
        let real = std::fs::canonicalize(&probe).map_err(|_| "not found or not allowed".to_string())?;
        if !real.starts_with(std::fs::canonicalize(&all).unwrap()) {
            return Err("outside the folders your account may use".into());
        }
        Ok(if write { real.join(pb.file_name().ok_or("no name")?) } else { real })
    });
    let m = Arc::new(Manager::new(&dir.join("data"), "amy", Arc::new(NetConnector), secrets, local, Arc::new(|_, _| {}), downloads.to_str().unwrap()));
    m.save(&Conn { name: "box".into(), host: "127.0.0.1".into(), port: srv.port, user: srv.user.clone(), proto: Proto::Sftp, auth: Auth::Key, key: "ssh.k1".into(), ..Conn::default() }, None, None).unwrap();
    let mut place = RemotePlace::new(Box::new(ServicesRemote::over(Arc::new(RemoteKitReal(m.clone())))), "box");

    // nothing is read before the yes
    assert!(matches!(place.list(""), Err(PlaceError::NotAllowed)));
    place.grant().unwrap();
    let rel = serve.strip_prefix("/").unwrap().display().to_string();
    // ask until the place says something other than "still working": the real server is not pinned, so its real fingerprint is named and nothing is listed
    let ask = |place: &mut RemotePlace, d: &str| -> Result<iyakki_ui_sdk::files::DirListing, PlaceError> {
        let mut out = None;
        iyakki_testkit::wait_for_state(Duration::from_secs(30), || match place.list(d) {
            Err(PlaceError::Busy(_)) => Err("still working".to_string()),
            other => {
                out = Some(other);
                Ok(())
            }
        });
        out.unwrap()
    };
    let refused = ask(&mut place, &rel).unwrap_err().sentence();
    assert!(refused.contains("not pinned") && refused.contains("SHA256:") && refused.contains("Remote files"), "{refused}");
    let fp = refused.split_whitespace().find(|w| w.starts_with("SHA256:")).unwrap().trim_end_matches(['.', ',']).to_string();
    // pinning is the Remote files way (a deliberate step with the fingerprint shown); then the real folder is listed, folders first, as the disk has it
    m.trust("box", &fp).unwrap();
    let l = ask(&mut place, &rel).unwrap();
    assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), vec![("docs", true), ("alpha.bin", false), ("Beta.txt", false)], "{:?}", l.entries);
    assert_eq!(l.entries.iter().find(|e| e.name == "alpha.bin").unwrap().size, 300_000);
    let inner = ask(&mut place, &format!("{rel}/docs")).unwrap();
    assert_eq!(inner.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["readme.md"]);
    assert!(ask(&mut place, &format!("{rel}/nowhere")).is_err(), "a folder the real server does not have is a sentence");

    // a failed listing dropped the session (the next ask opens a new one): look at the folder again, then the file is offered
    assert_eq!(ask(&mut place, &rel).unwrap().entries.len(), 3);
    // the bytes are never read into the app; a file is brought to the downloads folder by the core's queue, after the card
    assert!(matches!(place.read(&format!("{rel}/alpha.bin")), Err(PlaceError::Refused(_))));
    let card = place.fetch_card(&format!("{rel}/alpha.bin"), 300_000).unwrap();
    assert!(card.contains("alpha.bin") && card.contains("nothing on the server is changed"), "{card}");
    let id = place.fetch_start(&format!("{rel}/alpha.bin")).unwrap();
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || match place.fetch_state(id) {
        Some(f) if f.end.is_some() => {
            assert!(f.end.unwrap().is_ok(), "the real transfer failed");
            Ok(())
        }
        other => Err(format!("transfer not done: {:?}", other.map(|f| (f.done, f.total)))),
    });
    assert_eq!(std::fs::read(downloads.join("alpha.bin")).unwrap(), pattern(300_000, 3), "the real file arrived whole");
    assert_eq!(std::fs::read(serve.join("alpha.bin")).unwrap(), pattern(300_000, 3), "the server's file is as it was");
    // the same file again never replaces the one in downloads: the queue refuses it or fails it, and the bytes stay (the "already in" card needs the person's own
    // files port, which `ServicesRemote::over` does not have; the shell's `ServicesRemote::new` does)
    let again = place.fetch_start(&format!("{rel}/alpha.bin"));
    if let Ok(id2) = again {
        iyakki_testkit::wait_for_state(Duration::from_secs(30), || match place.fetch_state(id2) {
            Some(f) if f.end.is_some() => Ok(()),
            other => Err(format!("second transfer not over: {:?}", other.map(|f| (f.done, f.total)))),
        });
    }
    assert_eq!(std::fs::read(downloads.join("alpha.bin")).unwrap(), pattern(300_000, 3), "the file in downloads is as it was");
    place.sign_out();
    assert!(matches!(place.list(&rel), Err(PlaceError::NotAllowed)));
    let _ = std::fs::remove_dir_all(&dir);
}
