//! A call that the machine answers late (a provider that accepts the connection and never answers keeps the machine's serving loop busy): the
//! client gave up after its read timeout, and the late answer arrived while it waited for the answer of a LATER call. It was taken for that
//! answer ("The machine answered a different request"), and every call after it read the answer of the call before it, for ever: the screen's
//! core watch missed five times in a row and the program ended with status 5 (2026-12-05, QEMU run 4 and 6). Test level: a real loopback socket
//! and a hand-written machine that answers the first call late.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

use iyakki_ui_client::client::Connection;
use serde_json::{json, Value};

/// A machine that reads the requests one after the other (as the core's serving loop does) and answers each with `{"echo": call}`; the call named
/// `slow` is answered only after `late`.
fn machine(late: Duration) -> (String, std::thread::JoinHandle<()>) {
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
            let call = r["call"].as_str().unwrap_or("").to_string();
            if call == "slow" {
                std::thread::sleep(late);
            }
            let a = json!({"id": r["id"], "ok": {"echo": call}});
            if writeln!(out, "{a}").is_err() {
                return;
            }
        }
    });
    (addr, t)
}

#[test]
fn a_late_answer_is_never_taken_for_the_answer_of_a_later_call() {
    let (addr, t) = machine(Duration::from_millis(700));
    let mut c = Connection::tcp(&addr, Duration::from_millis(300)).unwrap();
    let e = c.call("slow", Value::Null).unwrap_err();
    assert_eq!(e.message_key.as_str(), "client.transport", "{e:?}");
    // the machine is still busy with `slow`: this call waits for its turn, and the late answer of `slow` comes first
    let mut c2 = c;
    let mut answers = Vec::new();
    for i in 0..4 {
        match c2.call(&format!("next{i}"), Value::Null) {
            Ok(v) => answers.push(v["echo"].as_str().unwrap().to_string()),
            Err(e) => answers.push(format!("ERR {}", e.message)),
        }
    }
    // a call may time out while the machine is still busy, but no call may read the answer of another one, and the line ends in step
    assert!(answers.iter().all(|a| !a.contains("different request")), "{answers:?}");
    assert_eq!(answers.last().unwrap(), "next3", "the last call got its own answer: {answers:?}");
    drop(c2);
    t.join().unwrap();
}

#[test]
fn an_answer_of_a_request_never_sent_is_told_in_words_and_the_connection_stays_usable() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let t = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut input = BufReader::new(s.try_clone().unwrap());
        let mut out = s;
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        let r: Value = serde_json::from_str(line.trim_end()).unwrap();
        // first an answer of the future, then the real one
        writeln!(out, "{}", json!({"id": 999, "ok": 1})).unwrap();
        writeln!(out, "{}", json!({"id": r["id"], "ok": {"echo": "a"}})).unwrap();
        line.clear();
        input.read_line(&mut line).unwrap();
        let r: Value = serde_json::from_str(line.trim_end()).unwrap();
        writeln!(out, "{}", json!({"id": r["id"], "ok": {"echo": "b"}})).unwrap();
    });
    let mut c = Connection::tcp(&addr, Duration::from_secs(2)).unwrap();
    let e = c.call("a", Value::Null).unwrap_err();
    assert!(e.message.contains("different request"), "{e:?}");
    // the stray answer of the future is gone with that error and the real answer of `a` is dropped as stale: the next call is in step
    let v = c.call("b", Value::Null).unwrap();
    assert_eq!(v["echo"], "b");
    t.join().unwrap();
}
