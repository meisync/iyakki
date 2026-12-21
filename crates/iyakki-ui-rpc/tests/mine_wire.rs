//! KI-24700: My IYAKKI in the split UI. The program has no agent, so the worker is started by the core and served as an object. Over a real loopback socket with
//! the real accounts (`ann` administrator, `gus` guest): the person's NAME crosses and is held to the account signed in; the core's own words (the model line, or
//! the reason: no model, no microphone, not allowed) arrive as they are; a core that was not given the hook says "not served" in the one form the program reads;
//! the worker the program holds answers the program's presses.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::facets_b4::MINE_NOT_SERVED;
use iyakki_agent_api::{AccountsApi, MineWorker, ServicesFacetB4};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::Role;
use iyakki_shared::store_catalog::Fetch;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{Host, MineHook, Obj, RemoteAny, Rpc};
use iyakki_voice_model::voiceassist::{State, Status};
use iyakki_voice_model::voiceassist_ports::Cmd;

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


/// What the program sent to the worker in the core, and what the core's worker says.
type Sent = Arc<Mutex<Vec<String>>>;

struct CoreWorker {
    sent: Sent,
}
impl MineWorker for CoreWorker {
    fn send(&self, cmd: Cmd) {
        self.sent.lock().unwrap().push(match cmd {
            Cmd::Tap => "tap".into(),
            Cmd::Stop => "stop".into(),
            Cmd::Quit => "quit".into(),
            _ => "other".into(),
        });
    }
    fn status(&self) -> Status {
        Status { state: State::Listening, muted: false, mic_open: true, level: 0.0, heard: String::new(), said: String::new(), note: String::new(), failed: false, approval: None, confirm: None, session: false, idle_left_ms: None, idle_stopped_s: None, listen_left_ms: None }
    }
    fn wake(&self, _text: &str) {}
}

struct Core4;
impl ServicesFacetB4 for Core4 {}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: PathBuf,
    sent: Sent,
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

/// `with_hook`: the core was given My IYAKKI. `no_model`: the core has no chat model (its reason is a sentence of its own).
fn machine(tag: &str, with_hook: bool, no_model: bool) -> Machine {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("iyakki-mine-wire-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("home")).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(|_, _| {});
    let (sent, asked): (Sent, Arc<Mutex<Vec<String>>>) = (Arc::default(), Arc::default());
    let mut host = Host::new().with_root(Obj::AccountsApi(accounts.clone())).with_root(Obj::ServicesFacetB4(Arc::new(Core4)));
    if with_hook {
        let (s1, a1, a2) = (sent.clone(), asked.clone(), asked.clone());
        host = host.with_mine(MineHook {
            model: Arc::new(move |u: &str| {
                a1.lock().unwrap().push(format!("model {u}"));
                if no_model { Err("No chat model is set up for My IYAKKI.".into()) } else { Ok("lemonade-local/Qwen (the chat model of Settings -> Models)".into()) }
            }),
            start: Arc::new(move |u: &str| {
                a2.lock().unwrap().push(format!("start {u}"));
                if no_model { Err("No chat model is set up for My IYAKKI.".into()) } else { Ok(Box::new(CoreWorker { sent: s1.clone() })) }
            }),
        });
    }
    let scope: Arc<dyn FileScope> = Arc::new(Under(data.join("home")));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, Some(scope), data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, sent, asked }
}

fn signed_in(m: &Machine, who: &str) -> (Rpc, Arc<dyn ServicesFacetB4>) {
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::AccountsApi(a)) = r.root("AccountsApi") else { panic!("the trait is generated") };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    let Some(RemoteAny::ServicesFacetB4(b4)) = r.root("ServicesFacetB4") else { panic!("the trait is generated") };
    (r, b4)
}

#[test]
fn the_core_starts_the_assistant_and_the_program_holds_a_worker_that_takes_its_presses() {
    let m = machine("ok", true, false);
    let (_r, b4) = signed_in(&m, "ann");
    let line = b4.voice_assistant_model("ann").expect("the call is served");
    assert!(line.contains("lemonade-local/Qwen") && line.contains("Settings -> Models"), "{line}");
    let w = b4.voice_assistant_start("ann").unwrap_or_else(|e| panic!("{e}"));
    w.send(Cmd::Tap);
    assert!(w.status().mic_open, "the indicator is the core's worker's own answer");
    w.send(Cmd::Stop);
    assert_eq!(m.sent.lock().unwrap().as_slice(), ["tap", "stop"], "the presses reached the worker in the core");
    assert_eq!(m.asked.lock().unwrap().as_slice(), ["model ann", "start ann"]);
}

#[test]
fn the_cores_reason_arrives_in_its_own_words_not_as_a_lost_call() {
    let m = machine("nomodel", true, true);
    let (_r, b4) = signed_in(&m, "ann");
    assert_eq!(b4.voice_assistant_model("ann").unwrap_err(), "No chat model is set up for My IYAKKI.");
    assert_eq!(b4.voice_assistant_start("ann").err().unwrap(), "No chat model is set up for My IYAKKI.");
}

#[test]
fn a_core_without_the_hook_says_it_does_not_serve_it_in_the_one_form_the_program_reads() {
    let m = machine("nohook", false, false);
    let (_r, b4) = signed_in(&m, "ann");
    assert_eq!(b4.voice_assistant_model("ann").unwrap_err(), MINE_NOT_SERVED);
    assert_eq!(b4.voice_assistant_start("ann").err().unwrap(), MINE_NOT_SERVED);
    assert!(m.asked.lock().unwrap().is_empty());
}

#[test]
fn a_program_cannot_start_the_assistant_of_another_person() {
    let m = machine("other", true, false);
    let (_r, b4) = signed_in(&m, "gus");
    let e = b4.voice_assistant_start("ann").err().unwrap();
    assert!(e.contains("may not act as ann"), "{e}");
    let e = b4.voice_assistant_model("ann").unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
    assert!(m.asked.lock().unwrap().is_empty(), "the hook was never asked: {:?}", m.asked.lock().unwrap());
}
