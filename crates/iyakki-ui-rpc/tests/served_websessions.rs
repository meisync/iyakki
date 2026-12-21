//! The browser sessions of the pixel-stream mode over a real loopback socket (F-SDK-1421, F-SDK-1420): the program takes the core's open command,
//! redeems the core-minted token once, draws into the per-session file and reports; another account, a forged token and a replay are refused, also
//! as a hostile program would send them, straight on the wire.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::contract::RateLimit;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{serve_web_sessions, Host, RemoteWebSessions, Rpc};
use iyakki_webview::proto::Rect;
use iyakki_websession::frame::{FrameReader, FrameWriter};
use iyakki_websession::{Broker, FrameReady, Op, RawInput, Report};
use serde_json::{json, Value};

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    broker: Arc<Broker>,
    audit: Arc<Mutex<Vec<String>>>,
    dir: std::path::PathBuf,
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A core that serves the object (`with_object`) or not, over the loopback transport.
fn machine(tag: &str, with_object: bool) -> Machine {
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-wss-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let broker = Arc::new(Broker::new(dir.clone()));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    broker.set_audit(Arc::new(move |who, ev, what| sink.lock().unwrap().push(format!("{who} {ev} {what}"))));
    let host = if with_object { Host::new().with_root(serve_web_sessions(broker.clone())) } else { Host::new() };
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(Arc::new(host)), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, broker, audit, dir }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap())
}

fn raw(m: &Machine) -> Connection {
    Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap()
}

fn raw_call(c: &mut Connection, method: &str, args: Value) -> Result<Value, String> {
    c.call("rpc.call", json!({"obj": 0, "iface": "WebSessions", "method": method, "args": args})).map_err(|e| e.message)
}

/// The open command the core queued, as the program takes it.
fn take_open(ws: &RemoteWebSessions) -> (String, String, String, Option<String>) {
    let cmds = ws.poll().unwrap();
    let c = cmds.iter().find(|c| matches!(c.op, Op::Open { .. })).expect("an open command");
    let Op::Open { account, token, password, .. } = &c.op else { unreachable!() };
    (c.session.clone(), account.clone(), token.clone(), password.clone())
}

#[test]
fn the_program_takes_the_open_command_redeems_the_token_once_draws_and_reports_and_the_core_reads_the_picture() {
    let m = machine("a", true);
    let ws = RemoteWebSessions::connect(&rpc(&m)).expect("the core serves WebSessions");
    assert_eq!(ws.frame_dir().unwrap(), m.dir);
    ws.poll().unwrap();
    let session = m.broker.open("ann", Some("pw-ann".into()), 64, 48).unwrap();
    let (s, account, token, password) = take_open(&ws);
    assert_eq!((s.as_str(), account.as_str(), password.as_deref()), (session.as_str(), "ann", Some("pw-ann")));
    ws.redeem(&s, &account, &token).unwrap();
    assert!(ws.redeem(&s, &account, &token).is_err(), "a token opens one session once");
    // the program draws into the file the core reads
    let mut w = FrameWriter::create(&ws.frame_dir().unwrap(), &s).unwrap();
    let rgba: Vec<u8> = (0..64 * 48 * 4).map(|i| (i % 251) as u8).collect();
    let seq = w.write(64, 48, &rgba).unwrap();
    ws.report(&s, "ann", &Report::Frame(FrameReady::new(seq, 64, 48, &[Rect::new(0, 0, 64, 48)]))).unwrap();
    ws.report(&s, "ann", &Report::Copy("hello".into())).unwrap();
    // the core's screen takes the reports and reads the file
    let got = m.broker.take(&s, "ann", Duration::from_secs(2)).unwrap();
    assert_eq!(got.len(), 2);
    let Report::Frame(f) = &got[0] else { panic!("{got:?}") };
    assert_eq!(f.parts().unwrap(), (64, 48, vec![Rect::new(0, 0, 64, 48)]));
    let (head, pixels) = FrameReader::open(&m.dir, &s).unwrap().read_all().unwrap();
    assert_eq!((head.seq, head.w, head.h), (1, 64, 48));
    assert_eq!(pixels, rgba);
    assert_eq!(got[1], Report::Copy("hello".into()));
    // and input goes the other way
    m.broker.send(&s, "ann", Op::Input(RawInput::Key { key: "a".into(), code: None, ctrl: false, alt: false, shift: false })).unwrap();
    let back = ws.poll().unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].session, s);
    m.broker.close(&s, "ann");
    assert!(matches!(ws.poll().unwrap()[0].op, Op::Close));
    let audit = m.audit.lock().unwrap().join("\n");
    assert!(audit.contains("ann web.session.open") && audit.contains("ann web.session.close"), "{audit}");
    assert!(!audit.contains("pw-ann") && !audit.contains(&token), "no password and no token in the audit log: {audit}");
}

#[test]
fn another_account_a_forged_token_and_a_replay_are_refused_on_the_raw_wire() {
    let m = machine("b", true);
    let mut c = raw(&m);
    raw_call(&mut c, "poll", json!([])).unwrap();
    let ann = m.broker.open("ann", None, 800, 600).unwrap();
    let bob = m.broker.open("bob", None, 800, 600).unwrap();
    let cmds: Vec<iyakki_websession::Cmd> = serde_json::from_value(raw_call(&mut c, "poll", json!([])).unwrap()).unwrap();
    let tok = |s: &str| match &cmds.iter().find(|c| c.session == s).unwrap().op {
        Op::Open { token, .. } => token.clone(),
        _ => unreachable!(),
    };
    let (t_ann, t_bob) = (tok(&ann), tok(&bob));
    // ann's token for bob's session, bob's name on ann's session, nothing at all, an unknown session
    assert!(raw_call(&mut c, "redeem", json!([ann, "bob", t_ann])).unwrap_err().contains("another account"));
    assert!(raw_call(&mut c, "redeem", json!(["0123456789abcdef0123456789abcdef", "ann", t_ann])).is_err());
    assert!(raw_call(&mut c, "redeem", json!([ann, "ann"])).is_err(), "a missing argument is refused");
    // the real ones work once
    assert!(raw_call(&mut c, "redeem", json!([ann, "ann", t_ann])).is_ok());
    assert!(raw_call(&mut c, "redeem", json!([ann, "ann", t_ann])).is_err(), "replay");
    // a report for the other account's session (bob never redeemed; and ann's is not bob's)
    let frame = serde_json::to_value(Report::Cursor(1)).unwrap();
    assert!(raw_call(&mut c, "report", json!([ann, "bob", frame])).unwrap_err().contains("another account"));
    assert!(raw_call(&mut c, "report", json!([bob, "bob", frame])).unwrap_err().contains("not redeemed"));
    assert!(raw_call(&mut c, "report", json!([ann, "ann", frame])).is_ok());
    // the core side: bob's screen cannot read ann's reports or close her session
    assert!(m.broker.take(&ann, "bob", Duration::ZERO).is_err());
    m.broker.close(&ann, "bob");
    assert!(!m.broker.finished(&ann));
    // ann's token never opens bob's session (a wrong token spends it); his own is the only way in for him, and it was spent by the guess
    assert!(raw_call(&mut c, "redeem", json!([bob, "bob", t_ann])).is_err());
    assert!(raw_call(&mut c, "redeem", json!([bob, "bob", t_bob])).unwrap_err().contains("used"));
}

#[test]
fn a_call_the_object_does_not_have_is_refused_by_name_and_a_malformed_report_is_refused() {
    let m = machine("c", true);
    let mut c = raw(&m);
    assert_eq!(raw_call(&mut c, "poll_forever", json!([])).unwrap_err(), "WebSessions has no call poll_forever");
    raw_call(&mut c, "poll", json!([])).unwrap();
    let s = m.broker.open("ann", None, 800, 600).unwrap();
    let Op::Open { token, .. } = serde_json::from_value::<Vec<iyakki_websession::Cmd>>(raw_call(&mut c, "poll", json!([])).unwrap()).unwrap().remove(0).op else { panic!() };
    raw_call(&mut c, "redeem", json!([s, "ann", token])).unwrap();
    assert!(raw_call(&mut c, "report", json!([s, "ann", {"Nonsense": 1}])).is_err());
    // a frame-ready message that is not a frame message
    let bad = json!({"Frame": {"seq": 1, "body": "00"}});
    assert!(raw_call(&mut c, "report", json!([s, "ann", bad])).is_err());
    assert!(m.audit.lock().unwrap().iter().any(|l| l.contains("web.session.refused") && l.contains("report:")), "{:?}", m.audit.lock().unwrap());
}

#[test]
fn a_core_that_serves_no_browser_sessions_is_not_taken_for_one() {
    let m = machine("d", false);
    assert!(RemoteWebSessions::connect(&rpc(&m)).is_none());
    let mut c = raw(&m);
    assert!(raw_call(&mut c, "poll", json!([])).unwrap_err().contains("no WebSessions object"));
}
