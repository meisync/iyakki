//! KI-16420: the Store card of the browser package, read in the UI program. The page asked `b0().quickinstall().browser_package_card(..)`, which in that
//! program was the facade's quiet default ("the browser package card is not available here"), while the Install button ran in the core and worked. The card is
//! read by the core (it holds the pinned store's key and certificate and the transport); the program only asks. Test level: a real loopback socket and a
//! hand-written core that answers the one call; the real core's side is checked by `iyakki-compose` (`browser_card_real`, Linux).

use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::AgentFacets;
use iyakki_core_api::contract::RateLimit;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, RpcServe, Served};
use iyakki_ui_client::{CallContext, CallError, CallResult, ErrorCode, Transport};
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("the program's own transport must never be used for the card".into())
    }
}

/// What the core is asked and what it answers.
struct Core {
    asked: Mutex<Vec<(String, String, Value)>>,
    answer: Result<Vec<String>, String>,
}
impl RpcServe for Core {
    fn call(&self, _ctx: &CallContext, _conn: u64, _obj: u64, iface: &str, method: &str, args: Value) -> CallResult<Value> {
        self.asked.lock().unwrap().push((iface.into(), method.into(), args));
        if (iface, method) != ("ServicesHandle", "core_browser_package_card") {
            return Err(CallError::new(ErrorCode::InvalidInput, "rpc.no_such_call", "not served by this test core"));
        }
        match &self.answer {
            Ok(lines) => Ok(json!(lines)),
            Err(why) => Err(CallError::new(ErrorCode::InvalidInput, "rpc.call_failed", why)),
        }
    }
    fn release(&self, _conn: u64, _obj: Option<u64>) {}
}

fn on_a_core<T>(answer: Result<Vec<String>, String>, f: impl FnOnce(&RemoteAgentApi) -> T) -> (T, Vec<(String, String, Value)>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let core = Arc::new(Core { asked: Mutex::new(Vec::new()), answer });
    let served = Served {
        hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }),
        settings: None,
        vault: None,
        flows: None,
        assistant: None,
        cameras: None,
            stereo: None,
        appevents: None,
        rpc: Some(core.clone()),
        ctx: CallContext::remote("ui", Transport::LocalSocket, &[]),
    };
    let s2 = stop.clone();
    let t = std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap());
    let api = RemoteAgentApi::new(Rpc::new(Connection::tcp(addr.as_str(), Duration::from_secs(5)).unwrap()));
    let out = f(&api);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
    let asked = core.asked.lock().unwrap().clone();
    (out, asked)
}

#[test]
fn the_card_is_read_by_the_core_and_its_lines_reach_the_page() {
    let lines = vec!["Full web engine 2026.12-1".to_string(), "94 MB".to_string()];
    let (got, asked) = on_a_core(Ok(lines.clone()), |a| a.b0().quickinstall().browser_package_card(Path::new("/the/programs/own/path"), Arc::new(Dead)));
    assert_eq!(got, Ok(lines), "the lines of the core's card are the page's");
    let call = asked.iter().find(|(i, m, _)| (i.as_str(), m.as_str()) == ("ServicesHandle", "core_browser_package_card")).expect("the core was asked for the card");
    assert!(!call.2.to_string().contains("/the/programs/own/path"), "the program's folder never crosses: the core reads its own data folder: {}", call.2);
}

#[test]
fn the_cores_own_reason_is_shown_not_the_quiet_default() {
    let why = "no store with a pinned key is set up (Settings, Store)";
    let (got, _) = on_a_core(Err(why.into()), |a| a.b0().quickinstall().browser_package_card(Path::new("/d"), Arc::new(Dead)));
    let e = got.unwrap_err();
    assert!(e.contains(why), "the core's reason is the page's: {e}");
    assert!(!e.contains("not available here"), "the quiet default must not answer: {e}");
}
