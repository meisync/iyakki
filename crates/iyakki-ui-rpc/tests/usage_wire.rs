//! KI-28000 (KI-21700, KI-27002): USAGE in the split UI said "The usage numbers are not available now." on every machine, because the usage log is an object of
//! the core and `ServicesFacetB4::usage_source` answered the trait's default (none) in the UI program. Over a real loopback socket with the real accounts (`ann`
//! administrator, `gus` guest): the program gets a source whose numbers are the core's; the person asked for is the account signed in on the connection, whatever
//! name the program sends; everyone's numbers are for an administrator only; the source goes on answering after the facet it came from is let go.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::{AccountsApi, ServicesFacetB4};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::Role;
use iyakki_shared::store_catalog::Fetch;
use iyakki_tile_api::usage::{Bucket, Range, Series, UsageSource};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};

struct Table;
impl Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

/// The core's file rules, reduced: a person may read what lies under one folder.
struct Under(PathBuf);
impl FileScope for Under {
    fn check_read(&self, _p: &iyakki_sec::policy::Policy, _user: &str, p: &Path) -> Result<(), String> {
        if p.starts_with(&self.0) {
            Ok(())
        } else {
            Err("permission denied".into())
        }
    }
}


/// The core's usage log, reduced: it records who was asked for and answers numbers that name the person and the range.
struct Log(Arc<Mutex<Vec<String>>>);
impl UsageSource for Log {
    fn now_unix(&self) -> i64 {
        1_800_000_000
    }
    fn series(&self, range: Range, now: i64, user: Option<&str>) -> Series {
        self.0.lock().unwrap().push(format!("{} {} at {now}", range.label(), user.unwrap_or("EVERYONE")));
        let calls = if user.is_some() { 3 } else { 10 };
        let b = Bucket { label: "Mon".into(), full: "Mon 1 Jan".into(), start: now - 3600, end: now, by_model: vec![700, 50], input: 500, output: 250, calls };
        Series { models: vec!["qwen".into(), format!("of {}", user.unwrap_or("everyone"))], buckets: vec![b], totals: vec![700, 50], input: 500, output: 250, calls }
    }
}

struct Core4(Option<Arc<Mutex<Vec<String>>>>);
impl ServicesFacetB4 for Core4 {
    fn usage_source(&self) -> Option<Arc<dyn UsageSource>> {
        self.0.clone().map(|l| Arc::new(Log(l)) as Arc<dyn UsageSource>)
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: PathBuf,
    asked: Arc<Mutex<Vec<String>>>,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// `with_log`: the core has a usage log.
fn machine(tag: &str, with_log: bool) -> Machine {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("iyakki-usage-wire-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("home")).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(|_, _| {});
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let host = Host::new().with_root(Obj::AccountsApi(accounts.clone())).with_root(Obj::ServicesFacetB4(Arc::new(Core4(with_log.then(|| asked.clone())))));
    let scope: Arc<dyn FileScope> = Arc::new(Under(data.join("home")));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, Some(scope), data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, asked }
}

fn signed_in(m: &Machine, who: &str) -> (Rpc, Arc<dyn ServicesFacetB4>) {
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::AccountsApi(a)) = r.root("AccountsApi") else { panic!("the trait is generated") };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    let Some(RemoteAny::ServicesFacetB4(b4)) = r.root("ServicesFacetB4") else { panic!("the trait is generated") };
    (r, b4)
}

#[test]
fn the_program_gets_the_cores_numbers_for_the_person_signed_in_and_keeps_the_source_after_the_facet_is_gone() {
    let m = machine("ok", true);
    let (_r, b4) = signed_in(&m, "gus");
    let src = b4.usage_source().expect("the usage log is served to the program");
    drop(b4);
    let s = src.series(Range::Week, 5, Some("gus"));
    assert_eq!((s.calls, s.input, s.output), (3, 500, 250));
    assert_eq!(s.models, ["qwen", "of gus"]);
    assert_eq!(s.totals, [700, 50]);
    assert_eq!(s.buckets.len(), 1);
    assert_eq!((s.buckets[0].label.as_str(), s.buckets[0].full.as_str(), s.buckets[0].by_model.as_slice(), s.buckets[0].calls), ("Mon", "Mon 1 Jan", &[700u64, 50][..], 3));
    let y = src.series(Range::Months, 5, Some("gus"));
    assert_eq!(y.calls, 3);
    assert_eq!(m.asked.lock().unwrap().as_slice(), ["Week gus at 1800000000", "3 months gus at 1800000000"], "the range crossed, the clock is the core's own");
}

#[test]
fn the_name_the_program_sends_is_not_trusted_and_everyones_numbers_are_for_an_administrator() {
    let m = machine("who", true);
    let (_r, b4) = signed_in(&m, "gus");
    let src = b4.usage_source().unwrap();
    let s = src.series(Range::Day, 0, Some("ann"));
    assert_eq!(s.models, ["qwen", "of gus"], "the account of the connection, not the name sent");
    let all = src.series(Range::Day, 0, None);
    assert_eq!((all.calls, all.buckets.len(), all.models.len()), (0, 0, 0), "a guest gets nothing of everyone's usage");
    assert_eq!(m.asked.lock().unwrap().as_slice(), ["Day gus at 1800000000"], "the log was never asked for everyone");
    let (_r2, b4) = signed_in(&m, "ann");
    let src = b4.usage_source().unwrap();
    let all = src.series(Range::Year, 0, None);
    assert_eq!((all.calls, all.models[1].as_str()), (10, "of everyone"));
}

#[test]
fn nobody_signed_in_gets_no_numbers_and_a_core_without_a_log_serves_no_source() {
    let m = machine("anon", true);
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::ServicesFacetB4(b4)) = r.root("ServicesFacetB4") else { panic!("the trait is generated") };
    if let Some(src) = b4.usage_source() {
        assert_eq!(src.series(Range::Week, 0, Some("ann")).calls, 0);
    }
    assert!(m.asked.lock().unwrap().is_empty(), "nobody is signed in: the log is not read");
    let m = machine("nolog", false);
    let (_r, b4) = signed_in(&m, "ann");
    assert!(b4.usage_source().is_none(), "no log in the core: the program says the numbers are not available");
}
