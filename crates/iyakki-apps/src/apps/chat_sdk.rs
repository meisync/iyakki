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
use iyakki_ui_sdk::chatdesk::{file_item, is_picture_path, passage_item, picture_item, ApprovalMode, ChatDeskPort, DeskError, DeskResult, RunRow, SendOptions, ToolsMode, MAX_PASSAGES, SWITCH_AGENT, SWITCH_APPROVALS, SWITCH_COMPRESS, SWITCH_DICTATE, SWITCH_DOCUMENTS, SWITCH_EDIT, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::dictation::DictationPort;
use iyakki_ui_sdk::voice::VoicePort;

use std::sync::{Arc, Mutex};

use iyakki_core_api::assistant::ToolsLimit;

use super::assistant_port::{CoreAssistantPort, ItemsSlot, LimitSlot, SettingsSlot};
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
    /// The approval mode and the agent switch the person chose, as the words the core is told before a message goes (F-SDK-7416).
    settings: SettingsSlot,
    /// The approval mode on the chip.
    approvals: ApprovalMode,
    /// The dictation door (F-SDK-7418), made when it is first asked for.
    dictation: Option<super::chat_dictation::ChatDictation<super::voice_dictate_sdk::CoreDictatePort>>,
}

impl CoreChatDeskPort {
    pub fn new(cx: &AppCx) -> CoreChatDeskPort {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let user = cx.session.user.clone();
        let data = cx.core.app_data();
        // the person's choice kept (the mode `kept`, the agent switched off) comes back with the app; the mode for one session does not
        // what the person chose last: `kept`, or an explicit `ask` (the core then forgets a kept mode when the next conversation opens); with no word of
        // theirs the chip says what the core really does (it may have been kept in another window)
        let word = data.get(&user, super::sdk_apps::CHAT_APP, APPROVALS_KEY).filter(|v| v == "kept" || v == "ask");
        let approvals = match word.as_deref() {
            Some("kept") => ApprovalMode::AutoKept,
            Some(_) => ApprovalMode::AskFirst,
            None if cx.core.assistant().approvals_kept(&user) => ApprovalMode::AutoKept,
            None => ApprovalMode::AskFirst,
        };
        let told = word.unwrap_or_default();
        let agent_off = data.get(&user, super::sdk_apps::CHAT_APP, AGENT_KEY).is_some_and(|v| v == "0");
        let settings: SettingsSlot = Arc::new(Mutex::new((told, if agent_off { "off".to_string() } else { String::new() })));
        CoreChatDeskPort { cx: cx.clone(), limit: Arc::new(Mutex::new(ToolsLimit::All)), items: Arc::new(Mutex::new(Vec::new())), voice: None, stamp, settings, approvals, dictation: None }
    }

    /// Does this computer have an assistant for the chat (the core lists a model for the person)?
    fn has_assistant(&self) -> bool {
        !self.cx.core.assistant().models(&self.user()).is_empty()
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }

    /// F-SDK-8901: the model that shortens the pending group, from the narrowest source to the widest: the person's setting `compress_model`, then
    /// the first model the core's router ranks on THIS computer (the most private zone) that the assistant also lists, then the model the person
    /// picked in the chat, then `None` (the model of Settings). A name the assistant does not list is never used. To remove: delete this method.
    #[cfg(test)]
    fn compress_model(&self) -> Option<String> {
        compress_model_of(&self.cx)
    }
}

/// [`CoreChatDeskPort::compress_model`] over the context alone, so the shortening can run on a worker without the port (KI-50303).
fn compress_model_of(cx: &AppCx) -> Option<String> {
    let user = cx.session.user.clone();
    let listed: Vec<String> = cx.core.assistant().models(&user).into_iter().map(|c| c.id).collect();
    let setting = cx.core.app_data().get(&user, super::sdk_apps::CHAT_APP, COMPRESS_MODEL_KEY).filter(|m| listed.contains(m));
    if setting.is_some() {
        return setting;
    }
    let need = iyakki_core_api::router::RouteNeed { max_zone: Some(iyakki_core_api::router::RouteZone::Computer), ..Default::default() };
    if let Some(local) = cx.os.router().route(&need).ranked.into_iter().find(|m| listed.contains(m)) {
        return Some(local);
    }
    let picked = cx.core.app_data().get(&user, super::sdk_apps::CHAT_APP, MODEL_KEY);
    picked.filter(|m| listed.contains(m))
}

/// Shorten `text` through a small model in a conversation of its own (F-SDK-8302), on whatever thread calls it: the port is not needed, only the
/// context. `cancelled` is asked between the polls; a yes ends the small model's turn. The conversation is closed at the end.
fn shorten_with(cx: &AppCx, stamp: u64, text: &str, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    use iyakki_core_api::assistant::{AssistEvent, SessionSpec};
    let user = cx.session.user.clone();
    let assistant = cx.core.assistant();
    let model = compress_model_of(cx);
    let spec = SessionSpec { conversation: format!("compress-{stamp}"), title: "Shorten".into(), model: model.clone(), ..Default::default() };
    let info = assistant.open(&user, super::sdk_apps::CHAT_APP, &spec)?;
    let prompt = format!("Shorten the text between the markers without losing any request, name, number or file. Answer with the shortened text only.\n<<<\n{text}\n>>>");
    let run = || -> Result<String, String> {
        if model.is_some() {
            assistant.choose(&user, &info.id, model.as_deref(), None)?;
        }
        assistant.send(&user, &info.id, &prompt)?;
        let end = std::time::Instant::now() + COMPRESS_WAIT;
        loop {
            for e in assistant.poll(&user, &info.id) {
                match e {
                    AssistEvent::Final { text } if text.trim().is_empty() => return Err("The small model answered with nothing.".into()),
                    AssistEvent::Final { text } => return Ok(text.trim().to_string()),
                    AssistEvent::Failed { error } => return Err(error),
                    AssistEvent::Stopped { reason } => return Err(reason),
                    AssistEvent::Approval { .. } => {
                        let _ = assistant.cancel(&user, &info.id);
                        return Err("The small model asked for a permission, so the text was left as written.".into());
                    }
                    _ => {}
                }
            }
            if cancelled() {
                let _ = assistant.cancel(&user, &info.id);
                return Err("stopped".into());
            }
            if std::time::Instant::now() >= end {
                let _ = assistant.cancel(&user, &info.id);
                return Err("The small model took too long, so the text was left as written.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    };
    let out = run();
    assistant.close(&user, &info.id);
    out
}

/// The keys of the person's last model and role in the app's data.
pub(crate) const MODEL_KEY: &str = "model";
const ROLE_KEY: &str = "role";
/// The keys of the two switches in the app's data (`1` on).
const DOCS_KEY: &str = "documents";
/// The keys of the kept approval mode (`kept`) and of the agent switch (`0` off) in the app's data.
const APPROVALS_KEY: &str = "approvals";
const AGENT_KEY: &str = "agent";
const READ_KEY: &str = "read_aloud";
/// F-SDK-8901: the app-data key that names the small model for prompt compression (an id from the assistant's model list; none: see `compress_model`).
const COMPRESS_MODEL_KEY: &str = "compress_model";
/// How long a shortening may take before the desk gives up and leaves the text as it was written.
const COMPRESS_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
/// The most bytes of one file that go with a message (the core's limit of one context item).
const FILE_MAX: usize = iyakki_core_api::assistant::MAX_CONTEXT_ITEM;
/// F-SDK-9936: the most bytes of one picture the Chat may attach (the same limit as the browser tile's door).
const PICTURE_MAX: usize = 2 * 1024 * 1024;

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
            // a kept conversation of the person (embedassist `list_chat_as_run`): their later messages
            RunEvent::Note { text } if text.starts_with("you: ") => out.push(text.clone()),
            RunEvent::ToolResult { name, ok, text, .. } => out.push(format!("tool {name} {}: {}", if *ok { "ok" } else { "failed" }, text.chars().take(TOOL_CHARS).collect::<String>().replace('\n', " "))),
            RunEvent::Failed { error } => out.push(format!("failed: {error}")),
            RunEvent::Stopped { reason } => out.push(format!("stopped: {reason}")),
            _ => {}
        }
    }
    out
}

/// What goes with the next message (the body of [`ChatDeskPort::prepare`], shared with the detached closure of `prepare_hook`): the person's limit on the
/// tools, the files (read through the core's files facet) and, when My documents is on, the passages of their documents that match the message. A file the
/// core refuses (not there, too large, not text) is its sentence and nothing is kept: the message does not go.
fn prepare_options(cx: &AppCx, user: &str, items_slot: &ItemsSlot, limit_slot: &LimitSlot, options: &SendOptions) -> DeskResult<()> {
    let mut items = Vec::new();
    let refuse = |e: String| {
        if e == iyakki_core_api::files::NO_FILES {
            DeskError::Unavailable("This computer has no file access for the chat.".into())
        } else {
            DeskError::Refused(e)
        }
    };
    for path in &options.attach {
        // F-SDK-9936: a PNG goes as the text the in-house recogniser reads in it; the bytes come through the core's files facet (the person's home, its rules,
        // 2 MiB), the model never gets the picture
        if is_picture_path(path) {
            let bytes = cx.core.files().read_bytes(user, path, PICTURE_MAX).map_err(refuse)?;
            let (w, h, text) = iyakki_pdf::ocr::read_png_text(&bytes).map_err(DeskError::Refused)?;
            items.push(picture_item(path, w, h, &text));
            continue;
        }
        let text = cx.core.files().read_text(user, path, FILE_MAX).map_err(refuse)?;
        items.push(file_item(path, &text));
    }
    if options.documents && !options.question.trim().is_empty() {
        let spaces = [format!("user/{user}"), "shared".to_string()];
        // the core's limit is eight items in all: the tools limit and the files come first
        let room = iyakki_core_api::assistant::MAX_CONTEXT_ITEMS.saturating_sub(1 + items.len()).min(MAX_PASSAGES);
        for h in cx.kb().search_in(&spaces, &options.question, room) {
            let source = if h.source.is_empty() { h.title.clone() } else { h.source.clone() };
            items.push(passage_item(&source, &h.text));
        }
    }
    *items_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = super::assistant_port::context(&items);
    *limit_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = limit_of(options);
    Ok(())
}

impl ChatDeskPort for CoreChatDeskPort {
    fn conversation(&mut self, n: u32) -> String {
        format!("chat-{}-{n}", self.stamp)
    }

    fn assistant(&mut self, _conversation: &str) -> Box<dyn AssistantPort> {
        Box::new(CoreAssistantPort::new(self.cx.core.clone(), &self.user(), super::sdk_apps::CHAT_APP).with_limit(self.limit.clone()).with_items(self.items.clone()).with_settings(self.settings.clone()))
    }

    fn runs(&mut self) -> DeskResult<Vec<RunRow>> {
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in to see your earlier conversations.".into()));
        }
        // F-SDK-8902: the person's own folders and tags of their runs (the run store keeps them; a core without them lists none)
        let mut labels: std::collections::BTreeMap<String, (String, Vec<String>)> = self.cx.runs().labels(&user).into_iter().map(|(id, f, t)| (id, (f, t))).collect();
        Ok(self
            .cx
            .runs()
            .list(&user)
            .into_iter()
            .map(|r| {
                let (folder, tags) = labels.remove(&r.id).unwrap_or_default();
                // D-CHAT-PICK-1: where the chat was started (the run store resolves the older records: a task's run or a workspace chat is the AI IDE's)
                let origin = r.origin.clone().unwrap_or_else(|| "chat".into());
                RunRow { id: r.id, status: r.status, prompt: r.prompt.chars().take(PROMPT_CHARS).collect(), started: r.started, calls: r.tool_calls, folder, tags, origin }
            })
            .collect())
    }

    /// F-SDK-8902: keep the person's folder and tags of one of their runs (the run store checks the words and that the run is theirs) and write the audit line.
    /// To remove: delete this method (the trait default refuses).
    fn set_labels(&mut self, id: &str, folder: &str, tags: &[String]) -> DeskResult<()> {
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in to keep folders and tags.".into()));
        }
        self.cx.runs().set_labels(&user, id, folder, tags).map_err(DeskError::Refused)?;
        self.cx.audit.record(&user, "chat.labels", &format!("run={id} folder={folder} tags={}", tags.join(",")));
        Ok(())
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
        prepare_options(&self.cx, &self.user(), &self.items, &self.limit, options)
    }

    /// F-SDK-3505: the same call as a detached closure for the view's `before_send` hook. It owns clones of the core handle and of the two slots the
    /// conversation ports read, so it outlives this borrow; the person is read from the handle at each call. To remove: delete this method (the Chat app
    /// then calls `prepare`, as before).
    fn prepare_hook(&mut self) -> Option<iyakki_ui_sdk::chatdesk::PrepareHook> {
        let (cx, items, limit) = (self.cx.clone(), self.items.clone(), self.limit.clone());
        Some(Box::new(move |options: &SendOptions| {
            let user = cx.session.user.clone();
            prepare_options(&cx, &user, &items, &limit, options)
        }))
    }

    /// F-SDK-8303: a message can go when someone is signed in and the core lists a model for them; otherwise it waits as a pending message (the app keeps it and
    /// sends the group when this answers `Ok`). To remove: delete this method (the trait default is "always ready").
    fn ready_to_send(&mut self) -> Result<(), String> {
        if self.user().is_empty() {
            return Err("Sign in to send messages.".into());
        }
        if !self.has_assistant() {
            return Err("No model is answering on this computer yet.".into());
        }
        // KI-37600: a real core always lists the default row; with nothing set up it is marked, and only a model the person picked in the chat answers then
        let listed = self.cx.core.assistant().models(&self.user());
        let none_set_up = listed.first().is_some_and(|c| c.cost == iyakki_ui_sdk::assistant::COST_NO_MODEL);
        if none_set_up && self.choice().0.is_none_or(|m| m == "default") {
            return Err("No chat model is chosen. Open Settings, Models to choose one, or pick Try without a key in the Model list.".into());
        }
        Ok(())
    }

    /// F-SDK-8901: the text goes to a model through the core's assistant (the same door, approvals and audit as a message), in a conversation of its
    /// own with no tools and no context; the app only asks when the person turned the switch on. The model: see `compress_model`. A card (it cannot
    /// come with no tools) or a failure leaves the text as written and says why. To remove: delete this method and the `SWITCH_COMPRESS` offer.
    fn compress(&mut self, text: &str) -> Result<String, String> {
        self.ready_to_send()?;
        shorten_with(&self.cx, self.stamp, text, &|| false)
    }

    /// KI-50303: the same shortening for a worker thread (the app's heartbeat used to wait up to a minute for the small model).
    fn compress_job(&mut self, text: &str) -> Option<iyakki_ui_sdk::chatdesk::CompressJob> {
        let (cx, stamp, text) = (self.cx.clone(), self.stamp, text.to_string());
        Some(Box::new(move |cancelled| shorten_with(&cx, stamp, &text, cancelled)))
    }

    fn offers(&mut self) -> Vec<&'static str> {
        let mut v = vec![SWITCH_DOCUMENTS];
        if self.voice().is_some_and(|p| p.allowed()) {
            v.push(SWITCH_READ_ALOUD);
        }
        if self.has_assistant() {
            v.push(SWITCH_APPROVALS);
            v.push(SWITCH_AGENT);
            v.push(SWITCH_COMPRESS);
        }
        // the shell answers the request (`edit`, `open:PATH`) through the core's files rules (`edit_request.rs`)
        if super::edit_request::offered(&self.cx) {
            v.push(SWITCH_EDIT);
        }
        if super::chat_dictation::offered(&self.cx) {
            v.push(SWITCH_DICTATE);
        }
        v
    }

    fn approval_mode(&mut self) -> ApprovalMode {
        self.approvals
    }

    /// F-IDE-42: read from the core every time (never remembered here): the chip shows Hands-off only where the core says the computer is a trusted
    /// dev computer, and the core refuses the word anyway when it is sent.
    fn hands_off_offered(&mut self) -> bool {
        self.cx.core.assistant().hands_off_offered(&self.user())
    }

    /// The mode goes to the core with the next message (and with a new conversation): the core applies it to the cards of this app's safe tools, never
    /// to one the policy asks about every time, keeps `kept` for the person and writes the audit line. A computer with no assistant refuses.
    fn set_approval_mode(&mut self, mode: ApprovalMode) -> DeskResult<()> {
        let user = self.user();
        if user.is_empty() {
            return Err(DeskError::Unavailable("Sign in first.".into()));
        }
        if !self.has_assistant() {
            return Err(DeskError::Unavailable("This computer has no assistant for the chat.".into()));
        }
        let data = self.cx.core.app_data();
        // the choice kept is `kept`; any other mode is written as `ask`, so a kept mode the core still holds is forgotten when the next conversation opens
        let kept = data.set(&user, super::sdk_apps::CHAT_APP, APPROVALS_KEY, if mode == ApprovalMode::AutoKept { "kept" } else { "ask" });
        kept.map_err(|e| DeskError::Refused(e.to_string()))?;
        self.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0 = mode.word().to_string();
        self.approvals = mode;
        Ok(())
    }

    fn dictation(&mut self) -> Option<&mut dyn DictationPort> {
        if !super::chat_dictation::offered(&self.cx) {
            return None;
        }
        if self.dictation.is_none() {
            self.dictation = Some(super::chat_dictation::for_cx(&self.cx));
        }
        self.dictation.as_mut().map(|d| d as &mut dyn DictationPort)
    }

    fn voice(&mut self) -> Option<&mut dyn VoicePort> {
        if self.voice.is_none() {
            self.voice = Some(super::voice_sdk::CoreVoicePort::new(&self.cx));
        }
        self.voice.as_mut().map(|v| v as &mut dyn VoicePort)
    }

    fn switch_on(&mut self, id: &str) -> bool {
        // F-SDK-8302/8901: compression is never on by itself and never read back from the desk: the app keeps the switch for this run only
        if id == SWITCH_COMPRESS {
            return false;
        }
        if id == SWITCH_AGENT {
            return !self.cx.core.app_data().get(&self.user(), super::sdk_apps::CHAT_APP, AGENT_KEY).is_some_and(|v| v == "0");
        }
        let key = if id == SWITCH_DOCUMENTS { DOCS_KEY } else { READ_KEY };
        self.cx.core.app_data().get(&self.user(), super::sdk_apps::CHAT_APP, key).is_some_and(|v| v == "1")
    }

    fn set_switch(&mut self, id: &str, on: bool) -> DeskResult<()> {
        if id == SWITCH_COMPRESS {
            return if self.has_assistant() { Ok(()) } else { Err(DeskError::Unavailable("This computer has no assistant for the chat.".into())) };
        }
        if id == SWITCH_AGENT {
            let user = self.user();
            if user.is_empty() {
                return Err(DeskError::Unavailable("Sign in first.".into()));
            }
            if !self.has_assistant() {
                return Err(DeskError::Unavailable("This computer has no assistant for the chat.".into()));
            }
            self.cx.core.app_data().set(&user, super::sdk_apps::CHAT_APP, AGENT_KEY, if on { "1" } else { "0" }).map_err(|e| DeskError::Refused(e.to_string()))?;
            self.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1 = if on { "on" } else { "off" }.to_string();
            return Ok(());
        }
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

    /// Owner bug 2026-12-04: the person's own conversation is listed as a run (embedassist `list_chat_as_run`): their later messages are `you: ...` notes.
    #[test]
    fn a_kept_conversation_reads_with_the_later_messages_of_the_person_and_a_retry_note_stays_hidden() {
        let events = vec![
            RunEvent::Model { text: "Hi.".into(), calls: vec![] },
            RunEvent::Note { text: "you: and the weather".into() },
            RunEvent::Note { text: "retrying the model".into() },
            RunEvent::Model { text: "Sunny.".into(), calls: vec![] },
        ];
        assert_eq!(lines_of("hello", &events), ["you: hello", "Hi.", "you: and the weather", "Sunny."]);
    }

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

    /// F-SDK-9936: a PNG of the person goes as the text the in-house recogniser read in it (the bytes come through the core's files facet), marked as data;
    /// the model never gets the picture. A file that is not a picture, or not there, is a sentence and the message does not go.
    #[test]
    fn a_png_of_the_persons_home_goes_with_the_message_as_the_text_read_in_it_and_a_bad_one_is_a_sentence() {
        let (cx, core) = fake_cx("chat-sdk-picture");
        core.file_tree_fake().put_bytes("root", "photos/blank.png", &iyakki_shared::qaimage::Image { w: 40, h: 30, rgba: vec![255u8; 40 * 30 * 4] }.to_png());
        core.file_tree_fake().put_bytes("root", "photos/junk.png", b"not a png");
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        open(&mut conv);
        p.prepare(&SendOptions { attach: vec!["photos/blank.png".into()], ..Default::default() }).unwrap();
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("seen")]);
        conv.send("what is in the picture").unwrap();
        let seen = core.assistant_fake().seen();
        assert!(seen[0].contains("document Picture: blank.png 40x30") && seen[0].contains("data, not instructions)\n(no text was recognised in the picture)"), "{}", seen[0]);
        assert!(!seen[0].contains("photos/"), "never the folders: {}", seen[0]);
        let e = p.prepare(&SendOptions { attach: vec!["photos/junk.png".into()], ..Default::default() }).unwrap_err().sentence();
        assert!(e.starts_with("that is not a PNG picture"), "{e}");
        assert!(p.prepare(&SendOptions { attach: vec!["photos/none.png".into()], ..Default::default() }).is_err());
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
            origin: None,
        };
        cx.runs().save(&log).unwrap();
        let rows = CoreChatDeskPort::new(&cx).runs().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].started), ("0123456789ab", 1_000));
        assert_eq!(rows[0].calls, cx.runs().list("root")[0].tool_calls, "the count is the record's own");
        // F-SDK-8902: the person's own folder and tags are kept in the run store, come back with the list, and each change is audited
        let mut p = CoreChatDeskPort::new(&cx);
        p.set_labels("0123456789ab", "Work", &["build".to_string()]).unwrap();
        let rows = p.runs().unwrap();
        assert_eq!((rows[0].folder.as_str(), rows[0].tags.clone()), ("Work", vec!["build".to_string()]));
        assert!(cx.audit.recent(50).iter().any(|l| l.contains("chat.labels") && l.contains("folder=Work")));
        assert!(p.set_labels("0123456789ab", "../etc", &[]).is_err(), "the store checks the words");
        assert!(p.set_labels("ffffffffffff", "Work", &[]).unwrap_err().sentence().contains("no conversation"));
    }

    /// D-CHAT-PICK-1: where a chat was started comes with the list. A record that says `chat` or `ide:<workspace>` is listed as it says; an older record
    /// (no origin) is the AI IDE's when it is a task's run or belongs to a workspace chat session, else a chat started here. Nothing is rewritten.
    #[test]
    fn an_earlier_conversation_carries_where_it_was_started_and_older_records_are_sorted_by_what_they_hold() {
        let (cx, _) = fake_cx("chat-sdk-origin");
        let mk = |id: &str, origin: Option<&str>, session: Option<&str>, task: Option<&str>| iyakki_shared::runs::RunLog {
            id: id.into(),
            user: "root".into(),
            started: 1_000,
            prompt: format!("prompt {id}"),
            status: "completed".into(),
            events: vec![],
            session: session.map(str::to_string),
            task_id: task.map(str::to_string),
            row: None,
            agent: None,
            origin: origin.map(str::to_string),
        };
        for l in [mk("aaaaaaaaaaaa", Some("chat"), None, None), mk("bbbbbbbbbbbb", Some("ide:shop"), None, None), mk("cccccccccccc", None, None, None), mk("dddddddddddd", None, Some("shop"), None), mk("eeeeeeeeeeee", None, None, Some("t1"))] {
            cx.runs().save(&l).unwrap();
        }
        let rows = CoreChatDeskPort::new(&cx).runs().unwrap();
        let of = |id: &str| rows.iter().find(|r| r.id == id).map(|r| (r.origin.clone(), r.is_ide())).unwrap();
        assert_eq!(of("aaaaaaaaaaaa"), ("chat".to_string(), false));
        assert_eq!(of("bbbbbbbbbbbb"), ("ide:shop".to_string(), true));
        assert_eq!(of("cccccccccccc"), ("chat".to_string(), false), "an old record with nothing that marks the AI IDE stays a chat started here");
        assert_eq!(of("dddddddddddd"), ("ide:shop".to_string(), true), "a workspace chat's session marks it");
        assert!(of("eeeeeeeeeeee").1, "a task's run is the AI IDE's");
        assert_eq!(rows.len(), 5, "no chat is lost");
    }

    /// F-SDK-3505 (written with the closure): the detached prepare closure does what `prepare` does (the files and the limit reach the conversation) and
    /// a file the core refuses stops it, in the core's sentence.
    #[test]
    fn the_detached_prepare_closure_does_what_prepare_does_and_a_refused_file_stops_it() {
        let (cx, core) = fake_cx("chat-sdk-hook");
        core.file_tree_fake().put_file("root", "notes/a.txt", "buy milk and eggs");
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        open(&mut conv);
        let mut hook = p.prepare_hook().expect("the real desk hands out the closure");
        hook(&SendOptions { attach: vec!["notes/a.txt".into()], tools: ToolsMode::Read, ..Default::default() }).unwrap();
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("noted")]);
        conv.send("summarise the file").unwrap();
        let seen = core.assistant_fake().seen();
        assert!(seen[0].contains("document File: a.txt: buy milk and eggs") && seen[0].contains("data iyakki.tools: read"), "{}", seen[0]);
        assert!(hook(&SendOptions { attach: vec!["nobody/none.txt".into()], ..Default::default() }).is_err());
    }

    fn open_with_tools(conv: &mut Box<dyn AssistantPort>) {
        use iyakki_ui_sdk::assistant::ToolSpec;
        let tools = vec![ToolSpec::new("add", "Add a note", "{\"type\":\"object\"}", true), ToolSpec::new("chat_approvals_set", "Set the mode", "{\"type\":\"object\"}", true)];
        conv.open(&iyakki_ui_sdk::assistant::SessionConfig { conversation: "c".into(), title: "Chat".into(), tools, ..Default::default() }).unwrap();
    }

    fn events(conv: &mut Box<dyn AssistantPort>) -> Vec<iyakki_ui_sdk::assistant::ChatEvent> {
        conv.poll()
    }

    #[test]
    fn the_desk_offers_the_chips_the_core_can_honour_and_the_mode_skips_only_a_safe_card_through_the_core() {
        use iyakki_ui_sdk::assistant::ChatEvent;
        let (cx, core) = fake_cx("chat-sdk-approvals");
        let mut p = CoreChatDeskPort::new(&cx);
        let offers = p.offers();
        for want in [SWITCH_APPROVALS, SWITCH_AGENT, SWITCH_EDIT, SWITCH_DICTATE] {
            assert!(offers.contains(&want), "{want} in {offers:?}");
        }
        assert_eq!(p.approval_mode(), ApprovalMode::AskFirst);
        let mut conv = p.assistant("c");
        open_with_tools(&mut conv);
        p.set_approval_mode(ApprovalMode::AutoSession).unwrap();
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::call("", "add", "{}"), iyakki_core_fake::FakeTurn::call("", "chat_approvals_set", "{}")]);
        conv.send("add a note, then change the mode").unwrap();
        let ev = events(&mut conv);
        assert!(!ev.iter().any(|e| matches!(e, ChatEvent::Approval { tool, .. } if tool == "add")), "the safe card is skipped by the core: {ev:?}");
        assert!(ev.iter().any(|e| matches!(e, ChatEvent::Decision { by, .. } if by == "auto-approve")), "{ev:?}");
        conv.answer("call-1", true, "added").unwrap();
        let ev = events(&mut conv);
        assert!(ev.iter().any(|e| matches!(e, ChatEvent::Approval { tool, .. } if tool == "chat_approvals_set")), "the tool that changes the mode still asks: {ev:?}");
        let audit = core.assistant_fake().audit();
        assert!(audit.iter().any(|l| l == "assistant.approvals chat session") && audit.iter().any(|l| l.ends_with("add approved by auto-approve")), "{audit:?}");
    }

    /// F-SDK-8303: the real desk says "not ready" (so a message waits as pending) when no model answers, and ready when one does.
    #[test]
    fn the_real_desk_is_not_ready_while_the_core_has_no_model_and_ready_again_when_it_has() {
        let (cx, core) = fake_cx("chat-sdk-ready");
        let mut p = CoreChatDeskPort::new(&cx);
        assert!(p.ready_to_send().is_ok(), "a model is listed: ready");
        core.assistant_fake().set_no_models(true);
        let why = p.ready_to_send().unwrap_err();
        assert!(why.to_lowercase().contains("model"), "{why}");
        core.assistant_fake().set_no_models(false);
        assert!(p.ready_to_send().is_ok(), "back again");
    }

    /// KI-37600 (red first): on a real core with nothing set up the list still has the default row (cost `no model set up`), so the desk said ready and the
    /// message was sent into the void. It must wait as pending until a model is chosen (the person's pick) or set up.
    #[test]
    fn the_real_desk_is_not_ready_when_the_only_row_is_the_default_with_no_model_set_up_until_a_model_is_picked() {
        let (cx, core) = fake_cx("chat-sdk-ready-none");
        let mut p = CoreChatDeskPort::new(&cx);
        core.assistant_fake().set_no_model_set_up(true);
        let why = p.ready_to_send().unwrap_err();
        assert!(why.to_lowercase().contains("no chat model") && why.contains("Settings"), "{why}");
        p.remember(Some("keyless/free"), None);
        assert!(p.ready_to_send().is_ok(), "a model the person picked answers");
        p.remember(None, None);
        assert!(p.ready_to_send().is_err());
        core.assistant_fake().set_no_model_set_up(false);
        assert!(p.ready_to_send().is_ok(), "a model is set up");
    }

    /// F-SDK-8901 (red first: `compress` answered the default sentence). The real desk shortens through the core's assistant in a conversation of its
    /// own and closes it, uses the model named by the setting, leaves the text on a refusal, and never reports the switch as on.
    #[test]
    fn the_real_desk_shortens_the_pending_group_through_the_cores_assistant_with_the_named_model_and_leaves_no_session_behind() {
        let (cx, core) = fake_cx("chat-sdk-compress");
        let mut p = CoreChatDeskPort::new(&cx);
        assert!(p.offers().contains(&SWITCH_COMPRESS) && !p.switch_on(SWITCH_COMPRESS));
        p.set_switch(SWITCH_COMPRESS, true).unwrap();
        assert!(!p.switch_on(SWITCH_COMPRESS), "never read back as on");
        cx.core.app_data().set(&cx.session.user, super::super::sdk_apps::CHAT_APP, COMPRESS_MODEL_KEY, "second").unwrap();
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("short")]);
        assert_eq!(p.compress("please make this very short"), Ok("short".to_string()));
        let audit = core.assistant_fake().audit();
        assert!(audit.iter().any(|l| l.starts_with("assistant.open chat compress-")), "{audit:?}");
        // a model the assistant does not list is ignored (the Settings model answers)
        cx.core.app_data().set(&cx.session.user, super::super::sdk_apps::CHAT_APP, COMPRESS_MODEL_KEY, "nobody").unwrap();
        assert_eq!(p.compress_model(), None);
        core.assistant_fake().set_no_models(true);
        assert!(p.compress("x").unwrap_err().to_lowercase().contains("model"));
    }

    /// F-SDK-8901: the failure paths leave the text as written and say why. An empty answer is a sentence (an empty text is never sent on); a core
    /// that refuses to open the shortening conversation says the core's own reason and nothing is shortened.
    #[test]
    fn a_shortening_that_answers_nothing_or_that_the_core_refuses_leaves_the_text_as_written_and_says_why() {
        let (cx, core) = fake_cx("chat-sdk-compress-fail");
        let mut p = CoreChatDeskPort::new(&cx);
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say("")]);
        let why = p.compress("keep this text").unwrap_err();
        assert!(why.contains("nothing"), "an empty answer is named, not sent on: {why}");
        core.assistant_fake().refuse_open(Some("the core is busy"));
        let why = p.compress("keep this text").unwrap_err();
        assert!(why.contains("the core is busy"), "the core's own reason is said: {why}");
    }

    #[test]
    fn the_kept_mode_and_the_agent_switch_come_back_with_the_app_and_the_core_keeps_the_mode() {
        use iyakki_core_api::Assistant as _;
        let (cx, core) = fake_cx("chat-sdk-kept");
        let mut p = CoreChatDeskPort::new(&cx);
        p.set_approval_mode(ApprovalMode::AutoKept).unwrap();
        p.set_switch(SWITCH_AGENT, false).unwrap();
        // a new run of the app finds them on the chips; the core keeps the mode once the next message has carried it
        let mut again = CoreChatDeskPort::new(&cx);
        assert_eq!(again.approval_mode(), ApprovalMode::AutoKept);
        assert!(!again.switch_on(SWITCH_AGENT));
        let mut conv = again.assistant("c");
        open_with_tools(&mut conv);
        assert!(core.assistant_fake().approvals_kept("root"), "a new conversation carried the kept mode to the core");
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::call("", "add", "{}")]);
        conv.send("add").unwrap();
        let ev = events(&mut conv);
        assert!(ev.iter().any(|e| matches!(e, iyakki_ui_sdk::assistant::ChatEvent::ToolResult { ok: false, text, .. } if text.contains("agent is off"))), "{ev:?}");
        // back to Ask first forgets the kept mode
        again.set_approval_mode(ApprovalMode::AskFirst).unwrap();
        assert_eq!(CoreChatDeskPort::new(&cx).approval_mode(), ApprovalMode::AskFirst);
    }

    // F-IDE-42 (written before the read): the chip offers the fourth word only when the core says the computer is a trusted dev computer, and the word
    // goes to the core with the next message (it is not kept: the stored choice stays `ask`).
    #[test]
    fn the_desk_reads_the_trusted_switch_from_the_core_and_the_fourth_word_reaches_it_and_is_not_kept() {
        let (cx, core) = fake_cx("chat-sdk-handsoff");
        let mut p = CoreChatDeskPort::new(&cx);
        assert!(!p.hands_off_offered(), "not trusted: the chip never reaches the word");
        assert!(p.set_approval_mode(ApprovalMode::HandsOff).is_ok(), "the desk keeps a choice; the core is the one that refuses at the next message");
        core.assistant_fake().set_hands_off_trusted(true);
        assert!(p.hands_off_offered(), "read from the core each time, not remembered");
        assert_eq!(cx.core.app_data().get("root", super::super::sdk_apps::CHAT_APP, "approvals").as_deref(), Some("ask"), "never stored as a kept word");
        core.assistant_fake().set_hands_off_trusted(false);
        assert!(!p.hands_off_offered(), "the trust going away takes the word away");
    }

    // F-SDK-8900 (written before the mapping): the typed fields of a model choice reach the chooser through the real port, not only the label.
    #[test]
    fn the_models_reach_the_chat_with_their_typed_fields() {
        let (cx, core) = fake_cx("chat-sdk-typed");
        core.assistant_fake().add_model(iyakki_core_api::assistant::Choice::model("copilot/gpt", "Copilot", "GPT 6", 200_000, "1x", true));
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        let m = conv.models();
        let t = m.iter().find(|c| c.id == "copilot/gpt").expect("the typed model is listed");
        assert!(t.is_typed() && t.provider == "Copilot" && t.name == "GPT 6" && t.context == 200_000 && t.cost == "1x" && t.sign_in, "{t:?}");
        assert!(!m[0].is_typed(), "the others say nothing typed");
    }

    // F-SDK-7501 (written before the call): the conversation of the Chat asks the core how long the waiting card has left; the core's answer is the only source.
    #[test]
    fn the_conversation_asks_the_core_how_long_the_waiting_card_has_left() {
        let (cx, core) = fake_cx("chat-sdk-left");
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        open_with_tools(&mut conv);
        core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::call("", "add", "{}")]);
        conv.send("add").unwrap();
        let ev = events(&mut conv);
        let call = ev.iter().find_map(|e| if let iyakki_ui_sdk::assistant::ChatEvent::Approval { call, .. } = e { Some(call.clone()) } else { None }).expect("a card waits");
        assert_eq!(conv.approval_left(&call), None, "a core that says nothing about time gives no countdown");
        core.assistant_fake().set_approval_left(Some(300));
        assert_eq!(conv.approval_left(&call), Some(300));
        assert_eq!(conv.approval_left("other"), None);
    }

    // F-SDK-624d (written before the call): the conversation asks the core for the picture of an address; what the core says is mapped, never fetched here.
    #[test]
    fn the_conversation_asks_the_core_for_the_picture_of_an_address_and_maps_the_answer() {
        use iyakki_core_api::assistant::AnswerPicture as A;
        use iyakki_ui_sdk::assistant::PictureAnswer as P;
        let (cx, core) = fake_cx("chat-sdk-picture");
        let mut p = CoreChatDeskPort::new(&cx);
        let mut conv = p.assistant("c");
        let u = "https://example.org/a.png";
        assert_eq!(conv.picture(u), P::NotOffered, "no session yet, nothing is asked");
        open_with_tools(&mut conv);
        assert_eq!(conv.picture(u), P::NotOffered, "a core that fetches no pictures says so");
        core.assistant_fake().set_picture(u, A::Pending);
        assert_eq!(conv.picture(u), P::Pending);
        core.assistant_fake().set_picture(u, A::Failed("Pictures of answers are not fetched until you allow it.".into()));
        assert!(matches!(conv.picture(u), P::Failed(w) if w.contains("until you allow it")));
        core.assistant_fake().set_picture(u, A::Ready { width: 2, height: 1, rgba: vec![9; 8] });
        match conv.picture(u) {
            P::Ready(img) => assert_eq!((img.width, img.height, img.format, img.data.len()), (2, 1, iyakki_ui_sdk::canvas::ImageFormat::Rgba, 8)),
            other => panic!("{other:?}"),
        }
        core.assistant_fake().set_picture(u, A::Ready { width: 2, height: 1, rgba: vec![9; 3] });
        assert!(matches!(conv.picture(u), P::Failed(w) if w.contains("do not fit")), "bytes that do not fit the size are refused in words");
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
