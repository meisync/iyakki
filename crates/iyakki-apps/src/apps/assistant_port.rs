//! The SDK's `AssistantPort` over the core's assistant facet (`cx.core.assistant()`), for one person and one app: what an SDK app gets so
//! that it can embed the assistant (`iyakki_ui_sdk::chatview::ChatView`). The port only maps types; the core decides everything (the
//! account's agent switch, the model, the approvals, the audit lines), so a refusal arrives here as a sentence and is handed to the app.
//! `AuditLogSink` lets the core write its lines into the machine's audit log.

use std::sync::{Arc, Mutex};

use iyakki_core_api::assistant as api;
use iyakki_core_api::Core;
use iyakki_ui_sdk::assistant::{AssistError, AssistResult, AssistantPort, ChatEvent, Choice, ContextItem, ContextKind, HistoryLine, SessionConfig, Speaker};


pub use iyakki_chatrun::apps::AuditLogSink;

pub struct CoreAssistantPort {
    core: Arc<dyn Core>,
    user: String,
    app: String,
    session: Option<String>,
    /// The person's limit on the tools of the next message (the Chat app's Tools chip), shared with the app's desk; sent to the core before a message goes.
    limit: Option<Arc<Mutex<api::ToolsLimit>>>,
    /// The limit the core has now (what was last sent).
    applied: api::ToolsLimit,
    /// The files and the passages of the person's documents that go with the next message (the Chat app's File and My documents), shared with the app's desk.
    items: Option<ItemsSlot>,
    /// The items the core has now (what was last sent).
    applied_items: Vec<api::ContextItem>,
    /// The context the app attached last (the limit travels with it as one more item).
    ctx: Vec<api::ContextItem>,
}

/// The slot the app's desk and its conversation ports share for the person's limit on the tools.
pub type LimitSlot = Arc<Mutex<api::ToolsLimit>>;

/// The slot the app's desk and its conversation ports share for what goes with the next message besides its words: files and passages, as context items.
pub type ItemsSlot = Arc<Mutex<Vec<api::ContextItem>>>;

impl CoreAssistantPort {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreAssistantPort {
        CoreAssistantPort { core, user: user.into(), app: app.into(), session: None, limit: None, applied: api::ToolsLimit::All, items: None, applied_items: Vec::new(), ctx: Vec::new() }
    }

    /// The port of an app whose person can limit the tools of a message: `slot` holds the limit the next message goes with.
    pub fn with_limit(mut self, slot: LimitSlot) -> CoreAssistantPort {
        self.limit = Some(slot);
        self
    }

    /// The port of an app whose person can send files and passages of their documents with a message: `slot` holds them for the next message.
    pub fn with_items(mut self, slot: ItemsSlot) -> CoreAssistantPort {
        self.items = Some(slot);
        self
    }

    /// The context the core is given: the app's items, the files and passages that go with this message and, when the tools are limited, the reserved item that says so.
    fn context_with_limit(&self, limit: &api::ToolsLimit) -> Vec<api::ContextItem> {
        let mut v = self.ctx.clone();
        v.extend(self.applied_items.iter().cloned());
        if *limit != api::ToolsLimit::All {
            v.push(api::ContextItem { kind: api::ContextKind::Other, name: api::TOOLS_LIMIT_ITEM.into(), text: limit.text() });
        }
        v
    }

    fn id(&self) -> AssistResult<&str> {
        self.session.as_deref().ok_or(AssistError::Unavailable)
    }
}

fn refused(e: String) -> AssistError {
    if e.contains("no embedded assistant") { AssistError::Unavailable } else { AssistError::Refused(e) }
}

fn kind(k: ContextKind) -> api::ContextKind {
    match k {
        ContextKind::Document => api::ContextKind::Document,
        ContextKind::Form => api::ContextKind::Form,
        ContextKind::Selection => api::ContextKind::Selection,
        ContextKind::Other => api::ContextKind::Other,
    }
}

pub(crate) fn context(items: &[ContextItem]) -> Vec<api::ContextItem> {
    items.iter().map(|c| api::ContextItem { kind: kind(c.kind), name: c.name.clone(), text: c.text.clone() }).collect()
}

fn choices(v: Vec<api::Choice>) -> Vec<Choice> {
    v.into_iter().map(|c| Choice { id: c.id, label: c.label }).collect()
}

fn event(e: api::AssistEvent) -> ChatEvent {
    use api::AssistEvent as E;
    match e {
        E::Partial { text } => ChatEvent::Partial(text),
        E::Note { text } => ChatEvent::Note(text),
        E::ToolRequest { call, tool, args } => ChatEvent::ToolRequest { call, tool, args },
        E::Approval { call, tool, summary, detail } => ChatEvent::Approval { call, tool, summary, detail },
        E::Decision { call, tool, approved, by } => ChatEvent::Decision { call, tool, approved, by },
        E::ToolCall { call, tool, args } => ChatEvent::ToolCall { call, tool, args },
        E::ToolResult { call, tool, ok, text } => ChatEvent::ToolResult { call, tool, ok, text },
        E::Final { text } => ChatEvent::Final(text),
        E::Failed { error } => ChatEvent::Failed(error),
        E::Stopped { reason } => ChatEvent::Stopped(reason),
    }
}

impl AssistantPort for CoreAssistantPort {
    fn models(&mut self) -> Vec<Choice> {
        choices(self.core.assistant().models(&self.user))
    }

    fn roles(&mut self) -> Vec<Choice> {
        choices(self.core.assistant().roles(&self.user))
    }

    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        let spec = api::SessionSpec {
            conversation: cfg.conversation.clone(),
            title: cfg.title.clone(),
            tools: cfg
                .tools
                .iter()
                .map(|t| api::AppToolSpec { name: t.name.clone(), description: t.description.clone(), schema: t.schema.clone(), approval: if t.ask { api::ToolApproval::Ask } else { api::ToolApproval::Safe } })
                .collect(),
            context: context(&cfg.context),
            model: cfg.model.clone(),
            role: cfg.role.clone(),
        };
        self.ctx = spec.context.clone();
        let info = self.core.assistant().open(&self.user, &self.app, &spec).map_err(refused)?;
        self.session = Some(info.id);
        self.applied = api::ToolsLimit::All;
        self.applied_items.clear();
        Ok(info.resumed)
    }

    fn set_context(&mut self, ctx: &[ContextItem]) -> AssistResult<()> {
        self.ctx = context(ctx);
        let limit = self.applied.clone();
        let all = self.context_with_limit(&limit);
        self.core.assistant().set_context(&self.user, self.id()?, &all).map_err(refused)
    }

    fn choose(&mut self, model: Option<&str>, role: Option<&str>) -> AssistResult<()> {
        self.core.assistant().choose(&self.user, self.id()?, model, role).map_err(refused)
    }

    fn send(&mut self, text: &str) -> AssistResult<()> {
        // the person's limit on the tools goes to the core first, when it changed since the last message
        let want = self.limit.as_ref().map(|l| l.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        let want_items = self.items.as_ref().map(|l| l.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        let limit_changed = want.as_ref().is_some_and(|w| *w != self.applied);
        let items_changed = want_items.as_ref().is_some_and(|w| *w != self.applied_items);
        if limit_changed || items_changed {
            let sid = self.id()?.to_string();
            let (limit, items) = (want.unwrap_or_else(|| self.applied.clone()), want_items.unwrap_or_else(|| self.applied_items.clone()));
            let (was_limit, was_items) = (std::mem::replace(&mut self.applied, limit.clone()), std::mem::replace(&mut self.applied_items, items));
            let all = self.context_with_limit(&limit);
            if let Err(e) = self.core.assistant().set_context(&self.user, &sid, &all) {
                // the core refused (too much, too long): nothing changed, and the message does not go
                self.applied = was_limit;
                self.applied_items = was_items;
                return Err(refused(e));
            }
        }
        self.core.assistant().send(&self.user, self.id()?, text).map_err(refused)
    }

    fn poll(&mut self) -> Vec<ChatEvent> {
        match self.id() {
            Ok(id) => self.core.assistant().poll(&self.user, id).into_iter().map(event).collect(),
            Err(_) => Vec::new(),
        }
    }

    fn decide(&mut self, call: &str, approve: bool) -> AssistResult<()> {
        self.core.assistant().decide(&self.user, self.id()?, call, approve).map_err(refused)
    }

    fn answer(&mut self, call: &str, ok: bool, text: &str) -> AssistResult<()> {
        self.core.assistant().answer(&self.user, self.id()?, call, ok, text).map_err(refused)
    }

    fn cancel(&mut self) -> AssistResult<()> {
        self.core.assistant().cancel(&self.user, self.id()?).map_err(refused)
    }

    fn history(&mut self) -> Vec<HistoryLine> {
        let Ok(id) = self.id() else { return Vec::new() };
        self.core
            .assistant()
            .history(&self.user, id)
            .into_iter()
            .map(|h| HistoryLine { who: match h.role { api::HistoryRole::User => Speaker::User, api::HistoryRole::Assistant => Speaker::Assistant, api::HistoryRole::Tool => Speaker::Tool }, text: h.text })
            .collect()
    }

    fn close(&mut self) {
        if let Some(id) = self.session.take() {
            self.core.assistant().close(&self.user, &id);
        }
    }
}

impl Drop for CoreAssistantPort {
    fn drop(&mut self) {
        self.close();
    }
}
