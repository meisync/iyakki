//! Parity of the SDK app with the older tile (`iyakki-tile-chat`): both are driven with the same scripted service (the tile's own doors `chat.send`,
//! `chat.models`, `chat.stop`, `runs.list`, `runs.get`, `clipboard.copy`, `clipboard.paste`) and the same inputs, and what they ask of the service (every call,
//! its payload) and what they say to the person are compared. The new app reaches the service through a test-only bridge that implements the desk and the
//! assistant port over the same doors, the way a tile's port would. The list of differences is in docs/development/SDK-MIGRATION-CHAT-NOTES.md. This file goes
//! away with the older tile.

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_app_chat::{ChatApp, ID};
use iyakki_tile_chat::ChatTile;
use iyakki_tile_kit::abi::{Event, Op};
use iyakki_tile_kit::{App as OldApp, Source};
use iyakki_ui_sdk::assistant::{AssistError, AssistResult, AssistantPort, ChatEvent, Choice, SessionConfig};
use iyakki_ui_sdk::chatdesk::{tool_names_of, ChatDeskPort, DeskError, DeskResult, RunRow, SendOptions, ToolsMode};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op as NewOp;
use iyakki_ui_sdk::look::Look;
use serde_json::{json, Value};

// ---- the scripted service ------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct State {
    calls: Vec<(String, String, String)>,
    models: Vec<(String, String)>,
    /// (id, status, prompt, lines) of the earlier runs, newest first.
    runs: Vec<(String, String, String, Vec<String>)>,
    gets: u32,
    /// What the run `r1` says once it is over.
    final_lines: Vec<String>,
    never_ends: bool,
    stopped: bool,
    fail_send: Option<String>,
    clip: String,
}

#[derive(Clone, Default)]
struct Svc(Rc<RefCell<State>>);

impl Svc {
    fn with(f: impl FnOnce(&mut State)) -> Svc {
        let s = Svc::default();
        f(&mut s.0.borrow_mut());
        s
    }

    fn calls(&self) -> Vec<(String, String, String)> {
        self.0.borrow().calls.clone()
    }

    fn payload(&self, domain: &str, method: &str) -> Option<Value> {
        self.0.borrow().calls.iter().rev().find(|c| c.0 == domain && c.1 == method).map(|c| serde_json::from_str(&c.2).unwrap())
    }

    fn count(&self, domain: &str, method: &str) -> usize {
        self.0.borrow().calls.iter().filter(|c| c.0 == domain && c.1 == method).count()
    }
}

impl Source for Svc {
    fn call(&mut self, d: &str, m: &str, j: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push((d.into(), m.into(), j.into()));
        match (d, m) {
            ("chat", "models") => Ok(json!({"models": s.models.iter().map(|(p, m)| json!({"provider": p, "model": m})).collect::<Vec<_>>()}).to_string()),
            ("chat", "send") => match &s.fail_send {
                Some(e) => Err(e.clone()),
                None => {
                    s.gets = 0;
                    s.stopped = false;
                    Ok(json!({"id": "r1"}).to_string())
                }
            },
            ("chat", "stop") => {
                s.stopped = true;
                Ok("{}".into())
            }
            ("runs", "list") => Ok(json!({"runs": s.runs.iter().map(|r| json!({"id": r.0, "status": r.1, "prompt": r.2})).collect::<Vec<_>>()}).to_string()),
            ("runs", "get") => {
                let id = serde_json::from_str::<Value>(j).unwrap()["id"].as_str().unwrap_or("").to_string();
                if id == "r1" {
                    s.gets += 1;
                    if s.stopped {
                        return Ok(json!({"id": "r1", "status": "stopped", "lines": ["stopped: you stopped it"]}).to_string());
                    }
                    if s.never_ends {
                        return Ok(json!({"id": "r1", "status": "running", "lines": s.final_lines}).to_string());
                    }
                    if s.gets < 2 {
                        return Ok(json!({"id": "r1", "status": "running", "lines": []}).to_string());
                    }
                    return Ok(json!({"id": "r1", "status": "completed", "lines": s.final_lines}).to_string());
                }
                match s.runs.iter().find(|r| r.0 == id) {
                    Some(r) => Ok(json!({"id": r.0, "status": r.1, "lines": r.3}).to_string()),
                    None => Err("no such run".into()),
                }
            }
            ("clipboard", "copy") => {
                s.clip = serde_json::from_str::<Value>(j).unwrap()["text"].as_str().unwrap_or("").to_string();
                Ok(json!({"ok": true}).to_string())
            }
            ("clipboard", "paste") => Ok(json!({"ok": true, "text": s.clip}).to_string()),
            _ => Err("unknown door".into()),
        }
    }
}

// ---- the new app's port over the same doors ----------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Prep(Rc<RefCell<SendOptions>>);

struct Bridge {
    svc: Svc,
    prep: Prep,
}

struct ServiceAssistant {
    svc: Svc,
    prep: Prep,
    model: Option<(String, String)>,
    run: Option<String>,
    seen_asks: usize,
}

impl AssistantPort for ServiceAssistant {
    fn models(&mut self) -> Vec<Choice> {
        let v: Value = serde_json::from_str(&self.svc.call("chat", "models", "{}").unwrap_or_default()).unwrap_or_default();
        v["models"].as_array().map(|a| a.iter().filter_map(|m| Some(Choice { id: format!("{}|{}", m["provider"].as_str()?, m["model"].as_str()?), label: format!("{} / {}", m["provider"].as_str()?, m["model"].as_str()?), ..Default::default() })).collect()).unwrap_or_default()
    }
    fn open(&mut self, _cfg: &SessionConfig) -> AssistResult<bool> {
        Ok(false)
    }
    fn choose(&mut self, model: Option<&str>, _role: Option<&str>) -> AssistResult<()> {
        if let Some((p, m)) = model.and_then(|m| m.split_once('|')) {
            self.model = Some((p.to_string(), m.to_string()));
        }
        Ok(())
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        let o = self.prep.0.borrow().clone();
        let mut args = json!({"prompt": text});
        if !o.attach.is_empty() {
            args["attach"] = json!(o.attach);
        }
        match o.tools {
            ToolsMode::All => {}
            ToolsMode::Read => args["tools"] = json!("reading"),
            ToolsMode::None => args["tools"] = json!("none"),
            ToolsMode::Pick => args["tools"] = json!(o.names),
        }
        if let Some((p, m)) = &self.model {
            args["provider"] = json!(p);
            args["model"] = json!(m);
        }
        let v: Value = serde_json::from_str(&self.svc.call("chat", "send", &args.to_string()).map_err(AssistError::Refused)?).map_err(|_| AssistError::Refused("the answer is not readable".into()))?;
        match v["id"].as_str().filter(|s| !s.is_empty()) {
            Some(id) => {
                self.run = Some(id.to_string());
                self.seen_asks = 0;
                Ok(())
            }
            None => Err(AssistError::Refused("the service did not name the run".into())),
        }
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        let Some(id) = self.run.clone() else { return vec![] };
        let Ok(text) = self.svc.call("runs", "get", &json!({"id": id}).to_string()) else { return vec![] };
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let lines: Vec<String> = v["lines"].as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let mut out = vec![];
        let asks: Vec<&String> = lines.iter().filter(|l| l.starts_with("asks: ")).collect();
        for a in asks.iter().skip(self.seen_asks) {
            out.push(ChatEvent::Note((*a).clone()));
        }
        self.seen_asks = asks.len();
        let answer = lines.iter().filter(|l| !l.starts_with("asks: ")).cloned().collect::<Vec<_>>().join("\n");
        match v["status"].as_str().unwrap_or("") {
            "running" => out.push(ChatEvent::Partial(answer)),
            "failed" => {
                out.push(ChatEvent::Failed(answer));
                self.run = None;
            }
            "stopped" => {
                out.push(ChatEvent::Stopped(answer));
                self.run = None;
            }
            _ => {
                out.push(ChatEvent::Final(answer));
                self.run = None;
            }
        }
        out
    }
    fn cancel(&mut self) -> AssistResult<()> {
        let id = self.run.clone().ok_or(AssistError::Unavailable)?;
        self.svc.call("chat", "stop", &json!({"id": id}).to_string()).map(|_| ()).map_err(AssistError::Refused)
    }
}

impl ChatDeskPort for Bridge {
    fn assistant(&mut self, _conversation: &str) -> Box<dyn AssistantPort> {
        Box::new(ServiceAssistant { svc: self.svc.clone(), prep: self.prep.clone(), model: None, run: None, seen_asks: 0 })
    }
    fn runs(&mut self) -> DeskResult<Vec<RunRow>> {
        let v: Value = serde_json::from_str(&self.svc.call("runs", "list", "{}").map_err(DeskError::Refused)?).unwrap_or_default();
        Ok(v["runs"].as_array().map(|a| a.iter().filter_map(|r| Some(RunRow { id: r["id"].as_str()?.into(), status: r["status"].as_str().unwrap_or("").into(), prompt: r["prompt"].as_str().unwrap_or("").into(), started: 0, calls: 0, folder: String::new(), tags: Vec::new() })).collect()).unwrap_or_default())
    }
    fn open_run(&mut self, id: &str) -> DeskResult<Vec<String>> {
        let prompt = self.runs()?.into_iter().find(|r| r.id == id).map(|r| r.prompt).unwrap_or_default();
        let v: Value = serde_json::from_str(&self.svc.call("runs", "get", &json!({"id": id}).to_string()).map_err(DeskError::Refused)?).unwrap_or_default();
        let mut lines = vec![format!("you: {prompt}")];
        lines.extend(v["lines"].as_array().map(|a| a.iter().map(|l| l.as_str().unwrap_or("").to_string()).collect::<Vec<_>>()).unwrap_or_default());
        Ok(lines)
    }
    fn prepare(&mut self, o: &SendOptions) -> DeskResult<()> {
        *self.prep.0.borrow_mut() = o.clone();
        Ok(())
    }
    fn copy(&mut self, text: &str) -> DeskResult<()> {
        let v: Value = serde_json::from_str(&self.svc.call("clipboard", "copy", &json!({"text": text}).to_string()).map_err(DeskError::Refused)?).unwrap_or_default();
        if v["ok"] == true { Ok(()) } else { Err(DeskError::Refused(v["error"].as_str().unwrap_or("the clipboard refused").into())) }
    }
    fn paste(&mut self) -> DeskResult<String> {
        let v: Value = serde_json::from_str(&self.svc.call("clipboard", "paste", "{}").map_err(DeskError::Refused)?).unwrap_or_default();
        if v["ok"] == true { Ok(v["text"].as_str().unwrap_or("").into()) } else { Err(DeskError::Refused(v["error"].as_str().unwrap_or("the clipboard refused").into())) }
    }
}

// ---- the two drivers ---------------------------------------------------------------------------------------------------------------------

struct Old {
    tile: ChatTile<Svc>,
}

impl Old {
    fn new(svc: &Svc) -> Old {
        let mut tile = ChatTile::new(svc.clone());
        tile.event(&Event::Resize { w: 360, h: 400, scale_pct: 100 });
        Old { tile }
    }
    fn type_in(&mut self, t: &str) {
        self.tile.event(&Event::TextInput { text: t.into() });
    }
    fn enter(&mut self) {
        self.tile.event(&Event::Key { code: 13, mods: 0, down: true });
    }
    fn hit(&mut self, id: u32) {
        self.tile.event(&Event::Hit { id });
    }
    fn finish(&mut self) {
        for _ in 0..4 {
            self.tile.event(&Event::Tick { dt_ms: 2000 });
        }
    }
    fn texts(&self) -> Vec<String> {
        self.tile.frame().ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
    }
}

struct New {
    host: Host<ChatApp>,
}

impl New {
    fn new(svc: &Svc) -> New {
        let bridge = Bridge { svc: svc.clone(), prep: Prep::default() };
        New { host: Host::new(ChatApp::new(Box::new(bridge)), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())) }
    }
    fn type_in(&mut self, t: &str) {
        self.host.event(&UiEvent::Text(t.into()));
    }
    fn enter(&mut self) {
        self.host.event(&UiEvent::Key(UiKey::Enter));
    }
    fn tap(&mut self, name: &str) {
        let l = self.host.record();
        let (x, y) = l
            .ops
            .iter()
            .find_map(|o| if let NewOp::Hit(r, h) = o { (h.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
            .unwrap_or_else(|| panic!("no control {name}"));
        self.host.mouse(x, y, Phase::Down, 0);
        self.host.mouse(x, y, Phase::Up, 60);
    }
    fn finish(&mut self) {
        for _ in 0..12 {
            self.host.event(&UiEvent::Tick);
        }
    }
    fn said(&self, s: &str) -> bool {
        self.host.app.transcript().iter().any(|l| l.contains(s))
    }
}

fn sent(svc: &Svc) -> Value {
    svc.payload("chat", "send").expect("a message was sent")
}

fn models() -> Vec<(String, String)> {
    vec![("local".into(), "tiny".into()), ("cloud".into(), "big".into())]
}

// ---- the comparisons ---------------------------------------------------------------------------------------------------------------------

#[test]
fn the_same_message_goes_with_the_same_payload_for_every_choice() {
    // (name, what to do on the old tile, what to do on the new app)
    type Case = (&'static str, fn(&mut Old), fn(&mut New));
    let cases: [Case; 6] = [
        ("plain", |_| {}, |_| {}),
        (
            "a chosen model",
            |o| o.hit(5),
            |n| {
                // the chip opens a list now (the old tile cycled): the first model is the one the old press took
                n.tap("Model: default");
                n.tap("local / tiny");
            },
        ),
        (
            "tools: read",
            |o| o.hit(8),
            |n| n.tap("Tools: all"),
        ),
        (
            "tools: none",
            |o| {
                o.hit(8);
                o.hit(8);
            },
            |n| {
                n.tap("Tools: all");
                n.tap("Tools: read");
            },
        ),
        (
            "tools: pick",
            |o| {
                for _ in 0..3 {
                    o.hit(8);
                }
                o.type_in("now, web_search");
                o.enter();
            },
            |n| {
                n.tap("Tools: all");
                n.tap("Tools: read");
                n.tap("Tools: none");
                n.type_in("now, web_search");
                n.enter();
            },
        ),
        (
            "two files",
            |o| {
                for p in ["/a", "/b"] {
                    o.hit(9);
                    o.type_in(p);
                    o.enter();
                }
            },
            |n| {
                for p in ["/a", "/b"] {
                    n.tap("File");
                    n.type_in(p);
                    n.enter();
                }
            },
        ),
    ];
    for (name, old_do, new_do) in cases {
        let so = Svc::with(|s| s.models = models());
        let mut old = Old::new(&so);
        old_do(&mut old);
        old.type_in("hello");
        old.enter();
        let sn = Svc::with(|s| s.models = models());
        let mut new = New::new(&sn);
        new_do(&mut new);
        new.type_in("hello");
        new.enter();
        assert_eq!(sent(&so), sent(&sn), "{name}");
        assert_eq!(so.count("chat", "send"), 1);
        assert_eq!(sn.count("chat", "send"), 1, "{name}: sent once");
    }
}

#[test]
fn the_same_answer_arrives_and_the_same_words_say_it_is_over() {
    let lines = || vec!["tool now ok: 12:00".to_string(), "answer: it is noon".to_string()];
    let so = Svc::with(|s| s.final_lines = lines());
    let mut old = Old::new(&so);
    old.type_in("what time is it");
    old.enter();
    old.finish();
    let t = old.texts();
    assert!(t.contains(&"you: what time is it".to_string()) && t.contains(&"answer: it is noon".to_string()) && t.contains(&"completed".to_string()), "{t:?}");
    let sn = Svc::with(|s| s.final_lines = lines());
    let mut new = New::new(&sn);
    new.type_in("what time is it");
    new.enter();
    new.finish();
    assert!(new.said("You: what time is it") && new.said("answer: it is noon") && new.said("tool now ok: 12:00"), "{:?}", new.host.app.transcript());
    assert_eq!(new.host.app.status_word(), "completed");
    // a finished run is not read again, by either
    let (a, b) = (so.count("runs", "get"), sn.count("runs", "get"));
    old.finish();
    new.finish();
    assert_eq!((so.count("runs", "get"), sn.count("runs", "get")), (a, b));
}

#[test]
fn a_question_for_the_person_is_shown_by_both_and_answered_by_neither() {
    let lines = || vec!["asks: delete the old files?".to_string()];
    let so = Svc::with(|s| {
        s.final_lines = lines();
        s.never_ends = true;
    });
    let mut old = Old::new(&so);
    old.type_in("clean up");
    old.enter();
    old.finish();
    assert!(old.texts().contains(&"asks: delete the old files?".to_string()));
    let sn = Svc::with(|s| {
        s.final_lines = lines();
        s.never_ends = true;
    });
    let mut new = New::new(&sn);
    new.type_in("clean up");
    new.enter();
    new.finish();
    assert!(new.said("asks: delete the old files?"));
    // no key and no tap but the Stop button reaches the service: the question is answered in the approvals list
    for c in "abcdefghijklmnopqrstuvwxyz0123456789 ".chars() {
        new.host.event(&UiEvent::Key(UiKey::Char(c)));
    }
    for id in 0..300 {
        old.hit(id);
    }
    let ok = |svc: &Svc| svc.calls().iter().all(|c| matches!((c.0.as_str(), c.1.as_str()), ("chat", "send" | "models" | "stop") | ("runs", "get" | "list")));
    assert!(ok(&so) && ok(&sn), "{:?} {:?}", so.calls(), sn.calls());
}

#[test]
fn stop_asks_the_service_to_stop_the_same_run_in_both() {
    let so = Svc::with(|s| s.never_ends = true);
    let mut old = Old::new(&so);
    old.type_in("long job");
    old.enter();
    old.hit(6);
    let sn = Svc::with(|s| s.never_ends = true);
    let mut new = New::new(&sn);
    new.type_in("long job");
    new.enter();
    new.tap("Stop");
    assert_eq!(so.payload("chat", "stop"), Some(json!({"id": "r1"})));
    assert_eq!(so.payload("chat", "stop"), sn.payload("chat", "stop"));
    assert!(old.texts().contains(&"stopped".to_string()) && old.texts().contains(&"stopped: you stopped it".to_string()), "{:?}", old.texts());
    assert!(new.said("stopped: you stopped it"), "{:?}", new.host.app.transcript());
    assert_eq!(new.host.app.status_word(), "");
}

#[test]
fn earlier_conversations_are_listed_and_read_again_with_the_same_calls() {
    let runs = || vec![("r9".to_string(), "completed".to_string(), "what is the weather".to_string(), vec!["answer: sunny".to_string()]), ("r8".to_string(), "failed".to_string(), "an old question".to_string(), vec![])];
    let so = Svc::with(|s| s.runs = runs());
    let mut old = Old::new(&so);
    old.hit(7);
    assert!(old.texts().contains(&"completed: what is the weather".to_string()));
    old.hit(100);
    let sn = Svc::with(|s| s.runs = runs());
    let mut new = New::new(&sn);
    new.tap("Earlier");
    assert!(new.host.app.earlier_open());
    new.tap("what is the weather");
    assert_eq!(so.payload("runs", "list"), sn.payload("runs", "list"));
    assert_eq!(so.payload("runs", "get"), sn.payload("runs", "get"));
    assert_eq!(so.payload("runs", "get"), Some(json!({"id": "r9"})));
    assert!(old.texts().contains(&"you: what is the weather".to_string()) && old.texts().contains(&"answer: sunny".to_string()));
    assert!(new.said("You: what is the weather") && new.said("answer: sunny"));
    assert_eq!(new.host.app.status_word(), "completed");
    // the same closing: the button of the list, and New
    let mut o2 = Old::new(&Svc::default());
    o2.hit(7);
    assert!(o2.texts().contains(&"No earlier conversations.".to_string()));
    let mut n2 = New::new(&Svc::default());
    n2.tap("Earlier");
    assert!(n2.host.record().texts().iter().any(|t| t.contains("No earlier conversations.")));
}

#[test]
fn a_refusal_of_the_service_is_the_same_sentence_and_the_message_stays() {
    let e = "this tile is not allowed to do that";
    let so = Svc::with(|s| s.fail_send = Some(e.into()));
    let mut old = Old::new(&so);
    old.type_in("hello");
    old.enter();
    assert_eq!(old.tile.error(), e);
    assert!(old.texts().contains(&"hello".to_string()));
    let sn = Svc::with(|s| s.fail_send = Some(e.into()));
    let mut new = New::new(&sn);
    new.type_in("hello");
    new.enter();
    assert_eq!(new.host.app.chat().error(), Some(e));
    assert_eq!(new.host.app.input(), "hello");
}

#[test]
fn copy_and_paste_use_the_same_slot_and_the_same_text() {
    let lines = || vec!["answer: it is noon".to_string(), "and sunny".to_string()];
    let so = Svc::with(|s| s.final_lines = lines());
    let mut old = Old::new(&so);
    old.type_in("time?");
    old.enter();
    old.finish();
    old.hit(11);
    let sn = Svc::with(|s| s.final_lines = lines());
    let mut new = New::new(&sn);
    new.type_in("time?");
    new.enter();
    new.finish();
    new.tap("Copy");
    assert_eq!(so.payload("clipboard", "copy"), sn.payload("clipboard", "copy"));
    assert_eq!(sn.payload("clipboard", "copy"), Some(json!({"text": "answer: it is noon\nand sunny"})));
    assert!(old.texts().contains(&"Copied".to_string()) && new.host.record().texts().iter().any(|t| t.contains("Copied")));
    // a paste: the slot goes at the end of the message with its line break as a space
    so.0.borrow_mut().clip = "pasted\ntext".into();
    sn.0.borrow_mut().clip = "pasted\ntext".into();
    old.type_in("see: ");
    old.tile.event(&Event::Key { code: 'v' as u32, mods: 2, down: true });
    new.type_in("see: ");
    new.tap("Paste");
    assert!(old.texts().contains(&"see: pasted text".to_string()), "{:?}", old.texts());
    assert_eq!(new.host.app.input(), "see: pasted text");
}

#[test]
fn the_tool_names_are_read_the_same_way() {
    for line in ["web_search, read_file  now ,web_search; bad name!", "", "a,b,c,d,e,f,g,h,i,j,k", "\u{7}x, ../etc", "ok_1 ok_2"] {
        assert_eq!(tool_names_of(line), iyakki_tile_chat::tool_names_of(line), "{line:?}");
    }
}

#[test]
fn the_older_tile_and_the_app_make_only_the_declared_calls() {
    let so = Svc::with(|s| {
        s.models = models();
        s.final_lines = vec!["answer: hi".into()];
        s.runs = vec![("r9".into(), "completed".into(), "p".into(), vec![])];
    });
    let sn = Svc::with(|s| {
        s.models = models();
        s.final_lines = vec!["answer: hi".into()];
        s.runs = vec![("r9".into(), "completed".into(), "p".into(), vec![])];
    });
    let mut old = Old::new(&so);
    let mut new = New::new(&sn);
    old.type_in("hi");
    old.enter();
    old.finish();
    old.hit(7);
    old.hit(2);
    old.hit(5);
    new.type_in("hi");
    new.enter();
    new.finish();
    new.tap("Earlier");
    new.tap("New chat");
    new.tap("Model: default");
    let kinds = |svc: &Svc| -> Vec<String> {
        let mut v: Vec<String> = svc.calls().iter().map(|c| format!("{}.{}", c.0, c.1)).collect();
        v.sort();
        v.dedup();
        v
    };
    assert_eq!(kinds(&so), kinds(&sn), "the same doors are used: {:?} / {:?}", kinds(&so), kinds(&sn));
}
