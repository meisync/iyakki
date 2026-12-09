//! The line transport of the host door (F-SDK-9977, tests first): the core side of the JSON-lines wire the connector answers. Nothing here opens a socket or a disk.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::hostdoor::*;
use crate::hostdoor_line::*;

/// A link that records every line and answers from a script.
struct Script {
    sent: Arc<Mutex<Vec<String>>>,
    answer: Box<dyn Fn(&Value) -> Result<String, String> + Send + Sync>,
}

impl DoorLink for Script {
    fn call(&self, line: &str) -> Result<String, String> {
        self.sent.lock().unwrap().push(line.to_string());
        (self.answer)(&serde_json::from_str(line).unwrap())
    }
}

fn conn(answer: impl Fn(&Value) -> Result<String, String> + Send + Sync + 'static) -> (LineConnector, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    (LineConnector::new(Box::new(Script { sent: sent.clone(), answer: Box::new(answer) }), "handle-0001"), sent)
}

#[test]
fn each_call_is_one_line_with_the_handle_and_the_answer_is_read_back() {
    let (c, sent) = conn(|r| {
        Ok(match r["op"].as_str().unwrap() {
            "list" => json!({"ok": true, "entries": [{"name": "a.txt", "is_dir": false, "size": 3}, {"name": "d", "is_dir": true, "size": 0}], "skipped": 1}),
            "read" => json!({"ok": true, "b64": crate::clouddrive::b64_encode(b"hello")}),
            "exists" => json!({"ok": true, "exists": true}),
            _ => json!({"ok": true}),
        }
        .to_string())
    });
    let l = c.list("sub").unwrap();
    assert_eq!(l, vec![DoorEntry { name: "a.txt".into(), is_dir: false, size: 3 }, DoorEntry { name: "d".into(), is_dir: true, size: 0 }]);
    assert_eq!(c.read("sub/a.txt", 100).unwrap(), b"hello");
    assert!(c.exists("sub/a.txt").unwrap());
    c.write("n.bin", &[0, 255, 7], true).unwrap();
    c.mkdir("made").unwrap();
    let lines = sent.lock().unwrap().clone();
    assert_eq!(lines.len(), 5);
    for l in &lines {
        assert!(!l.contains('\n'), "one line per request");
        assert_eq!(serde_json::from_str::<Value>(l).unwrap()["handle"], "handle-0001");
    }
    let w: Value = serde_json::from_str(&lines[3]).unwrap();
    assert_eq!((w["op"].as_str(), w["path"].as_str(), w["replace"].as_bool()), (Some("write"), Some("n.bin"), Some(true)));
    assert_eq!(crate::clouddrive::b64_decode(w["b64"].as_str().unwrap()).unwrap(), vec![0, 255, 7]);
}

#[test]
fn a_refusal_a_dead_link_and_a_bad_answer_are_sentences_never_silence() {
    let (c, _) = conn(|_| Ok(json!({"ok": false, "error": "Some files are never sent: keys and the ssh folder."}).to_string()));
    assert_eq!(c.read("id_rsa", 10).unwrap_err(), "Some files are never sent: keys and the ssh folder.");
    let (c, _) = conn(|_| Err("connection reset".into()));
    let e = c.list("").unwrap_err();
    assert!(e.contains("did not answer") && e.contains("connection reset"), "{e}");
    let (c, _) = conn(|_| Ok("this is not json".into()));
    assert!(c.exists("a").unwrap_err().contains("not understood"));
    let (c, _) = conn(|_| Ok(json!({"ok": true, "b64": "!!!"}).to_string()));
    assert!(c.read("a", 10).unwrap_err().contains("not understood"));
    let (c, _) = conn(|_| Ok(json!({"ok": true}).to_string()));
    assert!(c.list("").unwrap_err().contains("not understood"), "a listing with no entries field is not an empty folder");
}

#[test]
fn a_read_larger_than_the_asked_maximum_is_refused_after_the_answer_and_the_pieces_calls_say_they_are_not_offered() {
    let (c, _) = conn(|_| Ok(json!({"ok": true, "b64": crate::clouddrive::b64_encode(&[1u8; 50])}).to_string()));
    assert!(c.read("big", 10).unwrap_err().contains("larger"));
    assert_eq!(c.read("big", 50).unwrap().len(), 50);
    assert_eq!(c.append("p", 0, b"x").unwrap_err(), NO_APPEND);
    assert_eq!(c.rename_new("a", "b").unwrap_err(), NO_APPEND);
    assert_eq!(c.remove("a").unwrap_err(), NO_APPEND);
}

#[test]
fn a_stream_link_writes_a_line_and_reads_a_line_ends_at_the_end_of_the_stream_and_caps_a_reply() {
    let input = Cursor::new(b"{\"ok\":true}\n{\"ok\":true,\"exists\":false}\n".to_vec());
    let out = Arc::new(Mutex::new(Vec::<u8>::new()));
    struct W(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for W {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let l = StreamLink::new(input, W(out.clone()));
    assert_eq!(l.call("{\"op\":\"x\"}").unwrap(), "{\"ok\":true}");
    assert_eq!(l.call("{\"op\":\"y\"}").unwrap(), "{\"ok\":true,\"exists\":false}");
    assert_eq!(String::from_utf8(out.lock().unwrap().clone()).unwrap(), "{\"op\":\"x\"}\n{\"op\":\"y\"}\n");
    assert!(l.call("{\"op\":\"z\"}").unwrap_err().contains("ended"), "the end of the stream is said");
    let big = Cursor::new(vec![b'a'; 64]);
    let l = StreamLink::with_cap(big, W(Arc::default()), 16);
    assert!(l.call("{}").unwrap_err().contains("too long"), "a reply past the cap is refused, not buffered");
}
