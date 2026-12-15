//! KI-9469: a connection the machine closed is made again once, and a list call that failed says why.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_ui_client::client::Connection;
use iyakki_ui_client::facets::SocketAssistant;
use iyakki_core_api::assistant::Assistant;

fn short_dir(tag: &str) -> std::path::PathBuf {
    // a unix socket path must stay under about 100 bytes
    let d = std::path::PathBuf::from("/tmp").join(format!("iyk-r{}{}", tag, std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A machine that answers one line on its first connection and then closes it; later connections answer every line with a model list.
/// The returned channel gets one message when the first connection has been closed, so a test waits for that, not for a guessed time.
fn spawn_machine(listener: UnixListener) -> std::sync::mpsc::Receiver<()> {
    let (closed_tx, closed_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut first = true;
        for s in listener.incoming() {
            let Ok(s) = s else { return };
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let v: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
                let id = v["id"].as_u64().unwrap();
                let ok = if v["call"] == "assistant.models" { serde_json::json!([{"id": "lemonade-local/Qwen", "label": "Qwen", "provider": "", "name": "", "context": 0, "cost": "", "sign_in": false}]) } else { serde_json::json!({}) };
                writeln!(w, "{}", serde_json::json!({"id": id, "ok": ok})).unwrap();
                if first {
                    first = false;
                    break; // the machine closes this connection after one answer
                }
            }
            drop(w);
            drop(r);
            let _ = closed_tx.send(());
        }
    });
    closed_rx
}

#[test]
fn a_connection_the_machine_closed_is_made_again_once_and_the_call_succeeds() {
    let dir = short_dir("a");
    let path = dir.join("u.sock");
    let closed = spawn_machine(UnixListener::bind(&path).unwrap());
    let mut c = Connection::unix(&path, Duration::from_secs(5)).unwrap();
    c.call("ping", serde_json::json!({})).unwrap();
    closed.recv_timeout(Duration::from_secs(30)).expect("the machine closed its end");
    let v = c.call("ping", serde_json::json!({})).expect("the second call reconnects and succeeds");
    assert_eq!(v, serde_json::json!({}));
    // and the assistant over the same connection sees the models
    let a = SocketAssistant::new(Arc::new(Mutex::new(c)));
    assert_eq!(a.models("x").len(), 1);
    assert_eq!(a.last_error(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_models_call_leaves_the_sentence_why_and_does_not_pass_for_nothing_offered() {
    let dead = Connection::new(Box::new(std::io::Cursor::new(Vec::new())), Box::new(std::io::sink()));
    let a = SocketAssistant::new(Arc::new(Mutex::new(dead)));
    assert!(a.models("x").is_empty());
    let why = a.last_error().expect("the failure is kept");
    assert!(why.contains("did not answer"), "{why}");
}
