//! The assistant port: what an SDK app is handed so that it can embed the IYAKKI assistant (see [`crate::chatview::ChatView`]). Like the
//! storage port it carries no pixels and opens no socket: the host gives the app a port, and the port is the core's. One port is one
//! session (the person and the app are bound by the host), so no call names a session.
//!
//! The host-side meaning, in one paragraph: the core owns the model, the history and the person's approvals. The app declares its own
//! tools (a name, a description, a JSON Schema, and whether the person is asked first); the model can call only those. An app tool runs in
//! the app: the port hands out [`ChatEvent::ToolCall`], the app does the work on its own data and answers with [`AssistantPort::answer`].
//! A tool that changes something is `ask: true`: the core shows a card and waits for the person ([`ChatEvent::Approval`]), and writes the
//! audit line. [`ScriptedAssistant`] is the in-memory port for tests and the browser preview: a scripted model that follows the same rules.

use std::collections::{BTreeMap, VecDeque};

/// The most characters a scripted fake keeps of a message (the real core has its own limits and refuses with a sentence).
pub const MAX_TEXT: usize = 8 * 1024;

/// A tool the app offers to its own assistant. `schema` is JSON Schema text for the arguments object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: String,
    /// The person is asked before the tool runs (it changes something).
    pub ask: bool,
}

impl ToolSpec {
    pub fn new(name: &str, description: &str, schema: &str, ask: bool) -> ToolSpec {
        ToolSpec { name: name.into(), description: description.into(), schema: schema.into(), ask }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    Document,
    Form,
    Selection,
    Other,
}

/// Something the person is looking at in the app; the model reads it as untrusted data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextItem {
    pub kind: ContextKind,
    pub name: String,
    pub text: String,
}

impl ContextItem {
    pub fn new(kind: ContextKind, name: &str, text: &str) -> ContextItem {
        ContextItem { kind, name: name.into(), text: text.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionConfig {
    /// The app's own name for the conversation: opening the same name again gives the history back.
    pub conversation: String,
    pub title: String,
    pub tools: Vec<ToolSpec>,
    pub context: Vec<ContextItem>,
    pub model: Option<String>,
    pub role: Option<String>,
}

/// Lane K2 (keyless models): the id of a "Try without a key" row starts with this; the core marks the rows with the cost words below (the choice has no field for
/// them, so the core's `Choice` is unchanged). Kept equal to the core's own constants by a test in `iyakki-apps`.
pub const KEYLESS_PREFIX: &str = "keyless/";
/// The group the chooser draws them in (the choice's provider).
pub const KEYLESS_GROUP: &str = "Try without a key";
/// The cost word of the `default` choice when no model is set up on this computer at all (the first screen then offers a free one).
pub const COST_NO_MODEL: &str = "no model set up";
/// The start of the cost word of a keyless row the person agreed to (the service row goes on with the limit, `free, limited, 150 of 200 requests left this hour`).
pub const COST_ON: &str = "free, limited";
/// F-ASK-1: the reserved context item (`on`) a window adds when it draws the assistant's typed questions; only then does the core offer the session the tool `ask_user`.
/// Kept equal to `iyakki_core_api::assistant::QUESTIONS_ITEM` by a test in `iyakki-apps`.
pub const QUESTIONS_ITEM: &str = "iyakki.questions";
/// The tool of the consent card the core shows when a keyless model is picked before the person agreed to its service.
pub const KEYLESS_ENABLE_TOOL: &str = "keyless_enable";

/// One choice of a list (a model, a role). F-SDK-8900: a model choice carries TYPED fields from the core (provider, name, context size, cost, sign-in state)
/// beside the label, so a chooser no longer reads them out of `provider · model · detail`. All have defaults (an older core says none of them): build one with
/// [`Choice::new`] or `..Default::default()` so a field added later breaks no builder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// The provider or vendor of the model; empty: not said.
    pub provider: String,
    /// The model's own name; empty: not said.
    pub name: String,
    /// The context size in tokens; 0: not said.
    pub context: u64,
    /// The cost in the source's words; empty: not said.
    pub cost: String,
    /// The model needs a sign-in first.
    pub sign_in: bool,
}

impl Choice {
    /// A choice with only an id and a label.
    pub fn new(id: &str, label: &str) -> Choice {
        Choice { id: id.into(), label: label.into(), ..Default::default() }
    }

    /// Whether the core said anything typed about this choice (a chooser then uses the fields and not the label).
    pub fn is_typed(&self) -> bool {
        !self.provider.is_empty() && !self.name.is_empty()
    }
}

/// What the session tells the app, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatEvent {
    /// The answer so far (replaces the earlier partial).
    Partial(String),
    Note(String),
    ToolRequest { call: String, tool: String, args: String },
    /// A card: the person decides before the call runs.
    Approval { call: String, tool: String, summary: String, detail: String },
    /// F-ASK-1: the assistant asks a typed question and waits: the view draws buttons, radio rows, checkboxes or a searchable list and answers with
    /// [`AssistantPort::answer`] on this call (`ok` false skips; the text is [`crate::askquestion::wire`]).
    Question { call: String, question: crate::askquestion::AskQuestion },
    Decision { call: String, tool: String, approved: bool, by: String },
    /// Run this app tool now and answer it.
    ToolCall { call: String, tool: String, args: String },
    ToolResult { call: String, tool: String, ok: bool, text: String },
    Final(String),
    Failed(String),
    Stopped(String),
    /// KI-44902: what the latest request offered (`offered` of `total` tools) and cost, in tokens; the status line says it.
    Budget { offered: u32, total: u32, system: u64, tools: u64, history: u64, outputs: u64 },
}

impl ChatEvent {
    pub fn ends_turn(&self) -> bool {
        matches!(self, ChatEvent::Final(_) | ChatEvent::Failed(_) | ChatEvent::Stopped(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryLine {
    pub who: Speaker,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistError {
    /// The core refused, in a sentence for the person.
    Refused(String),
    /// This host has no assistant (a preview, a core without one).
    Unavailable,
}

impl AssistError {
    pub fn sentence(&self) -> String {
        match self {
            AssistError::Refused(s) => s.clone(),
            AssistError::Unavailable => "The assistant is not available here.".into(),
        }
    }
}

pub type AssistResult<T> = Result<T, AssistError>;

/// The assistant of this host, for one person and one app. A refusal is a sentence the app shows.
/// F-SDK-624d: what the core answers to the ask for the picture of an address in an answer. The core fetches (the view never does); it may keep the ask waiting.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureAnswer {
    /// This port fetches no pictures (the default): the picture stays the named box it was.
    NotOffered,
    /// The core is fetching it: ask again on the next beat.
    Pending,
    Ready(crate::canvas::Image),
    /// The core refused or could not fetch it, in a sentence.
    Failed(String),
}

pub trait AssistantPort {
    fn models(&mut self) -> Vec<Choice> {
        Vec::new()
    }
    fn roles(&mut self) -> Vec<Choice> {
        Vec::new()
    }
    /// Open (or reopen) the conversation. `true`: it existed and its history is there.
    fn open(&mut self, _cfg: &SessionConfig) -> AssistResult<bool> {
        Err(AssistError::Unavailable)
    }
    fn set_context(&mut self, _ctx: &[ContextItem]) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn choose(&mut self, _model: Option<&str>, _role: Option<&str>) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn send(&mut self, _text: &str) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        Vec::new()
    }
    fn decide(&mut self, _call: &str, _approve: bool) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn answer(&mut self, _call: &str, _ok: bool, _text: &str) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn cancel(&mut self) -> AssistResult<()> {
        Err(AssistError::Unavailable)
    }
    fn history(&mut self) -> Vec<HistoryLine> {
        Vec::new()
    }
    fn close(&mut self) {}
    /// The ticks the host wants between two reads of this port: (while an answer is coming, otherwise). `None`: the view's own pace (F-SDK-311).
    fn refresh_ticks(&self) -> Option<(u32, u32)> {
        None
    }
    /// After `open` said the conversation existed: whether it is still running (an answer is still coming), so the view follows it.
    fn running(&mut self) -> bool {
        false
    }
    /// F-SDK-7501: the seconds left before the card of `call` times out into denied, while it waits. `None`: the port does not say (no countdown).
    fn approval_left(&mut self, _call: &str) -> Option<u64> {
        None
    }
    /// F-SDK-624d: the picture of `url`, an address written in an answer (`![words](url)`). Never blocks: a slow fetch answers `Pending` and the view asks again.
    /// The core decides whether it fetches at all and how it asks the person first; a port that does not say `NotOffered`. Additive: the default offers nothing.
    fn picture(&mut self, _url: &str) -> PictureAnswer {
        PictureAnswer::NotOffered
    }
}

/// A host with no assistant: the chat view says so instead of failing.
pub struct NoAssistant;

impl AssistantPort for NoAssistant {}

/// One turn of the scripted model: text, and optionally a tool it asks for (the app's plain tool name and JSON arguments).
#[derive(Clone, Debug)]
pub struct Turn {
    pub text: String,
    pub call: Option<(String, String)>,
}

impl Turn {
    pub fn say(text: &str) -> Turn {
        Turn { text: text.into(), call: None }
    }
    pub fn call(text: &str, tool: &str, args: &str) -> Turn {
        Turn { text: text.into(), call: Some((tool.into(), args.into())) }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Idle,
    Approval(String),
    Answer(String),
    /// F-ASK-1: a typed question waits for the person.
    Question(String),
}

/// The in-memory port: a scripted model, the same approval rules as the core, every decision recorded in `audit`. For tests, the browser
/// preview and the sample's first run; share it with the test through [`ScriptedAssistant::handle`].
#[derive(Default)]
pub struct ScriptedAssistant {
    cfg: Option<SessionConfig>,
    script: VecDeque<Turn>,
    out: VecDeque<ChatEvent>,
    phase: Option<Phase>,
    history: Vec<HistoryLine>,
    pending: BTreeMap<String, (String, String)>,
    n_calls: usize,
    /// What the model was shown at each message: model, role and the context items.
    pub seen: Vec<String>,
    pub audit: Vec<String>,
    pub refuse: Option<String>,
    /// The port says its conversation is still running when it is opened again (a test of following one).
    pub running_on_resume: bool,
    /// The pace the port asks the view for (a test of the host-owned refresh).
    pub refresh: Option<(u32, u32)>,
    /// How many times the view read the port.
    pub polls: usize,
    /// Approvals, "auto-approve safe" (F-SDK-3500): a tool that asks is run without the card, EXCEPT the ones the policy marks ask-always
    /// ([`ASK_ALWAYS`] and `ask_always`). The core decides this in the real port; the made-up one follows the same rule.
    pub auto_safe: bool,
    /// Tool names the policy asks about every time, whatever the approval mode is.
    pub ask_always: Vec<String>,
    /// The agent is off (F-SDK-3501): no tool of the machine is used; a call the model makes is answered "the agent is off".
    pub agent_off: bool,
    /// More models the chooser lists after the two made-up ones (a test of the vendor chips and the search).
    pub extra_models: Vec<Choice>,
    /// Lane CT1: no model at all is offered (a machine with no model set up): the chooser has only its Settings, Models row.
    pub no_models: bool,
    /// A machine with no model set up but a list of choices: the default row says `no model set up` (what the real core does), so the first
    /// screen of the chat offers a free model when the list has `Try without a key` rows.
    pub no_model_set_up: bool,
    /// The seconds the waiting card has left before it times out (F-SDK-7501); a test sets and lowers it. `None`: the port says nothing about time.
    pub approval_left: Option<u64>,
    /// F-SDK-624d: what the made-up core answers to the ask for a picture, by address (an address not listed is `NotOffered`), and every address the view asked, in order.
    pub pictures: Vec<(String, PictureAnswer)>,
    pub picture_asks: Vec<String>,
    /// F-ASK-1: the answers the person gave to the typed questions, as `(call, ok, wire text)` (a skip is `ok` false).
    pub answers: Vec<(String, bool, String)>,
}

/// The tools of this app that change what the app may do (the approval mode, the agent, the microphone): the policy asks about them every time, in
/// every approval mode (the core's list, mirrored for the made-up port).
pub const ASK_ALWAYS: [&str; 3] = ["chat_approvals_set", "chat_agent_set", "chat_dictate"];

impl ScriptedAssistant {
    /// The context the session was last given (lane talesui: a test reads what the chat was told).
    pub fn context_given(&self) -> Vec<ContextItem> {
        self.cfg.as_ref().map(|c| c.context.clone()).unwrap_or_default()
    }
    /// The two "Try without a key" rows a core with no consent given yet lists (Lane K2), shaped as the real core's rows are (typed provider and name, the group the chooser draws them in,
    /// the cost words that say a yes is needed first, the label that joins the three). The conformance harness runs the same shape contract against these and the real core's list.
    pub fn with_keyless_rows(mut self) -> ScriptedAssistant {
        for (id, name) in [("keyless/kilo", "Kilo AI Gateway"), ("keyless/ovh", "OVHcloud AI Endpoints")] {
            let cost = "needs your yes first";
            self.extra_models.push(Choice { id: id.into(), label: format!("{KEYLESS_GROUP} \u{b7} {name} \u{b7} {cost}"), provider: KEYLESS_GROUP.into(), name: name.into(), context: 0, cost: cost.into(), sign_in: false });
        }
        self
    }

    pub fn new(script: Vec<Turn>) -> ScriptedAssistant {
        ScriptedAssistant { script: script.into(), ..Default::default() }
    }

    pub fn push_script(&mut self, turns: Vec<Turn>) {
        self.script.extend(turns);
    }

    /// Queue an event as if the model had produced it (a conversation that goes on while the view looks at it).
    pub fn push_event(&mut self, ev: ChatEvent) {
        self.out.push_back(ev);
    }

    /// F-ASK-1: the made-up model asks a typed question now (the turn waits until `answer` is called on `call`). The script goes on after the answer.
    pub fn push_question(&mut self, call: &str, q: crate::askquestion::AskQuestion) {
        self.pending.insert(call.to_string(), ("ask_user".into(), String::new()));
        self.out.push_back(ChatEvent::Question { call: call.into(), question: q });
        self.phase = Some(Phase::Question(call.into()));
    }

    fn advance(&mut self) {
        loop {
            let Some(turn) = self.script.pop_front() else {
                self.out.push_back(ChatEvent::Final("(the scripted model has nothing more to say)".into()));
                self.phase = Some(Phase::Idle);
                return;
            };
            if !turn.text.is_empty() {
                self.out.push_back(ChatEvent::Partial(turn.text.clone()));
            }
            let Some((tool, args)) = turn.call else {
                self.out.push_back(ChatEvent::Final(turn.text.clone()));
                self.history.push(HistoryLine { who: Speaker::Assistant, text: turn.text });
                self.phase = Some(Phase::Idle);
                return;
            };
            self.n_calls += 1;
            let call = format!("call-{}", self.n_calls);
            let spec = self.cfg.as_ref().and_then(|c| c.tools.iter().find(|t| t.name == tool)).cloned();
            let Some(spec) = spec else {
                self.out.push_back(ChatEvent::ToolResult { call, tool: tool.clone(), ok: false, text: format!("unknown tool `{tool}`") });
                continue;
            };
            self.pending.insert(call.clone(), (tool.clone(), args.clone()));
            self.out.push_back(ChatEvent::ToolRequest { call: call.clone(), tool: tool.clone(), args: args.clone() });
            if self.agent_off {
                self.out.push_back(ChatEvent::ToolResult { call, tool, ok: false, text: "the agent is off for this conversation".into() });
                continue;
            }
            let hard = ASK_ALWAYS.contains(&tool.as_str()) || self.ask_always.contains(&tool);
            if spec.ask && self.auto_safe && !hard {
                self.audit.push(format!("assistant.tool {tool} auto-approved"));
                self.out.push_back(ChatEvent::Decision { call: call.clone(), tool: tool.clone(), approved: true, by: "auto-approve".into() });
                self.out.push_back(ChatEvent::ToolCall { call: call.clone(), tool, args });
                self.phase = Some(Phase::Answer(call));
            } else if spec.ask {
                self.out.push_back(ChatEvent::Approval { call: call.clone(), tool, summary: spec.description, detail: args });
                self.phase = Some(Phase::Approval(call));
            } else {
                self.out.push_back(ChatEvent::Decision { call: call.clone(), tool: tool.clone(), approved: true, by: "auto".into() });
                self.out.push_back(ChatEvent::ToolCall { call: call.clone(), tool, args });
                self.phase = Some(Phase::Answer(call));
            }
            return;
        }
    }
}

impl AssistantPort for ScriptedAssistant {
    fn models(&mut self) -> Vec<Choice> {
        if self.no_models {
            return Vec::new();
        }
        let first_cost = if self.no_model_set_up { COST_NO_MODEL.to_string() } else { String::new() };
        let mut v = vec![Choice { id: "scripted".into(), label: "Scripted model".into(), cost: first_cost, ..Default::default() }, Choice { id: "second".into(), label: "Second model".into(), ..Default::default() }];
        v.extend(self.extra_models.iter().cloned());
        v
    }
    fn roles(&mut self) -> Vec<Choice> {
        vec![Choice { id: "assistant".into(), label: "Assistant".into(), ..Default::default() }, Choice { id: "concise".into(), label: "Concise".into(), ..Default::default() }]
    }
    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        if let Some(why) = &self.refuse {
            return Err(AssistError::Refused(why.clone()));
        }
        let resumed = self.cfg.as_ref().is_some_and(|c| c.conversation == cfg.conversation);
        self.audit.push(format!("assistant.open {}", cfg.conversation));
        self.cfg = Some(cfg.clone());
        self.phase.get_or_insert(Phase::Idle);
        Ok(resumed)
    }
    fn set_context(&mut self, ctx: &[ContextItem]) -> AssistResult<()> {
        self.cfg.as_mut().ok_or(AssistError::Unavailable)?.context = ctx.to_vec();
        Ok(())
    }
    fn choose(&mut self, model: Option<&str>, role: Option<&str>) -> AssistResult<()> {
        let c = self.cfg.as_mut().ok_or(AssistError::Unavailable)?;
        if let Some(m) = model {
            c.model = Some(m.into());
        }
        if let Some(r) = role {
            c.role = Some(r.into());
        }
        Ok(())
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(AssistError::Refused("the message is empty or too long".into()));
        }
        let c = self.cfg.clone().ok_or(AssistError::Unavailable)?;
        if self.phase != Some(Phase::Idle) {
            return Err(AssistError::Refused("the assistant is still answering the last message".into()));
        }
        self.history.push(HistoryLine { who: Speaker::User, text: text.into() });
        self.seen.push(format!("model={} role={} context=[{}]", c.model.as_deref().unwrap_or("default"), c.role.as_deref().unwrap_or("default"), c.context.iter().map(|i| format!("{:?} {}: {}", i.kind, i.name, i.text)).collect::<Vec<_>>().join(" | ")));
        self.advance();
        Ok(())
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        self.polls += 1;
        self.out.drain(..).collect()
    }
    fn refresh_ticks(&self) -> Option<(u32, u32)> {
        self.refresh
    }
    fn running(&mut self) -> bool {
        self.running_on_resume
    }
    fn approval_left(&mut self, call: &str) -> Option<u64> {
        if self.phase == Some(Phase::Approval(call.to_string())) {
            self.approval_left
        } else {
            None
        }
    }
    fn picture(&mut self, url: &str) -> PictureAnswer {
        self.picture_asks.push(url.to_string());
        self.pictures.iter().find(|(u, _)| u == url).map_or(PictureAnswer::NotOffered, |(_, a)| a.clone())
    }
    fn decide(&mut self, call: &str, approve: bool) -> AssistResult<()> {
        if self.phase != Some(Phase::Approval(call.to_string())) {
            return Err(AssistError::Refused("no approval is waiting for that call".into()));
        }
        let (tool, args) = self.pending.get(call).cloned().unwrap_or_default();
        self.out.push_back(ChatEvent::Decision { call: call.into(), tool: tool.clone(), approved: approve, by: "user".into() });
        self.audit.push(format!("assistant.tool {tool} {}", if approve { "approved" } else { "denied" }));
        if approve {
            self.out.push_back(ChatEvent::ToolCall { call: call.into(), tool, args });
            self.phase = Some(Phase::Answer(call.into()));
        } else {
            self.out.push_back(ChatEvent::ToolResult { call: call.into(), tool, ok: false, text: "the person did not allow it".into() });
            self.advance();
        }
        Ok(())
    }
    fn answer(&mut self, call: &str, ok: bool, text: &str) -> AssistResult<()> {
        if self.phase == Some(Phase::Question(call.to_string())) {
            self.answers.push((call.to_string(), ok, text.to_string()));
            self.audit.push(format!("assistant.question {}", if ok { "answered" } else { "skipped" }));
            self.out.push_back(ChatEvent::Decision { call: call.into(), tool: "ask_user".into(), approved: ok, by: "user".into() });
            self.advance();
            return Ok(());
        }
        if self.phase != Some(Phase::Answer(call.to_string())) {
            return Err(AssistError::Refused("no tool call is waiting for that answer".into()));
        }
        let (tool, _) = self.pending.get(call).cloned().unwrap_or_default();
        self.audit.push(format!("assistant.tool {tool} ran {}", if ok { "ok" } else { "failed" }));
        self.out.push_back(ChatEvent::ToolResult { call: call.into(), tool, ok, text: text.into() });
        self.history.push(HistoryLine { who: Speaker::Tool, text: text.into() });
        self.advance();
        Ok(())
    }
    fn cancel(&mut self) -> AssistResult<()> {
        if self.phase.as_ref().is_some_and(|p| *p != Phase::Idle) {
            self.out.push_back(ChatEvent::Stopped("stopped by the person".into()));
            self.phase = Some(Phase::Idle);
        }
        Ok(())
    }
    fn history(&mut self) -> Vec<HistoryLine> {
        self.history.clone()
    }
}

/// Lets a test (or the preview) keep a handle on the scripted port the app owns.
pub struct SharedAssistant(pub std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>);

impl SharedAssistant {
    pub fn new(script: Vec<Turn>) -> (SharedAssistant, std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>) {
        let h = std::rc::Rc::new(std::cell::RefCell::new(ScriptedAssistant::new(script)));
        (SharedAssistant(h.clone()), h)
    }
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $t:ty),*) -> $ret:ty;)*) => {
        $(fn $name(&mut self, $($arg: $t),*) -> $ret { self.0.borrow_mut().$name($($arg),*) })*
    };
}

impl AssistantPort for SharedAssistant {
    forward! {
        models() -> Vec<Choice>;
        roles() -> Vec<Choice>;
        open(cfg: &SessionConfig) -> AssistResult<bool>;
        set_context(ctx: &[ContextItem]) -> AssistResult<()>;
        choose(model: Option<&str>, role: Option<&str>) -> AssistResult<()>;
        send(text: &str) -> AssistResult<()>;
        poll() -> Vec<ChatEvent>;
        decide(call: &str, approve: bool) -> AssistResult<()>;
        answer(call: &str, ok: bool, text: &str) -> AssistResult<()>;
        cancel() -> AssistResult<()>;
        history() -> Vec<HistoryLine>;
    }
    fn close(&mut self) {
        self.0.borrow_mut().close()
    }
    fn refresh_ticks(&self) -> Option<(u32, u32)> {
        self.0.borrow().refresh
    }
    fn running(&mut self) -> bool {
        self.0.borrow_mut().running()
    }
    fn approval_left(&mut self, call: &str) -> Option<u64> {
        self.0.borrow_mut().approval_left(call)
    }
    fn picture(&mut self, url: &str) -> PictureAnswer {
        self.0.borrow_mut().picture(url)
    }
}
