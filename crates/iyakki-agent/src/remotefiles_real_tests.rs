//! The remote files manager and its transfer queue against a REAL OpenSSH server (F-SDK-5903a): the system `sshd`, started as the current user on
//! a high port of 127.0.0.1 (see `sshtunnel_real_tests`), the real network connector (`NetConnector`: the in-house SSH client and SFTP over a real
//! TCP socket), a key made by the machine's `ssh-keygen` whose private half sits in the manager's secrets. The server's identity is shown, checked
//! against what `ssh-keygen -l` says of the host key, and trusted; a file is fetched through the queue into the download folder and files are put
//! into the server folder, replacing only when told. Not covered: the Files app's server place, the cards of the SDK, FTPS, a server on another computer.

use super::*;
use crate::sshtunnel_real_tests::{find, start_sshd, temp};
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

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + i / 251) % 251) as u8).collect()
}

fn wait_finished(m: &Manager, id: u64) -> TransferInfo {
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || m.transfers().into_iter().find(|t| t.id == id && t.state.finished()).ok_or_else(|| format!("transfer did not finish: {:?}", m.transfers())))
}

#[test]
fn a_real_sftp_server_shows_its_identity_is_trusted_and_the_queue_fetches_and_puts_files_replacing_only_when_told() {
    for t in ["sshd", "ssh-keygen"] {
        if !iyakki_testkit::require_or_skip(t, find(t).is_some()) {
            return;
        }
    }
    let dir = temp("rfreal");
    let key = dir.join("client_key");
    assert!(Command::new(find("ssh-keygen").unwrap()).args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap().success());
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let srv = start_sshd(&dir, public.trim());
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    // what the server's own host key is, as ssh-keygen reads it
    let host_fp = String::from_utf8_lossy(&Command::new(find("ssh-keygen").unwrap()).args(["-l", "-f"]).arg(dir.join("host_key.pub")).output().unwrap().stdout).split_whitespace().nth(1).unwrap().to_string();
    assert!(host_fp.starts_with("SHA256:"), "{host_fp}");

    let serve = dir.join("serve");
    let dl = dir.join("Downloads");
    std::fs::create_dir_all(&serve).unwrap();
    std::fs::create_dir_all(&dl).unwrap();
    std::fs::write(serve.join("a.bin"), pattern(300_000)).unwrap();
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
    let m = Arc::new(Manager::new(&dir.join("data"), "amy", Arc::new(NetConnector), secrets, local, Arc::new(move |e, d| a2.lock().unwrap().push(format!("{e} {d}"))), dl.to_str().unwrap()));
    m.save(&Conn { name: "box".into(), host: "127.0.0.1".into(), port: srv.port, user: srv.user.clone(), proto: Proto::Sftp, auth: Auth::Key, key: "ssh.k1".into(), ..Conn::default() }, None, None).unwrap();

    // first contact: the card shows the real host key's fingerprint and nothing is connected until the person trusts it
    let card = match m.open("box").unwrap() {
        Opened::Unknown(c) => c,
        o => panic!("{o:?}"),
    };
    assert_eq!((card.host.as_str(), card.port, card.fingerprint.as_str()), ("127.0.0.1", srv.port, host_fp.as_str()), "{card:?}");
    assert!(m.sessions().is_empty());
    assert!(m.trust("box", "SHA256:not-the-servers").is_err(), "only the shown identity can be trusted");
    m.trust("box", &card.fingerprint).unwrap();
    let s = match m.open("box").unwrap() {
        Opened::Ready(id) => id,
        o => panic!("{o:?}"),
    };
    let (_, entries) = m.list(s, serve.to_str().unwrap()).unwrap();
    assert_eq!(entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>(), ["a.bin"]);

    // a fetch through the queue into the download folder: the same bytes, no part file left
    let target = dl.join("a.bin");
    let id = m.start_transfer(&TransferReq { session: s, download: true, remote: serve.join("a.bin").to_str().unwrap().into(), local: target.to_str().unwrap().into(), overwrite: false }).unwrap();
    let i = wait_finished(&m, id);
    assert_eq!((i.state, i.done, i.total), (State::Done, 300_000, 300_000), "{i:?}");
    assert_eq!(std::fs::read(&target).unwrap(), pattern(300_000));
    assert!(!dl.join("a.bin.part").exists());
    // fetching again does not replace
    let id = m.start_transfer(&TransferReq { session: s, download: true, remote: serve.join("a.bin").to_str().unwrap().into(), local: target.to_str().unwrap().into(), overwrite: false }).unwrap();
    assert_eq!(wait_finished(&m, id).state, State::Failed);

    // a copy into the server: new file lands whole; the same name is refused without overwrite and replaced with it
    let up = dir.join("up.bin");
    std::fs::write(&up, pattern(70_001)).unwrap();
    let put = |overwrite: bool| {
        let id = m.start_transfer(&TransferReq { session: s, download: false, remote: serve.join("up.bin").to_str().unwrap().into(), local: up.to_str().unwrap().into(), overwrite }).unwrap();
        wait_finished(&m, id)
    };
    assert_eq!(put(false).state, State::Done);
    assert_eq!(std::fs::read(serve.join("up.bin")).unwrap(), pattern(70_001));
    assert_eq!(put(false).state, State::Failed, "the same name is not replaced unless told");
    std::fs::write(&up, b"second").unwrap();
    assert_eq!(put(true).state, State::Done);
    assert_eq!(std::fs::read(serve.join("up.bin")).unwrap(), b"second");
    let log = audit.lock().unwrap().join("\n");
    assert!(log.contains("remotefiles.trust") && log.contains("remotefiles.open") && log.contains("remotefiles.download") && log.contains("remotefiles.upload"), "{log}");
    m.close(s);
    let _ = std::fs::remove_dir_all(&dir);
}
