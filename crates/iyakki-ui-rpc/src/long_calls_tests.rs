//! KI-41800 / KI-42404: a call that waits for a model does not hold the screen program's one connection (the media card of every frame and the core
//! watch were queued behind it for minutes), and a `None` answer is an answer. Test level: a real loopback socket and a hand-written core.

use super::*;
use iyakki_core_api::contract::RateLimit;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, RpcServe, Served};
use iyakki_ui_client::{CallContext, CallError, CallResult, ErrorCode, Transport};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iyakki_testkit::sync::Watch;

struct Core {
    /// The model "thinks" until the test opens this gate.
    answer: Arc<Watch<bool>>,
}
impl RpcServe for Core {
    fn call(&self, _ctx: &CallContext, _conn: u64, _obj: u64, iface: &str, method: &str, _args: Value) -> CallResult<Value> {
        match (iface, method) {
            ("Upstream", "request") => {
                self.answer.wait("the test lets the model answer", Duration::from_secs(30), |open| *open);
                Ok(json!({"Ok": [200, 0]}))
            }
            ("Upstream", "request_full") => Err(CallError::new(ErrorCode::InvalidInput, "rpc.call_failed", "the model server is not reachable")),
            ("Player", "now_playing") => Ok(Value::Null),
            // owner 2026-12-20: a call nobody listed as long (a store refresh, a kubectl) that takes as long as it likes
            ("Store", "refresh") => {
                self.answer.wait("the test lets the slow plain call answer", Duration::from_secs(30), |open| *open);
                Ok(json!("refreshed"))
            }
            // owner 2026-12-20: a job's poll waits in the core for news, a quarter of a second at most (served_apps.rs POLL_WAIT)
            ("ChatBackend", "poll") => {
                match self.answer.wait_quiet(Duration::from_millis(250), |ended| *ended) {
                    Some(_) => Ok(json!([["the end"], "ended"])),
                    None => Ok(json!([[], null])),
                }
            }
            _ => Ok(json!("quick")),
        }
    }
    fn release(&self, _conn: u64, _obj: Option<u64>) {}
}

fn rpc_over_a_core() -> (Rpc, Arc<AtomicBool>, std::thread::JoinHandle<()>, Arc<Watch<bool>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let answer = Arc::new(Watch::new(false));
    let a2 = answer.clone();
    let t = std::thread::spawn(move || {
        let served = Served {
            hello: settings_hello("m", RateLimit { calls: 200_000, per_ms: 1000 }),
            settings: None,
            vault: None,
            flows: None,
            assistant: None,
            cameras: None,
            stereo: None,
            rpc: Some(Arc::new(Core { answer: a2 })),
            appevents: None,
            ctx: CallContext::remote("ui", Transport::LocalSocket, &[]),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    (Rpc::new(Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap()), stop, t, answer)
}

#[test]
fn the_calls_that_wait_for_a_model_are_the_long_ones() {
    for (i, m) in [("Upstream", "request"), ("Upstream", "request_full"), ("Streamer", "open"), ("Streamer", "post"), ("Streamer", "open_tls"), ("Download", "read"), ("Synth", "synth"), ("Synth", "synth_timed"), ("Synth", "align"), ("LessonHost", "generate_image"), ("DashHost", "kubectl"), ("DashHost", "kubectl_big"), ("DevCluster", "kubectl"), ("CoreRunner", "run")] {
        assert!(long_call(i, m), "{i}::{m}");
    }
    for (i, m) in [("Player", "now_playing"), ("ServicesHandle", "upstream"), ("Upstream", "other"), ("LessonHost", "study_dir")] {
        assert!(!long_call(i, m), "{i}::{m}");
    }
}

#[test]
fn a_long_call_does_not_hold_the_connection_and_still_returns_its_answer() {
    let (rpc, stop, t, answer) = rpc_over_a_core();
    let r2 = rpc.clone();
    let long = std::thread::spawn(move || r2.call::<Value>("Upstream", 0, "request", json!([])));
    answer.wait_for_waiters(1, "the long call is parked at the model", Duration::from_secs(30));
    for _ in 0..5 {
        let t0 = Instant::now();
        let v = rpc.call::<String>("Media", 0, "check", json!([])).unwrap();
        assert_eq!(v, "quick");
        assert!(t0.elapsed() < Duration::from_secs(10), "a frame's own call waited {:?} behind the model", t0.elapsed());
    }
    answer.set(true);
    assert_eq!(long.join().unwrap().unwrap(), json!({"Ok": [200, 0]}), "the long call's answer comes through");
    drop(rpc);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

#[test]
fn a_long_call_that_fails_gives_the_cores_words() {
    let (rpc, stop, t, _answer) = rpc_over_a_core();
    let e = rpc.call::<Value>("Upstream", 0, "request_full", json!([])).unwrap_err();
    assert!(e.contains("the model server is not reachable"), "{e}");
    drop(rpc);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

#[test]
fn a_none_answer_is_a_none_and_not_an_error() {
    let (rpc, stop, t, _answer) = rpc_over_a_core();
    assert_eq!(rpc.call::<Option<String>>("Player", 0, "now_playing", json!([])), Ok(None));
    drop(rpc);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

/// Owner 2026-12-20: a worker thread's call that is NOT in the long list (the store's refresh) held the one connection for as long as the core
/// took, and the draw thread's calls waited behind it. A thread marked as a worker starts every call as a job: the connection is free meanwhile.
#[test]
fn any_call_of_a_marked_worker_thread_leaves_the_connection_free_and_returns_its_answer() {
    assert!(!long_call("Store", "refresh"));
    let (rpc, stop, t, answer) = rpc_over_a_core();
    let r2 = rpc.clone();
    let worker = std::thread::spawn(move || {
        mark_background_thread();
        assert!(on_background_thread());
        let slow = r2.call::<String>("Store", 0, "refresh", json!([]));
        // a quick call of the worker is answered too, within the first short polls
        let t0 = Instant::now();
        let quick = r2.call::<String>("Media", 0, "check", json!([]));
        (slow, quick, t0.elapsed())
    });
    answer.wait_for_waiters(1, "the worker's plain call is parked in the core", Duration::from_secs(30));
    assert!(!on_background_thread(), "the mark is the worker's own");
    let mut worst = Duration::ZERO;
    for _ in 0..20 {
        let t0 = Instant::now();
        assert_eq!(rpc.call::<String>("Media", 0, "check", json!([])).unwrap(), "quick");
        worst = worst.max(t0.elapsed());
    }
    assert!(worst < Duration::from_secs(2), "a call of the draw thread waited {worst:?} behind the worker's slow call");
    answer.set(true);
    let (slow, quick, quick_took) = worker.join().unwrap();
    assert_eq!(slow.as_deref(), Ok("refreshed"));
    assert_eq!(quick.as_deref(), Ok("quick"));
    assert!(quick_took < Duration::from_millis(500), "a quick call of a worker took {quick_took:?}");
    drop(rpc);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

#[test]
fn the_first_polls_of_a_workers_call_come_soon() {
    let ms: Vec<u128> = (0..8).map(|n| background_poll_pause(n).as_millis()).collect();
    assert_eq!(ms, vec![1, 2, 4, 8, 16, 25, 25, 25]);
}

#[test]
fn the_polls_that_wait_in_the_core_are_named() {
    for i in ["ChatBackend", "PictureBackend", "VisionBackend", "FrameSource", "HostApi", "Job", "CoreSound", "TerminalCall", "ExtRun"] {
        assert!(waiting_poll(i, "poll"), "{i}");
        assert!(!waiting_poll(i, "cancel"), "{i}");
    }
    // these polls answer at once: they stay one round trip
    for i in ["CoreMedia", "CoreAppEvents", "ChatRuns", "TaskMgr"] {
        assert!(!waiting_poll(i, "poll"), "{i}");
    }
}

/// Owner 2026-12-20, on the real Lenovo: with a model turn in flight the pointer stood still until the model answered, in every app. The thread
/// that drives a turn asks the core `poll` in a loop; the core waits up to 250 ms for news inside each one, and the program's one connection was
/// held for all of it, poll after poll, so every call of the draw thread queued behind them. A waiting poll is started as a job like a long call.
#[test]
fn a_job_that_is_driven_leaves_the_connection_free_between_its_news() {
    let (rpc, stop, t, answer) = rpc_over_a_core();
    let r2 = rpc.clone();
    let turn = std::thread::spawn(move || {
        let mut pieces = Vec::new();
        let r = crate::served_apps::drive::<String>(&r2, "ChatBackend", 0, 1, &mut |p| {
            pieces.push(p.to_string());
            true
        });
        (r, pieces)
    });
    let mut worst = Duration::ZERO;
    // three times: the turn's poll is parked in the core (waiting for news), and the draw thread makes its calls then
    for _ in 0..3 {
        answer.wait_for_waiters(1, "the turn's poll waits in the core for news", Duration::from_secs(30));
        for _ in 0..15 {
            let t0 = Instant::now();
            assert_eq!(rpc.call::<String>("Media", 0, "check", json!([])).unwrap(), "quick");
            worst = worst.max(t0.elapsed());
        }
        // the poll that was parked runs out (250 ms) and the next one parks
        let before = answer.checks();
        iyakki_testkit::wait::wait_until(Duration::from_secs(30), || answer.checks() > before);
    }
    answer.set(true);
    let (r, pieces) = turn.join().unwrap();
    assert_eq!(r.as_deref(), Ok("ended"), "the turn's answer comes through");
    assert_eq!(pieces, vec!["the end".to_string()], "and so does its text");
    assert!(worst < Duration::from_millis(150), "a call of the draw thread waited {worst:?} behind a poll that waits 250 ms in the core");
    drop(rpc);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}
