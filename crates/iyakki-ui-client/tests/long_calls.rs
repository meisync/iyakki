//! KI-41800 / KI-42404: the screen program has ONE connection to the core and the core serves it one line at a time. A call that waits for a model
//! (an upstream request, a stream's first bytes, a picture the image model draws) held that connection for minutes: the screen's own questions
//! (the media card in every frame, the core watch every 2 s) queued behind it, a frame took seconds and the watch ended the program (exit status 5).
//! A long call is started as a job (`rpc.start`) and asked for (`rpc.poll`); the calls between go through at once.
//! Also KI-42404: an answer that is a null (`None`) is an answer, not "neither a result nor an error".

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_testkit::sync::Watch;

use iyakki_core_api::contract::RateLimit;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, RpcServe, Served};
use iyakki_ui_client::*;
use serde_json::{json, Value};

/// Objects that answer at once, except `slow` (a model that thinks) and `boom` (a model that fails after a while).
struct Objects {
    /// The model "thinks" until the test opens this gate.
    answer: Arc<Watch<bool>>,
}
impl RpcServe for Objects {
    fn call(&self, _ctx: &CallContext, _conn: u64, _obj: u64, _iface: &str, method: &str, _args: Value) -> CallResult<Value> {
        match method {
            "slow" => {
                self.answer.wait("the test lets the model answer", Duration::from_secs(30), |open| *open);
                Ok(json!("the model answered"))
            }
            "boom" => {
                Err(CallError::new(ErrorCode::InvalidInput, "rpc.call_failed", "the model said no"))
            }
            _ => Ok(json!("quick")),
        }
    }
    fn release(&self, _conn: u64, _obj: Option<u64>) {}
}

fn machine() -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>, Arc<Watch<bool>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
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
            rpc: Some(Arc::new(Objects { answer: a2 })),
            appevents: None,
            ctx: CallContext::remote("ui", Transport::LocalSocket, &[]),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    (addr, stop, t, answer)
}

fn body(method: &str) -> Value {
    json!({"obj": 0, "iface": "Upstream", "method": method, "args": []})
}

#[test]
fn a_started_job_leaves_the_connection_free_and_its_answer_is_asked_for_by_poll() {
    let (addr, stop, t, answer) = machine();
    let mut c = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    let started = Instant::now();
    let job = c.call("rpc.start", body("slow")).unwrap()["job"].as_u64().expect("a job number");
    assert!(started.elapsed() < Duration::from_secs(10), "starting does not wait for the model: {:?}", started.elapsed());
    // while the model thinks, the screen's own calls are answered at once
    for _ in 0..5 {
        let t0 = Instant::now();
        assert_eq!(c.call("rpc.call", body("now_playing")).unwrap(), json!("quick"));
        assert!(t0.elapsed() < Duration::from_secs(10), "a call between is not queued behind the model: {:?}", t0.elapsed());
    }
    let first = c.call("rpc.poll", json!({"job": job})).unwrap();
    assert_eq!(first, json!({"pending": true}), "not ready yet");
    answer.set(true);
    let done = iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
        let v = c.call("rpc.poll", json!({"job": job})).map_err(|e| format!("{e:?}"))?;
        if v.get("pending").is_none() {
            Ok(v)
        } else {
            Err("the job is still pending".to_string())
        }
    });
    assert_eq!(done, json!({"done": "the model answered"}));
    // a job is taken once
    assert!(c.call("rpc.poll", json!({"job": job})).is_err());
    drop(c);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

#[test]
fn a_job_that_fails_says_why_through_poll() {
    let (addr, stop, t, _answer) = machine();
    let mut c = Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap();
    let job = c.call("rpc.start", body("boom")).unwrap()["job"].as_u64().unwrap();
    let err = iyakki_testkit::wait_for_state(Duration::from_secs(30), || match c.call("rpc.poll", json!({"job": job})) {
        Ok(v) if v.get("pending").is_some() => Err("the job is still pending".to_string()),
        Ok(v) => panic!("it should fail: {v}"),
        Err(e) => Ok(e),
    });
    assert!(err.message.contains("the model said no"));
    assert!(c.call("rpc.poll", json!({"job": 9999})).is_err(), "a job nobody started is refused");
    drop(c);
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}

#[test]
fn an_answer_that_is_null_is_an_answer_and_not_a_missing_one() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let t = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut input = BufReader::new(s.try_clone().unwrap());
        let mut out = s;
        let mut line = String::new();
        while input.read_line(&mut line).unwrap_or(0) > 0 {
            let r: Value = serde_json::from_str(line.trim_end()).unwrap();
            line.clear();
            // what the core writes for a method that answers `None`
            writeln!(out, "{}", json!({"id": r["id"], "ok": null})).unwrap();
        }
    });
    let mut c = Connection::tcp(addr.as_str(), Duration::from_secs(5)).unwrap();
    assert_eq!(c.call("rpc.call", body("now_playing")).expect("None is an answer"), Value::Null);
    drop(c);
    t.join().unwrap();
}
