//! The Connections tab of the CLI tile (Connect, Log in, Make key) over a real loopback socket. Before: `SshHost::run`, `interactive` and
//! `generate_key` took an I/O object of the program (a sink, a pseudo-terminal link, a closure that stores the private key), so the proxy
//! kept the trait's default and Connect answered `unavailable: this core does not serve this call`. Now:
//!
//! * Connect is a job of the core: the core runs the SSH client (stored host key, vault key) and every output chunk comes back to the program's sink;
//! * Log in hands the program a remote link over a pseudo-terminal the core keeps: bytes in, bytes out, resize, exit code, close;
//! * Make key is made and stored in the person's vault by the core: the private key never crosses and the program's store closure never runs;
//! * the program's own working folder is never used by the core.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::SshHost;
use iyakki_core_api::contract::RateLimit;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};
use iyakki_vt::{Link, LinkState};

type Log = Arc<Mutex<Vec<String>>>;

struct FakeLink {
    log: Log,
    out: Vec<u8>,
    exit: Option<i32>,
}
impl Link for FakeLink {
    fn read(&mut self, out: &mut Vec<u8>) -> LinkState {
        out.extend(self.out.drain(..));
        if self.exit.is_some() && self.out.is_empty() {
            LinkState::Closed
        } else {
            LinkState::Open
        }
    }
    fn write(&mut self, bytes: &[u8]) {
        self.log.lock().unwrap().push(format!("write {}", String::from_utf8_lossy(bytes)));
        if bytes == b"exit\n" {
            self.out.extend_from_slice(b"bye\r\n");
            self.exit = Some(3);
        }
    }
    fn resize(&mut self, cols: u16, rows: u16) {
        self.log.lock().unwrap().push(format!("resize {cols}x{rows}"));
    }
    fn exit_code(&mut self) -> Option<i32> {
        self.exit
    }
    fn close(&mut self) {
        self.log.lock().unwrap().push("close".into());
    }
}

struct FakeSsh {
    log: Log,
}
impl SshHost for FakeSsh {
    fn has_client(&self) -> bool {
        true
    }
    fn run(&self, args: &[String], cwd: &Path, seconds: u64, sink: Option<iyakki_shared::exec::Sink>) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("run {} secs={seconds} cwd_ui={}", args.join(" "), cwd.starts_with("/ui-only")));
        if args.iter().any(|a| a == "bad@host") {
            return Err("the host key of bad changed".into());
        }
        if let Some(s) = sink {
            s("amd-pc\n");
            s("Documents\n");
        }
        Ok("amd-pc\nDocuments\n".into())
    }
    fn login(&self, args: &[String], _cwd: &Path, cols: usize, rows: usize) -> Result<(Box<dyn Link + Send>, Box<dyn std::any::Any + Send>), String> {
        self.log.lock().unwrap().push(format!("login {} {cols}x{rows}", args.join(" ")));
        Ok((Box::new(FakeLink { log: self.log.clone(), out: b"Welcome\r\n".to_vec(), exit: None }), Box::new(())))
    }
    fn generate_key_in_vault(&self, name: &str, comment: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("keygen {name} {comment}"));
        Ok("ssh-ed25519 AAAAFAKE ann@iyakki".into())
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    log: Log,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn machine() -> Machine {
    let log: Log = Arc::default();
    let host = Arc::new(Host::new().with_root(Obj::SshHost(Arc::new(FakeSsh { log: log.clone() }))));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, log }
}

fn ssh(m: &Machine) -> Arc<dyn SshHost> {
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::SshHost(s)) = r.root("SshHost") else { panic!("the trait is generated") };
    s
}

fn log(m: &Machine) -> Vec<String> {
    m.log.lock().unwrap().clone()
}

#[test]
fn connect_reaches_the_core_and_every_output_chunk_and_the_answer_come_back() {
    let m = machine();
    let s = ssh(&m);
    let got: Arc<Mutex<String>> = Arc::default();
    let g2 = got.clone();
    let sink: iyakki_shared::exec::Sink = Arc::new(move |t: &str| g2.lock().unwrap().push_str(t));
    let args: Vec<String> = ["-p", "22", "muthukumar-vadivelu@192.168.68.103", "hostname; ls ~ | head -15"].map(String::from).to_vec();
    let out = s.run(&args, &PathBuf::from("/ui-only/tmp"), 120, Some(sink)).expect("served, not `does not serve this call`");
    assert_eq!(out, "amd-pc\nDocuments\n");
    assert_eq!(*got.lock().unwrap(), "amd-pc\nDocuments\n", "the output reached the program's sink as it came");
    assert_eq!(log(&m), ["run -p 22 muthukumar-vadivelu@192.168.68.103 hostname; ls ~ | head -15 secs=120 cwd_ui=false"], "the core used its own working folder, not the program's");
}

#[test]
fn a_refusal_of_the_core_reaches_the_program_in_the_cores_own_words() {
    let m = machine();
    let s = ssh(&m);
    let e = s.run(&["bad@host".into()], Path::new("/x"), 5, None).unwrap_err();
    assert_eq!(e, "the host key of bad changed");
}

#[test]
fn make_key_is_made_and_stored_by_the_core_and_the_private_key_never_reaches_the_program() {
    let m = machine();
    let s = ssh(&m);
    let store: &dyn Fn(&str, &str) -> Result<(), String> = &|_, _| panic!("the private key must never come to the program");
    let public = s.generate_key("ssh.work", "ann@iyakki", store).expect("served");
    assert_eq!(public, "ssh-ed25519 AAAAFAKE ann@iyakki");
    assert_eq!(log(&m), ["keygen ssh.work ann@iyakki"]);
}

#[test]
fn log_in_gives_a_remote_terminal_link_bytes_in_bytes_out_resize_exit_and_close() {
    let m = machine();
    let s = ssh(&m);
    let (mut link, _keep) = s.interactive(&["-p".into(), "22".into(), "-t".into(), "u@h".into()], Path::new("/x"), 100, 30).expect("served");
    let mut seen = Vec::new();
    let t0 = std::time::Instant::now();
    while !String::from_utf8_lossy(&seen).contains("Welcome") && t0.elapsed() < Duration::from_secs(5) {
        link.read(&mut seen);
    }
    assert!(String::from_utf8_lossy(&seen).contains("Welcome"), "{:?}", String::from_utf8_lossy(&seen));
    link.resize(120, 40);
    link.write(b"exit\n");
    let mut more = Vec::new();
    let mut state = LinkState::Open;
    while state == LinkState::Open && t0.elapsed() < Duration::from_secs(5) {
        state = link.read(&mut more);
    }
    assert_eq!((state, String::from_utf8_lossy(&more).contains("bye"), link.exit_code()), (LinkState::Closed, true, Some(3)));
    link.close();
    let l = log(&m);
    assert_eq!(l[0], "login -p 22 -t u@h 100x30");
    assert!(l.contains(&"resize 120x40".to_string()) && l.contains(&"write exit\n".to_string()) && l.contains(&"close".to_string()), "{l:?}");
}

#[test]
fn trust_and_forget_and_the_key_lists_stay_served() {
    let m = machine();
    let s = ssh(&m);
    assert!(s.has_client());
    assert!(s.connections().is_empty());
    assert!(s.trusted_keys("h", 22).is_empty());
}
