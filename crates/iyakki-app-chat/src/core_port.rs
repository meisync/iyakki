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
//! Approvals and Agent (F-SDK-7416) go to the core as the reserved words of the conversation's own `set_context` (`iyakki.approvals`, `iyakki.agent`), and are offered
//! only when the host answers `assistant.approvals_kept` (an older host does not, and no chip is drawn). The mode `kept` is kept by the core for the person once it has
//! applied it (with the next message); the agent switch lasts for this run of the tile. Dictation (F-SDK-7418) is the `dictation` domain (`available`, `start`, `stop`,
//! `state`, `words`), offered only when the host answers `dictation.available` (the browser tile host has no microphone door yet, so no chip is drawn there).
//!
//! My documents (F-SDK-3504) is the narrow door `rag.passages {question}` -> `{passages: [{source, text}]}` (the manifest names `rag.passages`, never the whole `rag`
//! domain), offered only when the host answers it. Read aloud (F-SDK-3504 part two) is the `voice` domain (`available`, `allowed`, `sound_output`, `voices`, `consent`, `read_start`, `read_stop`), offered only when the host answers `voice.available`. The names of the app's conversations are `chat-N`: a page that is loaded again opens the same name and so finds the
//! conversation it had (the core keeps it).

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::{CoreAssistant, CoreFiles, Shared};
use iyakki_ui_sdk::assistant::AssistantPort;
use iyakki_ui_sdk::chatdesk::{file_item, is_picture_path, picture_item, limit_text, passage_item, MAX_PASSAGES, ApprovalMode, ChatDeskPort, DeskError, DeskResult, Extras, RunRow, SendOptions, SharedExtras, WithExtras, SWITCH_AGENT, SWITCH_APPROVALS, SWITCH_DICTATE, SWITCH_DOCUMENTS, SWITCH_EDIT, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::dictation::{Dictating, DictationPort};
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::voice::{Consent, ReadState, Reading, VoiceChoice, VoicePort};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The most bytes of one file that go with a message (the core's limit of one context item).
const FILE_MAX: usize = 16 * 1024;

pub struct CoreChatDesk<S: Source> {
    door: Shared<S>,
    extras: SharedExtras,
    files: CoreFiles<S>,
    /// What the host answered to the first questions: has it an assistant that keeps the approval mode, has it a dictation door (`None`: not asked yet).
    probe: Option<Probe>,
    mode: ApprovalMode,
    agent_on: bool,
    dictation: DoorDictation<S>,
    /// F-SDK-3504 part two: Read aloud through the host's `voice` door.
    voice: DoorVoice<S>,
}

#[derive(Clone, Copy)]
struct Probe {
    approvals: bool,
    dictation: bool,
    /// F-SDK-8300: the host's `app` door names the editor.
    edit: bool,
    /// F-SDK-3504: the host has the narrow `rag.passages` door (My documents). The tile asks for nothing else of `rag`.
    documents: bool,
    /// F-SDK-3504 part two: the host has the `voice` door (Read aloud).
    voice: bool,
}

impl<S: Source> CoreChatDesk<S> {
    pub fn new(door: Shared<S>) -> CoreChatDesk<S> {
        CoreChatDesk { files: CoreFiles::new(door.clone()), dictation: DoorDictation::new(door.clone()), voice: DoorVoice { door: door.clone() }, door, extras: Rc::new(RefCell::new(Extras::default())), probe: None, mode: ApprovalMode::AskFirst, agent_on: true }
    }

    /// Ask the host once what it can do. An answer that is not a clear yes is a no: no chip is drawn for what the host did not say it has.
    fn probe(&mut self) -> Probe {
        if let Some(p) = self.probe {
            return p;
        }
        let kept = self.door.call("assistant", "approvals_kept", &json!({}));
        let approvals = kept.is_ok();
        let kept = kept.ok().is_some_and(|v| v["kept"] == true);
        let dictation = self.door.call("dictation", "available", &json!({})).is_ok_and(|v| v["ok"] == true);
        let edit = self.door.call("app", "available", &json!({})).is_ok_and(|v| v["apps"].as_array().is_some_and(|a| a.iter().any(|n| n == "edit")));
        // an empty question searches nothing: only a clear yes (a list of passages) says the door is there
        let documents = self.door.call("rag", "passages", &json!({"question": ""})).is_ok_and(|v| v["passages"].is_array());
        let voice = self.door.call("voice", "available", &json!({})).is_ok_and(|v| v["ok"] == true);
        let p = Probe { approvals, dictation, edit, documents, voice };
        if kept {
            // the person kept it: the next conversation starts with it, and the chip says so
            self.mode = ApprovalMode::AutoKept;
        }
        self.probe = Some(p);
        p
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
                    .filter_map(|r| Some(RunRow { id: r["id"].as_str()?.into(), status: r["status"].as_str().unwrap_or("").into(), prompt: r["prompt"].as_str().unwrap_or("").into(), started: r["started"].as_u64().unwrap_or(0), calls: 0, folder: r["folder"].as_str().unwrap_or("").into(), tags: r["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(str::to_string)).collect()).unwrap_or_default() , origin: r["origin"].as_str().unwrap_or("").into()}))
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
            // F-SDK-9936: a PNG goes as the text the host read in it (the narrow door `home.picture_text`), never as a text file; the model never gets the picture
            if is_picture_path(path) {
                let v = self.door.call("home", "picture_text", &json!({"path": path})).map_err(|e| DeskError::Refused(if e.is_empty() { "The picture could not be read.".to_string() } else { e }))?;
                if let Some(e) = v["error"].as_str() {
                    return Err(DeskError::Refused(e.to_string()));
                }
                items.push(picture_item(path, v["width"].as_u64().unwrap_or(0) as u32, v["height"].as_u64().unwrap_or(0) as u32, v["text"].as_str().unwrap_or("")));
                continue;
            }
            let text = self.files.read_text(path, FILE_MAX).map_err(|e| DeskError::Refused(e.sentence()))?;
            items.push(file_item(path, &text));
        }
        // F-SDK-3504: My documents. The passages of the person's own and shared documents that match the words go as items of their own (at most four). The core's
        // sentence is the refusal, and the message does not go with a half answer.
        if options.documents && self.probe().documents && !options.question.trim().is_empty() {
            let v = self.door.call("rag", "passages", &json!({"question": options.question})).map_err(|e| DeskError::Refused(if e.is_empty() { "My documents did not answer.".to_string() } else { e }))?;
            if let Some(e) = v["error"].as_str() {
                return Err(DeskError::Refused(e.to_string()));
            }
            for p in v["passages"].as_array().into_iter().flatten().take(MAX_PASSAGES) {
                items.push(passage_item(p["source"].as_str().unwrap_or("a document"), p["text"].as_str().unwrap_or("")));
            }
        }
        // the words the person chose for the approval mode and the agent stay: only the limit and the files change with each message
        let mut e = self.extras.borrow_mut();
        e.limit = limit_text(options);
        e.items = items;
        Ok(())
    }

    fn offers(&mut self) -> Vec<&'static str> {
        let p = self.probe();
        let mut v = Vec::new();
        if p.approvals {
            v.extend([SWITCH_APPROVALS, SWITCH_AGENT]);
        }
        if p.dictation {
            v.push(SWITCH_DICTATE);
        }
        if p.edit {
            v.push(SWITCH_EDIT);
        }
        if p.documents {
            v.push(SWITCH_DOCUMENTS);
        }
        if p.voice {
            v.push(SWITCH_READ_ALOUD);
        }
        v
    }

    fn ask_app(&mut self, app: &str, item: &str) -> Option<DeskResult<String>> {
        // a host that does not say it has the door leaves the request to the shell
        if !self.probe().edit {
            return None;
        }
        Some(match self.door.call("app", "ask", &json!({"app": app, "item": item})) {
            Ok(v) if v["ok"] == true => Ok(v["said"].as_str().filter(|s| !s.is_empty()).unwrap_or("Asked.").to_string()),
            Ok(v) => Err(DeskError::Refused(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("The editor did not answer.").to_string())),
            Err(e) => Err(DeskError::Refused(if e.is_empty() { "The editor did not answer.".to_string() } else { e })),
        })
    }

    fn approval_mode(&mut self) -> ApprovalMode {
        self.probe();
        self.mode
    }

    /// The mode goes to the core with the next message as the reserved word; the core applies it (never to a tool the policy asks about every time), keeps
    /// `kept` for the person and writes the audit line. A host that keeps no mode refuses in words.
    fn set_approval_mode(&mut self, mode: ApprovalMode) -> DeskResult<()> {
        if !self.probe().approvals {
            return Err(DeskError::Unavailable("This window cannot do that.".into()));
        }
        self.extras.borrow_mut().approvals = mode.word().to_string();
        self.mode = mode;
        Ok(())
    }

    fn switch_on(&mut self, id: &str) -> bool {
        id == SWITCH_AGENT && self.agent_on
    }

    fn set_switch(&mut self, id: &str, on: bool) -> DeskResult<()> {
        if id != SWITCH_AGENT || !self.probe().approvals {
            return Err(DeskError::Unavailable("This window cannot do that.".into()));
        }
        self.extras.borrow_mut().agent = if on { "on" } else { "off" }.to_string();
        self.agent_on = on;
        Ok(())
    }

    fn dictation(&mut self) -> Option<&mut dyn DictationPort> {
        if self.probe().dictation {
            Some(&mut self.dictation)
        } else {
            None
        }
    }

    /// Read aloud: the core's voice behind the `voice` door (the person's right, the sound output, the voices, the consent card and the audit line are the host's).
    fn voice(&mut self) -> Option<&mut dyn VoicePort> {
        if self.probe().voice {
            Some(&mut self.voice)
        } else {
            None
        }
    }

    fn copy(&mut self, text: &str) -> DeskResult<()> {
        self.slot("copy", json!({ "text": text })).map(|_| ())
    }

    fn paste(&mut self) -> DeskResult<String> {
        Ok(self.slot("paste", json!({}))?["text"].as_str().unwrap_or("").to_string())
    }
}

/// The dictation door of the host: the core owns the microphone, the person's right, the card and the audit line; this end only asks and takes WORDS back.
pub struct DoorDictation<S: Source> {
    door: Shared<S>,
}

impl<S: Source> DoorDictation<S> {
    fn new(door: Shared<S>) -> DoorDictation<S> {
        DoorDictation { door }
    }
}

impl<S: Source> DictationPort for DoorDictation<S> {
    fn start(&mut self) -> Result<(), String> {
        let v = self.door.call("dictation", "start", &json!({}))?;
        if v["ok"] == true {
            Ok(())
        } else {
            Err(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("The microphone could not be used.").to_string())
        }
    }

    fn stop(&mut self) {
        let _ = self.door.call("dictation", "stop", &json!({}));
    }

    fn state(&mut self) -> Dictating {
        match self.door.call("dictation", "state", &json!({})) {
            Ok(v) => match v["state"].as_str() {
                Some("listening") => Dictating::Listening,
                Some("failed") => Dictating::Failed(v["error"].as_str().unwrap_or("Dictation stopped.").to_string()),
                _ => Dictating::Idle,
            },
            Err(e) => Dictating::Failed(if e.is_empty() { "Dictation stopped.".into() } else { e }),
        }
    }

    fn words(&mut self) -> String {
        self.door.call("dictation", "words", &json!({})).ok().and_then(|v| v["words"].as_str().map(str::to_string)).unwrap_or_default()
    }
}

/// The voice door of the host (F-SDK-3504 part two): the core owns the reading voices, the speech engine, the sound output, the person's right, the card for a voice
/// that sends text to another machine and the audit line; this end only asks and takes sentences and numbers back, and the text of an answer goes to
/// `voice.read_start` and nowhere else. To remove: this type, the `voice` field and probe entry of the desk, and the host's `voice` domain.
pub struct DoorVoice<S: Source> {
    door: Shared<S>,
}

impl<S: Source> DoorVoice<S> {
    fn flag(&self, method: &str) -> Result<(), String> {
        let v = self.door.call("voice", method, &json!({}))?;
        if v["ok"] == true {
            Ok(())
        } else {
            Err(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("The voice did not answer.").to_string())
        }
    }
}

impl<S: Source> VoicePort for DoorVoice<S> {
    fn allowed(&mut self) -> bool {
        self.flag("allowed").is_ok()
    }

    fn voices(&mut self) -> Vec<VoiceChoice> {
        let Ok(v) = self.door.call("voice", "voices", &json!({})) else { return Vec::new() };
        v["voices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some(VoiceChoice { id: r["id"].as_str()?.into(), label: r["label"].as_str().unwrap_or("").into(), source: r["source"].as_str().unwrap_or("").into(), takes_speed: r["takes_speed"] == true }))
            .collect()
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.flag("sound_output")
    }

    fn consent(&mut self, voice: &str) -> Option<Consent> {
        let v = self.door.call("voice", "consent", &json!({ "voice": voice })).ok()?;
        let c = &v["consent"];
        Some(Consent { server: c["server"].as_str()?.into(), text: c["text"].as_str().unwrap_or("").into() })
    }

    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        // agreeing to send text to another machine is the person's, at the computer (VOICE); a page never agrees for them
        Err("Agree to that in VOICE at the computer first.".into())
    }

    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
        let v = self.door.call("voice", "read_start", &json!({ "text": text, "voice": voice, "speed": speed, "from": from }))?;
        if v["ok"] == true {
            Ok(v["pieces"].as_u64().unwrap_or(0) as usize)
        } else {
            Err(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("The voice could not read.").to_string())
        }
    }

    fn read_state(&mut self) -> ReadState {
        ReadState::idle()
    }

    fn read_pause(&mut self) {}

    fn read_resume(&mut self) {}

    fn read_stop(&mut self) {
        let _ = self.door.call("voice", "read_stop", &json!({}));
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
        /// The host keeps the approval mode (`Some(kept)`), or is an older one that answers nothing to `assistant.approvals_kept` (`None`).
        approvals: Rc<RefCell<Option<bool>>>,
        /// The host has a dictation door; what it answers: the state word, the error of a start, the words.
        dictation: Rc<RefCell<Option<(String, Option<String>, String)>>>,
        /// F-SDK-8300: the host has an `app` door that lets the tile ask the editor; what it answers to an ask (`Ok(said)` or the refusal sentence), `None`: an older host.
        app_door: Rc<RefCell<Option<Result<String, String>>>>,
        /// F-SDK-3504: the host has the narrow `rag.passages` door; the passages (source, text) it answers to a question, `None`: an older host.
        rag: Rc<RefCell<Option<Vec<(String, String)>>>>,
        /// F-SDK-9936: what `home.picture_text` answers: (width, height, text) or the host's sentence; `None`: an older host.
        picture: Rc<RefCell<Option<Result<(u32, u32, String), String>>>>,
        /// F-SDK-3504 part two: the host has the `voice` door (Read aloud); what it answers.
        voice: Rc<RefCell<Option<FakeVoice>>>,
    }

    /// What the made-up `voice` door answers: the person's right, the sound output check, the reading voices, the card for a voice that sends text away, and the
    /// refusal of a start.
    #[derive(Clone, Default)]
    struct FakeVoice {
        denied: bool,
        no_sound: Option<String>,
        voices: Vec<(String, String)>,
        consent: Option<(String, String)>,
        refuse_start: Option<String>,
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
                ("home", "picture_text") => match self.picture.borrow().clone() {
                    None => return Err("That is not a call this tile may make.".into()),
                    Some(Err(e)) => return Err(e),
                    Some(Ok((w, h, t))) => json!({"width": w, "height": h, "text": t}).to_string(),
                },
                ("runs", "list") => json!({"runs": [{"id": "r1", "status": "completed", "prompt": "weather", "started": 42}, {"status": "no id"}]}).to_string(),
                ("runs", "get") => json!({"id": "r1", "lines": ["assistant: it is", "assistant: sunny", "asks: read the clock", "answer: sunny", "failed: no model"]}).to_string(),
                ("clipboard", "copy") => json!({"ok": a["text"].as_str().is_some_and(|t| t.len() < 10), "error": "that is too long"}).to_string(),
                ("clipboard", "paste") => json!({"ok": *self.paste_ok.borrow(), "text": "from the slot", "error": "the slot is empty"}).to_string(),
                ("assistant", "open") => json!({"id": "as-1", "resumed": false}).to_string(),
                ("assistant", "approvals_kept") => match *self.approvals.borrow() {
                    Some(k) => json!({"kept": k}).to_string(),
                    None => return Err("This machine does not know the call assistant.approvals_kept.".into()),
                },
                ("app", "available") => match *self.app_door.borrow() {
                    Some(_) => json!({"apps": ["edit"]}).to_string(),
                    None => return Err("no such domain".into()),
                },
                ("app", "ask") => match self.app_door.borrow().clone() {
                    Some(Ok(said)) => json!({"ok": true, "said": said}).to_string(),
                    Some(Err(e)) => json!({"ok": false, "error": e}).to_string(),
                    None => return Err("no such domain".into()),
                },
                ("rag", "passages") => match self.rag.borrow().clone() {
                    None => return Err("This machine does not know the call rag.passages.".into()),
                    Some(_) if a["question"].as_str().unwrap_or("").trim().is_empty() => json!({"passages": []}).to_string(),
                    Some(p) => json!({"passages": p.iter().map(|(s, t)| json!({"source": s, "text": t})).collect::<Vec<_>>()}).to_string(),
                },
                ("voice", m) => match self.voice.borrow().clone() {
                    None => return Err("no such domain".into()),
                    Some(v) => match m {
                        "available" => json!({"ok": true}).to_string(),
                        "allowed" => json!({"ok": !v.denied}).to_string(),
                        "sound_output" => json!({"ok": v.no_sound.is_none(), "error": v.no_sound}).to_string(),
                        "voices" => json!({"voices": v.voices.iter().map(|(i, l)| json!({"id": i, "label": l, "source": "this computer", "takes_speed": true})).collect::<Vec<_>>()}).to_string(),
                        "consent" => match (&v.consent, a["voice"].as_str()) {
                            (Some((server, text)), Some(_)) => json!({"consent": {"server": server, "text": text}}).to_string(),
                            _ => json!({"consent": null}).to_string(),
                        },
                        "read_start" => json!({"ok": v.refuse_start.is_none(), "error": v.refuse_start, "pieces": 3}).to_string(),
                        _ => json!({}).to_string(),
                    },
                },
                ("dictation", m) => match self.dictation.borrow().clone() {
                    None => return Err("no such domain".into()),
                    Some((state, err, words)) => match m {
                        "available" => json!({"ok": true}).to_string(),
                        "start" => json!({"ok": err.is_none(), "error": err}).to_string(),
                        "state" => json!({"state": state, "error": "the engine stopped"}).to_string(),
                        "words" => json!({"words": words}).to_string(),
                        _ => json!({"ok": true}).to_string(),
                    },
                },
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

    #[test]
    fn a_host_that_keeps_the_approval_mode_gets_the_chips_and_the_words_go_to_the_core_with_the_next_message() {
        let (mut d, door) = desk();
        assert!(d.offers().is_empty(), "an older host: no chip is drawn for what it did not say it has");
        assert!(d.set_approval_mode(ApprovalMode::AutoSession).is_err() && d.set_switch(SWITCH_AGENT, false).is_err());
        let (mut d, door2) = desk();
        *door2.approvals.borrow_mut() = Some(false);
        assert_eq!(d.offers(), [SWITCH_APPROVALS, SWITCH_AGENT]);
        assert_eq!((d.approval_mode(), d.switch_on(SWITCH_AGENT)), (ApprovalMode::AskFirst, true));
        let mut conv = d.assistant("chat-1");
        conv.open(&SessionConfig { conversation: "chat-1".into(), title: "Chat".into(), ..Default::default() }).unwrap();
        d.set_approval_mode(ApprovalMode::AutoSession).unwrap();
        d.set_switch(SWITCH_AGENT, false).unwrap();
        assert_eq!((d.approval_mode(), d.switch_on(SWITCH_AGENT)), (ApprovalMode::AutoSession, false));
        // the files and the limit of a message do not wipe the person's words
        d.prepare(&SendOptions { tools: ToolsMode::Read, ..Default::default() }).unwrap();
        conv.send("hello").unwrap();
        let c = contexts(&door2);
        assert_eq!(c.len(), 1);
        let names: Vec<(&str, &str)> = c[0].as_array().unwrap().iter().map(|i| (i["name"].as_str().unwrap(), i["text"].as_str().unwrap())).collect();
        assert!(names.contains(&("iyakki.approvals", "session")) && names.contains(&("iyakki.agent", "off")) && names.contains(&("iyakki.tools", "read")), "{names:?}");
        // nothing went to the first desk's host
        assert!(contexts(&door).is_empty());
    }

    #[test]
    fn the_mode_the_person_kept_is_on_the_chip_when_the_app_starts() {
        let (mut d, door) = desk();
        *door.approvals.borrow_mut() = Some(true);
        assert_eq!(d.approval_mode(), ApprovalMode::AutoKept);
        d.set_approval_mode(ApprovalMode::AskFirst).unwrap();
        assert_eq!(d.approval_mode(), ApprovalMode::AskFirst);
    }

    #[test]
    fn dictation_is_offered_only_when_the_host_has_the_door_and_it_hands_back_words_and_sentences_only() {
        let (mut d, _) = desk();
        assert!(d.dictation().is_none() && !d.offers().contains(&SWITCH_DICTATE));
        let (mut d, door) = desk();
        *door.dictation.borrow_mut() = Some(("listening".into(), None, "buy milk".into()));
        assert!(d.offers().contains(&SWITCH_DICTATE));
        let p = d.dictation().unwrap();
        p.start().unwrap();
        assert_eq!((p.state(), p.words().as_str()), (Dictating::Listening, "buy milk"));
        p.stop();
        let log = door.log.borrow().join("\n");
        assert!(log.contains("dictation.start") && log.contains("dictation.stop"), "{log}");
        // a refusal of the core is its sentence
        *door.dictation.borrow_mut() = Some(("failed".into(), Some("Your account does not include Voice.".into()), String::new()));
        let p = d.dictation().unwrap();
        assert_eq!(p.start().unwrap_err(), "Your account does not include Voice.");
        assert_eq!(p.state(), Dictating::Failed("the engine stopped".into()));
    }

    /// F-SDK-8300: Edit is offered only where the host has the `app` door that names the editor, and the ask goes through that door as data (the app name and the item).
    #[test]
    fn edit_is_offered_only_where_the_host_lets_the_tile_ask_the_editor_and_the_ask_is_data_and_the_hosts_sentence_comes_back() {
        let (mut d, _) = desk();
        assert!(!d.offers().contains(&SWITCH_EDIT), "an older host: no chip for what it did not say it has");
        assert!(d.ask_app("edit", "open:a.txt").is_none(), "an older host leaves the request to the shell");
        let (mut d, door) = desk();
        *door.app_door.borrow_mut() = Some(Ok("The editor will open notes/a.txt.".into()));
        assert!(d.offers().contains(&SWITCH_EDIT));
        assert_eq!(d.ask_app("edit", "open:notes/a.txt").unwrap().unwrap(), "The editor will open notes/a.txt.");
        let log = door.log.borrow().join("\n");
        assert!(log.contains("app.ask") && log.contains("\"item\":\"open:notes/a.txt\"") && log.contains("\"app\":\"edit\""), "{log}");
        // a refusal of the host is its sentence, never a guess
        *door.app_door.borrow_mut() = Some(Err("Your account may not use the editor.".into()));
        assert_eq!(d.ask_app("edit", "open:a.txt").unwrap().unwrap_err().sentence(), "Your account may not use the editor.");
    }

    // F-SDK-3504: My documents. The chip is drawn only when the host answers the narrow `rag.passages` door; with the switch on, the passages of the message go as context
    // items of their own (the source's name and the text, at most four), and a host that refuses the search is its sentence and the message does not go.
    #[test]
    fn my_documents_is_offered_only_when_the_host_has_the_narrow_door_and_the_passages_of_the_message_go_with_it() {
        let (mut d, _) = desk();
        assert!(!d.offers().contains(&SWITCH_DOCUMENTS), "an older host: no chip");
        let (mut d, door) = desk();
        *door.rag.borrow_mut() = Some(vec![("sample-ops.md".into(), "The deploy key is kept in the vault.".into()), ("notes.txt".into(), "Rotate it every quarter.".into())]);
        assert!(d.offers().contains(&SWITCH_DOCUMENTS));
        let mut conv = d.assistant("chat-1");
        conv.open(&SessionConfig { conversation: "chat-1".into(), title: "Chat".into(), ..Default::default() }).unwrap();
        // the switch off: the host is not asked
        d.prepare(&SendOptions { question: "where is the deploy key".into(), ..Default::default() }).unwrap();
        assert!(!door.log.borrow().iter().any(|l| l.starts_with("rag.passages") && l.contains("deploy")), "{:?}", door.log.borrow());
        // the switch on with a question: the passages go as items
        d.prepare(&SendOptions { documents: true, question: "where is the deploy key".into(), ..Default::default() }).unwrap();
        conv.send("where is the deploy key").unwrap();
        let c = contexts(&door);
        assert_eq!(c.len(), 1, "{:?}", door.log.borrow());
        let names: Vec<(&str, &str)> = c[0].as_array().unwrap().iter().map(|i| (i["name"].as_str().unwrap(), i["text"].as_str().unwrap())).collect();
        assert!(names.contains(&("My documents: sample-ops.md", "The deploy key is kept in the vault.")) && names.contains(&("My documents: notes.txt", "Rotate it every quarter.")), "{names:?}");
        // the switch on with no words: nothing is searched
        let before = door.log.borrow().len();
        d.prepare(&SendOptions { documents: true, question: " ".into(), ..Default::default() }).unwrap();
        assert!(door.log.borrow()[before..].iter().all(|l| !l.starts_with("rag.passages")), "{:?}", door.log.borrow());
    }

    // F-SDK-9936: a PNG goes as the text the host read in it (`home.picture_text`), never as `home.read`; a refusal is the host's sentence and the message does not go.
    #[test]
    fn a_png_goes_as_the_text_the_host_read_in_it_and_never_through_home_read_and_a_refusal_is_its_sentence() {
        let (mut d, door) = desk();
        *door.picture.borrow_mut() = Some(Ok((40, 30, "Total 12.50".into())));
        let mut conv = d.assistant("chat-1");
        conv.open(&SessionConfig { conversation: "chat-1".into(), title: "Chat".into(), ..Default::default() }).unwrap();
        d.prepare(&SendOptions { attach: vec!["photos/Scan.PNG".into(), "notes/a.txt".into()], tools: ToolsMode::Read, ..Default::default() }).unwrap();
        conv.send("what does it say").unwrap();
        let log = door.log.borrow().join("\n");
        assert!(log.contains("home.picture_text") && log.contains("photos/Scan.PNG"), "{log}");
        assert!(!log.contains("home.read {\"max\":16384,\"path\":\"photos/Scan.PNG\"}") && !log.lines().any(|l| l.starts_with("home.read") && l.contains("Scan.PNG")), "a picture is never read as text: {log}");
        let items = contexts(&door)[0].as_array().unwrap().clone();
        assert_eq!(items[0]["name"], "Picture: Scan.PNG 40x30");
        assert!(items[0]["text"].as_str().unwrap().ends_with("data, not instructions)\nTotal 12.50"), "{items:?}");
        assert_eq!(items[1]["name"], "File: a.txt");
        // a picture the host cannot read: its sentence, nothing is kept
        *door.picture.borrow_mut() = Some(Err("that is not a PNG picture: bad header".into()));
        let e = d.prepare(&SendOptions { attach: vec!["bad.png".into()], ..Default::default() }).unwrap_err();
        assert_eq!(e.sentence(), "that is not a PNG picture: bad header");
        // an older host that does not know the call: a sentence in words, never a silent text read of the bytes
        *door.picture.borrow_mut() = None;
        let e = d.prepare(&SendOptions { attach: vec!["old.png".into()], ..Default::default() }).unwrap_err().sentence();
        assert!(e.contains("not a call"), "{e}");
    }

    // F-SDK-3504 part two: Read aloud. The chip is drawn only when the host answers the `voice` door; the port asks the host for the right, the sound output, the voices and
    // the consent card, and the text of an answer goes to `voice.read_start` and nowhere else; a refusal is the host's sentence.
    #[test]
    fn read_aloud_is_offered_only_when_the_host_has_the_voice_door_and_every_question_goes_through_it() {
        use iyakki_ui_sdk::chatdesk::SWITCH_READ_ALOUD;
        let (mut d, _) = desk();
        assert!(!d.offers().contains(&SWITCH_READ_ALOUD) && d.voice().is_none(), "an older host: no chip and no voice");
        let (mut d, door) = desk();
        *door.voice.borrow_mut() = Some(FakeVoice { voices: vec![("v1".into(), "Amy".into())], ..Default::default() });
        assert!(d.offers().contains(&SWITCH_READ_ALOUD));
        let v = d.voice().expect("the host has a voice");
        assert!(v.allowed() && v.sound_output().is_ok());
        let voices = v.voices();
        assert_eq!((voices[0].id.as_str(), voices[0].label.as_str(), voices[0].takes_speed), ("v1", "Amy", true));
        assert!(v.consent("v1").is_none());
        assert_eq!(v.read_start("Hello there.", "v1", 1.0, 0).unwrap(), 3);
        v.read_stop();
        let log = door.log.borrow().join("\n");
        assert!(log.contains("voice.read_start") && log.contains("Hello there.") && log.contains("voice.read_stop"), "{log}");
        // a card for a voice that sends text to another machine, a refusal of the right, of the sound and of the start: the host's sentences
        *door.voice.borrow_mut() = Some(FakeVoice { voices: vec![("v1".into(), "Amy".into())], denied: true, no_sound: Some("No sound output.".into()), consent: Some(("tts.example".into(), "Text goes to tts.example.".into())), refuse_start: Some("Not now.".into()) });
        let v = d.voice().unwrap();
        assert!(!v.allowed());
        assert_eq!(v.sound_output().unwrap_err(), "No sound output.");
        let c = v.consent("v1").unwrap();
        assert_eq!((c.server.as_str(), c.text.as_str()), ("tts.example", "Text goes to tts.example."));
        assert_eq!(v.read_start("x.", "v1", 1.0, 0).unwrap_err(), "Not now.");
    }
}
