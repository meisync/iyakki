//! Putting the person back after the UI program restarted, over the core's socket (F-SPLIT-03, D-SPLIT-10-RESUME, F-SHELL-65): the program says who is
//! signed in and which apps are open, the CORE keeps the ticket under its own rules (developer mode on AND the switch on), a second connection (the
//! program after its restart) asks who to put back, a sign-out removes the ticket, a change of the switch is an audit line of the core, and a program
//! cannot name an account that did not sign in on its connection. Real loopback transport, the fake core of `iyakki-core-fake` behind the object.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::{Core, SessionResume};
use iyakki_core_fake::FakeCore;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{remote_session_resume, serve_core_session, Host, RemoteSessionResume, Rpc};

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    core: Arc<FakeCore>,
    audit: Arc<Mutex<Vec<String>>>,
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
    let core = Arc::new(FakeCore::new());
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let a2 = audit.clone();
    let log: iyakki_shared::gitkeys::AuditFn = Arc::new(move |event, detail| a2.lock().unwrap().push(format!("{event} {detail}")));
    let c: Arc<dyn Core> = core.clone();
    let host = Host::new().with_root(serve_core_session(c, log));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served {
        hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }),
        settings: None,
        vault: None,
        flows: None,
        assistant: None,
        cameras: None,
        appevents: None,
        rpc: Some(Arc::new(host)),
        ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]),
    };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, core, audit }
}

fn program(m: &Machine) -> Arc<RemoteSessionResume> {
    remote_session_resume(&Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap()), 0)
}

#[test]
fn a_program_that_restarted_is_told_who_to_put_back_and_which_apps_were_open() {
    let m = machine();
    m.core.resume_fake().dev.store(true, Ordering::SeqCst);
    let first = program(&m);
    first.set_switch(true).unwrap();
    first.remember("amy");
    first.remember_apps(&["calendar".to_string(), "chat".to_string()]);
    first.remember_items(&[("edit".to_string(), "notes.txt".to_string())]);
    drop(first); // the program dies

    let second = program(&m); // the supervisor started it again
    assert!(second.allowed(), "developer mode and the switch are both on in the core");
    assert_eq!(second.who().as_deref(), Some("amy"));
    assert_eq!(second.apps(), ["calendar", "chat"]);
    assert_eq!(second.items(), [("edit".to_string(), "notes.txt".to_string())]);
    assert_eq!(m.core.session_resume_who().as_deref(), Some("amy"), "the ticket is the core's own");
}

#[test]
fn a_sign_out_removes_the_ticket_and_without_developer_mode_nobody_is_put_back() {
    let m = machine();
    let p = program(&m);
    p.set_switch(true).unwrap();
    p.remember("amy");
    assert_eq!(p.who(), None, "the switch alone is not enough: developer mode is off in the core");
    m.core.resume_fake().dev.store(true, Ordering::SeqCst);
    p.remember("amy");
    assert_eq!(p.who().as_deref(), Some("amy"));
    p.forget();
    assert_eq!(p.who(), None);
    assert!(p.apps().is_empty());
}

#[test]
fn the_end_of_a_program_without_a_sign_out_is_noticed_once_by_the_next_one() {
    let m = machine();
    let p = program(&m);
    p.remember("amy"); // somebody is signed in, no ticket may be written, only the marker
    drop(p);
    let next = program(&m);
    assert!(next.take_unexpected_end(), "the screen ended unexpectedly");
    assert!(!next.take_unexpected_end(), "and it is said once");
}

#[test]
fn every_change_of_the_switch_is_a_line_of_the_cores_audit_log() {
    let m = machine();
    let p = program(&m);
    p.set_switch(true).unwrap();
    p.set_switch(false).unwrap();
    let a = m.audit.lock().unwrap().clone();
    assert_eq!(a.len(), 2, "{a:?}");
    assert!(a[0].starts_with("session.resume.switch on via the UI program") && a[1].starts_with("session.resume.switch off via the UI program"), "{a:?}");
    assert!(!p.switch_on());
}

#[test]
fn a_core_that_does_not_answer_remembers_nobody_and_puts_nobody_back() {
    let m = machine();
    let rpc = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    assert!(RemoteSessionResume::connect(&rpc).is_none(), "no ServicesHandle root here: nothing to ask for");
    let dead = remote_session_resume(&rpc, 9);
    dead.remember("amy");
    assert_eq!((dead.who(), dead.allowed(), dead.take_unexpected_end()), (None, false, false));
    assert!(dead.set_switch(true).is_err());
}
