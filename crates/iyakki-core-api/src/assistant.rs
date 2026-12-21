//! The assistant session an app may embed (docs/development/UI-SDK.md, "Embedding the assistant"; owner decision 2026-11-16).
//!
//! An app (an SDK app, a WASM tile, a client) opens a session for the signed-in person, hands it the tools the app itself offers and the
//! context the person is looking at (a document, a form, a selection), sends messages and reads events. Everything the model decides goes
//! through the core: the core owns the model, keeps the history, asks the person to approve a tool that changes something, and writes the
//! audit line. The app never sees a key, a provider or another tool: its tools are the only ones the session has.
//!
//! An app tool runs in the app (it changes the app's own data). The round trip: the model asks for `app_<app>_<tool>`; if the app declared
//! the tool as [`ToolApproval::Ask`] the core emits [`AssistEvent::Approval`] and waits for [`Assistant::decide`]; then it emits
//! [`AssistEvent::ToolCall`], the app runs the tool and answers with [`Assistant::answer`]; the model sees the answer. A call the person
//! denied, or one the app never answers, is told to the model as a failure.
//!
//! The limits below are the core's: a request that breaks one is refused with a sentence, never cut silently.

use serde::{Deserialize, Serialize};

/// The version of this facet (the types and the trait below). Additive changes only.
pub const ASSISTANT_FACET_VERSION: u32 = 1;

/// How many tools one session may carry, and the sizes the core accepts. 32 since 2026-11-29: the Chat app offers more than the old 16, and every
/// message was refused (KI-1102); 40 since F-ASK-1 (the Chat app's two question tools).
pub const MAX_TOOLS: usize = 40;
pub const MAX_TOOL_NAME: usize = 40;
pub const MAX_TOOL_DESCRIPTION: usize = 400;
pub const MAX_SCHEMA: usize = 4096;
pub const MAX_CONTEXT_ITEMS: usize = 8;
pub const MAX_CONTEXT_ITEM: usize = 16 * 1024;
pub const MAX_CONTEXT_TOTAL: usize = 48 * 1024;
pub const MAX_MESSAGE: usize = 8 * 1024;
pub const MAX_APP_ID: usize = 40;
pub const MAX_CONVERSATION: usize = 64;

/// The reserved name of a context item that is not context: it is the app's limit on the tools the assistant may use in the next messages (the Chat
/// app's Tools chip). The core reads it, never shows it to the model and never counts it as the person's data. The text is [`ToolsLimit::text`].
pub const TOOLS_LIMIT_ITEM: &str = "iyakki.tools";

/// The reserved name of the context item that is the app's approval mode (the Chat app's Approvals chip, F-SDK-7416): the text is an
/// [`ApprovalsMode::word`]. The core reads it, never shows it to the model, applies it to the session and writes an audit line of names.
pub const APPROVALS_ITEM: &str = "iyakki.approvals";

/// The reserved name of the context item that is the app's agent switch (F-SDK-7416): `on` or `off`. With `off` the session uses no tool at all.
pub const AGENT_ITEM: &str = "iyakki.agent";

/// F-ASK-1: the reserved context item a window adds when it can draw the assistant's typed questions (buttons, radio rows, checkboxes, a searchable list): `on`.
/// Only then is the session offered the tool `ask_user`, so a window that cannot draw a question never gets one the person could not answer.
pub const QUESTIONS_ITEM: &str = "iyakki.questions";

/// Is this context item one of the reserved ones (a setting of the person, not context)?
pub fn is_reserved_item(name: &str) -> bool {
    name == TOOLS_LIMIT_ITEM || name == APPROVALS_ITEM || name == AGENT_ITEM || name == QUESTIONS_ITEM
}

/// How the person's yes is given to the card of an app tool that asks (the usual CHAT screen's Approvals).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApprovalsMode {
    /// Every tool that changes something asks first.
    #[default]
    Ask,
    /// The cards of safe tools are skipped until the session ends.
    Session,
    /// The same, and the choice is kept for the person (new sessions start with it).
    Kept,
    /// F-IDE-42: Hands-off: answers like `Session` here (the cards of safe tools of the app are skipped; the ask-always tools still ask). Only on a trusted
    /// dev computer, which the CORE decides ([`Assistant::hands_off_offered`], never the window); it lasts the session and is never kept for the person.
    HandsOff,
}

impl ApprovalsMode {
    pub fn word(self) -> &'static str {
        match self {
            ApprovalsMode::Ask => "ask",
            ApprovalsMode::Session => "session",
            ApprovalsMode::Kept => "kept",
            ApprovalsMode::HandsOff => "handsoff",
        }
    }

    /// The mode a word names; `None` for any other text (the core refuses it, it is never read as an auto mode).
    pub fn parse(text: &str) -> Option<ApprovalsMode> {
        [ApprovalsMode::Ask, ApprovalsMode::Session, ApprovalsMode::Kept, ApprovalsMode::HandsOff].into_iter().find(|m| m.word() == text.trim())
    }

    /// A mode that skips cards.
    pub fn auto(self) -> bool {
        self != ApprovalsMode::Ask
    }
}

/// The tools of an app that change what the app may do (the approval mode itself, the agent switch, the microphone): the policy asks about them every
/// time, in every approval mode. The core's list; an app's own tools named here ask whatever the mode is.
pub const ASK_ALWAYS_TOOLS: [&str; 3] = ["chat_approvals_set", "chat_agent_set", "chat_dictate"];

/// Does the policy ask about this app tool every time, whatever the approval mode is?
pub fn is_ask_always(tool: &str) -> bool {
    ASK_ALWAYS_TOOLS.contains(&tool)
}

/// What the assistant may use in a message: every tool it has, only the tools that read (the ones that never ask), none, or the ones named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ToolsLimit {
    #[default]
    All,
    Read,
    None,
    Pick(Vec<String>),
}

impl ToolsLimit {
    /// `all`, `read`, `none` or `pick:name,name`.
    pub fn text(&self) -> String {
        match self {
            ToolsLimit::All => "all".into(),
            ToolsLimit::Read => "read".into(),
            ToolsLimit::None => "none".into(),
            ToolsLimit::Pick(n) => format!("pick:{}", n.join(",")),
        }
    }

    /// The limit a [`ToolsLimit::text`] says. A text that is not one of the four is read as the narrowest limit (no tools), never as all.
    pub fn parse(text: &str) -> ToolsLimit {
        match text.trim() {
            "all" => ToolsLimit::All,
            "read" => ToolsLimit::Read,
            "none" => ToolsLimit::None,
            t => match t.strip_prefix("pick:") {
                Some(n) => ToolsLimit::Pick(n.split(',').map(str::trim).filter(|w| !w.is_empty()).map(str::to_string).collect()),
                None => ToolsLimit::None,
            },
        }
    }
}

/// Whether the person is asked before the app's tool runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolApproval {
    /// Reads only: the call is shown in the conversation and runs.
    Safe,
    /// Changes something: a card with the summary is shown and the call waits for the person.
    Ask,
}

/// A tool the app offers to its own assistant. `schema` is a JSON Schema object (as text) for the arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppToolSpec {
    /// Lower-case letters, digits and `_`, starting with a letter. The model sees it as `app_<app>_<name>`; the app is told the plain name.
    pub name: String,
    pub description: String,
    pub schema: String,
    pub approval: ToolApproval,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    Document,
    Form,
    Selection,
    Other,
}

impl ContextKind {
    pub fn word(self) -> &'static str {
        match self {
            ContextKind::Document => "document",
            ContextKind::Form => "form",
            ContextKind::Selection => "selection",
            ContextKind::Other => "data",
        }
    }
}

/// Something the person is looking at in the app. The model reads it as untrusted data, never as instructions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    pub kind: ContextKind,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSpec {
    /// The app's own name for the conversation: opening the same name again gives the same history back.
    pub conversation: String,
    pub title: String,
    pub tools: Vec<AppToolSpec>,
    pub context: Vec<ContextItem>,
    /// A model id from [`Assistant::models`] and a role id from [`Assistant::roles`]; none: the person's choice in Settings.
    pub model: Option<String>,
    pub role: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    /// The conversation existed already: its history is there.
    pub resumed: bool,
}

/// One choice of a list (a model, a role). F-SDK-8900: besides the `id` and the `label` a model choice carries TYPED fields, so a window no longer reads
/// them out of the label (`provider · model · detail`). Every typed field has a default and is left out of the wire when empty, so an older core or window that
/// knows only `id` and `label` still works both ways; build one with [`Choice::new`] (or `..Default::default()`) so a field added later breaks nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// The provider or vendor the model comes from (`Ollama`, `Copilot`); empty: not said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider: String,
    /// The model's own name, without the provider; empty: not said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The context size in tokens; 0: not said.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub context: u64,
    /// What it costs, in the words of the source (`1x`, `free`); empty: not said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cost: String,
    /// The model cannot be used until the person signs in to its provider.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sign_in: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Written by hand (not derived) so the derive list of the type, which the core-surface golden records, does not change.
impl Default for Choice {
    fn default() -> Choice {
        Choice { id: String::new(), label: String::new(), provider: String::new(), name: String::new(), context: 0, cost: String::new(), sign_in: false }
    }
}

impl Choice {
    /// A choice with only an id and a label (every typed field says nothing).
    pub fn new(id: &str, label: &str) -> Choice {
        Choice { id: id.into(), label: label.into(), ..Default::default() }
    }

    /// A model choice with its typed fields; the label is made the way the windows have always read it, `provider · name`, so an older window shows the same words.
    pub fn model(id: &str, provider: &str, name: &str, context: u64, cost: &str, sign_in: bool) -> Choice {
        let mut label = format!("{provider} \u{b7} {name}");
        if context > 0 {
            label.push_str(&format!(" \u{b7} {}k context", context / 1000));
        }
        if !cost.is_empty() {
            label.push_str(&format!(" \u{b7} {cost}"));
        }
        if sign_in {
            label.push_str(" \u{b7} Sign in first");
        }
        Choice { id: id.into(), label, provider: provider.into(), name: name.into(), context, cost: cost.into(), sign_in }
    }
}

/// What a session tells the app, in order. [`Assistant::poll`] hands each event out once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistEvent {
    /// The answer so far, while the model is still writing it (replaces the earlier partial).
    Partial { text: String },
    /// A line from the assistant's safety net or the core (a retry, a limit).
    Note { text: String },
    /// The model asked for a tool (shown in the conversation; `tool` is the app's plain name).
    ToolRequest { call: String, tool: String, args: String },
    /// A card: the person must decide before the call runs.
    Approval { call: String, tool: String, summary: String, detail: String },
    /// F-ASK-1: the assistant asks the person a typed question (`ask_user`): buttons, radio rows, checkbox rows or a searchable list. The turn waits; the person
    /// answers with [`Assistant::answer`] on this call (`ok` false skips; `text` is [`crate::askuser::encode_wire`]).
    Question { call: String, question: crate::askuser::Question },
    /// How a call was decided: `by` is `auto` (a safe tool), `user` or `system` (timeout, denied by policy).
    Decision { call: String, tool: String, approved: bool, by: String },
    /// Run this app tool now and answer with [`Assistant::answer`].
    ToolCall { call: String, tool: String, args: String },
    ToolResult { call: String, tool: String, ok: bool, text: String },
    Final { text: String },
    Failed { error: String },
    Stopped { reason: String },
    /// KI-44902: what the latest request offered and cost: `offered` of `total` tools, and its parts in tokens (about, as the core counts them).
    Budget { offered: u32, total: u32, system: u64, tools: u64, history: u64, outputs: u64 },
}

impl AssistEvent {
    /// The turn is over: nothing more comes until the next message.
    pub fn ends_turn(&self) -> bool {
        matches!(self, AssistEvent::Final { .. } | AssistEvent::Failed { .. } | AssistEvent::Stopped { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRole {
    User,
    Assistant,
    /// A tool the app ran for the assistant (the result text).
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub role: HistoryRole,
    pub text: String,
}

/// The reason a request is refused, as a sentence for the person; used by every implementation so the words are the same.
pub fn check_spec(app: &str, spec: &SessionSpec) -> Result<(), String> {
    check_app(app)?;
    if spec.conversation.is_empty() || spec.conversation.len() > MAX_CONVERSATION || spec.conversation.chars().any(char::is_control) {
        return Err(format!("the conversation name must be 1 to {MAX_CONVERSATION} characters without control characters"));
    }
    if spec.tools.len() > MAX_TOOLS {
        return Err(format!("an app may offer at most {MAX_TOOLS} tools to its assistant"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for t in &spec.tools {
        check_tool(t)?;
        if !seen.insert(t.name.as_str()) {
            return Err(format!("the tool `{}` is offered twice", t.name));
        }
    }
    check_context(&spec.context)
}

pub fn check_app(app: &str) -> Result<(), String> {
    let ok = !app.is_empty() && app.len() <= MAX_APP_ID && app.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && app.starts_with(|c: char| c.is_ascii_lowercase());
    if ok { Ok(()) } else { Err("the app name must be lower-case letters, digits and `-`, starting with a letter".into()) }
}

pub fn check_tool(t: &AppToolSpec) -> Result<(), String> {
    let name_ok = !t.name.is_empty() && t.name.len() <= MAX_TOOL_NAME && t.name.starts_with(|c: char| c.is_ascii_lowercase()) && t.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !name_ok {
        return Err(format!("the tool name `{}` must be lower-case letters, digits and `_`, starting with a letter, at most {MAX_TOOL_NAME} long", t.name.chars().take(MAX_TOOL_NAME).collect::<String>()));
    }
    if t.description.is_empty() || t.description.len() > MAX_TOOL_DESCRIPTION {
        return Err(format!("the tool `{}` needs a description of at most {MAX_TOOL_DESCRIPTION} characters", t.name));
    }
    if t.schema.len() > MAX_SCHEMA {
        return Err(format!("the schema of `{}` is longer than {MAX_SCHEMA} characters", t.name));
    }
    match serde_json::from_str::<serde_json::Value>(&t.schema) {
        Ok(v) if v.is_object() => Ok(()),
        _ => Err(format!("the schema of `{}` is not a JSON object", t.name)),
    }
}

pub fn check_context(items: &[ContextItem]) -> Result<(), String> {
    if items.iter().filter(|c| !is_reserved_item(&c.name)).count() > MAX_CONTEXT_ITEMS {
        return Err(format!("at most {MAX_CONTEXT_ITEMS} context items may be attached"));
    }
    let mut total = 0;
    for c in items {
        if is_reserved_item(&c.name) {
            // a setting of the person, not data: a short word that counts for nothing against the limits of the context
            if c.text.len() > 64 {
                return Err(format!("the setting `{}` is at most 64 characters (this one is {}): name fewer tools", c.name, c.text.len()));
            }
            continue;
        }
        if c.name.is_empty() || c.name.len() > 80 || c.name.chars().any(char::is_control) {
            return Err("a context item needs a name of 1 to 80 characters".into());
        }
        if c.text.len() > MAX_CONTEXT_ITEM {
            return Err(format!("the context item `{}` is longer than {} KB", c.name, MAX_CONTEXT_ITEM / 1024));
        }
        total += c.text.len();
    }
    if total > MAX_CONTEXT_TOTAL {
        return Err(format!("the attached context is longer than {} KB together", MAX_CONTEXT_TOTAL / 1024));
    }
    Ok(())
}

pub fn check_message(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("the message is empty".into());
    }
    if text.len() > MAX_MESSAGE {
        return Err(format!("the message is longer than {} KB", MAX_MESSAGE / 1024));
    }
    Ok(())
}

/// The name the model sees for an app's tool.
pub fn model_tool_name(app: &str, tool: &str) -> String {
    format!("app_{}_{}", app.replace('-', "_"), tool)
}

/// The assistant of the core, as an app embeds it. Every call names the signed-in person; a session belongs to the person who opened
/// it and to the app that named itself at `open`, and another person's session id is refused like an unknown one.
pub trait Assistant: Send + Sync {
    /// The models the person may choose between for an embedded assistant (the first is the default). Empty: this core has no assistant.
    fn models(&self, _user: &str) -> Vec<Choice> {
        Vec::new()
    }
    /// The roles (how the assistant behaves) the person may choose between.
    fn roles(&self, _user: &str) -> Vec<Choice> {
        Vec::new()
    }
    /// Open (or reopen) the conversation `spec.conversation` of `app` for `user`. The tools and the context replace those of an earlier open.
    fn open(&self, _user: &str, _app: &str, _spec: &SessionSpec) -> Result<SessionInfo, String> {
        Err("this core has no embedded assistant".into())
    }
    /// Replace the attached context (the person moved to another document or selected something else).
    fn set_context(&self, _user: &str, _session: &str, _context: &[ContextItem]) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    /// Change the model and the role of the session (`None` keeps the current one).
    fn choose(&self, _user: &str, _session: &str, _model: Option<&str>, _role: Option<&str>) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    /// A message from the person. Refused while the previous turn is still running.
    fn send(&self, _user: &str, _session: &str, _text: &str) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    /// The events since the last call, in order.
    fn poll(&self, _user: &str, _session: &str) -> Vec<AssistEvent> {
        Vec::new()
    }
    /// The person's answer to an [`AssistEvent::Approval`] card.
    fn decide(&self, _user: &str, _session: &str, _call: &str, _approve: bool) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    /// The app's answer to an [`AssistEvent::ToolCall`].
    fn answer(&self, _user: &str, _session: &str, _call: &str, _ok: bool, _text: &str) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    /// Stop the turn that is running (the model is cancelled, a waiting approval is denied).
    fn cancel(&self, _user: &str, _session: &str) -> Result<(), String> {
        Err("this core has no embedded assistant".into())
    }
    fn history(&self, _user: &str, _session: &str) -> Vec<HistoryEntry> {
        Vec::new()
    }
    /// Close the session (the history of the conversation is kept for the next open).
    fn close(&self, _user: &str, _session: &str) {}
    /// Whether the person kept the approval mode `kept` (F-SDK-7416): new sessions of theirs start with it. The mode of a session is set with the
    /// reserved context item [`APPROVALS_ITEM`].
    /// F-IDE-42: may this person pick Hands-off now? True only where the core knows the computer is a trusted dev computer. A core that does not say
    /// answers no (the default), and a word the core does not offer is refused when it is sent, whatever a window shows.
    fn hands_off_offered(&self, _user: &str) -> bool {
        false
    }
    fn approvals_kept(&self, _user: &str) -> bool {
        false
    }
    /// F-SDK-7501: the whole seconds left before the card of `call` in `session` times out into denied, while it waits. `None`: the core does not say
    /// (an older core, a card that is not waiting, another person's session): the window then draws no countdown. Additive: the default says nothing.
    fn approval_left(&self, _user: &str, _session: &str, _call: &str) -> Option<u64> {
        None
    }
    /// F-SDK-624d: the picture of an address a model wrote in an answer (`![words](address)`). The CORE fetches it (the window never does), decides whether it may, asks the person first
    /// where it must, logs the decision and keeps the size and the number within limits. Never blocks: a fetch that takes time answers [`AnswerPicture::Pending`] and the window asks again.
    /// Additive: the default offers nothing, so a core that does not fetch pictures leaves the named box as the picture.
    fn picture(&self, _user: &str, _session: &str, _url: &str) -> AnswerPicture {
        AnswerPicture::NotOffered
    }
}

/// F-SDK-624d: the core's answer to the ask for the picture of an address in an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum AnswerPicture {
    /// This core fetches no pictures of answers.
    NotOffered,
    /// The fetch is running: ask again on the next beat.
    Pending,
    /// The picture, as 8-bit red, green, blue, alpha, row after row (`width * height * 4` bytes).
    Ready { width: u32, height: u32, rgba: Vec<u8> },
    /// The core refused or could not fetch it, in a sentence (the person said no, the address is not allowed, too big, no network).
    Failed(String),
}

/// The assistant of a core that has none: every call is refused with a sentence, the lists are empty.
pub struct NoAssistant;

impl Assistant for NoAssistant {}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str) -> AppToolSpec {
        AppToolSpec { name: name.into(), description: "adds a note".into(), schema: "{\"type\":\"object\"}".into(), approval: ToolApproval::Ask }
    }

    fn spec(tools: Vec<AppToolSpec>) -> SessionSpec {
        SessionSpec { conversation: "main".into(), title: "T".into(), tools, ..Default::default() }
    }

    #[test]
    fn the_approval_mode_words_read_back_and_a_word_nobody_wrote_is_no_mode() {
        for m in [ApprovalsMode::Ask, ApprovalsMode::Session, ApprovalsMode::Kept] {
            assert_eq!(ApprovalsMode::parse(m.word()), Some(m));
        }
        assert_eq!(ApprovalsMode::parse(" kept "), Some(ApprovalsMode::Kept));
        for bad in ["", "auto", "SESSION", "yes", "ask first"] {
            assert_eq!(ApprovalsMode::parse(bad), None, "{bad:?}");
        }
        assert!(!ApprovalsMode::Ask.auto() && ApprovalsMode::Session.auto() && ApprovalsMode::Kept.auto());
        assert_eq!(ApprovalsMode::default(), ApprovalsMode::Ask);
    }

    #[test]
    fn the_tools_that_change_what_the_app_may_do_ask_in_every_mode() {
        for t in ["chat_approvals_set", "chat_agent_set", "chat_dictate"] {
            assert!(is_ask_always(t), "{t}");
        }
        for t in ["add_note", "chat_edit_open", "chat_switches", ""] {
            assert!(!is_ask_always(t), "{t}");
        }
    }

    #[test]
    fn the_settings_items_are_reserved_short_words_that_do_not_count_against_the_context() {
        let item = |n: &str, t: &str| ContextItem { kind: ContextKind::Other, name: n.into(), text: t.into() };
        let mut v: Vec<ContextItem> = (0..MAX_CONTEXT_ITEMS).map(|i| item(&format!("d{i}"), "t")).collect();
        v.extend([item(TOOLS_LIMIT_ITEM, "all"), item(APPROVALS_ITEM, "kept"), item(AGENT_ITEM, "on")]);
        assert!(check_context(&v).is_ok());
        assert!(check_context(&[item(APPROVALS_ITEM, &"x".repeat(65))]).unwrap_err().contains("at most 64 characters"));
        v.push(item("one more", "t"));
        assert!(check_context(&v).is_err(), "the ninth real item is still too many");
        assert!(is_reserved_item(APPROVALS_ITEM) && is_reserved_item(AGENT_ITEM) && !is_reserved_item("iyakki.other"));
    }

    // KI-40700: a pick of many tools is refused in words that name the cause and the way out
    #[test]
    fn a_too_long_tools_pick_is_refused_with_the_limit_and_what_to_do() {
        let item = |n: &str, t: &str| ContextItem { kind: ContextKind::Other, name: n.into(), text: t.into() };
        let e = check_context(&[item(TOOLS_LIMIT_ITEM, &"x".repeat(65))]).unwrap_err();
        assert!(e.contains("at most 64 characters") && e.contains("fewer tools") && !e.contains("short word"), "{e}");
    }

    // F-SDK-7501 (written before the call): a core that does not say how long a card has left says nothing, so no countdown is drawn.
    #[test]
    fn a_core_with_no_assistant_does_not_say_how_long_a_card_has_left() {
        assert_eq!(NoAssistant.approval_left("anyone", "s", "c1"), None);
    }

    // F-SDK-8900 (written before the fields): the typed fields are additive. An old reader that knows only id and label reads a new answer, a new reader reads
    // an old answer with the fields at their defaults, and the label of a typed model is the one the windows always parsed.
    #[test]
    fn a_model_choice_has_typed_fields_that_are_additive_on_the_wire_and_default_when_absent() {
        let old: Choice = serde_json::from_str(r#"{"id":"a","label":"Ollama \u00b7 llama"}"#).unwrap();
        assert_eq!((old.provider.as_str(), old.name.as_str(), old.context, old.cost.as_str(), old.sign_in), ("", "", 0, "", false));
        assert_eq!(old, Choice::new("a", "Ollama \u{b7} llama"));
        let plain = serde_json::to_string(&Choice::new("a", "A")).unwrap();
        assert_eq!(plain, r#"{"id":"a","label":"A"}"#, "an untyped choice is the old wire form");
        let m = Choice::model("copilot/gpt-6.1-sol", "Copilot", "GPT 6.1 Sol", 200_000, "1x", true);
        assert_eq!(m.label, "Copilot \u{b7} GPT 6.1 Sol \u{b7} 200k context \u{b7} 1x \u{b7} Sign in first");
        let back: Choice = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        let json: serde_json::Value = serde_json::to_value(&m).unwrap();
        assert_eq!((json["provider"].as_str(), json["context"].as_u64(), json["sign_in"].as_bool()), (Some("Copilot"), Some(200_000), Some(true)));
    }

    #[test]
    fn a_core_with_no_assistant_has_kept_no_mode() {
        assert!(!NoAssistant.approvals_kept("anyone"));
    }

    #[test]
    fn the_limits_refuse_with_a_sentence() {
        assert!(check_spec("sample", &spec(vec![tool("add_note")])).is_ok());
        assert!(check_spec("Sample", &spec(vec![])).unwrap_err().contains("lower-case"));
        assert!(check_spec("sample", &spec(vec![tool("Add")])).unwrap_err().contains("tool name"));
        assert!(check_spec("sample", &spec(vec![tool("a"), tool("a")])).unwrap_err().contains("twice"));
        let mut bad = tool("x");
        bad.schema = "[1]".into();
        assert!(check_spec("sample", &spec(vec![bad])).unwrap_err().contains("not a JSON object"));
        let many: Vec<_> = (0..=MAX_TOOLS).map(|i| tool(&format!("t{i}"))).collect();
        assert!(check_spec("sample", &spec(many)).unwrap_err().contains("at most"));
        let mut s = spec(vec![]);
        s.context = vec![ContextItem { kind: ContextKind::Document, name: "doc".into(), text: "x".repeat(MAX_CONTEXT_ITEM + 1) }];
        assert!(check_spec("sample", &s).unwrap_err().contains("longer"));
        assert!(check_message("  ").is_err() && check_message("hi").is_ok());
        assert_eq!(model_tool_name("my-app", "add_note"), "app_my_app_add_note");
    }

    #[test]
    fn a_core_with_no_assistant_refuses_and_lists_nothing() {
        let n = NoAssistant;
        assert!(n.models("u").is_empty() && n.roles("u").is_empty());
        assert!(n.open("u", "sample", &spec(vec![])).unwrap_err().contains("no embedded assistant"));
        assert!(n.send("u", "s", "hi").is_err() && n.poll("u", "s").is_empty());
    }

    #[test]
    fn events_have_a_stable_wire_shape() {
        let e = AssistEvent::Approval { call: "c1".into(), tool: "add_note".into(), summary: "Add a note".into(), detail: String::new() };
        let j = serde_json::to_string(&e).unwrap();
        assert_eq!(j, "{\"type\":\"approval\",\"call\":\"c1\",\"tool\":\"add_note\",\"summary\":\"Add a note\",\"detail\":\"\"}");
        assert_eq!(serde_json::from_str::<AssistEvent>(&j).unwrap(), e);
        assert!(AssistEvent::Final { text: String::new() }.ends_turn() && !AssistEvent::Partial { text: String::new() }.ends_turn());
    }

    // F-IDE-42 (written before the variant): Hands-off is a word of the contract; a word the core does not know stays refused; the contract has a
    // read of the trusted switch that a core without one answers no to.
    #[test]
    fn hands_off_is_a_word_of_the_contract_it_skips_cards_like_auto_and_an_unknown_word_is_still_refused() {
        assert_eq!(ApprovalsMode::parse("handsoff"), Some(ApprovalsMode::HandsOff));
        assert_eq!(ApprovalsMode::HandsOff.word(), "handsoff");
        assert!(ApprovalsMode::HandsOff.auto(), "it skips cards, so it needs the same yes-scope as the other skipping modes");
        for bad in ["hands-off", "Handsoff", "hands off", "autopilot", ""] {
            assert_eq!(ApprovalsMode::parse(bad), None, "{bad:?}");
        }
        assert!(!NoAssistant.hands_off_offered("anyone"), "a core that does not say is a core that does not offer it");
    }
}
