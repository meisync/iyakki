//! KI-8027: a story written with Claude Code starts an agent run from the UI program. The run cannot be a closure-carrying `ExtRunSpec` over the
//! socket, so the UI sends plain data and the core builds the run. Real loopback socket, fake external agent on the core's side.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::{ExtAgentFacet, ExtRunSpec};
use iyakki_core_api::contract::RateLimit;
use iyakki_shared::agent::{NoTools, RunEvent, RunHandle, RunLimits, Verdict};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};

/// The core's external agent: it answers "once upon a time" to any prompt.
struct FakeAgent;

impl ExtAgentFacet for FakeAgent {
    fn start(&self, s: ExtRunSpec) -> RunHandle {
        let (tx, rx) = std::sync::mpsc::channel();
        let (dtx, _drx) = std::sync::mpsc::channel();
        let _ = tx.send(RunEvent::Final { text: format!("once upon a time ({})", s.prompt) });
        RunHandle::from_parts(rx, dtx)
    }
}

fn story_spec() -> ExtRunSpec {
    ExtRunSpec {
        agent: "claude-code".into(),
        workspace: std::env::temp_dir(),
        prompt: "a fox".into(),
        system: Arc::new(String::new),
        model: String::new(),
        resume: None,
        tools: Arc::new(NoTools),
        limits: RunLimits { max_seconds: 900, max_steps: 1, ..Default::default() },
        allow_auto: false,
        key: None,
        audit: Arc::new(|_, _| {}),
        exe: std::path::PathBuf::new(),
        on_session: Arc::new(|_| {}),
        on_usage: Arc::new(|_, _, _, _| {}),
        no_tools: true,
        fresh_prompt: None,
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn machine(agent: Arc<dyn ExtAgentFacet>) -> Machine {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let host = Arc::new(Host::new().with_root(Obj::ExtAgentFacet(agent)));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, appevents: None, rpc: Some(host), ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread }
}

fn remote(m: &Machine) -> (Rpc, Arc<dyn ExtAgentFacet>) {
    let rpc = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(5)).unwrap());
    let f = match rpc.root("ExtAgentFacet").expect("generated") {
        RemoteAny::ExtAgentFacet(f) => f,
        _ => panic!("the root of ExtAgentFacet is an ExtAgentFacet"),
    };
    (rpc, f)
}

#[test]
fn a_story_written_with_claude_code_through_the_remote_facet_reaches_the_agent() {
    let m = machine(Arc::new(FakeAgent));
    let (_rpc, f) = remote(&m);
    let h = f.start(story_spec());
    let mut seen = Vec::new();
    while let Ok(e) = h.events.recv_timeout(Duration::from_secs(5)) {
        let end = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. });
        seen.push(e);
        if end {
            break;
        }
    }
    assert_eq!(seen, vec![RunEvent::Final { text: "once upon a time (a fox)".into() }], "the agent's text came back over the socket");
}

fn drain(h: &RunHandle) -> Vec<RunEvent> {
    let mut seen = Vec::new();
    while let Ok(e) = h.events.recv_timeout(Duration::from_secs(5)) {
        let end = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
        seen.push(e);
        if end {
            break;
        }
    }
    seen
}

/// A core whose agent cannot start says why, in its own words, and the UI gets that reason (not "this core does not serve this call").
struct Broken;
impl ExtAgentFacet for Broken {
    fn start(&self, _: ExtRunSpec) -> RunHandle {
        let (tx, rx) = std::sync::mpsc::channel();
        let (dtx, _drx) = std::sync::mpsc::channel();
        let _ = tx.send(RunEvent::Failed { error: "Claude Code is signed out: sign in under Settings, Agents.".into() });
        RunHandle::from_parts(rx, dtx)
    }
}

#[test]
fn a_failed_start_returns_the_cores_reason_and_a_run_with_tools_is_refused_in_words() {
    let m = machine(Arc::new(Broken));
    let (_rpc, f) = remote(&m);
    assert_eq!(drain(&f.start(story_spec())), vec![RunEvent::Failed { error: "Claude Code is signed out: sign in under Settings, Agents.".into() }]);
    // a run with tools needs the core's own tool chain: it is refused here with the reason, never started with a different rule
    let mut with_tools = story_spec();
    with_tools.no_tools = false;
    let seen = drain(&f.start(with_tools));
    assert!(matches!(&seen[..], [RunEvent::Failed { error }] if error.contains("starts inside the core") || error.contains("inside the core")), "{seen:?}");
}

/// The agent asks to use a tool: the answer of the UI (deny) reaches the run in the core; the key and the closures never crossed.
struct Asks(Arc<Mutex<Vec<(String, Verdict)>>>);
impl ExtAgentFacet for Asks {
    fn start(&self, _: ExtRunSpec) -> RunHandle {
        let (tx, rx) = std::sync::mpsc::channel();
        let (dtx, drx) = std::sync::mpsc::channel();
        let seen = self.0.clone();
        let _ = tx.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: "write".into(), detail: String::new() });
        std::thread::spawn(move || {
            if let Ok(d) = drx.recv_timeout(Duration::from_secs(5)) {
                seen.lock().unwrap().push(d);
            }
            let _ = tx.send(RunEvent::Final { text: "story".into() });
        });
        RunHandle::from_parts(rx, dtx)
    }
}

#[test]
fn a_tool_request_of_a_story_run_is_answered_from_the_ui_and_reaches_the_core() {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let m = machine(Arc::new(Asks(answers.clone())));
    let (_rpc, f) = remote(&m);
    let h = f.start(story_spec());
    let first = h.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(first, RunEvent::Approval { .. }));
    h.decide("c1", Verdict::Deny);
    assert_eq!(drain(&h), vec![RunEvent::Final { text: "story".into() }]);
    assert_eq!(answers.lock().unwrap().as_slice(), &[("c1".to_string(), Verdict::Deny)]);
}
