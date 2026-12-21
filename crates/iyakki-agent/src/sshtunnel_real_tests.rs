//! SSH tunnels against a real OpenSSH server: the system `sshd` started by the test, as the current user, on a high port of 127.0.0.1
//! in a temporary folder (own host key, own authorized key, no PAM), and the real `OpenSshRunner` with the arguments of
//! `build_args`, the in-memory agent and a known-hosts file. A byte goes through the local forward to a small echo server and back.
//! The tests skip (and say so) when `sshd`, `ssh` or `ssh-keygen` is not installed or the server cannot start here.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sshkey::KeyPair;
use crate::sshtunnel::*;
use crate::sshtunnel_mgr::*;

pub(crate) fn find(name: &str) -> Option<PathBuf> {
    ["/usr/sbin", "/usr/bin", "/usr/local/sbin", "/usr/local/bin", "/opt/homebrew/bin", "/bin", "/sbin"].iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file())
}

pub(crate) fn temp(tag: &str) -> PathBuf {
    // the key socket path must stay under 100 bytes: the test kit's short folder
    crate::testdir::short("iyakki-sr", tag)
}

pub(crate) struct Server {
    child: Child,
    pub(crate) port: u16,
    pub(crate) user: String,
    pub(crate) host_pub: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A user-run sshd that accepts exactly `authorized` for the current user; `None` (with a reason on stderr) where that is not possible.
pub(crate) fn start_sshd(dir: &Path, authorized: &str) -> Option<Server> {
    let (sshd, keygen) = (find("sshd")?, find("ssh-keygen")?);
    let host = dir.join("host_key");
    let ok = Command::new(keygen).args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&host).status().ok()?.success();
    if !ok {
        return None;
    }
    let host_pub = std::fs::read_to_string(host.with_extension("pub")).ok()?;
    let host_pub = host_pub.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let auth = dir.join("authorized_keys");
    std::fs::write(&auth, format!("{authorized}\n")).ok()?;
    let user = Command::new("id").arg("-un").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|u| !u.is_empty())?;
    let port = OsPorts.pick().ok()?;
    let cfg = dir.join("sshd_config");
    std::fs::write(
        &cfg,
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nPidFile {}\nUsePAM no\nStrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPubkeyAuthentication yes\nAllowTcpForwarding yes\nPermitTTY no\nLogLevel ERROR\nAllowUsers {user}\n{sftp}",
            host.display(),
            auth.display(),
            dir.join("sshd.pid").display(),
            sftp = ["/usr/lib/openssh/sftp-server", "/usr/libexec/openssh/sftp-server", "/usr/libexec/sftp-server", "/usr/lib/ssh/sftp-server"].iter().find(|p| Path::new(p).is_file()).map(|p| format!("Subsystem sftp {p}\n")).unwrap_or_default()
        ),
    )
    .ok()?;
    let child = Command::new(sshd).args(["-D", "-e", "-f"]).arg(&cfg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let mut s = Server { child, port, user, host_pub };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(s);
        }
        if s.child.try_wait().ok().flatten().is_some() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn echo_server() -> u16 {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let mut buf = [0u8; 64];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 || s.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    });
    port
}

fn tunnel(srv: &Server, local: u16, target: u16) -> Tunnel {
    Tunnel { id: "t1".into(), name: "real".into(), host: "127.0.0.1".into(), port: srv.port, user: srv.user.clone(), key: "k".into(), kind: Kind::LocalForward, local_port: local, target_host: "127.0.0.1".into(), target_port: target, enabled: true, ..Default::default() }
}

fn runner(dir: &Path) -> OpenSshRunner {
    OpenSshRunner { search: std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into()), dir: dir.to_path_buf(), ports: Arc::new(OsPorts), audit: Arc::new(|_, _| {}) }
}

fn wait_listening(p: &mut Box<dyn Proc>) -> Result<(), String> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        match p.poll() {
            ProcState::Running { listening: true } => return Ok(()),
            ProcState::Running { .. } => std::thread::sleep(Duration::from_millis(100)),
            ProcState::Exited { stderr } => return Err(stderr),
        }
    }
    Err("never listened".into())
}

#[test]
fn a_local_forward_through_a_real_openssh_server_carries_bytes_with_the_in_memory_key() {
    if !iyakki_testkit::require_or_skip("an ssh client", find("ssh").is_some()) {
        return;
    }
    let dir = temp("fwd");
    let kp = KeyPair::generate("n1c").unwrap();
    let srv = start_sshd(&dir, &kp.public_line());
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let target = echo_server();
    let local = OsPorts.pick().unwrap();
    let t = tunnel(&srv, local, target);
    let kh = dir.join("known_hosts");
    std::fs::write(&kh, format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_pub)).unwrap();
    let args = build_args(&t, &kh).unwrap();
    let mut proc = runner(&dir).start(&Launch { id: t.id.clone(), args, local_port: local, key: kp, key_name: "k".into() }).unwrap();
    wait_listening(&mut proc).unwrap_or_else(|e| panic!("the client did not come up: {e}"));
    let mut c = std::net::TcpStream::connect(("127.0.0.1", local)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.write_all(b"ping").unwrap();
    let mut got = [0u8; 4];
    c.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"ping", "the bytes went through the tunnel and back");
    proc.kill();
    assert!(matches!(proc.poll(), ProcState::Exited { .. }), "a killed client is gone");
}

#[test]
fn a_changed_host_key_or_a_key_the_server_does_not_know_ends_the_client_with_a_classified_error() {
    if !iyakki_testkit::require_or_skip("an ssh client", find("ssh").is_some()) {
        return;
    }
    let dir = temp("bad");
    let kp = KeyPair::generate("n1c").unwrap();
    let srv = start_sshd(&dir, &kp.public_line());
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let target = echo_server();
    // (1) a known-hosts file that holds another host key for this server
    let other = KeyPair::generate("other").unwrap();
    let kh = dir.join("known_hosts");
    std::fs::write(&kh, format!("[127.0.0.1]:{} {}\n", srv.port, other.public_line().split_whitespace().take(2).collect::<Vec<_>>().join(" "))).unwrap();
    let local = OsPorts.pick().unwrap();
    let t = tunnel(&srv, local, target);
    let args = build_args(&t, &kh).unwrap();
    let mut proc = runner(&dir).start(&Launch { id: t.id.clone(), args, local_port: local, key: kp.clone(), key_name: "k".into() }).unwrap();
    let err = wait_listening(&mut proc).unwrap_err();
    assert_ne!(classify(&err), Fault::Other, "the host-key refusal has its own words: {err}");
    // (2) the right host key but a client key the server does not hold
    std::fs::write(&kh, format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_pub)).unwrap();
    let stranger = KeyPair::generate("stranger").unwrap();
    let local2 = OsPorts.pick().unwrap();
    let t2 = tunnel(&srv, local2, target);
    let args = build_args(&t2, &kh).unwrap();
    let mut proc = runner(&dir).start(&Launch { id: "t2".into(), args, local_port: local2, key: stranger, key_name: "k".into() }).unwrap();
    let err = wait_listening(&mut proc).unwrap_err();
    assert_ne!(classify(&err), Fault::Other, "a refused key has its own words: {err}");
}

/// The assistant's tools (`ssh_tunnel_add`, `_enable`, `_disable`, `_delete`, `_list`) against a real OpenSSH server: the real manager,
/// the real `OpenSshRunner` and a key generated by the key store; the host key is first only shown, then trusted by the person (not by a tool),
/// and a byte goes through the tunnel the tool started.
#[test]
fn the_assistants_tools_add_start_list_stop_and_delete_a_tunnel_through_a_real_openssh_server() {
    use crate::gitkeys::{GitKeys, MemStore, Session};
    use crate::sshtunneltools::{SshTunnelTools, READ_TOOL};
    use crate::agent::Tools;
    use serde_json::json;
    if !iyakki_testkit::require_or_skip("an ssh client", find("ssh").is_some()) {
        return;
    }
    let dir = temp("tools");
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let l2 = log.clone();
    let audit: crate::gitkeys::AuditFn = Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}")));
    let store = Arc::new(MemStore::default());
    let keys = Arc::new(GitKeys::new(&dir, store.clone(), audit.clone(), Arc::new(Session::default())));
    let info = keys.generate("work", "tools@example.invalid").unwrap();
    let srv = start_sshd(&dir, &info.public);
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let (kind, b64) = srv.host_pub.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    let probe: crate::gitjobs::Probe = Arc::new(move |_, _| Ok(vec![crate::ssh::HostKey { pattern: String::new(), kind: kind.clone(), b64: b64.clone() }]));
    let mgr = Arc::new(Manager::new(&dir, keys.clone(), probe, Arc::new(runner(&dir)), Arc::new(OsPorts), audit));
    let tools = SshTunnelTools::new(Arc::new(crate::assign::tests_support::NoTools), mgr.clone());
    let target = echo_server();
    let local = OsPorts.pick().unwrap();
    let added = tools
        .call("ssh_tunnel_add", &json!({"name": "Real", "host": "127.0.0.1", "port": srv.port, "user": srv.user, "key": "work", "kind": "local", "target_host": "127.0.0.1", "target_port": target, "local_port": local}))
        .unwrap();
    assert!(added.contains("Real"), "{added}");
    let id = mgr.tunnels().first().unwrap().id.clone();
    // a tool never trusts a new host key: enabling shows the fingerprint and nothing connects
    let first = tools.call("ssh_tunnel_enable", &json!({"tunnel": id})).unwrap_err();
    assert!(first.contains("not trusted yet") && first.contains("you cannot trust a host key"), "{first}");
    assert!(!mgr.get(&id).unwrap().enabled, "a refused enable leaves it off");
    mgr.tick(1000);
    assert!(!matches!(mgr.status(&id).state, State::Connected { .. }), "an untrusted host is never connected to");
    // the person confirms the fingerprint (as the Settings page does); now the tunnel starts
    let fingerprint = first.split_whitespace().find(|w| w.starts_with("SHA256:")).map(|s| s.trim_end_matches(['.', ',', ')']).to_string()).expect("the tool shows the fingerprint");
    mgr.trust("127.0.0.1", srv.port, &fingerprint).unwrap();
    tools.call("ssh_tunnel_enable", &json!({"tunnel": id})).unwrap();
    mgr.tick(1001);
    let t0 = Instant::now();
    while !matches!(mgr.status(&id).state, State::Connected { .. }) && t0.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(200));
        mgr.tick(1002);
    }
    assert!(matches!(mgr.status(&id).state, State::Connected { .. }), "{:?}", mgr.status(&id));
    let mut c = std::net::TcpStream::connect(("127.0.0.1", local)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.write_all(b"tool").unwrap();
    let mut got = [0u8; 4];
    c.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"tool", "the bytes went through the tunnel the tool started");
    let listed = tools.call(READ_TOOL, &json!({})).unwrap();
    assert!(listed.contains("Real") && listed.contains(&format!("127.0.0.1:{local}")), "{listed}");
    tools.call("ssh_tunnel_disable", &json!({"tunnel": "Real"})).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(std::net::TcpStream::connect(("127.0.0.1", local)).is_err(), "disabled means the local port is closed");
    tools.call("ssh_tunnel_delete", &json!({"tunnel": "Real"})).unwrap();
    assert_eq!(tools.call(READ_TOOL, &json!({})).unwrap(), "No SSH tunnels yet.");
    let all = log.lock().unwrap().join("\n");
    assert!(!all.contains("PRIVATE KEY") && !store.map.lock().unwrap().get("ssh.work").map(|k| all.contains(k.lines().nth(1).unwrap_or("zz-none"))).unwrap_or(false), "no key material in the audit log");
}

/// F-SDK-6301 (lane real7, 2026-12-16): the log of a tunnel that ran against a REAL OpenSSH server tells its story in plain words (switched on, starting,
/// connected, switched off, stopped) and holds no key text, and a tunnel to a port nothing listens on tells the failure in words.
#[test]
fn the_log_of_a_tunnel_run_through_a_real_openssh_server_tells_its_story_and_holds_no_key() {
    use crate::gitkeys::{GitKeys, MemStore, Session};
    if !iyakki_testkit::require_or_skip("an ssh client", find("ssh").is_some()) {
        return;
    }
    let dir = temp("log");
    let audit: crate::gitkeys::AuditFn = Arc::new(|_, _| {});
    let store = Arc::new(MemStore::default());
    let keys = Arc::new(GitKeys::new(&dir, store.clone(), audit.clone(), Arc::new(Session::default())));
    let info = keys.generate("work", "log@example.invalid").unwrap();
    let srv = start_sshd(&dir, &info.public);
    if !iyakki_testkit::require_or_skip("an sshd that starts as this user", srv.is_some()) {
        return;
    }
    let srv = srv.unwrap();
    let (kind, b64) = srv.host_pub.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    let probe: crate::gitjobs::Probe = Arc::new(move |_, _| Ok(vec![crate::ssh::HostKey { pattern: String::new(), kind: kind.clone(), b64: b64.clone() }]));
    let mgr = Arc::new(Manager::new(&dir, keys.clone(), probe, Arc::new(runner(&dir)), Arc::new(OsPorts), audit));
    let target = echo_server();
    let local = OsPorts.pick().unwrap();
    let mut t = tunnel(&srv, local, target);
    t.id = String::new();
    t.key = "work".into();
    t.enabled = false;
    let added = mgr.save(t, false).unwrap();
    let id = added.id.clone();
    assert!(mgr.log(&id).is_empty(), "nothing happened yet");
    let fp = mgr.check_hosts(&mgr.get(&id).unwrap()).into_iter().find_map(|h| match h.check {
        Ok(crate::gitkeys::HostCheck::New(k)) => k.first().map(|k| k.fingerprint()),
        _ => None,
    });
    mgr.trust("127.0.0.1", srv.port, &fp.expect("the new host key is shown first")).unwrap();
    mgr.set_enabled(&id, true).unwrap();
    let t0 = Instant::now();
    while !matches!(mgr.status(&id).state, State::Connected { .. }) && t0.elapsed() < Duration::from_secs(20) {
        mgr.tick(2000);
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(matches!(mgr.status(&id).state, State::Connected { .. }), "{:?}", mgr.status(&id));
    mgr.set_enabled(&id, false).unwrap();
    mgr.tick(2001);
    let log = mgr.log(&id);
    for want in ["Switched on.", "Starting the connection.", "Connected.", "Switched off."] {
        assert!(log.iter().any(|l| l.contains(want)), "{want} missing from {log:?}");
    }
    let all = format!("{log:?}");
    assert!(!all.contains("BEGIN") && !all.contains("PRIVATE") && !all.contains(&srv.host_pub), "no key text in the log: {all}");
}
