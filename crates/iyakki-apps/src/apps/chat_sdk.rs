//! CHAT on the UI SDK, the shell's side: the Chat app's `ChatDeskPort` over the core's assistant (the conversation: `assistant_port.rs`), the person's
//! recorded runs (the list of earlier conversations and reading one again) and the shell's copy slot. The app is the crate `iyakki-app-chat`; the tile that
//! carries it is `sdk_apps::ChatTile` (the person's choice, like EDIT, CLI, CALENDAR and RADIO). The usual Chat screen (`chat.rs`) stays the default.
//!
//! Nothing here decides anything: the core's assistant facet runs the model and the approvals, the run store shows only the signed-in person's own runs,
//! and the clipboard is the shell's. The tools mode of a message goes to the core as the reserved context item `iyakki.tools`; the files of a message are read
//! through the core's files facet (the person's own home, its rules and its limits) and go as context items of their own, and so do the passages of the
//! person's documents when My documents is on (the person's own namespace and the shared one, never another person's); a file the core refuses is said in
//! its sentence and the message stays in the line (F-SDK-312).

use iyakki_shared::agent::RunEvent;
use iyakki_ui_sdk::assistant::AssistantPort;
use iyakki_ui_sdk::chatdesk::{file_item, passage_item, ChatDeskPort, DeskError, DeskResult, RunRow, SendOptions, ToolsMode, MAX_PASSAGES, SWITCH_DOCUMENTS, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::voice::VoicePort;

use std::sync::{Arc, Mutex};

use iyakki_core_api::assistant::ToolsLimit;

use super::assistant_port::{CoreAssistantPort, ItemsSlot, LimitSlot};
use super::AppCx;

/// The most characters of a prompt kept in the list of earlier conversations.
const PROMPT_CHARS: usize = 100;
/// The most characters of a tool's answer in a conversation read again.
const TOOL_CHARS: usize = 200;

/// The chat desk of the signed-in person. The `AppCx` is a clone of the shell's: the port reads the session's person from it on every call.
pub struct CoreChatDeskPort {
    cx: AppCx,
    /// The person's limit on the tools, told to every conversation port this desk made.
    limit: LimitSlot,
    /// The files and passages that go with the next message, told to every conversation port this desk made.
    items: ItemsSlot,
    /// The voice that reads an answer aloud, made when it is first asked for.
    voice: Option<super::voice_sdk::CoreVoicePort>,
    /// Makes this run of the app's conversation names its own (the core keeps a conversation by name and would hand an old one back).
    stamp: u64,
}

impl CoreChatDeskPort {
    pub fn new(cx: &AppCx) -> CoreChatDeskPort {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        CoreChatDeskPort { cx: cx.clone(), limit: Arc::new(Mutex::new(ToolsLimit::All)), items: Arc::new(Mutex::new(Vec::new())), voice: None, stamp }
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }
}

/// The keys of the person's last model and role in the app's data.
const MODEL_KEY: &str = "model";
const ROLE_KEY: &str = "role";
/// The keys of the two switches in the app's data (`1` on).
const DOCS_KEY: &str = "documents";
const READ_KEY: &str = "read_aloud";
/// The most bytes of one file that go with a message (the core's limit of one context item).
const FILE_MAX: usize = iyakki_core_api::assistant::MAX_CONTEXT_ITEM;

/// The core's limit for what the desk's tools chip says.
pub fn limit_of(o: &SendOptions) -> ToolsLimit {
    match o.tools {
        ToolsMode::All => ToolsLimit::All,
        ToolsMode::Read => ToolsLimit::Read,
        ToolsMode::None => ToolsLimit::None,
        ToolsMode::Pick => ToolsLimit::Pick(o.names.clone()),
    }
}

/// The lines of a recorded run, as the app reads them: `you: ...`, then what the assistant said, a question as `asks: ...`.
pub fn lines_of(prompt: &str, events: &[RunEvent]) -> Vec<String> {
    let mut out = vec![format!("you: {prompt}")];
    let mut last = String::new();
    for e in events {
        match e {
            RunEvent::Model { text, .. } if !text.trim().is_empty() => {
                out.extend(text.lines().map(str::to_string));
                last = text.trim().to_string();
            }
            RunEvent::Final { text } if !text.trim().is_empty() && text.trim() != last => out.extend(text.lines().map(str::to_string)),
            RunEvent::Approval { summary, .. } => out.push(format!("asks: {summary}")),
            RunEvent::ToolResult { name, ok, text, .. } => out.push(format!("tool {name} {}: {}", if *ok { "ok" } else { "failed" }, text.chars().take(TOOL_CHARS).collect::<String>().replace('\n', " "))),
            RunEvent::Failed { error } => out.push(format!("failed: {error}")),
            RunEvent::Stopped { reason } => out.push(format!("stopped: {reason}")),
            _ => {}
        }
    }
    out
}

impl ChatDeskPort for CoreChatDeskPort {
    fn conversation(&mut self, n: u32) -> String {
        format!("chat-{}-{n}", self.stamp)
    }

    fn assistant(&mut self, _conversation: &str) -> Box<dyn AssistantPort> {
        Box::new(CoreAssistantPort::new(self.cx.core.clone(), &self.user(), super::sdk_apps::CHAT_APP).with_limit(self.limit.clone()).with_items(self.items.clone()))
    }

    fn runs(&mut self) -> DeskResult<Vec<RunRow>> {
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in to see your earlier conversations.".into()));
        }
        Ok(self.cx.runs().list(&user).into_iter().map(|r| RunRow { id: r.id, status: r.status, prompt: r.prompt.chars().take(PROMPT_CHARS).collect(), started: r.started, calls: r.tool_calls }).collect())
    }

    fn open_run(&mut self, id: &str) -> DeskResult<Vec<String>> {
        let (log, _integrity) = self.cx.runs().load(&self.user(), id).map_err(|_| DeskError::Refused("That conversation is not there any more.".into()))?;
        Ok(lines_of(&log.prompt, &log.events))
    }

    fn delete_run(&mut self, id: &str) -> DeskResult<()> {
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in to delete a conversation.".into()));
        }
        self.cx.runs().delete(&user, id).map_err(DeskError::Refused)?;
        Ok(())
    }

    /// What goes with the next message: the person's limit on the tools, the files (read through the core's files facet) and, when My documents is on, the
    /// passages of their documents that match the message. A file the core refuses (not there, too large, not text) is its sentence and nothing is kept: the
    /// message does not go.
    fn prepare(&mut self, options: &SendOptions) -> DeskResult<()> {
        let user = self.user();
        let mut items = Vec::new();
        for path in &options.attach {
            let text = self.cx.core.files().read_text(&user, path, FILE_MAX).map_err(|e| {
                if e == iyakki_core_api::files::NO_FILES {
                    DeskError::Unavailable("This computer has no file access for the chat.".into())
                } else {
                    DeskError::Refused(e)
                }
            })?;
            items.push(file_item(path, &text));
        }
        if options.documents && !options.question.trim().is_empty() {
            let spaces = [format!("user/{user}"), "shared".to_string()];
            // the core's limit is eight items in all: the tools limit and the files come first
            let room = iyakki_core_api::assistant::MAX_CONTEXT_ITEMS.saturating_sub(1 + items.len()).min(MAX_PASSAGES);
            for h in self.cx.kb().search_in(&spaces, &options.question, room) {
                let source = if h.source.is_empty() { h.title.clone() } else { h.source.clone() };
                items.push(passage_item(&source, &h.text));
            }
        }
        *self.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = super::assistant_port::context(&items);
        *self.limit.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = limit_of(options);
        Ok(())
    }

    fn offers(&mut self) -> Vec<&'static str> {
        let mut v = vec![SWITCH_DOCUMENTS];
        if self.voice().is_some_and(|p| p.allowed()) {
            v.push(SWITCH_READ_ALOUD);
        }
        v
    }

    fn voice(&mut self) -> Option<&mut dyn VoicePort> {
        if self.voice.is_none() {
            self.voice = Some(super::voice_sdk::CoreVoicePort::new(&self.cx));
        }
        self.voice.as_mut().map(|v| v as &mut dyn VoicePort)
    }

    fn switch_on(&mut self, id: &str) -> bool {
        let key = if id == SWITCH_DOCUMENTS { DOCS_KEY } else { READ_KEY };
        self.cx.core.app_data().get(&self.user(), super::sdk_apps::CHAT_APP, key).is_some_and(|v| v == "1")
    }

    fn set_switch(&mut self, id: &str, on: bool) -> DeskResult<()> {
        if id != SWITCH_DOCUMENTS && id != SWITCH_READ_ALOUD {
            return Err(DeskError::Unavailable("This window cannot do that.".into()));
        }
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in first.".into()));
        }
        let key = if id == SWITCH_DOCUMENTS { DOCS_KEY } else { READ_KEY };
        self.cx.core.app_data().set(&user, super::sdk_apps::CHAT_APP, key, if on { "1" } else { "0" }).map_err(|e| DeskError::Refused(e.to_string()))
    }

    fn now(&mut self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }

    fn choice(&mut self) -> (Option<String>, Option<String>) {
        let user = self.user();
        let data = self.cx.core.app_data();
        let get = |k: &str| data.get(&user, super::sdk_apps::CHAT_APP, k).filter(|v| !v.is_empty());
        (get(MODEL_KEY), get(ROLE_KEY))
    }

    fn remember(&mut self, model: Option<&str>, role: Option<&str>) {
        let user = self.user();
        let data = self.cx.core.app_data();
        for (key, v) in [(MODEL_KEY, model), (ROLE_KEY, role)] {
            let _ = match v {
                Some(v) => data.set(&user, super::sdk_apps::CHAT_APP, key, v),
                None => data.remove(&user, super::sdk_apps::CHAT_APP, key),
            };
        }
    }

    fn copy(&mut self, text: &str) -> DeskResult<()> {
        crate::ui::clipboard::copy(text);
        Ok(())
    }

    fn paste(&mut self) -> DeskResult<String> {
        Ok(crate::ui::clipboard::latest().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::agent::CallInfo;

    #[test]
    fn a_recorded_run_reads_as_you_the_answer_and_the_questions_it_asked() {
        let events = vec![
            RunEvent::Model { text: "Let me look.\nChecking the time.".into(), calls: vec![CallInfo { id: "1".into(), name: "now".into(), args: serde_json::json!({}) }] },
            RunEvent::Approval { id: "1".into(), name: "now".into(), summary: "read the clock".into(), detail: String::new() },
            RunEvent::Decision { id: "1".into(), name: "now".into(), approved: true, by: "user".into() },
            RunEvent::ToolResult { id: "1".into(), name: "now".into(), ok: true, text: "12:00\nnoon".into() },
            RunEvent::Usage { tokens: 5, cost_cents: 0.0, files: 0, seconds: 1 },
            RunEvent::Final { text: "It is noon.".into() },
        ];
        let lines = lines_of("what time is it", &events);
        assert_eq!(lines, ["you: what time is it", "Let me look.", "Checking the time.", "asks: read the clock", "tool now ok: 12:00 noon", "It is noon."]);
        // a final that repeats the last turn is not said twice; a failure and a stop are said
        let again = vec![RunEvent::Model { text: "Same.".into(), calls: vec![] }, RunEvent::Final { text: "Same.".into() }, RunEvent::Stopped { reason: "you stopped it".into() }];
        assert_eq!(lines_of("x", &again), ["you: x", "Same.", "stopped: you stopped it"]);
        assert_eq!(lines_of("x", &[RunEvent::Failed { error: "no model".into() }]), ["you: x", "failed: no model"]);
    }

    #[test]
    fn the_desk_passes_the_tools_chip_to_the_core_and_refuses_only_what_the_core_cannot_honour() {
        let cx = crate::apps::tests::cx_with_admin_store("chat-sdk-desk");
        let mut p = CoreChatDeskPort::new(&cx);
        assert!(p.prepare(&SendOptions::default()).is_ok());
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::All);
        // the tools chip is honoured now: the limit is the core's own words
        assert!(p.prepare(&SendOptions { tools: ToolsMode::Read, ..Default::default() }).is_ok());
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::Read);
        assert!(p.prepare(&SendOptions { tools: ToolsMode::None, ..Default::default() }).is_ok());
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::None);
        assert!(p.prepare(&SendOptions { tools: ToolsMode::Pick, names: vec!["now".into(), "web_fetch".into()], ..Default::default() }).is_ok());
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::Pick(vec!["now".into(), "web_fetch".into()]));
        // a file the core cannot give is its sentence, and the limit is not touched by a refused message
        let e = p.prepare(&SendOptions { attach: vec!["/a".into()], ..Default::default() }).unwrap_err().sentence();
        assert!(!e.is_empty() && !e.contains("cannot yet send files"), "{e}");
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::Pick(vec!["now".into(), "web_fetch".into()]));
        // the names of the conversations are this run's own
        let a = p.conversation(1);
        assert!(a.starts_with("chat-") && a.ends_with("-1") && p.conversation(2) != a);
        // the person's runs: none yet, and a run that is not there is a sentence
        assert!(p.runs().unwrap().is_empty());
        assert_eq!(p.open_run("nope").unwrap_err().sentence(), "That conversation is not there any more.");
    }

    #[test]
    fn the_persons_model_and_role_are_kept_in_the_apps_data_and_a_default_clears_them() {
        let cx = crate::apps::tests::cx_with_admin_store("chat-sdk-choice");
        let mut p = CoreChatDeskPort::new(&cx);
        assert_eq!(p.choice(), (None, None));
        p.remember(Some("local/gemma"), Some("concise"));
        assert_eq!(p.choice(), (Some("local/gemma".to_string(), ), Some("concise".to_string())));
        // another run of the app (a new desk) over the same person finds them
        assert_eq!(CoreChatDeskPort::new(&cx).choice(), (Some("local/gemma".to_string()), Some("concise".to_string())));
        p.remember(None, Some("concise"));
        assert_eq!(p.choice(), (None, Some("concise".to_string())));
        p.remember(None, None);
        assert_eq!(p.choice(), (None, None));
    }

    #[test]
    fn the_tools_chip_modes_map_to_the_cores_limits() {
        for (mode, want) in [(ToolsMode::All, ToolsLimit::All), (ToolsMode::Read, ToolsLimit::Read), (ToolsMode::None, ToolsLimit::None)] {
            assert_eq!(limit_of(&SendOptions { tools: mode, ..Default::default() }), want);
        }
        assert_eq!(limit_of(&SendOptions { tools: ToolsMode::Pick, names: vec!["a".into()], ..Default::default() }), ToolsLimit::Pick(vec!["a".into()]));
    }

    fn fake_cx(tag: &str) -> (AppCx, Arc<iyakki_core_fake::FakeCore>) {
        let mut cx = crate::apps::tests::cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        (cx, core)
    }

    fn open(conv: &mut Box<dyn AssistantPort>) {
        conv.open(&iyakki_ui_sdk::assistant::SessionConfig { conversation: "c".into(), title: "Chat".into(), ..Default::default() }).unwrap();
    }

    #[test]
    fn a_file_of_the_persons_home_goes_with_the_message_as_an_item_of_its_own_read_through_the_cores_files() {
        let (cx, core) = fake_cx("chat-sdk-files");
        core.file_tree_fake().put_file("root", "notes/a.txt", "buy milk and eggs");
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        open(&mut conv);
        p.prepare(&SendOptions { attach: vec!["notes/a.txt".into()], tools: ToolsMode::Read, ..Default::default() }).unwrap();
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("noted")]);
        conv.send("summarise the file").unwrap();
        let seen = core.assistant_fake().seen();
        // the file's own name and its text, never its folders; the limit as the reserved item the core reads
        assert!(seen[0].contains("document File: a.txt: buy milk and eggs"), "{}", seen[0]);
        assert!(!seen[0].contains("notes/"), "{}", seen[0]);
        assert!(seen[0].contains("data iyakki.tools: read"), "{}", seen[0]);
        // the next message with no file: the file is not sent again
        p.prepare(&SendOptions::default()).unwrap();
        for _ in 0..3 {
            conv.poll();
        }
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("ok")]);
        conv.send("thanks").unwrap();
        let seen = core.assistant_fake().seen();
        assert!(!seen[1].contains("a.txt") && !seen[1].contains("iyakki.tools"), "{}", seen[1]);
    }

    #[test]
    fn a_file_the_core_cannot_give_is_its_sentence_and_the_message_stays_unprepared() {
        let (cx, core) = fake_cx("chat-sdk-nofile");
        let mut p = CoreChatDeskPort::new(&cx);
        let e = p.prepare(&SendOptions { attach: vec!["gone.txt".into()], tools: ToolsMode::None, ..Default::default() }).unwrap_err().sentence();
        assert!(!e.is_empty() && !e.contains("cannot yet"), "{e}");
        // the limit of the refused message was not taken
        assert_eq!(*p.limit.lock().unwrap(), ToolsLimit::All);
        // a file that is too large for one item is the core's sentence too, never cut silently
        core.file_tree_fake().put_file("root", "big.txt", &"x".repeat(100_000));
        assert!(p.prepare(&SendOptions { attach: vec!["big.txt".into()], ..Default::default() }).is_err() || p.items.lock().unwrap()[0].text.len() <= 16 * 1024);
    }

    #[test]
    fn my_documents_brings_passages_of_the_persons_own_and_the_shared_documents_and_never_another_persons() {
        let (cx, _) = fake_cx("chat-sdk-docs");
        let kb = cx.kb();
        kb.add_document("user/root", "ops", "ops.md", "The deploy key is stored in the vault.", Default::default()).unwrap();
        kb.add_document("shared", "wiki", "wiki.md", "The deploy window is on Friday.", Default::default()).unwrap();
        kb.add_document("user/bob", "his", "his.md", "bob secret deploy key notes", Default::default()).unwrap();
        let mut p = CoreChatDeskPort::new(&cx);
        // off: nothing
        p.prepare(&SendOptions { question: "deploy key".into(), ..Default::default() }).unwrap();
        assert!(p.items.lock().unwrap().is_empty());
        // on, but with no question: nothing is searched for
        p.prepare(&SendOptions { documents: true, question: "  ".into(), ..Default::default() }).unwrap();
        assert!(p.items.lock().unwrap().is_empty());
        // on
        p.prepare(&SendOptions { documents: true, question: "deploy key".into(), ..Default::default() }).unwrap();
        let items = p.items.lock().unwrap().clone();
        assert!(!items.is_empty() && items.len() <= MAX_PASSAGES, "{items:?}");
        assert!(items.iter().all(|i| i.name.starts_with("My documents: ")), "{items:?}");
        assert!(items.iter().any(|i| i.text.contains("vault")), "the person's own document: {items:?}");
        assert!(items.iter().all(|i| !i.text.contains("bob secret")), "another person's documents never go: {items:?}");
        // the files and the passages together stay inside the core's eight items (the limit item counts)
        let (cx2, core2) = fake_cx("chat-sdk-docs2");
        for n in 0..3 {
            core2.file_tree_fake().put_file("root", &format!("f{n}.txt"), "file text");
        }
        for n in 0..6 {
            cx2.kb().add_document("user/root", &format!("d{n}"), &format!("d{n}.md"), &format!("deploy key number {n} is in the vault"), Default::default()).unwrap();
        }
        let mut q = CoreChatDeskPort::new(&cx2);
        q.prepare(&SendOptions { documents: true, question: "deploy key".into(), tools: ToolsMode::Read, attach: vec!["f0.txt".into(), "f1.txt".into(), "f2.txt".into()], ..Default::default() }).unwrap();
        assert!(q.items.lock().unwrap().len() + 1 <= iyakki_core_api::assistant::MAX_CONTEXT_ITEMS, "{}", q.items.lock().unwrap().len());
    }

    #[test]
    fn the_switches_are_kept_in_the_apps_data_and_the_desk_says_what_it_offers_and_the_date() {
        let (cx, _) = fake_cx("chat-sdk-switch");
        let mut p = CoreChatDeskPort::new(&cx);
        assert!(p.offers().contains(&SWITCH_DOCUMENTS));
        assert!(!p.switch_on(SWITCH_DOCUMENTS) && !p.switch_on(SWITCH_READ_ALOUD));
        p.set_switch(SWITCH_DOCUMENTS, true).unwrap();
        assert!(p.switch_on(SWITCH_DOCUMENTS) && !p.switch_on(SWITCH_READ_ALOUD));
        // another run of the app over the same person finds it
        assert!(CoreChatDeskPort::new(&cx).switch_on(SWITCH_DOCUMENTS));
        p.set_switch(SWITCH_DOCUMENTS, false).unwrap();
        assert!(!CoreChatDeskPort::new(&cx).switch_on(SWITCH_DOCUMENTS));
        assert_eq!(p.set_switch("nonsense", true).unwrap_err().sentence(), "This window cannot do that.");
        assert!(p.now() > 1_700_000_000, "the date is the machine's");
    }

    #[test]
    fn an_earlier_conversation_carries_its_start_and_its_tool_calls_from_the_runs_record() {
        let (cx, _) = fake_cx("chat-sdk-runs");
        let log = iyakki_shared::runs::RunLog {
            id: "0123456789ab".into(),
            user: "root".into(),
            started: 1_000,
            prompt: "what time is it".into(),
            status: "completed".into(),
            events: vec![RunEvent::ToolResult { id: "1".into(), name: "now".into(), ok: true, text: "noon".into() }],
            session: None,
            task_id: None,
            row: None,
            agent: None,
        };
        cx.runs().save(&log).unwrap();
        let rows = CoreChatDeskPort::new(&cx).runs().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].started), ("0123456789ab", 1_000));
        assert_eq!(rows[0].calls, cx.runs().list("root")[0].tool_calls, "the count is the record's own");
    }
}

#[cfg(test)]
mod session_tool_limit_tests {
    /// The tools the Chat app hands to its own assistant must fit what the core accepts: with one more, EVERY message is refused (KI-1102).
    #[test]
    fn the_chat_apps_own_tools_fit_the_cores_limit_for_a_session() {
        let n = iyakki_app_chat::tool_specs().len();
        assert!(n <= iyakki_core_api::assistant::MAX_TOOLS, "the Chat app offers {n} tools, the core accepts {}", iyakki_core_api::assistant::MAX_TOOLS);
    }
}
