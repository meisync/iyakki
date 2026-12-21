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
            stereo: None,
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

/// F-SDK-9100 (test first): another person of a live restart's hand-over list is put back by a call of the screen, connector or web session, without a password;
/// somebody who was not handed over is refused in words, and every call is an audit line of the core.
#[test]
fn another_signed_in_person_of_a_live_restart_is_put_back_by_switch_to_and_nobody_else_is() {
    let m = machine();
    m.core.resume_fake().dev.store(true, Ordering::SeqCst);
    let p = program(&m);
    p.set_switch(true).unwrap();
    p.remember("amy");
    m.core.resume_fake().hand_over_for_test(&["amy", "bob"]);
    assert_eq!(p.who().as_deref(), Some("amy"));
    p.switch_to("bob").unwrap();
    assert_eq!(p.who().as_deref(), Some("bob"), "the ticket moved to the second person");
    let e = p.switch_to("mallory").unwrap_err();
    assert!(e.contains("not handed over"), "{e}");
    assert_eq!(p.who().as_deref(), Some("bob"), "a refusal changes nothing");
    let a = m.audit.lock().unwrap().clone();
    assert!(a.iter().any(|l| l.starts_with("session.resume.switch_to bob via the UI program: done")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("session.resume.switch_to mallory via the UI program: refused")), "{a:?}");
}

/// F-SDK-9100 / F-SDK-4900 (the ticket by account): a second connection of another person asks `ticket_for`; the answer moves nothing, so the person on the first screen keeps the
/// ticket; somebody who was not handed over is refused; every call is an audit line.
#[test]
fn the_ticket_by_account_answers_for_a_handed_over_person_moves_nothing_and_is_audited() {
    let m = machine();
    m.core.resume_fake().dev.store(true, Ordering::SeqCst);
    let p = program(&m);
    p.set_switch(true).unwrap();
    p.remember("amy");
    m.core.resume_fake().hand_over_for_test(&["amy", "bob"]);
    p.ticket_for("bob").unwrap();
    assert_eq!(p.who().as_deref(), Some("amy"), "the ticket stayed with the person on the first screen");
    assert!(p.ticket_for("mallory").unwrap_err().contains("not handed over"));
    let a = m.audit.lock().unwrap().clone();
    assert!(a.iter().any(|l| l.starts_with("session.resume.ticket_for bob via the UI program: done")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("session.resume.ticket_for mallory via the UI program: refused")), "{a:?}");
}

/// F-SDK-9943: a connector or web session's program hands its person's open apps to the core through the served calls (no ticket needed).
#[test]
fn a_connector_session_program_hands_its_persons_apps_and_items_to_the_core() {
    let m = machine();
    let p = program(&m);
    p.remember_apps_for("amy", &["chat".to_string(), "files".to_string()]);
    p.remember_items_for("amy", &[("files".to_string(), "state:place=own;dir=Documents".to_string())]);
    let (apps, items) = m.core.resume_fake().live_of_for_test("amy");
    assert_eq!(apps, ["chat", "files"]);
    assert_eq!(items, [("files".to_string(), "state:place=own;dir=Documents".to_string())]);
    assert!(p.who().is_none() && p.apps().is_empty(), "no ticket");
}
