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

use std::cell::RefCell;
use std::rc::Rc;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::{SessionConfig, ToolSpec};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::chatdesk::{COMPRESS_PRIVACY, tool_names_of, ApprovalMode, ChatDeskPort, MemChatDesk, RunRow, SendOptions, ToolsMode, MAX_ATTACH, SWITCH_AGENT, SWITCH_APPROVALS, SWITCH_COMPRESS, SWITCH_DICTATE, SWITCH_DOCUMENTS, SWITCH_EDIT, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::dictation::Dictating;
use iyakki_ui_sdk::chatview::{wrap, ChatView, Entry, ToolInvocation, MAX_INPUT};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::jobsview::JobsView;
use iyakki_ui_sdk::phone::PhonePort;
use iyakki_ui_sdk::phoneview::PhoneView;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::picker::{Picker as StrategyPicker, PickerEvent};
use iyakki_ui_sdk::toast::Kind as ToastKind;
use iyakki_ui_sdk::assistant::KEYLESS_GROUP;
use iyakki_ui_sdk::modelpicker::{ModelPicker, Pick};
use iyakki_ui_sdk::runlog::RunLogPort;
use iyakki_ui_sdk::size::{Metrics, TypeRole, MEDIUM_BELOW};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::treeview::{Node, TreeView};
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
/// F-SDK-8301: `dictation` is named so the probe `dictation.available` reaches the core, which says no in words while a browser page has no microphone door (no Dictate chip is drawn).
pub const TILE_CAPS: [&str; 11] = ["assistant", "runs.list", "runs.get", "clipboard.copy", "clipboard.paste", "home", "app", "dictation", "rag.passages", "voice", "dock"];

/// The id the browser tile host registers the tile under (the older CHAT tile keeps `chat`).
pub const TILE_ID: &str = "chat-sdk";

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "chat";
/// The accent of the usual CHAT screen; the Look may move it a little for contrast (`UiCx::accent`).
pub const ACCENT: Color = iyakki_ui_sdk::themecolours::CHAT;

/// One line of key help for the header.
pub const HINT: &str = "Enter send · Esc back";

/// Every key and tap, one per line (the help popup).
pub const HELP: [&str; 12] = [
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
    "Approvals · Ask first, or Auto-approve safe for this session, or kept (a tool the policy always asks about still asks); Agent · the assistant may or may not use the machine's tools; Edit (Ctrl+E) · open a file of yours in the editor; Dictate · what you say goes into the message line (each only where this window can do it)",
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
/// The Approvals, Agent, Edit and Dictate chips (shown only where the desk offers them).
const A_APPROVALS: u32 = 27;
const A_AGENT: u32 = 28;
const A_EDIT: u32 = 29;
const A_DICT: u32 = 30;
/// KI-31001: the microphone in the message field (the same switch as the Dictate chip and the tool `chat_dictate`).
const A_MIC: u32 = 31;
/// F-SDK-7490: the Cancel button of the role chooser (the model chooser is the SDK's own widget).
const A_PICK_CANCEL: u32 = 36;
/// F-SDK-7490: the chips' words, and the text each one puts in the list's filter (empty: everything). A chip is a filter word, nothing more; to take
/// the chips away delete this table, the two constants and the chip row in `view`.
/// The badge beside the Approvals chip that names what is answered without asking (it does nothing when pressed; F-SDK-7501).
const A_BADGE: u32 = 37;
/// F-SDK-8302: the Compress switch; F-SDK-5701: Group by state or by day in the list of chats.
const A_COMPRESS: u32 = 38;
const A_GROUP: u32 = 39;
/// F-SDK-8902: the longest folder or tag name, the most tags on a chat, and the name of the group of chats that are in no folder.
const MAX_LABEL: usize = 24;
const MAX_TAGS: usize = 8;
const NO_FOLDER: &str = "No folder";
/// F-SDK-9303: the Jobs chip, and the base of the actions of the embedded `JobsView` (a range of 1000).
const A_JOBS: u32 = 40;
const JOBS_BASE: u32 = 7000;
/// F-NET-40: the phone screens a chat's "Add to my list" opens (`iyakki_ui_sdk::phoneview::ACTIONS` numbers from here).
const PHONE_BASE: u32 = 9000;
/// The strip takes this share of what is left of the pane and at most this many target heights.
const JOBS_SHARE: f32 = 0.4;
const JOBS_ROWS: f32 = 8.0;
/// F-SDK-8303: the Edit and Drop buttons of the pending messages (this number and the index of the message), the most that are drawn.
const PEND_EDIT_BASE: u32 = 4000;
const PEND_DROP_BASE: u32 = 4100;
const MAX_PEND_ROWS: usize = 8;
/// F-SDK-5700 and F-SDK-5701: the action numbers of the model chooser tree and of the tree of chats (each takes the `TreeView`'s own run of numbers).
const MODELS_TREE_BASE: u32 = 5000;
const CHATS_TREE_BASE: u32 = 6000;
/// F-SDK-5700: the ids of the tree's own rows (the others are the index of a model, `g/NAME` for a group and `signin/N` for a model that needs a sign in).
/// D-CHAT-PICK-1: the AI IDE chats check in the list of chats, and the base of the Strategy picker's actions (a run of `picker::ACTIONS`).
const A_IDE_CHATS: u32 = 41;
/// KI-37600: the small warning icon beside the `Not sent` chip (the sentence is in its tooltip and name, never drawn in a line).
const A_WARN: u32 = 42;
/// KI-50303: Cancel on the row of a pending group that is being shortened on a worker (`shorten`).
const A_SHORTEN_CANCEL: u32 = 43;
/// The width of the Strategy field, in text sizes.
const STRATEGY_EM: f32 = 11.0;
const STRATEGY_BASE: u32 = 8000;
/// The rows of the list of chats at the left: this number and the index of the earlier conversation.
const A_ROW_BASE: u32 = 100;
const CHAT_BASE: u32 = 200;
const LIST_BASE: u32 = 3000;

/// The longest line typed for a file or for tool names.
const MAX_LINE: usize = 300;
/// The longest sentence of a refusal shown on the screen.
const MAX_SAY: usize = 200;
/// The width of the list of chats at the left, in text sizes.
const SIDE_EM: f32 = 24.0;
/// The most characters of the title of a conversation.
const MAX_TITLE: usize = 80;

/// KI-40602: the title of a conversation from the words of its first turn: line breaks and runs of blanks become one space (a pending group joins its
/// messages with a blank line, which must not glue them), cut at [`MAX_TITLE`] characters.
fn title_of(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE).collect()
}
/// The ticks between two readings of an earlier conversation that is still running (about two seconds at the shell's heartbeat, like the older tile).
const FOLLOW_EVERY: u32 = 20;
/// F-SDK-7496: the ticks between two tries to send a pending group the core refused.
const PENDING_RETRY: u32 = 30;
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
        ToolSpec::new("chat_earlier_list", "List the person's earlier conversations (id, how it ended, first words), newest first; a filter narrows them by the words of the first line and how they ended", "{\"type\":\"object\",\"properties\":{\"filter\":{\"type\":\"string\"}}}", false),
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
        // D-CHAT-PICK-1: the list of chats shows the AI IDE's chats too, or only this app's (nothing is deleted either way)
        ToolSpec::new("chat_ide_chats_set", "Show the chats the AI IDE started in the list of chats too (on), or only the chats started here (off, the usual); nothing is deleted", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_documents_set", "Turn My documents on or off: passages of the person's own documents that match a message go with it (only where this window offers it)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_read_aloud_set", "Turn Read aloud on or off: each finished answer is read with the person's voice (only where this window has a voice)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_approvals_set", "Choose how the person's yes is given to a tool's card: ask (Ask first), session (Auto-approve safe until the session ends), kept (Auto-approve safe, kept for this person) or handsoff (trusted dev computer only: the workspace's chosen secrets, own namespace and files answer themselves, the rest asks). This tool always asks, in every mode", "{\"type\":\"object\",\"properties\":{\"mode\":{\"type\":\"string\",\"description\":\"ask, session, kept or handsoff\"}},\"required\":[\"mode\"]}", true),
        ToolSpec::new("chat_agent_set", "Turn the agent on or off for this window: on, the assistant may use the machine's tools (asking as always); off, it only talks (only where this window offers it)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        // F-SDK-3501: the agent line the host gives, read back (a free read; the switch itself is chat_agent_set)
        ToolSpec::new("chat_agent_status", "Say whether the agent is on for this window and who changes it, in the host's own words (only where this window says it); a free read", none, false),
        ToolSpec::new("chat_edit_open","Open a file of the person's in the editor (EDIT); the core's files rules decide whether it may be opened; the person is asked first", "{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}},\"required\":[\"path\"]}", true),
        ToolSpec::new("chat_dictate", "Turn dictation on or off: with it on, the microphone is open and the words the person says go into the message line (the person is asked first, every time; only where this window has a microphone)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_switches", "Say which of My documents, Read aloud, Approvals, Agent, Edit and Dictate this window offers and how each stands", none, false),
        // F-SDK-8305: what the assistant is doing, in the words of the status line (a free read)
        ToolSpec::new("chat_status", "Say what the assistant is doing now (Idle, Thinking, Waiting for you, Stopped) and how many messages wait to be sent", none, false),
        ToolSpec::new("chat_compress_set", "Turn prompt compression on or off: with it on, the pending messages are shortened by a small model before they are sent, the text before and after is shown, and the text goes to that model (the person is asked first; only where this window can do it)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
        ToolSpec::new("chat_pending", "List the messages that could not be sent yet and wait together (number and words, oldest first)", none, false),
        ToolSpec::new("chat_pending_drop", "Drop one pending message by its number (from chat_pending) before the group is sent; the person is asked first", "{\"type\":\"object\",\"properties\":{\"index\":{\"type\":\"integer\"}},\"required\":[\"index\"]}", true),
        ToolSpec::new("chat_copy_answer", "Put the assistant's answer in the person's copy slot", none, true),
        ToolSpec::new("chat_paste", "Put the person's copy slot at the end of the message being typed", none, true),
        ToolSpec::new("chat_earlier_label", "Give one of the person's earlier conversations a folder and tags (id from chat_earlier_list; an empty folder and no tags take the labels off); the person is asked first", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"folder\":{\"type\":\"string\"},\"tags\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_jobs", "List the person's detached jobs (id, name, state); only where the window has the jobs strip", none, false),
        ToolSpec::new("chat_job_stop", "Stop a running detached job by its id (from chat_jobs); the person is asked first", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("chat_search", "Find words in this conversation (case ignored): says how many entries hold them and shows the first lines; the search bar opens with the words so the person sees the matches", "{\"type\":\"object\",\"properties\":{\"query\":{\"type\":\"string\"}},\"required\":[\"query\"]}", false),
        // F-ASK-1: the assistant's typed question (buttons, rows, a list): read what waits, and answer it as the person would (for a dev client and automation; the model is blocked on its own question, so it cannot answer for the person)
        ToolSpec::new("chat_question", "Say which question the assistant is asking the person now (its words, how it is answered and the options with their ids), or that none waits; a free read", none, false),
        ToolSpec::new("chat_question_answer", "Answer the question the assistant waits on, as the person would by pressing: `ids` the option ids (a comma between them; yes or no for a yes or no question), or `text` the person's own words where the question takes them, or `skip` true. A refusal says why; nothing is sent then", "{\"type\":\"object\",\"properties\":{\"ids\":{\"type\":\"string\"},\"text\":{\"type\":\"string\"},\"skip\":{\"type\":\"boolean\"}}}", false),
    ]
}

fn config(name: &str, choice: &(Option<String>, Option<String>)) -> SessionConfig {
    SessionConfig { conversation: name.to_string(), title: "Chat".into(), tools: tool_specs(), model: choice.0.clone(), role: choice.1.clone(), ..Default::default() }
}

/// The view of the app's `n`th conversation, over a conversation port of its own.
fn view_of(desk: &mut dyn ChatDeskPort, n: u32, gate: &Rc<RefCell<Gate>>) -> (ChatView, bool) {
    let name = desk.conversation(n);
    let choice = desk.choice();
    let mut chat = ChatView::new(desk.assistant(&name), config(&name, &choice), CHAT_BASE);
    // F-SDK-3505: the view owns the whole send. A desk that hands out a detached prepare closure gets it through the view's own `before_send` hook; the
    // options it sees are the app's, copied into the gate just before the key or tap goes to the view (`ChatApp::prime_send`), the words come from the view.
    // Whether a message can go now (the `ready` hook) and what a message that went lets go of (the `after_send` hook) are read from and left in the gate too,
    // so the app wraps nothing round the view's Send.
    let mut prepare = desk.prepare_hook();
    let hooked = prepare.is_some();
    let g = gate.clone();
    chat.set_before_send(Box::new(move |text: &str| match prepare.as_mut() {
        Some(p) => {
            let mut o = g.borrow().opts.clone();
            o.question = text.to_string();
            p(&o).map_err(|e| say(&e.sentence()))
        }
        None => Ok(()),
    }));
    let g = gate.clone();
    chat.set_ready_hook(Box::new(move || g.borrow().ready.clone()));
    let g = gate.clone();
    chat.set_after_send(Box::new(move || g.borrow_mut().sent = true));
    chat.focused = true;
    // F-SDK-8305: the one quiet line that says what the assistant is doing (the editor's assistant has it since F-SDK-7500)
    chat.status_line_shown = true;
    // F-SDK-624a: the Copy button of a code block and a pressed link of an answer go to the person's copy slot (this app opens no address)
    chat.copies_to_app = true;
    (chat, hooked)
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

/// F-SDK-3505: what the view's three send hooks read from the app and leave for it (they are closures of the view, so they cannot borrow the app): the options
/// that go with the next message, whether a message can go now, and that one went (the app lets go of its files at the next `settle`). To remove: this type,
/// `ChatApp::prime_send` and the three `set_*` calls in `view_of`.
struct Gate {
    opts: SendOptions,
    ready: Result<(), String>,
    sent: bool,
}

impl Default for Gate {
    fn default() -> Gate {
        Gate { opts: SendOptions::default(), ready: Ok(()), sent: false }
    }
}

pub struct ChatApp {
    desk: Box<dyn ChatDeskPort>,
    chat: ChatView,
    /// F-SDK-3505: what the view's send hooks read and leave (see [`Gate`]), and whether the desk gave the prepare hook (else `prepare` is called by `prime_send`).
    gate: Rc<RefCell<Gate>>,
    hooked: bool,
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
    /// F-SDK-8300: what a host that asks the editor itself said it will do (a muted line under the red one); empty when nothing was asked.
    edit_note: String,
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
    /// The approval mode and the agent switch (F-SDK-3500, F-SDK-3501), kept through the desk.
    approvals: ApprovalMode,
    agent_on: bool,
    /// F-SDK-3501: the agent line the host gives (one line, said and never changed here); `None` when the host does not say.
    agent_line: Option<String>,
    /// The line for a file is for the editor (F-SDK-3502), not for the next message.
    file_for_edit: bool,
    /// The microphone is open and what it hears goes into the message line (F-SDK-3503).
    dictating: bool,
    /// The earlier conversation on the screen is still running: it is read again every [`FOLLOW_EVERY`] ticks until it ends.
    follow: Option<String>,
    follow_ticks: u32,
    /// The date the desk said it is (seconds since 1970), for the age of a conversation in the list; 0 when it does not say.
    now: u64,
    /// How many entries of the transcript Read aloud has already looked at (an answer that is new is read once).
    read_seen: usize,
    /// The conversation is opened at the next heartbeat ([`ChatApp::deferred`]).
    open_pending: bool,
    /// F-SDK-7496: heartbeats to wait before the pending group is tried again after a refusal.
    pending_wait: u32,
    /// KI-50303 (owner 2026-12-20): the shortening of the pending group runs here, off the thread that draws; `shortening` is the group it was started for
    /// (the messages as written). To remove: these two fields, `poll_shorten`, `after_shorten`, `A_SHORTEN_CANCEL` and the row in `view`.
    shorten: iyakki_ui_sdk::jobs::Job<String>,
    shortening: Option<Vec<String>>,
    /// F-SDK-8302: the Compress switch (never on by itself, never read back from the desk).
    compress_on: bool,
    /// F-SDK-5700: the model chooser as a tree; F-SDK-5701: the list of chats as a tree, grouped by day or by state, and whether the filter field has the keys.
    mp: ModelPicker,
    ctree: TreeView,
    by_day: bool,
    /// F-SDK-8902: the third grouping, by the person's own folders (`by_day` is off then).
    by_folder: bool,
    filter_focus: bool,
    /// The groups of the chat tree that were opened once (a group the person folds stays folded; a new one starts open).
    groups_seen: Vec<String>,
    /// The id, title and detail of each row of the tree of chats (the row under the cursor is written out in full under the tree).
    chat_rows: Vec<(String, String, String)>,
    /// F-SDK-331, F-SDK-9303: the strip of the person's detached jobs (a host that gave a port), and whether it is shown. Not read while hidden.
    jobs: Option<JobsView>,
    jobs_on: bool,
    /// F-NET-40: the phone screens, given by the host; opened only by the number "Add to my list" hands over.
    phone: Option<PhoneView>,
    phone_open: bool,
    /// D-CHAT-PICK-1: the chats the AI IDE started are listed here too (off by default: the list is the chats started in this app).
    show_ide: bool,
    /// D-CHAT-PICK-1: the Strategy picker at the bottom (the same chooser the SDK's other apps use); its rows are the approval modes.
    strategy: StrategyPicker,
}

/// The chooser of the model (`models`) or the role: the ids of its rows (the row after them, in the models chooser, opens Settings, Models).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Picker {
    models: bool,
    ids: Vec<String>,
    /// The whole label of each choice (the full name and its details are drawn under the tree for the row under the cursor).
    labels: Vec<String>,
}

/// Lane CT1 (owner, on the Lenovo): the on/off switches of the header as checkboxes in rows from the left, each one hit target of its own action, with
/// the plain label. They wrap to a new row like the chips do, so no switch leaves the pane. Returns the bottom of the last row. HOW TO REMOVE: put the
/// switches back into `specs` as chips (the labels then said "on" or "off").
fn check_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, items: &[(&str, u32, bool)], xs: f32, t: f32) -> f32 {
    let (mut x, mut y) = (area.x, area.y);
    for (label, action, checked) in items {
        let w = widgets::check_width(c, m, label).min(area.w);
        if x > area.x + 0.5 && x + w > area.right() + 0.5 {
            x = area.x;
            y += t + xs;
        }
        widgets::check_with(c, th, m, Rect::new(x, y, w, t), &widgets::CheckSpec::new(label, *action, *checked));
        x += w + xs;
    }
    y + t
}

/// The id of the last row of the models chooser: Settings, Models.
/// The page the shell opens for that row (the classic Settings app, its Models page).
pub const SETTINGS_APP: &str = "settings-classic";
pub const SETTINGS_MODELS: &str = "tab:models";
/// The Settings page that signs an agent in (the chooser's Sign in action opens it).
pub const SETTINGS_AGENTS: &str = "tab:agents";

/// What a tool asked to happen once the answer it is part of is finished.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Later {
    New,
    Open(String),
}

impl ChatApp {
    pub fn new(desk: Box<dyn ChatDeskPort>) -> ChatApp {
        let mut a = ChatApp::build(desk, true);
        a.chat.open();
        a
    }

    /// The app over a desk whose conversation is opened at the first heartbeat, not now (a tile makes its module before it may call the core).
    pub fn deferred(desk: Box<dyn ChatDeskPort>) -> ChatApp {
        // nothing is asked of the host while the module is made: what the desk offers is read at the first heartbeat, with the conversation opening
        let mut a = ChatApp::build(desk, false);
        a.open_pending = true;
        a
    }

    /// What the app shows before the shell has given it the core's port: an empty conversation, nothing opened.
    pub fn empty() -> ChatApp {
        ChatApp::build(Box::new(MemChatDesk::new()), true)
    }

    /// What the desk offers and how each switch stands now: the offers, My documents, Read aloud, the approval mode and the agent.
    fn desk_state(desk: &mut dyn ChatDeskPort) -> (Vec<&'static str>, bool, bool, ApprovalMode, bool) {
        let offered = desk.offers();
        let docs_on = offered.contains(&SWITCH_DOCUMENTS) && desk.switch_on(SWITCH_DOCUMENTS);
        let read_on = offered.contains(&SWITCH_READ_ALOUD) && desk.switch_on(SWITCH_READ_ALOUD);
        let approvals = if offered.contains(&SWITCH_APPROVALS) { desk.approval_mode() } else { ApprovalMode::AskFirst };
        let agent_on = !offered.contains(&SWITCH_AGENT) || desk.switch_on(SWITCH_AGENT);
        (offered, docs_on, read_on, approvals, agent_on)
    }

    fn build(mut desk: Box<dyn ChatDeskPort>, ask_desk: bool) -> ChatApp {
        let gate = Rc::new(RefCell::new(Gate::default()));
        let (chat, hooked) = view_of(&mut *desk, 1, &gate);
        let (offered, docs_on, read_on, approvals, agent_on) = if ask_desk { ChatApp::desk_state(&mut *desk) } else { (Vec::new(), false, false, ApprovalMode::AskFirst, true) };
        let agent_line = if ask_desk && offered.contains(&SWITCH_AGENT) { desk.agent_line() } else { None };
        ChatApp {
            desk,
            chat,
            gate,
            hooked,
            n: 1,
            tools: ToolsMode::All,
            names: Vec::new(),
            names_input: String::new(),
            names_focus: false,
            attach: Vec::new(),
            attach_input: String::new(),
            attach_focus: false,
            error: String::new(),
            edit_note: String::new(),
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
            approvals,
            agent_on,
            agent_line,
            file_for_edit: false,
            dictating: false,
            follow: None,
            follow_ticks: 0,
            now: 0,
            read_seen: 0,
            open_pending: false,
            pending_wait: 0,
            shorten: iyakki_ui_sdk::jobs::Job::new(),
            shortening: None,
            compress_on: false,
            mp: {
                // D-CHAT-PICK-1: no heading and no hint line in the Chat (the chips and the list say what this is); the closing line stays
                let mut p = ModelPicker::new(MODELS_TREE_BASE);
                p.set_caller("chat", "this_session");
                p.configure(iyakki_ui_sdk::modelpickercfg::ModelPickerConfig::default().with_title("").with_search_hint(""));
                p
            },
            ctree: ChatApp::chats_tree(),
            by_day: false,
            by_folder: false,
            filter_focus: false,
            groups_seen: Vec::new(),
            chat_rows: Vec::new(),
            jobs: None,
            jobs_on: false,
            phone: None,
            phone_open: false,
            show_ide: false,
            strategy: ChatApp::strategy_picker(),
        }
    }

    /// D-CHAT-PICK-1: the Strategy picker: Manual (asks before actions), Auto (safe tools answer without asking, this session), Auto (kept) and, only where the
    /// computer is a trusted dev computer, Hands-off. The closed field shows the one in use. To remove: delete this method, the field and the bottom row of `view`.
    fn strategy_picker() -> StrategyPicker {
        let mut p = StrategyPicker::new(STRATEGY_BASE, "Strategy");
        p.dropdown = true;
        p.set_options(vec![Item::new(ApprovalMode::AskFirst.word(), "Manual"), Item::new(ApprovalMode::AutoSession.word(), "Auto"), Item::new(ApprovalMode::AutoKept.word(), "Auto (kept)")]);
        p.set_value(ApprovalMode::AskFirst.word());
        p
    }

    /// The words of an approval mode on the Strategy picker.
    pub fn strategy_word(mode: ApprovalMode) -> &'static str {
        match mode {
            ApprovalMode::AskFirst => "Manual",
            ApprovalMode::AutoSession => "Auto",
            ApprovalMode::AutoKept => "Auto (kept)",
            ApprovalMode::HandsOff => "Hands-off",
        }
    }

    /// D-CHAT-PICK-1: the chats of this app, and the AI IDE's only while the person asked for them: the one place the port's list is read for the screen.
    fn runs_listed(&mut self) -> iyakki_ui_sdk::chatdesk::DeskResult<Vec<RunRow>> {
        let show = self.show_ide;
        self.desk.runs().map(|v| v.into_iter().filter(|r| show || !r.is_ide()).collect())
    }

    /// D-CHAT-PICK-1: whether the AI IDE's chats are listed too.
    pub fn ide_chats_shown(&self) -> bool {
        self.show_ide
    }

    /// D-CHAT-PICK-1: list the AI IDE's chats too, or only this app's. Nothing is deleted either way.
    pub fn set_ide_chats(&mut self, on: bool) {
        self.show_ide = on;
        self.recent_stale = true;
        self.earlier = None;
    }

    /// D-CHAT-PICK-1: the Strategy picker's rows and value follow the desk (Hands-off appears only where the desk offers it).
    fn sync_strategy(&mut self) {
        let hands = self.offered.contains(&SWITCH_APPROVALS) && self.desk.hands_off_offered();
        let mut rows = vec![Item::new(ApprovalMode::AskFirst.word(), "Manual"), Item::new(ApprovalMode::AutoSession.word(), "Auto"), Item::new(ApprovalMode::AutoKept.word(), "Auto (kept)")];
        if hands || self.approvals == ApprovalMode::HandsOff {
            rows.push(Item::new(ApprovalMode::HandsOff.word(), "Hands-off"));
        }
        if !self.strategy.is_open() {
            if self.strategy.options().len() != rows.len() {
                self.strategy.set_options(rows);
            }
            self.strategy.set_value(self.approvals.word());
        }
    }

    /// D-CHAT-PICK-1: a row of the Strategy picker was chosen.
    fn strategy_chosen(&mut self, id: &str) {
        let mode = [ApprovalMode::AskFirst, ApprovalMode::AutoSession, ApprovalMode::AutoKept, ApprovalMode::HandsOff].into_iter().find(|m| m.word() == id);
        if let Some(m) = mode {
            // D-CHAT-PICK-1: what the mode answers by itself is said once, as a toast, when it is chosen (it was a badge line that stayed)
            if self.set_approvals(m).is_ok() {
                if let Some(b) = m.badge() {
                    self.chat.toast(b, ToastKind::Info);
                }
            }
        }
    }

    /// F-SDK-9303: give the app the Jobs strip: the host hands it the run-log port (the person's own detached jobs, asked of the core). The chip `Jobs` shows
    /// or hides it; while it is shown the jobs are read on the host's clock, while hidden the core is not asked. HOW TO REMOVE: delete this method, the chip,
    /// the two tools `chat_jobs` and `chat_job_stop`, the strip in `view` and the `jobs` fields.
    /// The job that shortens the pending group, given (its clock and its workers): what a test does.
    pub fn with_shorten_job(mut self, job: iyakki_ui_sdk::jobs::Job<String>) -> ChatApp {
        self.shorten = job;
        self
    }

    /// The pending group is being shortened on a worker now.
    pub fn is_shortening(&self) -> bool {
        self.shortening.is_some()
    }

    pub fn with_jobs(mut self, port: Box<dyn RunLogPort>) -> ChatApp {
        self.jobs = Some(JobsView::new(port, JOBS_BASE));
        self
    }

    /// F-NET-40: give the chat the phone screens (the host's `PhonePort`). "Add to my list" on a phone card then opens them on Add number with the number filled
    /// in; the person names it and answers the card. Without a port the chat only says where to add the number. HOW TO REMOVE: delete this method, the
    /// `phone` fields, the arm at the top of `event`, the line in the heartbeat and the one in `view`.
    pub fn with_phone(mut self, port: Box<dyn PhonePort>) -> ChatApp {
        self.phone = Some(PhoneView::new(port, PHONE_BASE).closable());
        self
    }

    /// F-SDK-7490o: give the model chooser's Manage models dialog its port (Install, Sign in, the models of Settings); without one the dialog is read only.
    pub fn set_manage_port(&mut self, port: Box<dyn iyakki_ui_sdk::modelmanage::ManagePort>) {
        self.mp.set_manage_port(port);
    }

    /// Whether the chooser's Manage models dialog has its port.
    pub fn has_manage_port(&self) -> bool {
        self.mp.has_manage_port()
    }

    /// The builder form of [`ChatApp::set_manage_port`].
    pub fn with_manage_port(mut self, port: Box<dyn iyakki_ui_sdk::modelmanage::ManagePort>) -> ChatApp {
        self.set_manage_port(port);
        self
    }

    /// The phone screens are open over the chat.
    pub fn phone_open(&self) -> bool {
        self.phone_open
    }

    /// The Jobs strip is shown.
    pub fn jobs_shown(&self) -> bool {
        self.jobs.is_some() && self.jobs_on
    }

    /// The job whose log is open in the strip, if any.
    pub fn jobs_open_log(&self) -> Option<&str> {
        self.jobs.as_ref().and_then(|j| j.open_log())
    }

    /// F-SDK-5701: the tree of chats, its filter field named for a screen reader.
    fn chats_tree() -> TreeView {
        let mut t = TreeView::new(CHATS_TREE_BASE, Select::Single);
        t.search_label = "Filter chats".into();
        t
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
    /// What the host said it will do after Edit (F-SDK-8300); empty when it said nothing or the shell handles the request.
    pub fn edit_note(&self) -> &str {
        &self.edit_note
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
    /// F-SDK-7496: the messages kept as pending (not sent yet), oldest first.
    pub fn pending(&self) -> Vec<String> {
        self.chat.pending.clone()
    }
    /// F-SDK-7496: drop pending message `i` (0 is the oldest) before it goes. A number nobody has is a sentence.
    pub fn drop_pending(&mut self, i: usize) -> Result<(), String> {
        if i >= self.chat.pending.len() {
            return Err(format!("There is no pending message {i}."));
        }
        self.chat.pending.remove(i);
        Ok(())
    }
    /// F-SDK-7496: take pending message `i` back into the message line to change it. The line must be empty: text being typed is never lost.
    pub fn edit_pending(&mut self, i: usize) -> Result<(), String> {
        if i >= self.chat.pending.len() {
            return Err(format!("There is no pending message {i}."));
        }
        if !self.chat.input.trim().is_empty() {
            return Err("Send or clear the message in the line first.".into());
        }
        self.chat.input = self.chat.pending.remove(i);
        self.chat.focused = true;
        Ok(())
    }
    /// F-SDK-7496: at a heartbeat, when the desk can take messages again, the pending group goes together as one turn. A refusal keeps the group and is
    /// tried again after [`PENDING_RETRY`] ticks (so a refusal is not repeated on every tick).
    fn release_pending(&mut self) {
        if self.shortening.is_some() {
            return self.poll_shorten();
        }
        if self.chat.pending.is_empty() || self.chat.busy() {
            return;
        }
        if self.pending_wait > 0 {
            self.pending_wait -= 1;
            return;
        }
        if self.desk.ready_to_send().is_err() {
            return;
        }
        let original = self.chat.pending.clone();
        let group = original.join("\n\n");
        let mut o = self.options();
        o.question = group.clone();
        if let Err(e) = self.desk.prepare(&o) {
            self.error = say(&e.sentence());
            self.pending_wait = PENDING_RETRY;
            return;
        }
        // F-SDK-8302: with the switch on the group is shortened by the desk's small model first; what was changed is shown beside the original, and a
        // shortener that cannot answer leaves the group as written (said in one line). To remove: delete this block, `compress_on` and the chip.
        let mut short = None;
        if self.compress_on && self.offered.contains(&SWITCH_COMPRESS) {
            // KI-50303: a desk that can shorten on another thread does; the heartbeat goes on and takes the answer when it is there
            if let Some(work) = self.desk.compress_job(&group) {
                self.shorten.start("Shortening your message", move |ctl| work(&|| ctl.cancelled()));
                self.shortening = Some(original);
                return;
            }
            short = Some(self.desk.compress(&group));
        }
        self.after_shorten(original, short);
    }

    /// The heartbeat while the group is being shortened: nothing waits; when the answer is there (and the chat can take a message) the group goes.
    fn poll_shorten(&mut self) {
        if self.shorten.poll_is_running() || self.chat.busy() {
            return;
        }
        let Some(original) = self.shortening.take() else { return };
        // a person's Cancel has no answer: the group goes as written, and says so
        let short = self.shorten.take().unwrap_or_else(|| Err("stopped".into()));
        // the person changed the group meanwhile (Edit, Drop, one more message): this shortening is of another text, the next heartbeat starts over
        if self.chat.pending != original {
            return;
        }
        self.after_shorten(original, Some(short));
    }

    /// Send the pending group: shortened when `short` has a text, as written otherwise (with a line why when the shortener could not).
    fn after_shorten(&mut self, original: Vec<String>, short: Option<Result<String, String>>) {
        let group = original.join("\n\n");
        let (mut shown, mut note) = (None, None);
        match short {
            Some(Ok(short)) if !short.trim().is_empty() && short != group => {
                self.chat.pending = vec![short.clone()];
                shown = Some((group.clone(), short));
            }
            Some(Ok(_)) | None => {}
            Some(Err(e)) => note = Some(format!("Not shortened: {}. Sent as written.", say(e.trim_end_matches('.')))),
        }
        if !self.chat.release_pending() {
            self.chat.pending = original;
            self.pending_wait = PENDING_RETRY;
        } else {
            if let Some((before, after)) = shown {
                self.chat.entries.push(Entry::Note(format!("Before: {before}")));
                self.chat.entries.push(Entry::Note(format!("After: {after}")));
            }
            if let Some(n) = note {
                self.chat.entries.push(Entry::Note(n));
            }
            self.let_go();
        }
    }
    /// The words the model line says: the model the next message goes to.
    pub fn transcript(&self) -> Vec<String> {
        self.chat.transcript()
    }

    // ---- the switches (the screen and the chat tools both use these)

    /// Start over: a conversation of a new name, the person's files and refusals cleared (the tools mode stays).
    pub fn new_conversation(&mut self) {
        // KI-37300: an agent chosen for one chat is not carried into the next one; it starts on the person's own model (Settings, Models) again.
        // A plain model the person picked stays their choice.
        if let (Some(m), r) = self.desk.choice() {
            if m.starts_with("ext/") {
                self.desk.remember(None, r.as_deref());
            }
        }
        self.n += 1;
        self.stop_dictation();
        (self.chat, self.hooked) = view_of(&mut *self.desk, self.n, &self.gate);
        self.chat.open();
        self.attach.clear();
        self.attach_focus = false;
        self.error.clear();
        self.copied = false;
        self.opened.clear();
        self.earlier = None;
        self.close_chooser();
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
        self.close_chooser();
        match self.runs_listed() {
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
                (self.chat, self.hooked) = view_of(&mut *self.desk, self.n, &self.gate);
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
            self.close_chooser();
            return;
        }
        if self.chat.busy() {
            self.error = say("Choose when the answer is finished: the choice goes with the next message.");
            return;
        }
        let (choices, at) = self.chat.choices(models);
        // Lane CT1: no model set up still opens the chooser (its one row asks for Settings, Models); no role at all says so
        if choices.is_empty() && !models {
            self.error = say("No roles are offered here.");
            return;
        }
        self.error.clear();
        self.earlier = None;
        if models {
            // D-MODEL-PICKER-ONE-SDK-1211: the chooser of the model is the SDK's one widget; this app only gives it the core's choices and takes the pick
            if !self.mp.open(&choices, at) {
                return;
            }
            self.picker = Some(Picker { models, ids: Vec::new(), labels: Vec::new() });
            return;
        }
        let labels: Vec<String> = choices.iter().map(|c| c.label.clone()).collect();
        let items: Vec<Item> = choices.iter().enumerate().map(|(i, c)| Item::new(&i.to_string(), &c.label).with_detail(if i == at { "in use" } else { "" })).collect();
        self.list.set_items(items);
        self.list.set_filter("");
        self.picker = Some(Picker { models, ids: choices.into_iter().map(|c| c.id).collect(), labels });
    }

    /// KI-3948: open the model chooser with the `Try without a key` group open and the cursor on its first model. When the core lists no free model any
    /// more, the chooser is not opened and a sentence says so (the button is never silent).
    fn open_free_group(&mut self) {
        let (choices, _) = self.chat.choices(true);
        if !choices.iter().any(|c| c.provider == KEYLESS_GROUP && !c.sign_in) {
            self.error = say("No free model is offered here.");
            return;
        }
        self.close_chooser();
        if self.mp.open_at_group(&choices, 0, "Settings model", true, KEYLESS_GROUP) {
            self.picker = Some(Picker { models: true, ids: Vec::new(), labels: Vec::new() });
        }
    }

    /// Close the chooser of the model or the role, whichever is open, choosing nothing.
    fn close_chooser(&mut self) {
        self.mp.close();
        self.picker = None;
    }

    /// The SDK chooser closed itself or gave a pick: choose that model for the next message and keep it, ask the shell for Settings, Models, or, for a row
    /// that needs a sign in, say so and open Settings, Agents. The chooser's own state decides whether the marker is still needed.
    fn after_mp(&mut self) {
        // F-SDK-7490o: something was set up in the Manage models dialog and the person came back: the core's models are asked for again
        if self.mp.take_refresh() && self.mp.is_open() {
            self.chat.reload_models();
            let (choices, at) = self.chat.choices(true);
            self.mp.open(&choices, at);
        }
        match self.mp.take_pick() {
            Some(Pick::Model(id) | Pick::Choice(id)) => {
                let _ = self.choose_id(true, &id);
            }
            Some(Pick::Settings) => self.request = Some((SETTINGS_APP.to_string(), SETTINGS_MODELS.to_string())),
            Some(Pick::Login(action)) if action == "manage:agents" => self.request = Some((SETTINGS_APP.to_string(), SETTINGS_AGENTS.to_string())),
            Some(Pick::Login(action)) => {
                let who = action.strip_prefix("signin:").unwrap_or("that agent").to_string();
                self.error = say(&format!("Sign in to {who} first: Settings, Agents is open. Then choose the model again."));
                self.request = Some((SETTINGS_APP.to_string(), SETTINGS_AGENTS.to_string()));
            }
            _ => {}
        }
        if !self.mp.is_open() && self.picker.as_ref().is_some_and(|p| p.models) {
            self.close_chooser();
        }
    }

    /// Row `id` of the role chooser was used: choose that role for the next message and keep it.
    fn pick_row(&mut self, id: &str) {
        let Some(p) = self.picker.take() else { return };
        if let Some(choice) = id.parse::<usize>().ok().and_then(|i| p.ids.get(i)) {
            let _ = self.choose_id(p.models, &choice.clone());
        }
    }

    /// F-SDK-9957: choose the agent account `account` (`claude-code` or `claude-code@work`) for the next message: the core lists it as the choice
    /// `ext/<account>/default` when it is installed, signed in and switched on. Nothing is sent. A name that is not an account, or an account the core does not
    /// list, is said in words and changes nothing.
    pub fn open_tale(&mut self, id: &str) {
        let well_formed = !id.is_empty() && id.len() <= 200 && !id.chars().any(|c| c.is_control() || c == ';');
        if !well_formed {
            return;
        }
        if std::mem::take(&mut self.open_pending) {
            (self.offered, self.docs_on, self.read_on, self.approvals, self.agent_on) = ChatApp::desk_state(&mut *self.desk);
            self.agent_line = if self.offered.contains(&SWITCH_AGENT) { self.desk.agent_line() } else { None };
            self.chat.open();
        }
        let note = format!("The person wants to change the Tales story with the id \"{id}\". Read it with tales_story_text (id), change its text with tales_revise (id, request), and draw its pictures with tales_pictures_make or tales_picture_redraw. Ask what should change if it is not clear.");
        self.chat.set_context(vec![iyakki_ui_sdk::assistant::ContextItem::new(iyakki_ui_sdk::assistant::ContextKind::Other, "Tales story", &note)]);
        self.chat.focused = true;
        self.chat.text("Change the story: ");
    }

    pub fn open_account(&mut self, account: &str) {
        let well_formed = !account.is_empty() && account.len() <= 64 && account.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '@'));
        if !well_formed || account.matches('@').count() > 1 {
            self.error = say("That is not the name of an agent account.");
            return;
        }
        if std::mem::take(&mut self.open_pending) {
            (self.offered, self.docs_on, self.read_on, self.approvals, self.agent_on) = ChatApp::desk_state(&mut *self.desk);
            self.agent_line = if self.offered.contains(&SWITCH_AGENT) { self.desk.agent_line() } else { None };
            self.chat.open();
        }
        let id = format!("ext/{account}/default");
        if self.chat.choices(true).0.iter().any(|c| c.id == id) {
            let _ = self.choose_id(true, &id);
        } else {
            self.error = say("That agent account is not one of the choices. Install it, sign in and switch it on in Settings, Agents.");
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
        let rows = self.runs_listed().map_err(|e| say(&e.sentence()))?;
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

    /// F-SDK-624a: what the answer's rich text reported: the code to copy, or the address of a link (copied, never opened). A refusal is one red line.
    fn settle_rich(&mut self) {
        let t = self.chat.take_copy().or_else(|| self.chat.take_link().map(|l| l.url));
        if let Some(t) = t {
            if let Err(e) = self.desk.copy(&t) {
                self.error = say(&e.sentence());
            }
        }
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
                // KI-32002: line breaks stay (a copied list was pasted as one run); the message line shows them as a pilcrow
                let t = t.replace("\r\n", "\n").replace('\r', "\n");
                for c in t.chars().map(|c| if c == '\n' { c } else if c.is_control() { ' ' } else { c }) {
                    if c == '\n' && self.chat.input.is_empty() {
                        continue;
                    }
                    if self.chat.input.chars().count() < MAX_INPUT {
                        self.chat.input.push(c);
                    }
                }
                while self.chat.input.ends_with('\n') {
                    self.chat.input.pop();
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

    /// F-SDK-3505: just before the key or the tap that sends goes to the chat view, tell its hooks what they read (nothing else is done here: the view holds a
    /// message that cannot go, asks the desk's closure, sends, and tells `settle` that a message went). The desk is asked whether a message can go now
    /// (F-SDK-7496: when it cannot, the view keeps the message as pending); the pick mode needs names; a desk with no prepare closure is told what goes with the
    /// message here. False: do not send, the reason is on the screen.
    fn prime_send(&mut self) -> bool {
        if self.chat.input.trim().is_empty() || self.chat.busy() {
            return true;
        }
        let ready = self.desk.ready_to_send();
        let waits = ready.is_err();
        self.gate.borrow_mut().ready = ready;
        if waits {
            // the view will keep it as pending: nothing else is asked of the desk now
            self.error.clear();
            return true;
        }
        if self.tools == ToolsMode::Pick && self.names.is_empty() {
            self.error = NAMES_FIRST.into();
            return false;
        }
        let options = self.options();
        if self.hooked {
            // the view calls the desk's closure itself, with these options and the words it is about to send
            self.gate.borrow_mut().opts = options;
            return true;
        }
        if let Err(e) = self.desk.prepare(&options) {
            self.error = say(&e.sentence());
            return false;
        }
        true
    }

    /// F-SDK-3505: a message went (the view said so through its after-send hook): its files, the reading of the last answer and the red line go with it.
    fn let_go_after_send(&mut self) {
        if std::mem::take(&mut self.gate.borrow_mut().sent) {
            self.let_go();
        }
    }

    /// What a message that went lets go of (also the pending group the app sent itself).
    fn let_go(&mut self) {
        self.stop_reading();
        self.attach.clear();
        self.copied = false;
        self.error.clear();
        self.opened.clear();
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
        // F-SDK-8302: the shortening switch is the app's own and is never kept: the desk is asked to shorten only while it is on
        if id == SWITCH_COMPRESS {
            self.compress_on = on;
            self.error.clear();
            return Ok(());
        }
        if let Err(e) = self.desk.set_switch(id, on) {
            self.error = say(&e.sentence());
            return Err(self.error.clone());
        }
        self.error.clear();
        if id == SWITCH_DOCUMENTS {
            self.docs_on = on;
        } else if id == SWITCH_AGENT {
            self.agent_on = on;
        } else {
            self.read_on = on;
            if !on {
                self.stop_reading();
            }
        }
        Ok(())
    }

    pub fn approvals(&self) -> ApprovalMode {
        self.approvals
    }

    pub fn agent_on(&self) -> bool {
        self.agent_on
    }

    /// F-SDK-3501: the agent line the host gives, `None` when it does not say.
    pub fn agent_line(&self) -> Option<&str> {
        self.agent_line.as_deref()
    }

    pub fn dictating(&self) -> bool {
        self.dictating
    }

    /// Choose how a tool's card is answered (F-SDK-3500). The core applies it and decides which asks may be skipped (a tool the policy always asks about
    /// still asks); a refusal is one red line and nothing changes.
    pub fn set_approvals(&mut self, mode: ApprovalMode) -> Result<(), String> {
        if !self.offered.contains(&SWITCH_APPROVALS) {
            let e = "This window cannot do that.".to_string();
            self.error = e.clone();
            return Err(e);
        }
        if let Err(e) = self.desk.set_approval_mode(mode) {
            self.error = say(&e.sentence());
            return Err(self.error.clone());
        }
        self.error.clear();
        self.approvals = mode;
        Ok(())
    }

    /// Ask the shell to open a file of the person's in the editor (F-SDK-3502): the request `("edit", "open:PATH")`. The shell hands it to the core's files
    /// rules; this app only checks that the path is a path.
    pub fn open_in_editor(&mut self, path: &str) -> Result<String, String> {
        let fail = |a: &mut ChatApp, e: &str| {
            a.error = e.to_string();
            Err(e.to_string())
        };
        if !self.offered.contains(&SWITCH_EDIT) {
            return fail(self, "This window cannot do that.");
        }
        let p = path.trim();
        if p.is_empty() {
            return fail(self, "Name the file to open in the editor.");
        }
        if p.chars().count() > MAX_LINE || p.chars().any(|c| c.is_control()) || p.split('/').any(|part| part == "..") {
            return fail(self, "That is not a file name the editor can open.");
        }
        self.error.clear();
        self.edit_note.clear();
        let item = format!("open:{p}");
        // F-SDK-8300: a host with a door of its own for this (the browser tile) answers here; the shell never sees the request then
        match self.desk.ask_app("edit", &item) {
            Some(Ok(said)) => self.edit_note = said,
            Some(Err(e)) => {
                self.error = say(&e.sentence());
                return Err(self.error.clone());
            }
            None => self.request = Some(("edit".to_string(), item)),
        }
        Ok(p.to_string())
    }

    /// Open the microphone: what is said goes into the message line as words (the core owns the microphone, judges the person's right and writes the audit
    /// line). A refusal is one red line and nothing listens.
    pub fn set_dictation(&mut self, on: bool) -> Result<(), String> {
        if !self.offered.contains(&SWITCH_DICTATE) {
            let e = "This window cannot do that.".to_string();
            self.error = e.clone();
            return Err(e);
        }
        let r = match self.desk.dictation() {
            None => Err("This window has no microphone to listen with.".to_string()),
            Some(d) => {
                if on {
                    d.start()
                } else {
                    d.stop();
                    Ok(())
                }
            }
        };
        match r {
            Ok(()) => {
                self.error.clear();
                self.dictating = on;
                if on {
                    self.chat.focused = true;
                }
                Ok(())
            }
            Err(e) => {
                self.error = say(&e);
                self.dictating = false;
                Err(self.error.clone())
            }
        }
    }

    fn stop_dictation(&mut self) {
        if self.dictating {
            if let Some(d) = self.desk.dictation() {
                d.stop();
            }
            self.dictating = false;
        }
    }

    /// The words heard since the last heartbeat go to the end of the message line (a space between); a port that stopped says why.
    fn take_dictation(&mut self) {
        if !self.dictating {
            return;
        }
        let Some(d) = self.desk.dictation() else { return };
        let words = d.words();
        let state = d.state();
        let words = words.trim();
        if !words.is_empty() {
            if !self.chat.input.is_empty() && !self.chat.input.ends_with(' ') {
                self.chat.input.push(' ');
            }
            let room = MAX_INPUT.saturating_sub(self.chat.input.chars().count());
            self.chat.input.extend(words.chars().filter(|c| !c.is_control()).take(room));
        }
        if let Dictating::Failed(why) = state {
            self.error = say(&why);
            self.dictating = false;
        } else if state == Dictating::Idle {
            self.dictating = false;
        }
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
        if let Ok(rows) = self.runs_listed() {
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
        // F-SDK-8903: while the model chooser is open Ctrl+1 to Ctrl+5 are the vendor chips (All, Claude, GPT, Gemini, Local), like a tap on the chip
        if self.picker.as_ref().is_some_and(|p| p.models) {
            let used = self.mp.key_mod(k, m);
            self.after_mp();
            return used;
        }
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
            'e' if self.offered.contains(&SWITCH_EDIT) => self.start_edit_line(),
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
            "chat_jobs" => {
                let v = self.jobs.as_mut().ok_or("This window has no jobs list.")?;
                v.refresh();
                if let Some(e) = v.status() {
                    return Err(e.to_string());
                }
                if v.jobs().is_empty() {
                    return Ok("No detached jobs.".into());
                }
                Ok(v.jobs().iter().map(|j| format!("{}: {} ({})", j.id, j.label, j.state.label())).collect::<Vec<_>>().join("\n"))
            }
            "chat_search" => {
                let q = args.str("query").map(str::trim).filter(|q| !q.is_empty()).ok_or("a query is needed (the words to find)")?.to_string();
                self.chat.search_for(&q);
                let hits = self.chat.search_entries(&q);
                if hits.is_empty() {
                    return Ok("No entries match.".into());
                }
                Ok(format!("{} matching entries:\n{}", hits.len(), hits.join("\n")))
            }
            "chat_job_stop" => {
                let id = args.str("id").ok_or("an id is needed (see chat_jobs)")?.to_string();
                let v = self.jobs.as_mut().ok_or("This window has no jobs list.")?;
                v.refresh();
                v.stop(&id)
            }
            "chat_options" => Ok(format!(
                "tools: {}; names: {}; files: {}",
                self.tools.word(),
                if self.names.is_empty() { "(none)".to_string() } else { self.names.join(", ") },
                if self.attach.is_empty() { "(none)".to_string() } else { self.attach.join(", ") }
            )),
            "chat_earlier_list" => match self.runs_listed() {
                Ok(rows) if rows.is_empty() => Ok("No earlier conversations.".into()),
                Ok(rows) => {
                    let now = self.desk.now();
                    // F-SDK-5701: the same words the tree's filter field reads (the first line and how it ended)
                    let filter = args.str("filter").unwrap_or("").trim().to_lowercase();
                    let lines: Vec<String> = rows
                        .iter()
                        .take(MAX_RUNS)
                        .filter(|r| filter.is_empty() || format!("{} {} {}", r.prompt, r.status, r.label_words()).to_lowercase().contains(&filter))
                        .map(|r| format!("{}: {}: {}{}{}", r.id, r.status, r.prompt, detail_of(r, now), if r.label_words().is_empty() { String::new() } else { format!(" {}", r.label_words()) }))
                        .collect();
                    if lines.is_empty() { Ok("No earlier conversations match.".into()) } else { Ok(lines.join("\n")) }
                }
                Err(e) => Err(e.sentence()),
            },
            "chat_earlier_label" => {
                let id = args.str("id").ok_or("an id is needed (see chat_earlier_list)")?.to_string();
                let folder = args.str("folder").unwrap_or("").trim().to_string();
                let tags: Vec<String> = args.str("tags").unwrap_or("").split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                if (!folder.is_empty() && !ChatApp::label_ok(&folder)) || tags.len() > MAX_TAGS || tags.iter().any(|t| !ChatApp::label_ok(t)) {
                    return Err(format!("A folder or tag is one to {MAX_LABEL} letters, digits, spaces, dashes or underscores, and at most {MAX_TAGS} tags."));
                }
                self.desk.set_labels(&id, &folder, &tags).map_err(|e| e.sentence())?;
                self.recent_stale = true;
                Ok(match (folder.is_empty(), tags.is_empty()) {
                    (true, true) => format!("{id} has no folder and no tags."),
                    (false, true) => format!("{id} is in {folder}."),
                    (true, false) => format!("{id} has the tags {}.", tags.join(", ")),
                    (false, false) => format!("{id} is in {folder} with the tags {}.", tags.join(", ")),
                })
            }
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
                let rows = self.runs_listed().map_err(|e| e.sentence())?;
                if !rows.iter().take(MAX_RUNS).any(|r| r.id == id) {
                    return Err("There is no earlier conversation with that id.".into());
                }
                self.later = Some(Later::Open(id));
                Ok("That conversation is shown when this answer is finished.".into())
            }
            "chat_earlier_delete" => {
                let id = args.str("id").ok_or("an id is needed (see chat_earlier_list)")?.to_string();
                let rows = self.runs_listed().map_err(|e| e.sentence())?;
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
            "chat_ide_chats_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_ide_chats(on);
                Ok(if on { "The AI IDE's chats are listed too." } else { "Only the chats started here are listed." }.into())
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
            "chat_approvals_set" => {
                let mode = args.str("mode").and_then(ApprovalMode::from_word).ok_or("the mode is ask, session or kept (or handsoff on a trusted dev computer)")?;
                self.set_approvals(mode)?;
                Ok(format!("Approvals: {}.{}", mode.label(), mode.badge().map(|b| format!(" It {b}.")).unwrap_or_default()))
            }
            "chat_agent_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_switch(SWITCH_AGENT, on)?;
                Ok(format!("The agent is {}.", if on { "on: the assistant may use the machine's tools, asking as always" } else { "off: the assistant only talks" }))
            }
            "chat_agent_status" => self.agent_line.clone().ok_or_else(|| "This window does not say whether the agent is on.".to_string()),
            "chat_edit_open" => {
                let p = args.str("path").ok_or("a path is needed")?.to_string();
                let p = self.open_in_editor(&p)?;
                Ok(format!("The editor is asked to open {p}."))
            }
            "chat_dictate" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_dictation(on)?;
                Ok(format!("Dictation is {}.", if on { "on: what you say goes into the message line" } else { "off" }))
            }
            "chat_switches" => Ok(format!(
                "My documents: {}; Read aloud: {}; {}",
                if self.offered.contains(&SWITCH_DOCUMENTS) { if self.docs_on { "on" } else { "off" } } else { "not offered in this window" },
                if self.offered.contains(&SWITCH_READ_ALOUD) { if self.read_on { "on" } else { "off" } } else { "not offered in this window" },
                [
                    ("Approvals", SWITCH_APPROVALS, self.approvals.label().to_string()),
                    ("Agent", SWITCH_AGENT, if self.agent_on { "on" } else { "off" }.to_string()),
                    ("Edit", SWITCH_EDIT, "can open a file".to_string()),
                    ("Dictate", SWITCH_DICTATE, if self.dictating { "on" } else { "off" }.to_string()),
                    ("Compress", SWITCH_COMPRESS, if self.compress_on { "on" } else { "off" }.to_string()),
                ]
                .iter()
                .map(|(n, id, st)| format!("{n}: {}", if self.offered.contains(id) { st.as_str() } else { "not offered in this window" }))
                .collect::<Vec<_>>()
                .join("; ")
            )),
            "chat_question" => Ok(match self.chat.pending_question() {
                None => "No question is waiting.".to_string(),
                Some(q) => {
                    let how = match q.kind {
                        iyakki_ui_sdk::askquestion::AskKind::YesNo => "yes or no (ids yes, no)",
                        iyakki_ui_sdk::askquestion::AskKind::Choice => "one of the options",
                        iyakki_ui_sdk::askquestion::AskKind::Multi => "any of the options, then Confirm",
                        iyakki_ui_sdk::askquestion::AskKind::List => if q.multiple { "any of the list" } else { "one of the list" },
                        iyakki_ui_sdk::askquestion::AskKind::Text => "typed words",
                    };
                    let opts: Vec<String> = q.options.iter().take(40).map(|o| format!("{}: {}", o.id, o.label)).collect();
                    format!("The assistant asks: {} Answer: {how}{}{}.{}", q.question, if q.allow_other { ", or your own words" } else { "" }, if q.skip { ", or skip" } else { "" }, if opts.is_empty() { String::new() } else { format!(" Options: {}{}", opts.join("; "), if q.options.len() > 40 { "; ..." } else { "" }) })
                }
            }),
            "chat_question_answer" => {
                let ids: Vec<String> = args.str("ids").unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                let text = args.str("text").unwrap_or("").to_string();
                let skip = args.bool("skip").unwrap_or(false);
                let shown = self.chat.answer_question_with(&ids, &text, skip)?;
                Ok(format!("Answered: {shown}."))
            }
            "chat_status" => {
                let n = self.chat.pending.len();
                let mut say = self.chat.status_line();
                if n > 0 {
                    say.push_str(&format!(". {n} message{} {} waiting to be sent", if n == 1 { "" } else { "s" }, if n == 1 { "is" } else { "are" }));
                }
                Ok(say)
            }
            "chat_compress_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_switch(SWITCH_COMPRESS, on)?;
                Ok(format!("Compress is {}.", if on { format!("on: {COMPRESS_PRIVACY}") } else { "off".to_string() }))
            }
            "chat_pending" => {
                if self.chat.pending.is_empty() {
                    return Ok("Nothing is waiting.".into());
                }
                Ok(self.chat.pending.iter().enumerate().map(|(i, p)| format!("{i}: {p}")).collect::<Vec<_>>().join("\n"))
            }
            "chat_pending_drop" => {
                let i = args.uint("index").ok_or("a number is needed (see chat_pending)")?;
                self.drop_pending(i as usize).map(|_| "The pending message is dropped.".to_string())
            }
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
        self.let_go_after_send();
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
        if std::mem::take(&mut self.file_for_edit) {
            let _ = self.open_in_editor(&p);
        } else {
            let _ = self.attach_file(&p);
        }
    }

    /// The line for the file to open in the editor (the File line, used for the editor).
    fn start_edit_line(&mut self) {
        self.attach_focus = true;
        self.names_focus = false;
        self.file_for_edit = true;
        self.attach_input.clear();
    }

    fn attach_key(&mut self, k: UiKey) {
        match k {
            UiKey::Esc => {
                self.attach_focus = false;
                self.file_for_edit = false;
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
            A_PICK_CANCEL => self.close_chooser(),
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
                self.file_for_edit = false;
            }
            A_EDIT => self.start_edit_line(),
            A_APPROVALS => {
                // F-IDE-40: Hands-off follows Auto-approve safe only where the core says this computer is a trusted dev computer
                let offer = self.offered.contains(&SWITCH_APPROVALS) && self.desk.hands_off_offered();
                let next = self.approvals.next_with(offer);
                let _ = self.set_approvals(next);
            }
            A_AGENT => {
                let on = !self.agent_on;
                // D-CHAT-PICK-1: the host's one sentence about the agent is said once, when the person turns it on or off (not a line that stays)
                if self.set_switch(SWITCH_AGENT, on).is_ok() {
                    if let Some(line) = self.agent_line.clone() {
                        self.chat.toast(&line, ToastKind::Info);
                    }
                }
            }
            A_DICT | A_MIC => {
                let on = !self.dictating;
                let _ = self.set_dictation(on);
            }
            A_NO_FILES => self.clear_files(),
            A_TOOLS => {
                let next = self.tools.next();
                self.set_tools(next);
            }
            A_FILE_OK => self.attach_commit(),
            A_FILE_CANCEL => {
                self.attach_focus = false;
                self.file_for_edit = false;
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
            A_JOBS => self.jobs_on = self.jobs.is_some() && !self.jobs_on,
            A_COMPRESS => {
                let on = !self.compress_on;
                // D-CHAT-PICK-1: where the text goes while the shortening is on is said once, as a toast, not as a line that stays
                if self.set_switch(SWITCH_COMPRESS, on).is_ok() && on {
                    self.chat.toast(COMPRESS_PRIVACY, ToastKind::Info);
                }
            }
            A_SHORTEN_CANCEL => self.shorten.cancel(),
            A_IDE_CHATS => self.set_ide_chats(!self.show_ide),
            // F-SDK-8902: state, then day, then folder, then state again
            A_GROUP => (self.by_day, self.by_folder) = match (self.by_day, self.by_folder) {
                (false, false) => (true, false),
                (true, _) => (false, true),
                (false, true) => (false, false),
            },
            a if (PEND_EDIT_BASE..PEND_EDIT_BASE + MAX_PEND_ROWS as u32).contains(&a) => {
                if let Err(e) = self.edit_pending((a - PEND_EDIT_BASE) as usize) {
                    self.error = say(&e);
                }
            }
            a if (PEND_DROP_BASE..PEND_DROP_BASE + MAX_PEND_ROWS as u32).contains(&a) => {
                let _ = self.drop_pending((a - PEND_DROP_BASE) as usize);
            }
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
        let Some(id) = self.current.clone() else {
            // KI-9998: a conversation that failed before anything was saved has nothing on the machine to delete: the screen starts afresh
            if self.chat.error().is_some() {
                self.new_conversation();
            }
            return;
        };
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
    /// A row of the tree of chats was used: a chat opens, a group row (or the chat on the screen) does nothing more.
    fn open_chat_row(&mut self, id: &str) {
        if let Some(i) = id.strip_prefix('r').and_then(|n| n.parse::<usize>().ok()) {
            self.open_recent(i);
        }
    }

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
    /// F-SDK-9963: the earlier conversation on the screen, as plain text for the resume ticket (`state:thread=ID`). A new conversation, a typed message
    /// and anything the text cannot carry are not handed over.
    fn resume_item(&self) -> Option<String> {
        let id = self.current.as_deref()?;
        (!id.is_empty() && id.len() <= 200 && !id.contains(';') && !id.chars().any(char::is_control)).then(|| format!("state:thread={id}"))
    }

    /// F-SDK-9963: the thread a restart gives back; it reads the conversation again and sends nothing. Another app's request, damaged text or a thread that
    /// is not there any more changes nothing and shows no error.
    fn open_item(&mut self, item: &str) {
        // F-SDK-9957: Settings, Agents `Open`: the agent account (`kind` or `kind@label`) answers the next message
        if let Some(account) = item.strip_prefix("account:") {
            self.open_account(account);
            return;
        }
        // lane talesui (owner, 2026-12-16): Tales asks for a talk about one of its stories: the box starts with "Change the story: " and has the keyboard, and the
        // chat is told which story it is and which Tales tools read and change it (the story itself is read with `tales_story_text`, so it is never copied here)
        if let Some(id) = item.strip_prefix("tale:") {
            self.open_tale(id);
            return;
        }
        let Some(id) = item.strip_prefix("state:thread=") else { return };
        if id.is_empty() || id.contains(';') {
            return;
        }
        if std::mem::take(&mut self.open_pending) {
            (self.offered, self.docs_on, self.read_on, self.approvals, self.agent_on) = ChatApp::desk_state(&mut *self.desk);
            self.agent_line = if self.offered.contains(&SWITCH_AGENT) { self.desk.agent_line() } else { None };
            self.chat.open();
        }
        // a thread that is gone leaves the screen as it was: the error of the lookup is not shown
        let _ = self.open_earlier_id(id);
    }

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

    /// KI-31000: the press, drag and lift of the mouse over the conversation select its words; a finger's long press selects one.
    fn wants_text_select(&self) -> bool {
        true
    }

    fn wants_touch(&self) -> bool {
        true
    }

    /// KI-31101: the shell's right-click menu over the chat offers Select all, and Copy while words are selected.
    fn text_selected(&self) -> Option<bool> {
        Some(self.chat.has_selection())
    }

    /// KI-31000: the right button over the conversation opens the menu with Copy and Select all.
    fn wants_secondary(&self) -> bool {
        true
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.sub_focus() || self.filter_focus || self.earlier.is_some() || self.picker.is_some() || self.chat.wants_keyboard()
    }

    /// KI-50904: a press outside every text box gives the keys of the list's filter box back to the message line (the host asks only while a box has them).
    fn blur_text(&mut self) {
        self.filter_focus = false;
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

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        // KI-24400: the mouse's presses count the clicks of a double or triple click in the transcript (the event goes on to the arms below)
        if let UiEvent::Pointer(p) = ev {
            if self.chat.pointer(p) {
                self.settle_rich();
            }
        }
        // F-NET-40: while the phone screens are open they have the keys, the taps and the heartbeat
        if self.phone_open {
            if let Some(v) = self.phone.as_mut() {
                match ev {
                    UiEvent::Tick => v.tick_at(cx.now_ms),
                    UiEvent::Wheel(d) => v.wheel(*d),
                    UiEvent::Key(k) => {
                        v.key(*k);
                    }
                    UiEvent::Text(t) => {
                        v.text(t);
                    }
                    UiEvent::Action(a) => {
                        v.action(*a);
                    }
                    _ => {}
                }
                if v.take_closed() {
                    self.phone_open = false;
                }
                return Flow::Stay;
            }
        }
        match ev {
            UiEvent::Tick => {
                // F-SDK-9303: the jobs are read on the host's clock only while the strip shows
                if self.jobs_on {
                    if let Some(v) = self.jobs.as_mut() {
                        v.tick(cx.now_ms);
                    }
                }
                if std::mem::take(&mut self.open_pending) {
                    (self.offered, self.docs_on, self.read_on, self.approvals, self.agent_on) = ChatApp::desk_state(&mut *self.desk);
                    self.agent_line = if self.offered.contains(&SWITCH_AGENT) { self.desk.agent_line() } else { None };
                    self.chat.open();
                }
                self.take_dictation();
                let calls = self.chat.tick();
                // F-NET-40: the number "Add to my list" handed over opens the phone screens on Add number
                if let Some(n) = self.chat.take_phone_add() {
                    if let Some(v) = self.phone.as_mut().filter(|_| !n.is_empty()) {
                        v.start_add(&n);
                        self.phone_open = true;
                    }
                }
                self.serve_tools(calls);
                self.apply_later();
                self.release_pending();
                self.settle();
                if self.was_busy && !self.chat.busy() {
                    self.recent_stale = true;
                }
                self.was_busy = self.chat.busy();
                self.read_new_answer();
                self.follow_run();
            }
            // F-SDK-624a: words selected in an answer are what Ctrl+C copies (with none selected the chord copies the whole answer, as before)
            UiEvent::KeyMod(k, m) if !self.names_focus && !self.attach_focus && self.chat.key_mod(*k, *m) => {
                self.settle_rich();
                self.settle();
            }
            // KI-31000: with fingers on, the open list of earlier conversations is scrolled by a finger's drag (it took only the wheel before)
            UiEvent::Gesture(g) if (self.earlier.is_some() || self.picker.is_some() || self.chats_shown) && self.list.gesture(g) => {}
            // F-SDK-624a: a mouse drag over an answer selects words, a long press selects one and opens the menu (Copy, Select all)
            UiEvent::Gesture(g) if self.chat.gesture(g) => {
                self.settle_rich();
            }
            UiEvent::KeyMod(k, m) => {
                if self.names_focus || self.attach_focus {
                    // a chord inside a line being typed is not a command
                } else if !self.chord(*k, *m) && !m.ctrl && !m.alt {
                    // Shift with a named key is that key
                    return self.event(&UiEvent::Key(*k), cx);
                }
                self.settle();
            }
            UiEvent::Key(k) => {
                if self.strategy.is_open() {
                    // D-CHAT-PICK-1: the Strategy list has every key while it is open: Up and Down move, Enter chooses, typing searches, Esc closes it
                    if let PickerEvent::Chosen(id) = self.strategy.key(*k) {
                        self.strategy_chosen(&id);
                    }
                } else if self.names_focus {
                    self.names_key(*k);
                } else if self.attach_focus {
                    self.attach_key(*k);
                } else if self.picker.as_ref().is_some_and(|p| p.models) {
                    // the SDK chooser: Up and Down, Left and Right fold, Enter chooses, Esc clears the filter and then closes, Tab steps the chips
                    self.mp.key(*k);
                    self.after_mp();
                } else if self.picker.is_some() {
                    match k {
                        // Esc clears the filter first, and closes the chooser when the filter is empty
                        UiKey::Esc if self.list.pick.filter().is_empty() => self.close_chooser(),
                        k => {
                            self.list.key(*k);
                            if let Some(id) = self.list.take_activated() {
                                self.pick_row(&id);
                            }
                        }
                    }
                } else if self.filter_focus && self.earlier.is_none() {
                    // F-SDK-5701: the filter field of the list of chats has the keys: Esc clears it, then gives the keys back
                    match k {
                        UiKey::Esc if self.ctree.pick.filter().is_empty() => self.filter_focus = false,
                        // KI-50904: Tab moves on (the box lets go and the key goes to the message line's own Tab)
                        UiKey::Tab => {
                            self.filter_focus = false;
                            self.chat.key(UiKey::Tab);
                        }
                        k => {
                            self.ctree.key(*k);
                            if let Some(id) = self.ctree.take_activated() {
                                self.open_chat_row(&id);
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
                } else if *k == UiKey::Esc && self.jobs_on && self.jobs.is_some() {
                    // F-SDK-9303: Esc closes an open log first, then the strip (and does not leave the chat)
                    if !self.jobs.as_mut().is_some_and(|v| v.key(UiKey::Esc)) {
                        self.jobs_on = false;
                    }
                } else if *k == UiKey::Esc && self.chat.close_search() {
                    // KI-40301: Esc closes the Find bar first and does not leave the chat
                } else if *k == UiKey::Esc {
                    return Flow::Back;
                } else if *k == UiKey::Enter && self.chat.focused {
                    if self.prime_send() {
                        self.chat.key(UiKey::Enter);
                    }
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
                if self.strategy.is_open() {
                    self.strategy.text(t);
                } else if self.names_focus {
                    Self::type_into(&mut self.names_input, t);
                } else if self.attach_focus {
                    Self::type_into(&mut self.attach_input, t);
                } else if self.picker.as_ref().is_some_and(|p| p.models) {
                    self.mp.text(t);
                } else if self.earlier.is_some() || self.picker.is_some() {
                    self.list.text(t);
                } else if self.filter_focus {
                    self.ctree.text(t);
                } else {
                    self.chat.text(t);
                }
            }
            UiEvent::Wheel(d) => {
                // F-SDK-8902: the pointer decides when it is over the list of chats, whoever has the keys (the pointer is in `UiCx::hover` while a wheel is handled)
                let over_chats = self.chats_shown && self.picker.is_none() && self.earlier.is_none() && cx.hover.at.is_some_and(|(x, y)| self.ctree.rows_area().contains(x, y));
                if over_chats {
                    self.ctree.wheel(*d);
                } else if self.picker.as_ref().is_some_and(|p| p.models) {
                    self.mp.wheel(*d);
                } else if self.earlier.is_some() || self.picker.is_some() {
                    self.list.wheel(*d);
                } else if self.filter_focus {
                    self.ctree.wheel(*d);
                } else {
                    self.chat.wheel(*d);
                }
            }
            UiEvent::Action(a) => {
                let a = *a;
                if self.strategy.owns(a) {
                    if let PickerEvent::Chosen(id) = self.strategy.action(a) {
                        self.strategy_chosen(&id);
                    }
                } else if self.jobs.is_some() && (JOBS_BASE..JOBS_BASE + 1000).contains(&a) {
                    if let Some(v) = self.jobs.as_mut() {
                        v.action(a);
                    }
                } else if self.mp.owns(a) {
                    self.mp.action(a);
                    self.after_mp();
                } else if self.ctree.owns(a) {
                    // a tap in the filter field gives it the keys; a tap on a chat opens it
                    self.filter_focus = a == CHATS_TREE_BASE;
                    self.ctree.action(a);
                    if let Some(id) = self.ctree.take_activated() {
                        self.open_chat_row(&id);
                    }
                } else if self.list.owns(a) {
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
                        if self.prime_send() {
                            self.chat.action(a);
                        }
                    } else {
                        self.chat.action(a);
                        self.settle_rich();
                        // KI-3948: the first screen's `Try a free model` only sets a flag in the view; this app opens its chooser at that group
                        if self.chat.take_try_free() {
                            self.open_free_group();
                        }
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
        if self.phone_open {
            if let Some(v) = self.phone.as_mut() {
                let (w, h) = c.size();
                let th = cx.colors_with_accent(ACCENT);
                let m = cx.metrics();
                c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
                let g = m.gutter();
                v.draw(c, &th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0)));
                return;
            }
        }
        self.sync_strategy();
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        let (w, h) = c.size();
        let side = if w >= MEDIUM_BELOW && self.chats_shown { m.em(SIDE_EM).min(w * 0.3) } else { 0.0 };
        // D-CHAT-PICK-1: the bottom row of the pane is the Strategy picker (where the desk offers approvals): the conversation takes what is above it
        let row = if self.offered.contains(&SWITCH_APPROVALS) && self.earlier.is_none() { m.control_h() + m.gap(Space::Sm) } else { 0.0 };
        self.view_pane(c, cx, row);
        if row > 0.0 {
            let (sm, md, t) = (m.gap(Space::Sm), m.gap(Space::Md), m.control_h());
            let y = h - md - t;
            let label = "Strategy";
            let cap = m.size(TypeRole::Caption);
            let lw = c.measure(cap, label, TextStyle::Regular);
            let fx = side + md + lw + sm;
            let fw = m.em(STRATEGY_EM).min((w - fx - md).max(0.0));
            c.text(side + md, y + ((t - cap) / 2.0).max(0.0), cap, th.muted, label, TextStyle::Regular);
            let pane = Rect::new(side, 0.0, w - side, h);
            self.strategy.draw(c, &th, &m, Rect::new(fx, y, fw, t), pane);
        }
    }
}

impl ChatApp {
    fn view_pane(&mut self, c: &mut dyn Canvas, cx: &UiCx, below: f32) {
        let (w, h) = c.size();
        let h = (h - below).max(0.0);
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        self.chat.reserve_right = cx.corner_reserve;
        self.chat.page = true;
        self.chat.paste_action = Some(A_PASTE);
        self.chat.mic_action = self.offered.contains(&SWITCH_DICTATE).then_some(A_MIC);
        self.chat.mic_on = self.dictating;
        c.gradient(Rect::new(0.0, 0.0, w, h + below), th.bg_top, th.bg_bottom);
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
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
        // Lane CT1 (owner, on the Lenovo): the on/off switches are checkboxes with their plain label, in a row at the top of the pane (not chips)
        let mut checks: Vec<(&str, u32, bool)> = Vec::new(); // label, action, checked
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
                checks.push(("My documents", A_DOCS, self.docs_on));
            }
            if self.offered.contains(&SWITCH_READ_ALOUD) {
                checks.push(("Read aloud", A_READ, self.read_on));
            }
            // D-CHAT-PICK-1: the approvals chip and its badge are the Strategy picker at the bottom now (same modes, same tool `chat_approvals_set`)
            if self.offered.contains(&SWITCH_AGENT) {
                checks.push(("Agent", A_AGENT, self.agent_on));
            }
            if self.offered.contains(&SWITCH_COMPRESS) {
                checks.push(("Compress", A_COMPRESS, self.compress_on));
            }
            if self.offered.contains(&SWITCH_EDIT) {
                specs.push(("Edit".into(), A_EDIT, self.attach_focus && self.file_for_edit, false, true));
            }
            if self.offered.contains(&SWITCH_DICTATE) {
                checks.push(("Dictate", A_DICT, self.dictating));
            }
        }
        if !self.chat.busy() || self.earlier.is_some() {
            specs.push((earlier_label.into(), A_EARLIER, self.earlier.is_some(), false, true));
        }
        if self.jobs.is_some() {
            checks.push(("Jobs", A_JOBS, self.jobs_on));
        }
        specs.push(("New chat".into(), A_NEW, true, false, true));
        specs.push((delete_label.into(), A_DELETE, false, true, self.current.is_some() || self.chat.error().is_some()));
        if wide {
            checks.push(("Chats", A_CHATS, self.chats_shown));
        }
        // the switches first, in a row at the top of the pane (they wrap like the chips do); the buttons and chips follow below them
        if !checks.is_empty() {
            y = check_row(c, &th, &m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)), &checks, xs, t) + sm;
        }
        // lane chaticons: every button wears its line icon (the words stay its name); where the words do not fit one row, the icons stand alone
        // (a slot for the search icon of the search bar, icon name "search", is kept before "File" by lane chatselect)
        for (label, action, on, danger, enabled) in &specs {
            let mut b = ButtonSpec { variant: Some(if *on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), icon: iyakki_ui_sdk::chaticons::icon_for(label), ..ButtonSpec::new(label, *action, *on) };
            b.danger = *danger;
            b.enabled = *enabled;
            if *danger && *enabled {
                b.variant = Some(ButtonVariant::Filled);
            }
            chips.push(b);
        }
        let labelled: f32 = chips.iter().map(|b| widgets::spec_width(c, &m, b) + xs).sum::<f32>() - xs;
        if labelled + md + c.measure(body, &title, TextStyle::Bold).min(area.w * 0.3) > area.w {
            for b in chips.iter_mut().filter(|b| b.icon.is_some() && !(self.confirm_delete && b.action == A_DELETE)) {
                b.compact = true;
            }
        }
        let widths: Vec<f32> = chips.iter().map(|b| widgets::spec_width(c, &m, b)).collect();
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

        // D-CHAT-PICK-1: the agent's sentence is a toast when the switch is used (and `chat_agent_status` reads it); no line stays on the screen

        // a refusal of the desk, one red line
        if !self.error.is_empty() {
            let s = fit(c, small, &self.error, TextStyle::Regular, area.w);
            c.text(area.x, y, small, th.err, &s, TextStyle::Regular);
            y += m.leading(small) + xs;
        }
        // F-SDK-8300: what a host that asked the editor itself will do, one muted line (nothing is drawn while it is empty, so no older picture changes)
        if !self.edit_note.is_empty() {
            let s = fit(c, small, &self.edit_note, TextStyle::Regular, area.w);
            c.text(area.x, y, small, th.muted, &s, TextStyle::Regular);
            y += m.leading(small) + xs;
        }

        let rest = |y: f32| Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        let enough = |y: f32, need: f32| rest(y).h - need >= MIN_ROWS * t;

        // KI-37600: the warning icon's tooltip (the pointer is told to the view, which draws the bubble last)
        let why = if self.chat.pending.is_empty() { String::new() } else { self.gate.borrow().ready.clone().err().unwrap_or_default() };
        self.chat.set_tip(A_WARN, &why);
        self.chat.hover(cx.hover.action, cx.hover.at);
        // F-SDK-8303: the pending messages, each with Edit and Drop, under a count chip
        if self.earlier.is_none() && self.picker.is_none() && !self.chat.pending.is_empty() {
            let room = rest(y).h;
            y += self.pending_strip(c, &th, &m, area, y, room) + sm;
        }
        // KI-50303: the group is being shortened on a worker: the line with the seconds and Cancel (which sends it as written)
        if let Some(v) = self.shorten.view().filter(|_| self.earlier.is_none() && self.picker.is_none()) {
            let r = iyakki_ui_sdk::jobs::progress_row(c, &th, &m, Rect::new(area.x, y, area.w, 0.0), &v, Some(A_SHORTEN_CANCEL));
            y += r.h + sm;
        }

        // F-SDK-9303: the strip of detached jobs, a band of its own (at most 40 % of what is left, never more than eight rows)
        if self.jobs_on && self.earlier.is_none() && self.picker.is_none() {
            if let Some(v) = self.jobs.as_mut() {
                let band = (rest(y).h * JOBS_SHARE).min(JOBS_ROWS * t);
                if band >= 2.0 * t {
                    v.draw(c, &th, &m, Rect::new(area.x, y, area.w, band));
                    y += band + sm;
                }
            }
        }

        // the line being typed for tool names or a file, or what is chosen now
        if self.earlier.is_none() {
            if self.names_focus && enough(y, t + t + sm) {
                widgets::field(c, &th, &m, Rect::new(area.x, y, area.w, t), "Tool names, a comma between them", &self.names_input, true, A_NAMES_FIELD);
                y += t + sm;
                y += flow(c, &th, &m, area, y, &[("Use these tools".to_string(), A_NAMES_OK, true), ("Cancel tool names".to_string(), A_NAMES_CANCEL, false)]) + sm;
            } else if self.attach_focus && enough(y, t + t + sm) {
                widgets::field(c, &th, &m, Rect::new(area.x, y, area.w, t), if self.file_for_edit { "File to open in the editor" } else { "File to send with the message" }, &self.attach_input, true, A_FILE_FIELD);
                y += t + sm;
                y += flow(c, &th, &m, area, y, &[(if self.file_for_edit { "Open this file" } else { "Add this file" }.to_string(), A_FILE_OK, true), ("Cancel file".to_string(), A_FILE_CANCEL, false)]) + sm;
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
            let models = p.models;
            if models {
                self.mp.draw(c, &th, &m, pane);
                return;
            }
            let below = flow(c, &th, &m, pane, pane.y, &[("Cancel".to_string(), A_PICK_CANCEL, false)]) + sm;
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
    /// The words of the Group chip now.
    fn group_word(&self) -> &'static str {
        if self.by_folder {
            "Group: folder"
        } else if self.by_day {
            "Group: day"
        } else {
            "Group: state"
        }
    }

    /// F-SDK-8902: a folder or tag name the person may give: one to 24 letters, digits, spaces, dashes or underscores (never a path).
    fn label_ok(w: &str) -> bool {
        !w.is_empty() && w.chars().count() <= MAX_LABEL && w.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_') && w.trim() == w
    }

    /// What the conversation is called: the first words of the person's first message, or `New chat`.
    fn title_words(&self) -> String {
        self.chat.entries.iter().find_map(|e| if let Entry::User(t) = e { Some(title_of(t)) } else { None }).unwrap_or_else(|| "New chat".to_string())
    }

    /// The list of chats at the left: its heading and Hide, `+ New chat`, then this conversation and the person's earlier ones, a tap on one reads
    /// it again.
    fn sidebar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, cx: &UiCx) {
        if self.recent_stale {
            self.recent_stale = false;
            self.recent = self.runs_listed().map(|v| v.into_iter().take(MAX_RUNS).collect()).unwrap_or_default();
            self.now = self.desk.now();
        }
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        c.rect(r, th.well);
        let inner = r.inset(md);
        let cap = m.size(TypeRole::Caption);
        c.text(inner.x, inner.y + ((t - cap) / 2.0).max(0.0), cap, th.muted, "CHATS", TextStyle::Bold);
        let hide = ButtonSpec { variant: Some(ButtonVariant::Text), icon: iyakki_ui_sdk::chaticons::icon_for("Hide"), ..ButtonSpec::new("Hide", A_CHATS, false) };
        let hide_w = widgets::spec_width(c, m, &hide);
        widgets::button_with(c, th, m, Rect::new(inner.right() - hide_w, inner.y, hide_w, t), &hide);
        let mut y = inner.y + t + sm;
        // the plus of the icon replaces the "+ " of the words; the name stays "+ New chat"
        let new = ButtonSpec { icon: iyakki_ui_sdk::chaticons::icon_for("New chat"), name: Some("+ New chat"), ..ButtonSpec::new("New chat", A_NEW, true) };
        let nw = widgets::spec_width(c, m, &new).min(inner.w);
        widgets::button_with(c, th, m, Rect::new(inner.x, y, nw, t), &new);
        y += t + md;
        // F-SDK-5701: Group by state or by day, then the tree of chats with its filter field
        let group = self.group_word();
        let gw = widgets::button_width(c, m, group).min(inner.w);
        widgets::button(c, th, m, Rect::new(inner.x, y, gw, t), group, A_GROUP, false);
        y += t + sm;
        // D-CHAT-PICK-1: the chats the AI IDE started are listed only when the person asks (off by default)
        let cw = widgets::check_width(c, m, "AI IDE chats").min(inner.w);
        widgets::check(c, th, m, Rect::new(inner.x, y, cw, t), "AI IDE chats", A_IDE_CHATS, self.show_ide);
        y += t + sm;
        self.rebuild_chat_tree();
        // the row under the pointer is lit (the tree does not know the pointer: the app says which of its rows it is)
        self.ctree.hover_action = (0..64u32).map(|k| CHATS_TREE_BASE + 8 + k).find(|a| cx.hovering(*a));
        // the chat under the cursor is written out in full under the tree (its whole title and its status line, age and tool calls): a row is one line
        let area = Rect::new(inner.x, y, inner.w, (r.bottom() - md - y).max(0.0));
        let mut lines: Vec<String> = Vec::new();
        if let Some((_, label, detail)) = self.ctree.cursor_id().and_then(|id| self.chat_rows.iter().find(|(i, _, _)| *i == id)) {
            lines.extend(wrap(c, cap, TextStyle::Bold, label, inner.w));
            lines.extend(wrap(c, cap, TextStyle::Regular, detail, inner.w));
        }
        lines.truncate(4);
        let strip = if lines.is_empty() { 0.0 } else { (lines.len() as f32 * m.leading(cap) + xs).min(area.h * 0.35) };
        // KI-50904: the ring is drawn only while the box has the keys (it was always on)
        self.ctree.pick.filter_ring = self.filter_focus;
        self.ctree.draw(c, th, m, Rect::new(area.x, area.y, area.w, (area.h - strip).max(0.0)));
        let mut ly = area.bottom() - strip + xs;
        for l in &lines {
            c.text(area.x + sm, ly, cap, th.muted, l, TextStyle::Regular);
            ly += m.leading(cap);
        }
    }

    /// F-SDK-5701: the nodes of the tree of chats now: this conversation first (it is not saved until it has been asked something), then the earlier ones
    /// in groups (by state, or by how long ago they began), each group with its count. A group starts open the first time it is seen; the open chat is marked.
    fn rebuild_chat_tree(&mut self) {
        let current_detail = if self.chat.entries.is_empty() { "not saved yet".to_string() } else { let s = self.status_word(); if s.is_empty() { "this chat".into() } else { s } };
        // an earlier chat that is open is listed in its group, marked; a new conversation (not saved yet, or just asked) is the row on top
        let open_run = self.current.as_ref().and_then(|cur| self.recent.iter().position(|r| &r.id == cur));
        let mut roots = if open_run.is_some() { Vec::new() } else { vec![Node::leaf("current", &self.title_words()).with_detail(&current_detail)] };
        let mut live_seen = self.current.is_some() || self.chat.entries.is_empty();
        let live_words = self.title_words();
        // (group, node): the groups keep a fixed order
        let mut order: Vec<String> = if self.by_day { ["Today", "Yesterday", "This week", "Earlier"].map(String::from).to_vec() } else { ["Running", "Completed", "Failed", "Other"].map(String::from).to_vec() };
        if self.by_folder {
            // F-SDK-8902: the person's folders, in name order, then the chats that are in none
            order = self.recent.iter().filter(|r| !r.folder.is_empty()).map(|r| r.folder.clone()).collect();
            order.sort();
            order.dedup();
            order.push(NO_FOLDER.to_string());
        }
        let mut groups: Vec<Vec<Node>> = vec![Vec::new(); order.len()];
        for (i, run) in self.recent.iter().enumerate() {
            // the conversation being had is recorded as a run once it is asked: it is the first row already, not listed twice
            if !live_seen && title_of(&run.prompt) == live_words {
                live_seen = true;
                continue;
            }
            let at = if self.by_folder {
                order.iter().position(|f| *f == run.folder).unwrap_or(order.len() - 1)
            } else if self.by_day {
                let age = if run.started == 0 || self.now < run.started { u64::MAX } else { self.now - run.started };
                match age {
                    0..=86_399 => 0,
                    86_400..=172_799 => 1,
                    172_800..=604_799 => 2,
                    _ => 3,
                }
            } else {
                match run.status.as_str() {
                    "running" => 0,
                    "completed" => 1,
                    "failed" => 2,
                    _ => 3,
                }
            };
            let labels = run.label_words();
            let detail = format!("{}{}{}", run.status, detail_of(run, self.now), if labels.is_empty() { String::new() } else { format!(" \u{b7} {labels}") });
            groups[at].push(Node::leaf(&format!("r{i}"), &run.prompt).with_detail(&detail).with_keywords(&format!("{} {} {}", run.status, run.folder, run.tags.join(" "))));
        }
        let mut ids = Vec::new();
        for (name, kids) in order.iter().zip(groups) {
            if kids.is_empty() {
                continue;
            }
            let id = format!("g/{}/{name}", if self.by_folder { "folder" } else if self.by_day { "day" } else { "state" });
            ids.push(id.clone());
            let n = kids.len().to_string();
            roots.push(Node { children: kids, ..Node::leaf(&id, name).with_detail(&n) });
        }
        self.chat_rows.clear();
        fn walk(n: &Node, out: &mut Vec<(String, String, String)>) {
            out.push((n.id.clone(), n.label.clone(), n.detail.clone()));
            n.children.iter().for_each(|k| walk(k, out));
        }
        roots.iter().for_each(|n| walk(n, &mut self.chat_rows));
        self.ctree.set_roots(roots);
        for id in ids {
            if !self.groups_seen.contains(&id) {
                self.ctree.expand(&id);
                self.groups_seen.push(id);
            }
        }
        // the chat on the screen stays marked (and, being under an open group, shown)
        match open_run {
            Some(i) => self.ctree.select(&format!("r{i}")),
            None => self.ctree.select("current"),
        };
    }

    /// F-SDK-8303: the count chip and one row for each pending message (at most [`MAX_PEND_ROWS`]) with its Edit and Drop buttons; the first row is always
    /// drawn, the others only while the conversation keeps its room. Returns the height used.
    fn pending_strip(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, room: f32) -> f32 {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let t = m.control_h();
        let small = m.size(TypeRole::Caption);
        let count = format!("Not sent: {}", self.chat.pending.len());
        let cw = widgets::button_width(c, m, &count).min(area.w);
        let chip = ButtonSpec { variant: Some(ButtonVariant::Tonal), enabled: false, ..ButtonSpec::new(&count, A_BADGE, false) };
        widgets::button_with(c, th, m, Rect::new(area.x, y, cw, t), &chip);
        // KI-37600: why nothing goes is one small icon (its name and tooltip carry the sentence), not a line
        let mut lead = cw + sm;
        if let Some(why) = self.gate.borrow().ready.clone().err() {
            let d = (t * 0.6).max(small * 1.6).min(t);
            let r = Rect::new(area.x + lead, y + (t - d) / 2.0, d, d);
            if r.right() <= area.right() + 0.5 {
                c.rrect(r, d / 2.0, th.amber);
                let bw = c.measure(small, "!", TextStyle::Bold);
                c.text(r.x + (d - bw) / 2.0, r.y + ((d - small) / 2.0).max(0.0), small, th.bg_top, "!", TextStyle::Bold);
                c.hit(r, iyakki_ui_sdk::canvas::Hit::new(A_WARN, format!("Warning: {why}"), iyakki_ui_sdk::canvas::Role::Button));
                lead += d + sm;
            }
        }
        let note = fit(c, small, "These go together, as one message, when sending works again.", TextStyle::Regular, (area.w - lead).max(0.0));
        c.text(area.x + lead, y + ((t - small) / 2.0).max(0.0), small, th.muted, &note, TextStyle::Regular);
        let mut used = t + xs;
        for (i, p) in self.chat.pending.iter().enumerate().take(MAX_PEND_ROWS) {
            if i > 0 && used + t > room - MIN_ROWS * t {
                break;
            }
            let (edit, drop) = (format!("Edit {}", i + 1), format!("Drop {}", i + 1));
            let mut eb = ButtonSpec { variant: Some(ButtonVariant::Tonal), icon: iyakki_ui_sdk::chaticons::icon_for("Edit"), ..ButtonSpec::new(&edit, PEND_EDIT_BASE + i as u32, false) };
            let mut db = ButtonSpec { variant: Some(ButtonVariant::Tonal), danger: true, icon: iyakki_ui_sdk::chaticons::icon_for("Drop"), ..ButtonSpec::new(&drop, PEND_DROP_BASE + i as u32, false) };
            // the message keeps its room: when the words of the buttons would leave it under 10 text sizes, the buttons are the pictures alone
            if area.w - widgets::spec_width(c, m, &eb) - widgets::spec_width(c, m, &db) - 2.0 * xs < m.em(10.0) {
                eb.compact = true;
                db.compact = true;
            }
            let (ew, dw) = (widgets::spec_width(c, m, &eb), widgets::spec_width(c, m, &db));
            let ry = y + used;
            widgets::button_with(c, th, m, Rect::new((area.right() - dw).max(area.x), ry, dw.min(area.w), t), &db);
            widgets::button_with(c, th, m, Rect::new((area.right() - dw - xs - ew).max(area.x), ry, ew.min(area.w), t), &eb);
            let body = m.size(TypeRole::Body);
            let tw = (area.w - ew - dw - 2.0 * xs).max(0.0);
            let line = fit(c, body, p, TextStyle::Regular, tw);
            c.text(area.x, ry + ((t - body) / 2.0).max(0.0), body, th.muted, &line, TextStyle::Regular);
            used += t + xs;
        }
        used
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
