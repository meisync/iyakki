//! The Chat desk over a tile's one door, `call(domain, method, json)` (feature `tile`, F-SDK-312). The host checks that the manifest names each domain before
//! anything is forwarded, and answers from the person's own data: the conversation is the core's embedded assistant (`assistant.*`, for this tile's id and only
//! the sessions it opened; the person's yes to a tool's card is taken from their page), the earlier conversations are the person's own runs (`runs.list`,
//! `runs.get`), a file that goes with a message is read through the person's home (`home.*`, its rules and its limits), and Copy and Paste are the person's own
//! copy slot (`clipboard.copy`, `clipboard.paste`).
//!
//! Methods and their JSON, besides the `assistant` ones the SDK's `CoreAssistant` speaks: `runs.list {}` -> `{runs: [{id, status, prompt, started}]}`;
//! `runs.get {id}` -> `{id, status, done, lines: ["assistant: ...", "asks: ...", "answer: ...", ...]}`; `clipboard.copy {text}` -> `{ok, error?}`;
//! `clipboard.paste {}` -> `{ok, text, error?}`.
//!
//! What this desk does not offer (the host has no door for it, and no chip is drawn): My documents (it needs the `rag` domain, which carries more than a search)
//! and Read aloud (the `voice` domain). The names of the app's conversations are `chat-N`: a page that is loaded again opens the same name and so finds the
//! conversation it had (the core keeps it).

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::{CoreAssistant, CoreFiles, Shared};
use iyakki_ui_sdk::assistant::AssistantPort;
use iyakki_ui_sdk::chatdesk::{file_item, limit_text, ChatDeskPort, DeskError, DeskResult, Extras, RunRow, SendOptions, SharedExtras, WithExtras};
use iyakki_ui_sdk::files::FilesPort;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The most bytes of one file that go with a message (the core's limit of one context item).
const FILE_MAX: usize = 16 * 1024;

pub struct CoreChatDesk<S: Source> {
    door: Shared<S>,
    extras: SharedExtras,
    files: CoreFiles<S>,
}

impl<S: Source> CoreChatDesk<S> {
    pub fn new(door: Shared<S>) -> CoreChatDesk<S> {
        CoreChatDesk { files: CoreFiles::new(door.clone()), door, extras: Rc::new(RefCell::new(Extras::default())) }
    }

    fn ask(&self, domain: &str, method: &str, args: Value) -> DeskResult<Value> {
        self.door.call(domain, method, &args).map_err(|e| DeskError::Refused(if e.is_empty() { "The chat did not answer.".to_string() } else { e }))
    }

    fn slot(&self, method: &str, args: Value) -> DeskResult<Value> {
        let v = self.ask("clipboard", method, args)?;
        if v["ok"] == true {
            Ok(v)
        } else {
            Err(DeskError::Refused(v["error"].as_str().unwrap_or("the copy slot refused").to_string()))
        }
    }
}

impl<S: Source + 'static> ChatDeskPort for CoreChatDesk<S> {
    fn assistant(&mut self, _conversation: &str) -> Box<dyn AssistantPort> {
        Box::new(WithExtras::new(Box::new(CoreAssistant::new(self.door.clone())), self.extras.clone()))
    }

    fn runs(&mut self) -> DeskResult<Vec<RunRow>> {
        let v = self.ask("runs", "list", json!({}))?;
        Ok(v["runs"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| Some(RunRow { id: r["id"].as_str()?.into(), status: r["status"].as_str().unwrap_or("").into(), prompt: r["prompt"].as_str().unwrap_or("").into(), started: r["started"].as_u64().unwrap_or(0), calls: 0 }))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn open_run(&mut self, id: &str) -> DeskResult<Vec<String>> {
        let prompt = self.runs()?.into_iter().find(|r| r.id == id).map(|r| r.prompt).unwrap_or_default();
        let v = self.ask("runs", "get", json!({ "id": id }))?;
        let mut lines = vec![format!("you: {prompt}")];
        let mut last = String::new();
        for l in v["lines"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            // the host says who spoke; the transcript shows the words (the final answer repeats the last turn: once)
            if let Some(t) = l.strip_prefix("assistant: ") {
                last = t.to_string();
                lines.push(t.to_string());
            } else if let Some(t) = l.strip_prefix("answer: ") {
                if t != last {
                    lines.push(t.to_string());
                }
            } else {
                lines.push(l.to_string());
            }
        }
        Ok(lines)
    }

    /// The tools mode goes with the next message as the reserved context item; each file is read through the person's home and goes as an item of its own. A file
    /// the core refuses is its sentence and the message does not go.
    fn prepare(&mut self, options: &SendOptions) -> DeskResult<()> {
        let mut items = Vec::new();
        for path in &options.attach {
            let text = self.files.read_text(path, FILE_MAX).map_err(|e| DeskError::Refused(e.sentence()))?;
            items.push(file_item(path, &text));
        }
        *self.extras.borrow_mut() = Extras { limit: limit_text(options), items };
        Ok(())
    }

    fn copy(&mut self, text: &str) -> DeskResult<()> {
        self.slot("copy", json!({ "text": text })).map(|_| ())
    }

    fn paste(&mut self) -> DeskResult<String> {
        Ok(self.slot("paste", json!({}))?["text"].as_str().unwrap_or("").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::assistant::SessionConfig;
    use iyakki_ui_sdk::chatdesk::ToolsMode;

    #[derive(Clone, Default)]
    struct Door {
        log: Rc<RefCell<Vec<String>>>,
        /// The paths the home domain refuses, with the sentence.
        refuse_read: Rc<RefCell<Option<String>>>,
        paste_ok: Rc<RefCell<bool>>,
    }

    impl Source for Door {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.log.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).unwrap();
            Ok(match (domain, method) {
                ("home", "read") => match self.refuse_read.borrow().clone() {
                    Some(e) => return Err(e),
                    None => json!({"text": format!("the text of {}", a["path"].as_str().unwrap_or(""))}).to_string(),
                },
                ("runs", "list") => json!({"runs": [{"id": "r1", "status": "completed", "prompt": "weather", "started": 42}, {"status": "no id"}]}).to_string(),
                ("runs", "get") => json!({"id": "r1", "lines": ["assistant: it is", "assistant: sunny", "asks: read the clock", "answer: sunny", "failed: no model"]}).to_string(),
                ("clipboard", "copy") => json!({"ok": a["text"].as_str().is_some_and(|t| t.len() < 10), "error": "that is too long"}).to_string(),
                ("clipboard", "paste") => json!({"ok": *self.paste_ok.borrow(), "text": "from the slot", "error": "the slot is empty"}).to_string(),
                ("assistant", "open") => json!({"id": "as-1", "resumed": false}).to_string(),
                _ => json!({"ok": true}).to_string(),
            })
        }
    }

    fn desk() -> (CoreChatDesk<Door>, Door) {
        let door = Door::default();
        (CoreChatDesk::new(Shared::new(door.clone())), door)
    }

    fn contexts(door: &Door) -> Vec<Value> {
        door.log.borrow().iter().filter(|l| l.starts_with("assistant.set_context")).map(|l| serde_json::from_str::<Value>(l.trim_start_matches("assistant.set_context ")).unwrap()["context"].clone()).collect()
    }

    #[test]
    fn the_persons_runs_are_listed_with_their_start_and_one_is_read_again_without_the_speakers_labels() {
        let (mut d, _) = desk();
        let rows = d.runs().unwrap();
        assert_eq!(rows.len(), 1, "a row with no id is not a run");
        assert_eq!((rows[0].id.as_str(), rows[0].started), ("r1", 42));
        let lines = d.open_run("r1").unwrap();
        assert_eq!(lines, ["you: weather", "it is", "sunny", "asks: read the clock", "failed: no model"], "the final answer that repeats the last turn is said once");
    }

    #[test]
    fn the_tools_mode_and_the_files_go_with_the_next_message_as_context_and_only_when_they_changed() {
        let (mut d, door) = desk();
        let mut conv = d.assistant("chat-1");
        let cfg = SessionConfig { conversation: "chat-1".into(), title: "Chat".into(), ..Default::default() };
        assert!(!conv.open(&cfg).unwrap());
        // a plain message: nothing is sent as context
        d.prepare(&SendOptions::default()).unwrap();
        conv.send("hello").unwrap();
        assert!(contexts(&door).is_empty(), "{:?}", door.log.borrow());
        // the tools mode read and one file: the file is read through the home, its own name goes, never its folders
        d.prepare(&SendOptions { tools: ToolsMode::Read, attach: vec!["notes/a.txt".into()], ..Default::default() }).unwrap();
        assert!(door.log.borrow().iter().any(|l| l.starts_with("home.read") && l.contains("notes/a.txt")));
        conv.send("summarise it").unwrap();
        let c = contexts(&door);
        assert_eq!(c.len(), 1);
        let items = c[0].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!((items[0]["name"].as_str().unwrap(), items[0]["text"].as_str().unwrap()), ("File: a.txt", "the text of notes/a.txt"));
        assert_eq!((items[1]["name"].as_str().unwrap(), items[1]["text"].as_str().unwrap()), ("iyakki.tools", "read"));
        // the same again: not sent twice
        d.prepare(&SendOptions { tools: ToolsMode::Read, attach: vec!["notes/a.txt".into()], ..Default::default() }).unwrap();
        conv.send("and again").unwrap();
        assert_eq!(contexts(&door).len(), 1);
        // the next message with no file and all tools: the file and the limit are taken away
        d.prepare(&SendOptions::default()).unwrap();
        conv.send("thanks").unwrap();
        let c = contexts(&door);
        assert_eq!(c.len(), 2);
        assert!(c[1].as_array().unwrap().is_empty(), "{:?}", c[1]);
        // the names of the pick mode travel in the limit
        d.prepare(&SendOptions { tools: ToolsMode::Pick, names: vec!["now".into(), "web_fetch".into()], ..Default::default() }).unwrap();
        conv.send("pick").unwrap();
        assert_eq!(contexts(&door)[2][0]["text"], "pick:now,web_fetch");
    }

    #[test]
    fn a_file_the_home_refuses_is_its_sentence_the_message_does_not_go_and_nothing_is_kept() {
        let (mut d, door) = desk();
        *door.refuse_read.borrow_mut() = Some("That file is too large to send.".into());
        let e = d.prepare(&SendOptions { attach: vec!["big.bin".into()], tools: ToolsMode::None, ..Default::default() }).unwrap_err();
        assert_eq!(e.sentence(), "That file is too large to send.");
        // the tools limit was not taken either: the next plain message goes with no limit
        *door.refuse_read.borrow_mut() = None;
        d.prepare(&SendOptions::default()).unwrap();
        let mut conv = d.assistant("chat-1");
        conv.open(&SessionConfig { conversation: "chat-1".into(), title: "Chat".into(), ..Default::default() }).unwrap();
        conv.send("hi").unwrap();
        assert!(contexts(&door).is_empty());
    }

    #[test]
    fn copy_and_paste_are_the_persons_slot_and_a_refusal_is_its_sentence() {
        let (mut d, door) = desk();
        d.copy("short").unwrap();
        assert_eq!(d.copy("this is much too long").unwrap_err().sentence(), "that is too long");
        assert_eq!(d.paste().unwrap_err().sentence(), "the slot is empty");
        *door.paste_ok.borrow_mut() = true;
        assert_eq!(d.paste().unwrap(), "from the slot");
        // what this desk cannot do has no chip
        assert!(d.offers().is_empty() && d.voice().is_none());
    }
}
