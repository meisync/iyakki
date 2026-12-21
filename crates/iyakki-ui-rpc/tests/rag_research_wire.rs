//! KI-37301: Agentic research asked from the screen program. The model cannot travel over the socket, so the program sends the question and the
//! core runs the loop with its own model, says progress on the way and answers the ledger. Real loopback socket, a fake kit in the core.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::RagKit;
use iyakki_core_api::contract::RateLimit;
use iyakki_shared::agenticrag::{Budget, Ledger, Stop};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};

/// The core's kit: it keeps what it was asked and answers a ledger of a run that searched and called its model.
#[derive(Default)]
struct CoreKit {
    asked: Mutex<Vec<(String, usize)>>,
}
impl RagKit for CoreKit {
    fn research_in_core(&self, question: &str, k: usize, say: &mut dyn FnMut(&str)) -> Ledger {
        self.asked.lock().unwrap().push((question.to_string(), k));
        say("planning");
        say("searching");
        let mut l = Ledger::new(question, &[], Budget::default(), "run1".into());
        l.searches = 2;
        l.model_calls = 3;
        l.stop = Stop::Sufficient;
        l.answer = "The key is in the vault [1].".into();
        l
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
fn machine(host: Host) -> Machine {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(Arc::new(host)), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread }
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[test]
fn the_screen_program_gets_a_real_ledger_from_the_core_and_the_model_never_crosses() {
    let kit = Arc::new(CoreKit::default());
    let m = machine(Host::new().with_root(Obj::RagKit(kit.clone())));
    let rpc = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let remote = match rpc.root("RagKit") {
        Some(RemoteAny::RagKit(k)) => k,
        _ => panic!("the trait is generated"),
    };
    // the plain `research` of the trait (what the Chat and RAG apps call, with a model of their own that cannot cross) reaches the core's loop
    let l = remote.research("Where is the key kept?", 5, None);
    assert!(l.searches >= 1 && l.model_calls >= 1, "the loop ran in the core: {} searches, {} model calls", l.searches, l.model_calls);
    assert_eq!(l.stop, Stop::Sufficient);
    assert!(l.answer.contains("vault"));
    assert_eq!(kit.asked.lock().unwrap().as_slice(), [("Where is the key kept?".to_string(), 5)]);
    // and the progress of the core reaches the program's closure, in order
    let mut lines = Vec::new();
    let l2 = remote.research_in_core("again", 3, &mut |s| lines.push(s.to_string()));
    assert_eq!(lines, ["planning", "searching"]);
    assert_eq!(l2.searches, 2);
}
