//! Lenovo 2026-12-19 (My IYAKKI): "Open the browser." was heard, the 4B model called no tool and the Browser did not open. An unambiguous
//! "open <app>" is turned into the `app_open` call by the core itself: the call goes through the usual card, audit and the screen program.

use super::*;
use crate::chat::{ChatBackend, Message, ModelTurn, ToolCall, ToolSpec};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn apps() -> Vec<(String, String)> {
    ["browser:Browser", "calendar:Calendar", "tales:Tales", "files:Files", "ide:AI IDE", "chat:Chat"].iter().map(|s| { let (a, b) = s.split_once(':').unwrap(); (a.to_string(), b.to_string()) }).collect()
}

#[test]
fn an_unambiguous_open_phrase_names_the_app() {
    let a = apps();
    for (said, id) in [("Open the browser.", "browser"), ("open browser", "browser"), ("Please launch the calendar!", "calendar"), ("start my Tales app", "tales"), ("could you open the web browser?", "browser"), ("Open the AI IDE", "ide"), ("show the files app", "files")] {
        assert_eq!(spoken_open(said, &a).as_deref(), Some(id), "{said}");
    }
}

#[test]
fn anything_else_is_left_to_the_model() {
    let a = apps();
    for said in ["open the browser and play YouTube Tamil songs", "open the door", "what does open mean", "open youtube", "open the file notes.txt", "close the browser", "open the browser or the calendar", "open the doctor", ""] {
        assert_eq!(spoken_open(said, &a), None, "{said}");
    }
}

struct Inner(Mutex<usize>);
impl ChatBackend for Inner {
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("unused".into())
    }
    fn complete_tools(&self, _: &[Message], _: &[ToolSpec]) -> Result<ModelTurn, String> {
        *self.0.lock().unwrap() += 1;
        Ok(ModelTurn { text: "model".into(), calls: vec![] })
    }
}

fn spec(n: &str) -> ToolSpec {
    ToolSpec { name: n.into(), description: String::new(), schema: json!({"type": "object"}) }
}

#[test]
fn the_backend_calls_app_open_itself_then_says_what_the_tool_answered_and_never_asks_the_model() {
    let inner = Arc::new(Inner(Mutex::new(0)));
    let b = OpenShortcut::new(inner.clone(), apps());
    let mut h = vec![Message::system("s"), Message::user("Open the browser.")];
    let t = b.complete_tools(&h, &[spec("app_open"), spec("now")]).unwrap();
    assert_eq!(t.calls.len(), 1);
    assert_eq!((t.calls[0].name.as_str(), t.calls[0].args.clone()), ("app_open", json!({"app": "browser"})));
    h.push(Message::assistant_calls("", t.calls.clone()));
    h.push(Message::tool_result(&t.calls[0], "Browser is in front."));
    let t2 = b.complete_tools(&h, &[spec("app_open")]).unwrap();
    assert!(t2.calls.is_empty() && t2.text.contains("Browser is in front"), "{t2:?}");
    // a refusal or a no is said in words
    let mut h2 = h.clone();
    h2.pop();
    h2.push(Message::tool_result(&t.calls[0], "Error: the person said no"));
    let t3 = b.complete_tools(&h2, &[spec("app_open")]).unwrap();
    assert!(t3.text.starts_with("I could not open") && t3.text.contains("said no") && !t3.text.contains("Error:"), "{t3:?}");
    assert_eq!(*inner.0.lock().unwrap(), 0, "the model was never asked");
}

#[test]
fn without_the_tool_or_for_other_words_the_model_answers() {
    let inner = Arc::new(Inner(Mutex::new(0)));
    let b = OpenShortcut::new(inner.clone(), apps());
    // the account may not use app_open: the model answers as before
    assert_eq!(b.complete_tools(&[Message::user("Open the browser.")], &[spec("now")]).unwrap().text, "model");
    assert_eq!(b.complete_tools(&[Message::user("What time is it?")], &[spec("app_open")]).unwrap().text, "model");
    // a tool result of another call does not trigger the canned answer
    let c = ToolCall { id: "x".into(), name: "now".into(), args: json!({}) };
    let h = vec![Message::user("Open the browser."), Message::assistant_calls("", vec![c.clone()]), Message::tool_result(&c, "noon")];
    assert_eq!(b.complete_tools(&h, &[spec("app_open")]).unwrap().text, "model");
    assert_eq!(*inner.0.lock().unwrap(), 3);
}
