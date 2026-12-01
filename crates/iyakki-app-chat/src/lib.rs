//! CHAT as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): one conversation with the IYAKKI assistant, as `UiApp`
//! over the [`ChatDeskPort`]. It does what the CHAT tile (`iyakki-tile-chat`) does: type a message and send it, read the answer as it comes, stop it, see a
//! question the assistant puts to the person, choose the model, choose what the assistant may use (all tools, only the ones that read, none, or named
//! ones), send up to three files with a message, copy the answer, paste into the message, start a new conversation, and read an earlier one again.
//!
//! The conversation itself is the SDK's [`ChatView`] (transcript, field, Send and Stop, the approval card, the model and role choice): nothing of a chat is
//! drawn here. The earlier conversations are a [`ListView`] with its search filter. The app starts no model, reads no file and no clipboard, and keeps no
//! history: all of it is the port's, which is the core's. The same source runs in the shell (as the person's choice, `iyakki-apps` `sdk_apps.rs`) and in the
//! browser preview.
//!
//! Every switch on the screen has an app tool the assistant can call, answered by the same function the screen uses (see [`tool_specs`]).

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::{SessionConfig, ToolSpec};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatdesk::{tool_names_of, ChatDeskPort, MemChatDesk, RunRow, SendOptions, ToolsMode, MAX_ATTACH, SWITCH_DOCUMENTS, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::chatview::{ChatView, Entry, ToolInvocation, MAX_INPUT};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::size::{Metrics, TypeRole, MEDIUM_BELOW};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec, ButtonVariant};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-chat --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the CHAT tile (F-SDK-312). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `assistant`, `runs`, `home`, `clipboard` and
/// `dock` domains, and the tile calls only these methods of them.
pub const TILE_CAPS: [&str; 7] = ["assistant", "runs.list", "runs.get", "clipboard.copy", "clipboard.paste", "home", "dock"];

/// The id the browser tile host registers the tile under (the older CHAT tile keeps `chat`).
pub const TILE_ID: &str = "chat-sdk";

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "chat";
/// The accent of the usual CHAT screen; the Look may move it a little for contrast (`UiCx::accent`).
pub const ACCENT: Color = iyakki_ui_sdk::themecolours::CHAT;

/// One line of key help for the header.
pub const HINT: &str = "Enter send · Esc back · tap Earlier, File, Tools or Model to change what the next message does";

/// Every key and tap, one per line (the help popup).
pub const HELP: [&str; 11] = [
    "Type · the message; Enter or Send sends it (Stop while the answer comes)",
    "Allow or Deny, or y and n · answer a question the assistant puts to you (only you decide: nothing is answered for you)",
    "Model · a list of the models set up in Settings, Models (the one in use is marked, the last row opens Settings, Models); Role · the same for the assistant's role; the choice goes with the next message and is kept",
    "Tools · all tools, only the ones that read, none, or the ones you name; the names are typed after the choice (a comma between them)",
    "File · name a file to go with the next message (at most three); No files takes them away again",
    "Copy · put the answer in your copy slot; Paste · put your copy slot at the end of the message",
    "New · start over; Earlier · your earlier conversations (type to filter them, Enter or a tap opens one)",
    "Up and Down, Page Up and Page Down · scroll the conversation while the message line has the keys; Newest goes back to the last line",
    "Ctrl+C copies the answer · Ctrl+V pastes · Ctrl+N a new chat · Ctrl+P the model · Ctrl+W the list of chats · Ctrl+D My documents (where the host has them)",
    "My documents · passages of your own documents that match the message go with it; Read aloud · the answer is read with your voice when it is finished (each only where this window can do it)",
    "Esc · back to the apps (in a name or file line: leave the line)",
];

// ---- action numbers (the chat view owns eight from its base, the list 72 from its base)
const A_NEW: u32 = 10;
const A_EARLIER: u32 = 11;
const A_COPY: u32 = 12;
const A_PASTE: u32 = 13;
const A_FILE: u32 = 14;
const A_NO_FILES: u32 = 15;
const A_TOOLS: u32 = 16;
const A_FILE_OK: u32 = 17;
const A_FILE_CANCEL: u32 = 18;
const A_NAMES_OK: u32 = 19;
const A_NAMES_CANCEL: u32 = 20;
const A_FILE_FIELD: u32 = 21;
const A_NAMES_FIELD: u32 = 22;
/// Chats: shown or hidden (and Hide in the list).
const A_CHATS: u32 = 23;
const A_DELETE: u32 = 24;
/// The My documents and Read aloud chips (shown only where the desk offers them).
const A_DOCS: u32 = 25;
const A_READ: u32 = 26;
/// The rows of the list of chats at the left: this number and the index of the earlier conversation.
const A_ROW_BASE: u32 = 100;
const CHAT_BASE: u32 = 200;
const LIST_BASE: u32 = 3000;

/// The longest line typed for a file or for tool names.
const MAX_LINE: usize = 300;
/// The longest sentence of a refusal shown on the screen.
const MAX_SAY: usize = 200;
/// The width of the list of chats at the left, in text sizes.
const SIDE_EM: f32 = 17.0;
/// The most characters of the title of a conversation.
const MAX_TITLE: usize = 80;
/// The ticks between two readings of an earlier conversation that is still running (about two seconds at the shell's heartbeat, like the older tile).
const FOLLOW_EVERY: u32 = 20;
/// The most earlier conversations listed.
const MAX_RUNS: usize = 40;
/// Smallest height of the conversation, in finger-high rows, below which the option lines are left out.
const MIN_ROWS: f32 = 5.0;

/// The refusal to send with no tool named in the "pick" mode (the words of the older tile).
pub const NAMES_FIRST: &str = "Type the names of the tools first (a comma between them), or choose another tools mode.";
/// The words when a fourth file is named.
pub const THREE_FILES: &str = "At most three files go with a message.";

/// The tools the app offers to its own assistant: one read tool and one asking tool for every switch on the screen. Starting over and opening an
/// earlier conversation are not offered: they replace the conversation the tool is called in.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("chat_choices", "List the models and the roles the person may choose between for the next message (ids and names, the one in use marked)", none, false),
        ToolSpec::new("chat_model_set", "Choose the model for the next message by its id (from chat_choices); it is kept for the next conversations too", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_role_set", "Choose the role of the assistant for the next message by its id (from chat_choices); it is kept for the next conversations too", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_options", "Say what goes with the next message: the tools mode (all, read, none or pick), the tool names and the files", none, false),
        ToolSpec::new("chat_earlier_list", "List the person's earlier conversations (id, how it ended, first words), newest first", none, false),
        ToolSpec::new(
            "chat_tools_mode_set",
            "Choose what the assistant may use in the next message: all, read (only the tools that read), none, or pick with the tool names",
            "{\"type\":\"object\",\"properties\":{\"mode\":{\"type\":\"string\",\"description\":\"all, read, none or pick\"},\"names\":{\"type\":\"string\",\"description\":\"for pick: tool names with a comma between them\"}},\"required\":[\"mode\"]}",
            true,
        ),
        ToolSpec::new("chat_attach", "Name a file of the person to go with the next message (at most three)", "{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}},\"required\":[\"path\"]}", true),
        ToolSpec::new("chat_attach_clear", "Take the named files away again", none, true),
        ToolSpec::new("chat_new", "Start a new conversation once this answer is finished (the conversation now on the screen is kept among the earlier ones)", none, true),
        ToolSpec::new("chat_earlier_open", "Read an earlier conversation again once this answer is finished (id from chat_earlier_list)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_earlier_delete", "Delete one of the person's earlier conversations (id from chat_earlier_list); the person is asked first", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_list_show", "Show or hide the list of chats at the left of the conversation (wide panes only)", "{\"type\":\"object\",\"properties\":{\"shown\":{\"type\":\"boolean\"}},\"required\":[\"shown\"]}", true),
        ToolSpec::new("chat_documents_set", "Turn My documents on or off: passages of the person's own documents that match a message go with it (only where this window offers it)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_read_aloud_set", "Turn Read aloud on or off: each finished answer is read with the person's voice (only where this window has a voice)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_switches", "Say which of My documents and Read aloud this window offers and whether each is on", none, false),
        ToolSpec::new("chat_copy_answer", "Put the assistant's answer in the person's copy slot", none, true),
        ToolSpec::new("chat_paste", "Put the person's copy slot at the end of the message being typed", none, true),
    ]
}

fn config(name: &str, choice: &(Option<String>, Option<String>)) -> SessionConfig {
    SessionConfig { conversation: name.to_string(), title: "Chat".into(), tools: tool_specs(), model: choice.0.clone(), role: choice.1.clone(), ..Default::default() }
}

/// The view of the app's `n`th conversation, over a conversation port of its own.
fn view_of(desk: &mut dyn ChatDeskPort, n: u32) -> ChatView {
    let name = desk.conversation(n);
    let choice = desk.choice();
    let mut chat = ChatView::new(desk.assistant(&name), config(&name, &choice), CHAT_BASE);
    chat.focused = true;
    chat
}

/// The lines of a conversation read again (`you: ...`, `asks: ...`, the answer) as the transcript: the person's words, a question as a note, and the
/// answer's lines together as one reply.
pub fn entries_of(lines: &[String]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut reply: Vec<&str> = Vec::new();
    let flush = |out: &mut Vec<Entry>, reply: &mut Vec<&str>| {
        if !reply.is_empty() {
            out.push(Entry::Assistant(reply.join("\n")));
            reply.clear();
        }
    };
    for l in lines {
        if let Some(t) = l.strip_prefix("you: ") {
            flush(&mut out, &mut reply);
            out.push(Entry::User(t.to_string()));
        } else if l.starts_with("asks: ") {
            flush(&mut out, &mut reply);
            out.push(Entry::Note(l.clone()));
        } else {
            reply.push(l.trim_end());
        }
    }
    flush(&mut out, &mut reply);
    out
}

fn say(s: &str) -> String {
    s.chars().take(MAX_SAY).collect()
}

pub struct ChatApp {
    desk: Box<dyn ChatDeskPort>,
    chat: ChatView,
    /// The number of the conversation (its name for the port); a new conversation takes the next one.
    n: u32,
    tools: ToolsMode,
    names: Vec<String>,
    names_input: String,
    names_focus: bool,
    attach: Vec<String>,
    attach_input: String,
    attach_focus: bool,
    error: String,
    copied: bool,
    /// How an earlier conversation that was opened ended (its status word); empty for a live one.
    opened: String,
    /// The earlier conversations while they are shown.
    earlier: Option<Vec<RunRow>>,
    /// The chooser of the model or the role while it is shown (it uses the same list as the earlier conversations).
    picker: Option<Picker>,
    /// The shell is asked to open another app (Settings, Models): taken once after an event.
    request: Option<(String, String)>,
    list: ListView,
    /// The card was showing at the last look (the message line gets the keys back once it is answered).
    was_asked: bool,
    /// A change of conversation a tool asked for: it replaces the conversation the tool was called in, so it waits until that answer is over.
    later: Option<Later>,
    /// The list of chats at the left is shown (a wide pane only).
    chats_shown: bool,
    /// The earlier conversations the list at the left shows, and whether they are read again from the port at the next frame.
    recent: Vec<RunRow>,
    recent_stale: bool,
    /// The id of the earlier conversation on the screen (what Delete chat deletes); `None` for a new one.
    current: Option<String>,
    /// Delete chat was pressed once: the next press deletes.
    confirm_delete: bool,
    /// The answer was coming at the last heartbeat (the list of chats is read again when it is over).
    was_busy: bool,
    /// The switches the desk offers, and which of them are on.
    offered: Vec<&'static str>,
    docs_on: bool,
    read_on: bool,
    /// The earlier conversation on the screen is still running: it is read again every [`FOLLOW_EVERY`] ticks until it ends.
    follow: Option<String>,
    follow_ticks: u32,
    /// The date the desk said it is (seconds since 1970), for the age of a conversation in the list; 0 when it does not say.
    now: u64,
    /// How many entries of the transcript Read aloud has already looked at (an answer that is new is read once).
    read_seen: usize,
    /// The conversation is opened at the next heartbeat ([`ChatApp::deferred`]).
    open_pending: bool,
}

/// The chooser of the model (`models`) or the role: the ids of its rows (the row after them, in the models chooser, opens Settings, Models).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Picker {
    models: bool,
    ids: Vec<String>,
}

/// The id of the last row of the models chooser: Settings, Models.
const SETTINGS_ROW: &str = "settings";
/// The page the shell opens for that row (the classic Settings app, its Models page).
pub const SETTINGS_APP: &str = "settings-classic";
pub const SETTINGS_MODELS: &str = "tab:models";

/// What a tool asked to happen once the answer it is part of is finished.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Later {
    New,
    Open(String),
}

impl ChatApp {
    pub fn new(desk: Box<dyn ChatDeskPort>) -> ChatApp {
        let mut a = ChatApp::build(desk);
        a.chat.open();
        a
    }

    /// The app over a desk whose conversation is opened at the first heartbeat, not now (a tile makes its module before it may call the core).
    pub fn deferred(desk: Box<dyn ChatDeskPort>) -> ChatApp {
        let mut a = ChatApp::build(desk);
        a.open_pending = true;
        a
    }

    /// What the app shows before the shell has given it the core's port: an empty conversation, nothing opened.
    pub fn empty() -> ChatApp {
        ChatApp::build(Box::new(MemChatDesk::new()))
    }

    fn build(mut desk: Box<dyn ChatDeskPort>) -> ChatApp {
        let chat = view_of(&mut *desk, 1);
        let offered = desk.offers();
        let docs_on = offered.contains(&SWITCH_DOCUMENTS) && desk.switch_on(SWITCH_DOCUMENTS);
        let read_on = offered.contains(&SWITCH_READ_ALOUD) && desk.switch_on(SWITCH_READ_ALOUD);
        ChatApp {
            desk,
            chat,
            n: 1,
            tools: ToolsMode::All,
            names: Vec::new(),
            names_input: String::new(),
            names_focus: false,
            attach: Vec::new(),
            attach_input: String::new(),
            attach_focus: false,
            error: String::new(),
            copied: false,
            opened: String::new(),
            earlier: None,
            picker: None,
            request: None,
            list: ListView::new(LIST_BASE, Select::Single),
            was_asked: false,
            later: None,
            chats_shown: true,
            recent: Vec::new(),
            recent_stale: true,
            current: None,
            confirm_delete: false,
            was_busy: false,
            offered,
            docs_on,
            read_on,
            follow: None,
            follow_ticks: 0,
            now: 0,
            read_seen: 0,
            open_pending: false,
        }
    }

    // ---- what a test or a host may ask
    pub fn tools(&self) -> ToolsMode {
        self.tools
    }
    pub fn names(&self) -> &[String] {
        &self.names
    }
    pub fn attached(&self) -> &[String] {
        &self.attach
    }
    pub fn error(&self) -> &str {
        &self.error
    }
    pub fn input(&self) -> &str {
        &self.chat.input
    }
    pub fn chat(&self) -> &ChatView {
        &self.chat
    }
    pub fn chat_mut(&mut self) -> &mut ChatView {
        &mut self.chat
    }
    pub fn earlier_open(&self) -> bool {
        self.earlier.is_some()
    }
    pub fn copied(&self) -> bool {
        self.copied
    }
    pub fn names_focused(&self) -> bool {
        self.names_focus
    }
    pub fn attach_focused(&self) -> bool {
        self.attach_focus
    }
    /// The word in the header: what the conversation is doing now, or how an opened earlier one ended.
    pub fn status_word(&self) -> String {
        if self.chat.busy() {
            "running".into()
        } else if !self.opened.is_empty() {
            self.opened.clone()
        } else if self.chat.error().is_some() {
            "failed".into()
        } else if self.answer_text().is_empty() {
            String::new()
        } else {
            "completed".into()
        }
    }
    /// The assistant's words of the conversation on the screen (not the person's own, not a question).
    pub fn answer_text(&self) -> String {
        self.chat.entries.iter().filter_map(|e| if let Entry::Assistant(t) = e { Some(t.trim_end()) } else { None }).collect::<Vec<_>>().join("\n")
    }
    /// The words the model line says: the model the next message goes to.
    pub fn transcript(&self) -> Vec<String> {
        self.chat.transcript()
    }

    // ---- the switches (the screen and the chat tools both use these)

    /// Start over: a conversation of a new name, the person's files and refusals cleared (the tools mode stays).
    pub fn new_conversation(&mut self) {
        self.n += 1;
        self.chat = view_of(&mut *self.desk, self.n);
        self.chat.open();
        self.attach.clear();
        self.attach_focus = false;
        self.error.clear();
        self.copied = false;
        self.opened.clear();
        self.earlier = None;
        self.picker = None;
        self.was_asked = false;
        self.current = None;
        self.confirm_delete = false;
        self.recent_stale = true;
        self.follow = None;
        self.stop_reading();
        self.read_seen = 0;
    }

    /// Show the earlier conversations, or close the list when it is open.
    pub fn toggle_earlier(&mut self) {
        if self.earlier.is_some() {
            self.earlier = None;
            return;
        }
        self.picker = None;
        match self.desk.runs() {
            Ok(rows) => {
                self.error.clear();
                let rows: Vec<RunRow> = rows.into_iter().take(MAX_RUNS).collect();
                self.list.set_items(rows.iter().enumerate().map(|(i, r)| Item::new(&i.to_string(), &r.prompt).with_detail(&r.status)).collect());
                self.list.set_filter("");
                self.earlier = Some(rows);
            }
            Err(e) => self.error = say(&e.sentence()),
        }
    }

    /// Read an earlier conversation again (row `i` of the list); it is shown as it was and the next message starts a new one.
    pub fn open_earlier(&mut self, i: usize) {
        let Some(row) = self.earlier.as_ref().and_then(|r| r.get(i)).cloned() else { return };
        match self.desk.open_run(&row.id) {
            Ok(lines) => {
                self.n += 1;
                self.chat = view_of(&mut *self.desk, self.n);
                self.chat.open();
                self.chat.entries = entries_of(&lines);
                self.mark_read();
                self.current = Some(row.id.clone());
                self.confirm_delete = false;
                self.opened = if row.status.is_empty() { "earlier".into() } else { row.status.clone() };
                self.follow = (row.status == "running").then(|| row.id.clone());
                self.follow_ticks = 0;
                self.earlier = None;
                self.attach.clear();
                self.copied = false;
                self.error.clear();
                self.was_asked = false;
            }
            Err(e) => self.error = say(&e.sentence()),
        }
    }

    /// The chooser of the model (`true`) or the role is open.
    pub fn chooser_open(&self) -> Option<bool> {
        self.picker.as_ref().map(|p| p.models)
    }

    /// Open the chooser of the model (`true`) or the role, or close it when that one is open. The rows are the choices the core gives (the models of
    /// Settings, Models; the roles), the one in use is marked; the models chooser has one more row that asks the shell for Settings, Models.
    pub fn open_chooser(&mut self, models: bool) {
        if self.picker.as_ref().is_some_and(|p| p.models == models) {
            self.picker = None;
            return;
        }
        if self.chat.busy() {
            self.error = say("Choose when the answer is finished: the choice goes with the next message.");
            return;
        }
        let (choices, at) = self.chat.choices(models);
        if choices.is_empty() {
            self.error = say(if models { "No models are offered here. Open Settings, Models to add one." } else { "No roles are offered here." });
            return;
        }
        self.error.clear();
        self.earlier = None;
        let mut items: Vec<Item> = choices.iter().enumerate().map(|(i, c)| Item::new(&i.to_string(), &c.label).with_detail(if i == at { "in use" } else { "" })).collect();
        if models {
            items.push(Item::new(SETTINGS_ROW, "Add or change models: Settings, Models"));
        }
        self.list.set_items(items);
        self.list.set_filter("");
        self.picker = Some(Picker { models, ids: choices.into_iter().map(|c| c.id).collect() });
    }

    /// Row `id` of the chooser was used: choose that model or role for the next message and keep it, or ask for Settings, Models.
    fn pick_row(&mut self, id: &str) {
        let Some(p) = self.picker.take() else { return };
        if id == SETTINGS_ROW {
            self.request = Some((SETTINGS_APP.to_string(), SETTINGS_MODELS.to_string()));
            return;
        }
        if let Some(choice) = id.parse::<usize>().ok().and_then(|i| p.ids.get(i)) {
            let _ = self.choose_id(p.models, &choice.clone());
        }
    }

    /// Choose the model (`true`) or the role by its id for the next message, and keep the choice for the next conversations.
    pub fn choose_id(&mut self, models: bool, id: &str) -> Result<String, String> {
        let (list, _) = self.chat.choices(models);
        let Some(c) = list.iter().find(|c| c.id == id) else {
            let e = "That is not one of the choices (chat_choices lists them).".to_string();
            self.error = e.clone();
            return Err(e);
        };
        let label = c.label.clone();
        self.chat.choose(models, id);
        let (_, at) = self.chat.choices(models);
        if list.get(at).map(|c| c.id.as_str()) != Some(id) {
            let e = self.chat.error().map(say).unwrap_or_else(|| "The choice was not taken.".to_string());
            self.error = e.clone();
            return Err(e);
        }
        self.error.clear();
        let id_of = |models: bool, chat: &mut ChatView| {
            let (l, at) = chat.choices(models);
            (at > 0).then(|| l.get(at).map(|c| c.id.clone())).flatten()
        };
        let (m, r) = (id_of(true, &mut self.chat), id_of(false, &mut self.chat));
        self.desk.remember(m.as_deref(), r.as_deref());
        Ok(label)
    }

    /// A change of conversation is waiting for the end of the answer (a tool asked for it).
    pub fn change_waiting(&self) -> bool {
        self.later.is_some()
    }

    /// Read the earlier conversation named by its id again (the same as a tap on its row).
    pub fn open_earlier_id(&mut self, id: &str) -> Result<(), String> {
        let rows = self.desk.runs().map_err(|e| say(&e.sentence()))?;
        let Some(i) = rows.iter().take(MAX_RUNS).position(|r| r.id == id) else {
            return Err("There is no earlier conversation with that id.".into());
        };
        let had_list = self.earlier.is_some();
        self.earlier = Some(rows.into_iter().take(MAX_RUNS).collect());
        self.open_earlier(i);
        if self.earlier.is_some() || (!had_list && !self.error.is_empty()) {
            let e = std::mem::take(&mut self.error);
            self.earlier = None;
            return Err(e);
        }
        Ok(())
    }

    /// Do what a tool asked for, now that the answer is over.
    fn apply_later(&mut self) {
        if self.chat.busy() || self.chat.pending_approval().is_some() {
            return;
        }
        match self.later.take() {
            Some(Later::New) => self.new_conversation(),
            Some(Later::Open(id)) => {
                if let Err(e) = self.open_earlier_id(&id) {
                    self.error = e;
                }
            }
            None => {}
        }
    }

    /// Choose the tools mode; in the pick mode the names are asked for next (the screen shows the line, a tool gives them).
    pub fn set_tools(&mut self, mode: ToolsMode) {
        self.tools = mode;
        self.names_focus = mode == ToolsMode::Pick;
        if self.names_focus {
            self.names_input.clear();
        }
        self.attach_focus = false;
    }

    /// Keep the typed tool names (or the ones a tool gave).
    pub fn keep_names(&mut self, text: &str) {
        self.names = tool_names_of(text);
        self.names_input = self.names.join(", ");
        self.names_focus = false;
    }

    /// Name a file for the next message. Refuses a fourth.
    pub fn attach_file(&mut self, path: &str) -> Result<(), String> {
        let p = path.trim().to_string();
        if self.attach.len() >= MAX_ATTACH {
            self.error = THREE_FILES.into();
            return Err(THREE_FILES.into());
        }
        if !p.is_empty() && !self.attach.contains(&p) {
            self.attach.push(p);
        }
        Ok(())
    }

    pub fn clear_files(&mut self) {
        self.attach.clear();
    }

    /// Put the answer in the person's copy slot. `Ok(false)` when there is nothing to copy; a refusal is one red line (and the `Err`) and loses nothing.
    pub fn copy_answer(&mut self) -> Result<bool, String> {
        let t = self.answer_text();
        if t.trim().is_empty() {
            return Ok(false);
        }
        match self.desk.copy(&t) {
            Ok(()) => {
                self.copied = true;
                self.error.clear();
                Ok(true)
            }
            Err(e) => {
                self.error = say(&e.sentence());
                Err(self.error.clone())
            }
        }
    }

    /// The person's copy slot goes at the end of the message; controls become spaces, an empty slot is said.
    pub fn paste_into_message(&mut self) -> Result<(), String> {
        match self.desk.paste() {
            Ok(t) if t.is_empty() => {
                self.error = "The clipboard is empty.".into();
                Err(self.error.clone())
            }
            Ok(t) => {
                for c in t.chars().map(|c| if c.is_control() { ' ' } else { c }) {
                    if self.chat.input.chars().count() < MAX_INPUT {
                        self.chat.input.push(c);
                    }
                }
                self.error.clear();
                Ok(())
            }
            Err(e) => {
                self.error = say(&e.sentence());
                Err(self.error.clone())
            }
        }
    }

    /// What goes with the next message.
    pub fn options(&self) -> SendOptions {
        SendOptions { tools: self.tools, names: self.names.clone(), attach: self.attach.clone(), documents: self.docs_on, question: self.chat.input.trim().to_string() }
    }

    /// Just before a message goes: the pick mode needs names, and the port is told what goes with it. False: do not send, the reason is on the screen.
    fn before_send(&mut self) -> bool {
        if self.chat.input.trim().is_empty() || self.chat.busy() {
            return true;
        }
        if self.tools == ToolsMode::Pick && self.names.is_empty() {
            self.error = NAMES_FIRST.into();
            return false;
        }
        if let Err(e) = self.desk.prepare(&self.options()) {
            self.error = say(&e.sentence());
            return false;
        }
        true
    }

    /// Just after the keys or a tap went to the chat view: a message that went (the line was full and is empty now; a refusal puts the text back)
    /// takes its files with it.
    fn after_send(&mut self, had_text: bool) {
        if had_text && self.chat.input.is_empty() {
            self.stop_reading();
            self.attach.clear();
            self.copied = false;
            self.error.clear();
            self.opened.clear();
        }
    }

    fn send_through_view(&mut self, f: impl FnOnce(&mut ChatView)) {
        if !self.before_send() {
            return;
        }
        let had_text = !self.chat.input.is_empty();
        f(&mut self.chat);
        self.after_send(had_text);
    }

    // ---- My documents, Read aloud (only where the desk offers them: no chip, no tool answer for what cannot work)

    /// Which switches this window offers.
    pub fn offered(&self) -> &[&'static str] {
        &self.offered
    }

    pub fn documents_on(&self) -> bool {
        self.docs_on
    }

    pub fn read_aloud_on(&self) -> bool {
        self.read_on
    }

    /// Turn My documents (`SWITCH_DOCUMENTS`) or Read aloud on or off and keep it through the desk. A refusal is one red line (and the `Err`) and nothing changes.
    pub fn set_switch(&mut self, id: &'static str, on: bool) -> Result<(), String> {
        if !self.offered.contains(&id) {
            let e = "This window cannot do that.".to_string();
            self.error = e.clone();
            return Err(e);
        }
        if let Err(e) = self.desk.set_switch(id, on) {
            self.error = say(&e.sentence());
            return Err(self.error.clone());
        }
        self.error.clear();
        if id == SWITCH_DOCUMENTS {
            self.docs_on = on;
        } else {
            self.read_on = on;
            if !on {
                self.stop_reading();
            }
        }
        Ok(())
    }

    /// Stop what is being read aloud.
    fn stop_reading(&mut self) {
        if let Some(v) = self.desk.voice() {
            v.read_stop();
        }
    }

    /// Read the last answer aloud with the first reading voice, when Read aloud is on. The voice port judges the person's right, says when the text would
    /// leave this machine (then nothing is read and the person is told where to agree) and writes the audit line.
    fn read_last_answer(&mut self) {
        let Some(text) = self.chat.entries.iter().rev().find_map(|e| if let Entry::Assistant(t) = e { Some(t.clone()) } else { None }) else { return };
        let outcome: Result<(), String> = match self.desk.voice() {
            None => Err("This window has no voice to read with.".into()),
            Some(v) => {
                if !v.allowed() {
                    Err("Your account may not use the voice.".into())
                } else if let Err(e) = v.sound_output() {
                    Err(e)
                } else {
                    match v.voices().into_iter().next() {
                        None => Err("No reading voice is set up yet (open VOICE).".into()),
                        Some(voice) => match v.consent(&voice.id) {
                            Some(c) => Err(format!("The voice {} sends the text to {}: agree to that in VOICE first.", voice.label, c.server)),
                            None => v.read_start(&text, &voice.id, 1.0, 0).map(|_| ()),
                        },
                    }
                }
            }
        };
        if let Err(e) = outcome {
            self.error = say(&e);
        }
    }

    /// Read the answer that finished since the last look, when Read aloud is on. What was already on the screen (an earlier conversation read again) is not read.
    fn read_new_answer(&mut self) {
        if self.chat.busy() {
            return;
        }
        let n = self.chat.entries.len();
        if self.read_on && n > self.read_seen && matches!(self.chat.entries.last(), Some(Entry::Assistant(_))) {
            self.read_last_answer();
        }
        self.read_seen = n;
    }

    /// The transcript was replaced (a new chat, an earlier one read again): what is on it now is not new.
    fn mark_read(&mut self) {
        self.read_seen = self.chat.entries.len();
    }

    /// Read an earlier conversation that is still running again, and note how it ended once it has.
    fn follow_run(&mut self) {
        let Some(id) = self.follow.clone() else { return };
        self.follow_ticks += 1;
        if self.follow_ticks < FOLLOW_EVERY {
            return;
        }
        self.follow_ticks = 0;
        if let Ok(lines) = self.desk.open_run(&id) {
            let now = entries_of(&lines);
            if now != self.chat.entries {
                self.chat.entries = now;
                self.mark_read();
            }
        }
        if let Ok(rows) = self.desk.runs() {
            match rows.iter().find(|r| r.id == id) {
                Some(r) if r.status == "running" => {}
                Some(r) => {
                    self.opened = if r.status.is_empty() { "earlier".into() } else { r.status.clone() };
                    self.follow = None;
                    self.recent_stale = true;
                }
                None => self.follow = None,
            }
        }
    }

    /// Ctrl and a letter, as the CHAT screen has them. True: the chord was used.
    fn chord(&mut self, k: UiKey, m: Mods) -> bool {
        if !m.ctrl || m.alt {
            return false;
        }
        let UiKey::Char(c) = k else { return false };
        match c.to_ascii_lowercase() {
            'c' => {
                let _ = self.copy_answer();
            }
            'v' => {
                let _ = self.paste_into_message();
                self.chat.focused = true;
            }
            'n' => self.new_conversation(),
            'p' => self.open_chooser(true),
            'w' => self.chats_shown = !self.chats_shown,
            'd' if self.offered.contains(&SWITCH_DOCUMENTS) => {
                let on = !self.docs_on;
                let _ = self.set_switch(SWITCH_DOCUMENTS, on);
            }
            _ => return false,
        }
        true
    }

    // ---- the tools the assistant may call
    fn run_tool(&mut self, inv: &ToolInvocation) -> Result<String, String> {
        let args = Args::parse(&inv.args)?;
        match inv.tool.as_str() {
            "chat_choices" => {
                let line = |models: bool, chat: &mut ChatView| {
                    let (l, at) = chat.choices(models);
                    l.iter().enumerate().map(|(i, c)| format!("{}: {}{}", c.id, c.label, if i == at { " (in use)" } else { "" })).collect::<Vec<_>>().join("\n")
                };
                let (m, r) = (line(true, &mut self.chat), line(false, &mut self.chat));
                Ok(format!("models:\n{m}\nroles:\n{r}"))
            }
            "chat_model_set" => {
                let id = args.str("id").ok_or("an id is needed (see chat_choices)")?.to_string();
                self.choose_id(true, &id).map(|l| format!("The next message goes to {l}."))
            }
            "chat_role_set" => {
                let id = args.str("id").ok_or("an id is needed (see chat_choices)")?.to_string();
                self.choose_id(false, &id).map(|l| format!("The next message uses the role {l}."))
            }
            "chat_options" => Ok(format!(
                "tools: {}; names: {}; files: {}",
                self.tools.word(),
                if self.names.is_empty() { "(none)".to_string() } else { self.names.join(", ") },
                if self.attach.is_empty() { "(none)".to_string() } else { self.attach.join(", ") }
            )),
            "chat_earlier_list" => match self.desk.runs() {
                Ok(rows) if rows.is_empty() => Ok("No earlier conversations.".into()),
                Ok(rows) => {
                    let now = self.desk.now();
                    Ok(rows.iter().take(MAX_RUNS).map(|r| format!("{}: {}: {}{}", r.id, r.status, r.prompt, detail_of(r, now))).collect::<Vec<_>>().join("\n"))
                }
                Err(e) => Err(e.sentence()),
            },
            "chat_tools_mode_set" => {
                let mode = args.str("mode").and_then(ToolsMode::from_word).ok_or("the mode is all, read, none or pick")?;
                let names = tool_names_of(args.str("names").unwrap_or(""));
                if mode == ToolsMode::Pick && names.is_empty() {
                    return Err(NAMES_FIRST.into());
                }
                self.set_tools(mode);
                if mode == ToolsMode::Pick {
                    self.keep_names(&names.join(","));
                }
                Ok(format!("The next message may use: {}.", if mode == ToolsMode::Pick { self.names.join(", ") } else { mode.word().to_string() }))
            }
            "chat_attach" => {
                let p = args.str("path").ok_or("a path is needed")?;
                self.attach_file(p)?;
                Ok(format!("Files for the next message: {}.", self.attach.join(", ")))
            }
            "chat_attach_clear" => {
                self.clear_files();
                Ok("No files go with the next message.".into())
            }
            "chat_new" => {
                self.later = Some(Later::New);
                Ok("A new conversation starts when this answer is finished.".into())
            }
            "chat_earlier_open" => {
                let id = args.str("id").ok_or("an id is needed (see chat_earlier_list)")?.to_string();
                let rows = self.desk.runs().map_err(|e| e.sentence())?;
                if !rows.iter().take(MAX_RUNS).any(|r| r.id == id) {
                    return Err("There is no earlier conversation with that id.".into());
                }
                self.later = Some(Later::Open(id));
                Ok("That conversation is shown when this answer is finished.".into())
            }
            "chat_earlier_delete" => {
                let id = args.str("id").ok_or("an id is needed (see chat_earlier_list)")?.to_string();
                let rows = self.desk.runs().map_err(|e| e.sentence())?;
                if !rows.iter().take(MAX_RUNS).any(|r| r.id == id) {
                    return Err("There is no earlier conversation with that id.".into());
                }
                self.desk.delete_run(&id).map_err(|e| e.sentence())?;
                self.recent_stale = true;
                if self.current.as_deref() == Some(id.as_str()) {
                    self.later = Some(Later::New);
                }
                Ok("That conversation is deleted.".into())
            }
            "chat_list_show" => {
                self.chats_shown = args.bool("shown").ok_or("shown is true or false")?;
                Ok(format!("The list of chats is {}.", if self.chats_shown { "shown" } else { "hidden" }))
            }
            "chat_documents_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_switch(SWITCH_DOCUMENTS, on)?;
                Ok(format!("My documents is {}.", if on { "on: passages of your documents that match a message go with it" } else { "off" }))
            }
            "chat_read_aloud_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_switch(SWITCH_READ_ALOUD, on)?;
                Ok(format!("Read aloud is {}.", if on { "on: each finished answer is read with your voice" } else { "off" }))
            }
            "chat_switches" => Ok(format!(
                "My documents: {}; Read aloud: {}",
                if self.offered.contains(&SWITCH_DOCUMENTS) { if self.docs_on { "on" } else { "off" } } else { "not offered in this window" },
                if self.offered.contains(&SWITCH_READ_ALOUD) { if self.read_on { "on" } else { "off" } } else { "not offered in this window" }
            )),
            "chat_copy_answer" => {
                match self.copy_answer()? {
                    true => Ok("The answer is in the copy slot.".into()),
                    false => Err("There is no answer to copy yet.".into()),
                }
            }
            "chat_paste" => {
                self.paste_into_message()?;
                Ok("The copy slot is in the message.".into())
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }

    fn serve_tools(&mut self, calls: Vec<ToolInvocation>) {
        for inv in calls {
            let r = self.run_tool(&inv);
            self.chat.answer(&inv, r);
        }
    }

    /// The message line gets the keys back once a question was answered.
    fn settle(&mut self) {
        let asked = self.chat.pending_approval().is_some();
        if self.was_asked && !asked && !self.names_focus && !self.attach_focus && self.earlier.is_none() && self.picker.is_none() {
            self.chat.focused = true;
        }
        self.was_asked = asked;
    }

    fn type_into(buf: &mut String, t: &str) {
        for c in t.chars().filter(|c| !c.is_control()) {
            if buf.chars().count() < MAX_LINE {
                buf.push(c);
            }
        }
    }

    fn line_key(buf: &mut String, k: UiKey) {
        match k {
            UiKey::Char(c) if !c.is_control() => {
                if buf.chars().count() < MAX_LINE {
                    buf.push(c);
                }
            }
            UiKey::Backspace => {
                buf.pop();
            }
            _ => {}
        }
    }

    fn names_key(&mut self, k: UiKey) {
        match k {
            UiKey::Esc => {
                self.names_focus = false;
                self.names_input = self.names.join(", ");
            }
            UiKey::Enter => {
                let t = self.names_input.clone();
                self.keep_names(&t);
            }
            k => Self::line_key(&mut self.names_input, k),
        }
    }

    fn attach_commit(&mut self) {
        let p = std::mem::take(&mut self.attach_input);
        self.attach_focus = false;
        let _ = self.attach_file(&p);
    }

    fn attach_key(&mut self, k: UiKey) {
        match k {
            UiKey::Esc => {
                self.attach_focus = false;
                self.attach_input.clear();
            }
            UiKey::Enter => self.attach_commit(),
            k => Self::line_key(&mut self.attach_input, k),
        }
    }

    fn action(&mut self, a: u32) {
        match a {
            A_NEW => self.new_conversation(),
            A_EARLIER => {
                if !self.chat.busy() || self.earlier.is_some() {
                    self.toggle_earlier();
                }
            }
            A_COPY => {
                let _ = self.copy_answer();
            }
            A_PASTE => {
                let _ = self.paste_into_message();
                self.chat.focused = true;
            }
            A_FILE => {
                self.attach_focus = true;
                self.names_focus = false;
            }
            A_NO_FILES => self.clear_files(),
            A_TOOLS => {
                let next = self.tools.next();
                self.set_tools(next);
            }
            A_FILE_OK => self.attach_commit(),
            A_FILE_CANCEL => {
                self.attach_focus = false;
                self.attach_input.clear();
            }
            A_NAMES_OK => {
                let t = self.names_input.clone();
                self.keep_names(&t);
            }
            A_NAMES_CANCEL => {
                self.names_focus = false;
                self.names_input = self.names.join(", ");
            }
            A_CHATS => self.chats_shown = !self.chats_shown,
            A_DELETE => self.delete_chat(),
            A_DOCS => {
                let on = !self.docs_on;
                let _ = self.set_switch(SWITCH_DOCUMENTS, on);
            }
            A_READ => {
                let on = !self.read_on;
                let _ = self.set_switch(SWITCH_READ_ALOUD, on);
            }
            a if (A_ROW_BASE..CHAT_BASE).contains(&a) => self.open_recent((a - A_ROW_BASE) as usize),
            A_FILE_FIELD => {
                self.attach_focus = true;
                self.names_focus = false;
            }
            A_NAMES_FIELD => {
                self.names_focus = true;
                self.attach_focus = false;
            }
            _ => {}
        }
    }

    /// Delete chat: the first press asks (the chip says so), the second deletes the earlier conversation on the screen and starts a new one.
    pub fn delete_chat(&mut self) {
        let Some(id) = self.current.clone() else { return };
        if !self.confirm_delete {
            self.confirm_delete = true;
            return;
        }
        self.confirm_delete = false;
        match self.desk.delete_run(&id) {
            Ok(()) => self.new_conversation(),
            Err(e) => self.error = say(&e.sentence()),
        }
    }

    /// Read the earlier conversation of row `i` of the list at the left again.
    fn open_recent(&mut self, i: usize) {
        let had_list = self.earlier.is_some();
        self.earlier = Some(self.recent.clone());
        self.open_earlier(i);
        if self.earlier.is_some() && !had_list {
            self.earlier = None;
        }
    }

    /// Read the list of chats at the left again from the port at the next frame.
    pub fn reload_chats(&mut self) {
        self.recent_stale = true;
    }

    /// Whether the list of chats at the left is shown (on a pane wide enough for it).
    pub fn chats_shown(&self) -> bool {
        self.chats_shown
    }

    /// Whether the next press of Delete chat deletes.
    pub fn delete_waiting(&self) -> bool {
        self.confirm_delete
    }

    fn sub_focus(&self) -> bool {
        self.names_focus || self.attach_focus
    }
}

impl UiApp for ChatApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Chat".into()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn wants_hover(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.sub_focus() || self.earlier.is_some() || self.picker.is_some() || self.chat.wants_keyboard()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => {
                if std::mem::take(&mut self.open_pending) {
                    self.chat.open();
                }
                let calls = self.chat.tick();
                self.serve_tools(calls);
                self.apply_later();
                self.settle();
                if self.was_busy && !self.chat.busy() {
                    self.recent_stale = true;
                }
                self.was_busy = self.chat.busy();
                self.read_new_answer();
                self.follow_run();
            }
            UiEvent::KeyMod(k, m) => {
                if self.names_focus || self.attach_focus {
                    // a chord inside a line being typed is not a command
                } else if !self.chord(*k, *m) && !m.ctrl && !m.alt {
                    // Shift with a named key is that key
                    return self.event(&UiEvent::Key(*k), _cx);
                }
                self.settle();
            }
            UiEvent::Key(k) => {
                if self.names_focus {
                    self.names_key(*k);
                } else if self.attach_focus {
                    self.attach_key(*k);
                } else if self.picker.is_some() {
                    match k {
                        // Esc clears the filter first, and closes the chooser when the filter is empty
                        UiKey::Esc if self.list.pick.filter().is_empty() => self.picker = None,
                        k => {
                            self.list.key(*k);
                            if let Some(id) = self.list.take_activated() {
                                self.pick_row(&id);
                            }
                        }
                    }
                } else if self.earlier.is_some() {
                    match k {
                        // Esc clears the filter first, and closes the list when the filter is empty
                        UiKey::Esc if self.list.pick.filter().is_empty() => self.earlier = None,
                        k => {
                            self.list.key(*k);
                            if let Some(id) = self.list.take_activated() {
                                if let Ok(i) = id.parse::<usize>() {
                                    self.open_earlier(i);
                                }
                            }
                        }
                    }
                } else if *k == UiKey::Esc && self.confirm_delete {
                    self.confirm_delete = false;
                } else if *k == UiKey::Esc {
                    return Flow::Back;
                } else if *k == UiKey::Enter && self.chat.focused {
                    self.send_through_view(|c| {
                        c.key(UiKey::Enter);
                    });
                } else if !self.chat.key(*k) {
                    match k {
                        UiKey::PageUp => self.chat.scroll_page(true),
                        UiKey::PageDown => self.chat.scroll_page(false),
                        _ => {}
                    }
                }
                self.settle();
            }
            UiEvent::Text(t) => {
                if self.names_focus {
                    Self::type_into(&mut self.names_input, t);
                } else if self.attach_focus {
                    Self::type_into(&mut self.attach_input, t);
                } else if self.earlier.is_some() || self.picker.is_some() {
                    self.list.text(t);
                } else {
                    self.chat.text(t);
                }
            }
            UiEvent::Wheel(d) => {
                if self.earlier.is_some() || self.picker.is_some() {
                    self.list.wheel(*d);
                } else {
                    self.chat.wheel(*d);
                }
            }
            UiEvent::Action(a) => {
                let a = *a;
                if self.list.owns(a) {
                    self.list.action(a);
                    if let Some(id) = self.list.take_activated() {
                        if self.picker.is_some() {
                            self.pick_row(&id);
                        } else if let Ok(i) = id.parse::<usize>() {
                            self.open_earlier(i);
                        }
                    }
                } else if self.chat.owns(a) {
                    let (model_a, role_a) = self.chat.chooser_actions();
                    if a == model_a || a == role_a {
                        self.open_chooser(a == model_a);
                    } else if a == self.chat.send_action() {
                        self.send_through_view(|c| {
                            c.action(a);
                        });
                    } else {
                        self.chat.action(a);
                    }
                } else {
                    self.action(a);
                }
                self.settle();
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        self.chat.reserve_right = cx.corner_reserve;
        self.chat.page = true;
        self.chat.paste_action = Some(A_PASTE);
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.min_target();
        let small = m.size(TypeRole::Caption);

        // ---- the list of chats at the left, as the CHAT screen has it (only where there is room for it: a wide pane)
        let wide = w >= MEDIUM_BELOW;
        let side_w = if wide && self.chats_shown { m.em(SIDE_EM).min(w * 0.3) } else { 0.0 };
        if side_w > 0.0 {
            self.sidebar(c, &th, &m, Rect::new(0.0, 0.0, side_w, h), cx);
        }
        let main = Rect::new(side_w, 0.0, w - side_w, h);
        let area = main.inset(md);
        let mut y = area.y;

        // ---- the header: the title of the conversation, and the chips at its right (under it when they do not fit beside it)
        let body = m.size(TypeRole::Title);
        let title = self.title_words();
        let mut chips: Vec<ButtonSpec> = Vec::new();
        let tools_label = format!("Tools: {}", self.tools.word());
        let (copy_label, earlier_label) = (if self.copied { "Copied" } else { "Copy" }, if self.earlier.is_some() { "Close" } else { "Earlier" });
        let delete_label = if self.confirm_delete { "Delete this chat?" } else { "Delete chat" };
        let mut specs: Vec<(String, u32, bool, bool, bool)> = Vec::new(); // label, action, on, danger, enabled
        if self.earlier.is_none() {
            if !self.chat.busy() && !self.answer_text().trim().is_empty() {
                specs.push((copy_label.into(), A_COPY, false, false, true));
            }
            specs.push(("File".into(), A_FILE, self.attach_focus, false, true));
            if !self.attach.is_empty() {
                specs.push(("No files".into(), A_NO_FILES, false, false, true));
            }
            specs.push((tools_label.clone(), A_TOOLS, self.tools != ToolsMode::All, false, true));
            if self.offered.contains(&SWITCH_DOCUMENTS) {
                specs.push((format!("My documents: {}", if self.docs_on { "on" } else { "off" }), A_DOCS, self.docs_on, false, true));
            }
            if self.offered.contains(&SWITCH_READ_ALOUD) {
                specs.push((format!("Read aloud: {}", if self.read_on { "on" } else { "off" }), A_READ, self.read_on, false, true));
            }
        }
        if !self.chat.busy() || self.earlier.is_some() {
            specs.push((earlier_label.into(), A_EARLIER, self.earlier.is_some(), false, true));
        }
        specs.push(("New chat".into(), A_NEW, true, false, true));
        specs.push((delete_label.into(), A_DELETE, false, true, self.current.is_some()));
        if wide {
            specs.push((if self.chats_shown { "Chats: shown" } else { "Chats: hidden" }.into(), A_CHATS, false, false, true));
        }
        for (label, action, on, danger, enabled) in &specs {
            let mut b = ButtonSpec { variant: Some(if *on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(label, *action, *on) };
            b.danger = *danger;
            b.enabled = *enabled;
            if *danger && *enabled {
                b.variant = Some(ButtonVariant::Filled);
            }
            chips.push(b);
        }
        let widths: Vec<f32> = chips.iter().map(|b| widgets::button_width(c, &m, b.label)).collect();
        let total: f32 = widths.iter().map(|x| x + xs).sum::<f32>() - xs;
        let title_w = c.measure(body, &title, TextStyle::Bold);
        let row_h = t.max(m.leading(body));
        let beside = total + md + title_w.min(area.w * 0.3) <= area.w;
        if beside {
            let ts = fit(c, body, &title, TextStyle::Bold, (area.w - total - md).max(0.0));
            c.text(area.x, y + (row_h - m.leading(body)).max(0.0) / 2.0, body, th.text, &ts, TextStyle::Bold);
            let mut x = area.right() - total;
            for (b, bw) in chips.iter().zip(&widths) {
                widgets::button_with(c, &th, &m, Rect::new(x, y, *bw, t), b);
                x += bw + xs;
            }
            y += row_h + sm;
        } else {
            let ts = fit(c, body, &title, TextStyle::Bold, area.w);
            c.text(area.x, y, body, th.text, &ts, TextStyle::Bold);
            y += m.leading(body) + xs;
            let end = widgets::button_flow(c, &th, &m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)), &chips);
            y = end.bottom + sm;
        }
        // the conversation says how an opened earlier one ended
        let status = self.status_word();
        if !status.is_empty() && self.earlier.is_none() {
            let col = if status == "failed" { th.err } else { th.muted };
            let s = fit(c, small, &status, TextStyle::Regular, area.w);
            c.text(area.x, y, small, col, &s, TextStyle::Regular);
            y += m.leading(small) + xs;
        }

        // a refusal of the desk, one red line
        if !self.error.is_empty() {
            let s = fit(c, small, &self.error, TextStyle::Regular, area.w);
            c.text(area.x, y, small, th.err, &s, TextStyle::Regular);
            y += m.leading(small) + xs;
        }

        let rest = |y: f32| Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        let enough = |y: f32, need: f32| rest(y).h - need >= MIN_ROWS * t;

        // the line being typed for tool names or a file, or what is chosen now
        if self.earlier.is_none() {
            if self.names_focus && enough(y, t + t + sm) {
                widgets::field(c, &th, &m, Rect::new(area.x, y, area.w, t), "Tool names, a comma between them", &self.names_input, true, A_NAMES_FIELD);
                y += t + sm;
                y += flow(c, &th, &m, area, y, &[("Use these tools".to_string(), A_NAMES_OK, true), ("Cancel tool names".to_string(), A_NAMES_CANCEL, false)]) + sm;
            } else if self.attach_focus && enough(y, t + t + sm) {
                widgets::field(c, &th, &m, Rect::new(area.x, y, area.w, t), "File to send with the message", &self.attach_input, true, A_FILE_FIELD);
                y += t + sm;
                y += flow(c, &th, &m, area, y, &[("Add this file".to_string(), A_FILE_OK, true), ("Cancel file".to_string(), A_FILE_CANCEL, false)]) + sm;
            } else {
                if self.tools == ToolsMode::Pick && enough(y, m.leading(small)) {
                    let line = format!("only: {}", if self.names.is_empty() { "(none named)".to_string() } else { self.names.join(", ") });
                    let s = fit(c, small, &line, TextStyle::Regular, area.w);
                    c.text(area.x, y, small, th.muted, &s, TextStyle::Regular);
                    y += m.leading(small) + xs;
                }
                if !self.attach.is_empty() && enough(y, m.leading(small)) {
                    let line = format!("with: {}", self.attach.join(", "));
                    let s = fit(c, small, &line, TextStyle::Regular, area.w);
                    c.text(area.x, y, small, th.muted, &s, TextStyle::Regular);
                    y += m.leading(small) + xs;
                }
            }
        }

        let pane = rest(y);
        if let Some(p) = &self.picker {
            let heading = if p.models { "Choose the model for the next message" } else { "Choose the role for the next message" };
            let s = fit(c, small, &format!("{heading} · Enter or a tap chooses · Esc closes"), TextStyle::Regular, area.w);
            c.text(pane.x, pane.y, small, th.muted, &s, TextStyle::Regular);
            let below = m.leading(small) + xs;
            self.list.draw(c, &th, &m, Rect::new(pane.x, pane.y + below, pane.w, (pane.h - below).max(0.0)));
            return;
        }
        match &self.earlier {
            Some(rows) if rows.is_empty() => {
                widgets::panel(c, &th, &m, pane);
                let s = fit(c, m.size(TypeRole::Body), "No earlier conversations.", TextStyle::Regular, (pane.w - 2.0 * md).max(0.0));
                c.text(pane.x + md, pane.y + md, m.size(TypeRole::Body), th.dim, &s, TextStyle::Regular);
            }
            Some(_) => self.list.draw(c, &th, &m, pane),
            None => self.chat.draw(c, &th, &m, pane),
        }
    }
}

impl ChatApp {
    /// What the conversation is called: the first words of the person's first message, or `New chat`.
    fn title_words(&self) -> String {
        self.chat.entries.iter().find_map(|e| if let Entry::User(t) = e { Some(t.chars().take(MAX_TITLE).collect::<String>()) } else { None }).unwrap_or_else(|| "New chat".to_string())
    }

    /// The list of chats at the left: its heading and Hide, `+ New chat`, then this conversation and the person's earlier ones, a tap on one reads
    /// it again.
    fn sidebar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, cx: &UiCx) {
        if self.recent_stale {
            self.recent_stale = false;
            self.recent = self.desk.runs().map(|v| v.into_iter().take(MAX_RUNS).collect()).unwrap_or_default();
            self.now = self.desk.now();
        }
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.min_target();
        c.rect(r, th.well);
        let inner = r.inset(md);
        let cap = m.size(TypeRole::Caption);
        c.text(inner.x, inner.y + ((t - cap) / 2.0).max(0.0), cap, th.muted, "CHATS", TextStyle::Bold);
        let hide_w = widgets::button_width(c, m, "Hide");
        widgets::button_with(c, th, m, Rect::new(inner.right() - hide_w, inner.y, hide_w, t), &ButtonSpec { variant: Some(ButtonVariant::Text), ..ButtonSpec::new("Hide", A_CHATS, false) });
        let mut y = inner.y + t + sm;
        let nw = widgets::button_width(c, m, "+ New chat").min(inner.w);
        widgets::button(c, th, m, Rect::new(inner.x, y, nw, t), "+ New chat", A_NEW, true);
        y += t + md;
        let body = m.size(TypeRole::Body);
        let rh = m.leading(body) + m.leading(cap) + 2.0 * sm;
        // this conversation first (it is not saved until it has been asked something), then the earlier ones
        let current_detail = if self.chat.entries.is_empty() { "not saved yet".to_string() } else { let s = self.status_word(); if s.is_empty() { "this chat".into() } else { s } };
        let mut rows: Vec<(u32, String, String, bool)> = vec![(0, self.title_words(), current_detail, true)];
        // the conversation being had is recorded as a run once it is asked: it is the first row already, not listed twice
        let mut live_seen = self.current.is_some() || self.chat.entries.is_empty();
        let live_words = self.title_words();
        for (i, run) in self.recent.iter().enumerate() {
            if self.current.as_deref() == Some(run.id.as_str()) {
                continue;
            }
            if !live_seen && run.prompt.chars().take(MAX_TITLE).collect::<String>() == live_words {
                live_seen = true;
                continue;
            }
            rows.push((A_ROW_BASE + i as u32, run.prompt.clone(), format!("{}{}", run.status, detail_of(run, self.now)), false));
        }
        for (action, title, detail, current) in rows {
            if y + rh > r.bottom() - md {
                break;
            }
            let rr = Rect::new(inner.x, y, inner.w, rh);
            let fill = if current {
                th.card_sel
            } else if action != 0 && cx.hovering(action) {
                th.card_hover
            } else {
                th.card
            };
            let rad = widgets::surface(c, th, m, rr, fill, Radius::Sm, false);
            if current {
                c.rect(Rect::new(rr.x, rr.y + rad, m.line(Line::Thick), (rr.h - 2.0 * rad).max(0.0)), th.accent);
            }
            let tw = (rr.w - 2.0 * md).max(0.0);
            let ts = fit(c, body, &title, TextStyle::Bold, tw);
            c.text(rr.x + md, rr.y + sm, body, th.text, &ts, TextStyle::Bold);
            let ds = fit(c, cap, &detail, TextStyle::Regular, tw);
            c.text(rr.x + md, rr.y + sm + m.leading(body), cap, th.muted, &ds, TextStyle::Regular);
            if action != 0 {
                c.hit(rr, Hit { action, name: title.clone(), role: Role::ListItem, ..Default::default() });
            }
            y += rh + xs;
        }
    }
}

/// What the list says about an earlier conversation besides how it ended: how long ago it began and how many tool calls it made (nothing for what the host
/// does not know).
fn detail_of(r: &RunRow, now: u64) -> String {
    let mut s = String::new();
    let age = r.age(now);
    if !age.is_empty() {
        s.push_str(" \u{b7} ");
        s.push_str(&age);
    }
    if r.calls > 0 {
        s.push_str(&format!(" \u{b7} {} tool call{}", r.calls, if r.calls == 1 { "" } else { "s" }));
    }
    s
}

/// Lay the buttons out from left to right at the width the widget needs for each label (the toolbar of the SDK, `widgets::button_flow`), onto more
/// lines when they do not fit, from `y`: no label is ever cut at a normal size. A button that is on is filled; the others are tonal. Returns the height used.
fn flow(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, items: &[(String, u32, bool)]) -> f32 {
    let specs: Vec<ButtonSpec> = items
        .iter()
        .map(|(label, action, on)| ButtonSpec { variant: Some(if *on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(label, *action, *on) })
        .collect();
    let end = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)), &specs);
    (end.bottom - y).max(0.0)
}

#[cfg(test)]
mod tests;
