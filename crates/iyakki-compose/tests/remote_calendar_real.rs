//! The calendar facet over the real UI socket (F-SDK-8700): the core serves `CoreCalendar` (root call `core_calendar`) over its own calendar store (a real
//! folder under the test machine's data folder), held to the account signed in on the connection. Real accounts (`ann`, `bob`), the real audit sink.
//! The program's end is `RemoteCalendar`, the object the SDK's calendar view will hold instead of the agent's `CalendarApi`.
//! Linux only: the UI socket reads the peer's credentials (SO_PEERCRED), which macOS does not give.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::AuditApi;
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::calendar::{CalendarFacet, NewAlarm, NewEvent, Repeat};
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteCalendar, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

struct Machine {
    notes: Arc<Notes>,
    sock: PathBuf,
    dir: PathBuf,
    _on: UiServer,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-cal", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    // the calendar store is the core's own (`svc.calendar`), which the roots take from the services: no fake here
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, dir: d, _on: on }
}

const ANN: (&str, &str) = ("ann", "annpass12345");
const BOB: (&str, &str) = ("bob", "bobpass12345");

fn dentist() -> NewEvent {
    NewEvent { title: "Dentist".into(), start: 1_800_003_600, minutes: 30, all_day: false, repeat: Repeat::None, notes: "the private notes".into(), remind: Some(10) }
}

#[test]
fn a_signed_in_person_adds_reads_and_removes_an_event_and_the_core_audits_it_by_title_only() {
    let m = machine("event");
    let cal = RemoteCalendar::connect(&signed_in(&m.sock, ANN.0, ANN.1)).unwrap();
    let made = cal.add_event(dentist()).expect("the core adds the event");
    assert_eq!(made.by, "user", "the screen cannot say who made an entry");
    assert_eq!(cal.events().len(), 1);
    assert!(m.dir.join("svc/calendar/ann.json").exists(), "the event is not in the core's own calendar folder");
    cal.remove_event(&made.id).unwrap();
    assert!(cal.events().is_empty());
    let log = m.notes.everything();
    assert!(log.contains("calendar.add ann via the UI program: Dentist"), "{log}");
    assert!(log.contains("calendar.delete"), "{log}");
    assert!(!log.contains("private notes"), "the audit names the notes: {log}");
}

#[test]
fn a_person_never_reaches_another_persons_calendar_and_the_core_has_the_clock_and_the_zone() {
    let m = machine("people");
    let ann = RemoteCalendar::connect(&signed_in(&m.sock, ANN.0, ANN.1)).unwrap();
    let bob = RemoteCalendar::connect(&signed_in(&m.sock, BOB.0, BOB.1)).unwrap();
    let e = ann.add_event(dentist()).unwrap();
    assert!(bob.events().is_empty(), "bob read ann's calendar");
    assert!(bob.remove_event(&e.id).is_err(), "bob removed ann's event");
    assert_eq!(ann.events().len(), 1);
    assert!(ann.now_unix() > 1_700_000_000, "the clock is the core's");
    assert!(!ann.zone_name().is_empty());
}

#[test]
fn an_alarm_is_made_switched_and_audited_and_a_bad_time_is_refused_with_no_line() {
    let m = machine("alarm");
    let cal = RemoteCalendar::connect(&signed_in(&m.sock, BOB.0, BOB.1)).unwrap();
    let a = cal.add_alarm(NewAlarm { label: "Wake".into(), hour: 6, minute: 45, days: 0b0111110 }).unwrap();
    cal.set_alarm_enabled(&a.id, false).unwrap();
    assert!(!cal.alarms()[0].enabled);
    let before = m.notes.everything();
    assert!(cal.add_alarm(NewAlarm { label: "Bad".into(), hour: 26, minute: 0, days: 0 }).is_err());
    assert_eq!(m.notes.everything(), before, "a refused change wrote an audit line");
    assert!(before.contains("alarm.add") && before.contains("alarm.disable"), "{before}");
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_is_written() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_calendar", json!([])).unwrap();
    let e = rpc.call::<Value>("CoreCalendar", id, "events", json!([])).expect_err("nobody is signed in");
    assert!(e.contains("sign in"), "{e}");
    let e = rpc.call::<Value>("CoreCalendar", id, "add_event", json!([dentist()])).expect_err("nobody is signed in");
    assert!(e.contains("sign in"), "{e}");
    assert!(!m.dir.join("svc/calendar").exists() || std::fs::read_dir(m.dir.join("svc/calendar")).unwrap().next().is_none());
}

#[test]
fn the_ranges_and_the_next_alarm_come_over_the_socket_for_the_signed_in_person_only_and_write_no_audit_line() {
    let m = machine("ranges");
    let ann = RemoteCalendar::connect(&signed_in(&m.sock, ANN.0, ANN.1)).unwrap();
    let bob = RemoteCalendar::connect(&signed_in(&m.sock, BOB.0, BOB.1)).unwrap();
    let mut daily = dentist();
    daily.repeat = Repeat::Daily;
    ann.add_event(daily).unwrap();
    ann.add_alarm(NewAlarm { label: "Wake".into(), hour: 6, minute: 45, days: 0x7f }).unwrap();
    let before = m.notes.everything();
    let days = ann.events_in(1_800_000_000, 1_800_000_000 + 3 * 86_400);
    assert_eq!(days.len(), 3, "the core expanded the daily repeat: {days:?}");
    assert!(!ann.alarms_in(1_800_000_000, 1_800_000_000 + 3 * 86_400).is_empty());
    assert_eq!(ann.next_alarm().map(|a| a.label), Some("Wake".to_string()));
    assert!(bob.events_in(1_800_000_000, 1_800_000_000 + 3 * 86_400).is_empty() && bob.next_alarm().is_none(), "bob saw ann's calendar");
    assert_eq!(m.notes.everything(), before, "reading a range wrote an audit line");
}
