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
    /// The person's approval mode and agent switch (the Chat app's Approvals and Agent chips), shared with the app's desk; sent to the core before a message goes.
    settings: Option<SettingsSlot>,
    /// What the core has now of them (what was last sent).
    applied_settings: (String, String),
}

/// The slot the app's desk and its conversation ports share for the approval mode word (`ask`, `session`, `kept`) and the agent word (`on`, `off`);
/// empty: the person has not chosen, the core keeps what it has (F-SDK-7416).
pub type SettingsSlot = Arc<Mutex<(String, String)>>;

/// The slot the app's desk and its conversation ports share for the person's limit on the tools.
pub type LimitSlot = Arc<Mutex<api::ToolsLimit>>;

/// The slot the app's desk and its conversation ports share for what goes with the next message besides its words: files and passages, as context items.
pub type ItemsSlot = Arc<Mutex<Vec<api::ContextItem>>>;

impl CoreAssistantPort {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreAssistantPort {
        CoreAssistantPort { core, user: user.into(), app: app.into(), session: None, limit: None, applied: api::ToolsLimit::All, items: None, applied_items: Vec::new(), ctx: Vec::new(), settings: None, applied_settings: (String::new(), String::new()) }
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

    /// The port of an app whose person chooses the approval mode and the agent switch: `slot` holds the words the core is told before a message goes.
    pub fn with_settings(mut self, slot: SettingsSlot) -> CoreAssistantPort {
        self.settings = Some(slot);
        self
    }

    /// The context the core is given: the app's items, the files and passages that go with this message and, when the tools are limited, the reserved item that says so.
    fn context_with_limit(&self, limit: &api::ToolsLimit) -> Vec<api::ContextItem> {
        let mut v = self.ctx.clone();
        v.extend(self.applied_items.iter().cloned());
        if *limit != api::ToolsLimit::All {
            v.push(api::ContextItem { kind: api::ContextKind::Other, name: api::TOOLS_LIMIT_ITEM.into(), text: limit.text() });
        }
        if !self.applied_settings.0.is_empty() {
            v.push(api::ContextItem { kind: api::ContextKind::Other, name: api::APPROVALS_ITEM.into(), text: self.applied_settings.0.clone() });
        }
        if !self.applied_settings.1.is_empty() {
            v.push(api::ContextItem { kind: api::ContextKind::Other, name: api::AGENT_ITEM.into(), text: self.applied_settings.1.clone() });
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
    // F-SDK-8900: the typed fields of the core travel with the label
    v.into_iter().map(|c| Choice { id: c.id, label: c.label, provider: c.provider, name: c.name, context: c.context, cost: c.cost, sign_in: c.sign_in }).collect()
}

/// F-ASK-1: the core's typed question as the SDK's own (the same words, field by field).
pub(crate) fn ask_question(q: iyakki_core_api::askuser::Question) -> iyakki_ui_sdk::askquestion::AskQuestion {
    use iyakki_core_api::askuser::AskKind as K;
    use iyakki_ui_sdk::askquestion::{AskKind, AskOption, AskQuestion};
    AskQuestion {
        question: q.question,
        kind: match q.kind {
            K::YesNo => AskKind::YesNo,
            K::Choice => AskKind::Choice,
            K::Multi => AskKind::Multi,
            K::List => AskKind::List,
            K::Text => AskKind::Text,
        },
        options: q.options.into_iter().map(|o| AskOption { id: o.id, label: o.label, detail: o.detail }).collect(),
        multiple: q.multiple,
        default: q.default,
        allow_other: q.allow_other,
        skip: q.skip,
    }
}

fn event(e: api::AssistEvent) -> ChatEvent {
    use api::AssistEvent as E;
    match e {
        E::Partial { text } => ChatEvent::Partial(text),
        E::Note { text } => ChatEvent::Note(text),
        E::ToolRequest { call, tool, args } => ChatEvent::ToolRequest { call, tool, args },
        E::Approval { call, tool, summary, detail } => ChatEvent::Approval { call, tool, summary, detail },
        E::Question { call, question } => ChatEvent::Question { call, question: ask_question(question) },
        E::Decision { call, tool, approved, by } => ChatEvent::Decision { call, tool, approved, by },
        E::ToolCall { call, tool, args } => ChatEvent::ToolCall { call, tool, args },
        E::ToolResult { call, tool, ok, text } => ChatEvent::ToolResult { call, tool, ok, text },
        E::Final { text } => ChatEvent::Final(text),
        E::Failed { error } => ChatEvent::Failed(error),
        E::Stopped { reason } => ChatEvent::Stopped(reason),
        E::Budget { offered, total, system, tools, history, outputs } => ChatEvent::Budget { offered, total, system, tools, history, outputs },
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
        // a new conversation starts with the person's words (the core starts it at Ask first, or at the mode the person kept)
        let mut spec = spec;
        if let Some(w) = self.settings.as_ref().map(|l| l.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()) {
            self.applied_settings = w;
            let words = self.context_with_limit(&api::ToolsLimit::All).into_iter().filter(|c| c.name == api::APPROVALS_ITEM || c.name == api::AGENT_ITEM);
            spec.context.extend(words);
        }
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
        let want_settings = self.settings.as_ref().map(|l| l.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        let settings_changed = want_settings.as_ref().is_some_and(|w| *w != self.applied_settings);
        let limit_changed = want.as_ref().is_some_and(|w| *w != self.applied);
        let items_changed = want_items.as_ref().is_some_and(|w| *w != self.applied_items);
        if limit_changed || items_changed || settings_changed {
            let sid = self.id()?.to_string();
            let (limit, items) = (want.unwrap_or_else(|| self.applied.clone()), want_items.unwrap_or_else(|| self.applied_items.clone()));
            let (was_limit, was_items) = (std::mem::replace(&mut self.applied, limit.clone()), std::mem::replace(&mut self.applied_items, items));
            let was_settings = want_settings.map(|w| std::mem::replace(&mut self.applied_settings, w));
            let all = self.context_with_limit(&limit);
            if let Err(e) = self.core.assistant().set_context(&self.user, &sid, &all) {
                // the core refused (too much, too long): nothing changed, and the message does not go
                self.applied = was_limit;
                self.applied_items = was_items;
                if let Some(w) = was_settings {
                    self.applied_settings = w;
                }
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
        // R-2: ALLOW is the person's own press at the screen; Deny is taken from anywhere
        if approve {
            if let Some(why) = crate::card_gate::allow_refusal("chat") {
                return Err(refused(why.to_string()));
            }
        }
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

    /// F-SDK-7501: the core's own count of the seconds the card has left; none when the core does not say.
    fn approval_left(&mut self, call: &str) -> Option<u64> {
        self.core.assistant().approval_left(&self.user, self.id().ok()?, call)
    }

    /// F-SDK-624d: the picture of an address in an answer is the core's to fetch (its permission, its card, its limits); here the answer is only mapped.
    fn picture(&mut self, url: &str) -> iyakki_ui_sdk::assistant::PictureAnswer {
        use iyakki_core_api::assistant::AnswerPicture as A;
        use iyakki_ui_sdk::assistant::PictureAnswer as P;
        let Some(id) = self.session.as_deref() else { return P::NotOffered };
        match self.core.assistant().picture(&self.user, id, url) {
            A::NotOffered => P::NotOffered,
            A::Pending => P::Pending,
            A::Failed(w) => P::Failed(w),
            A::Ready { width, height, rgba } => {
                if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
                    return P::Failed("The picture's bytes do not fit its size (the core sent a broken picture).".into());
                }
                P::Ready(iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width, height, seq: 1, data: Arc::new(rgba) })
            }
        }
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

/// F-ASK-1: the SDK's question is the core's, word for word: the reserved item, the answer text and the mapping of every kind.
#[cfg(test)]
mod ask_tests {
    use super::*;
    use iyakki_core_api::askuser as core;
    use iyakki_ui_sdk::askquestion::{self as sdk, Outcome};

    #[test]
    fn the_reserved_item_and_the_answer_text_are_the_same_in_the_core_and_the_sdk() {
        assert_eq!(iyakki_ui_sdk::assistant::QUESTIONS_ITEM, iyakki_core_api::assistant::QUESTIONS_ITEM);
        assert!(iyakki_core_api::assistant::is_reserved_item(iyakki_ui_sdk::assistant::QUESTIONS_ITEM));
        for (o, a) in [
            (Outcome::Skip, core::Answer::skip()),
            (Outcome::Ids(vec!["a".into(), "b_c".into()]), core::Answer::ids(&["a", "b_c"])),
            (Outcome::Text("one two".into()), core::Answer::text("one two")),
            (Outcome::Ids(vec![]), core::Answer::default()),
        ] {
            assert_eq!(sdk::wire(&o), core::encode_wire(&a), "{o:?}");
            assert_eq!(core::decode_wire(&sdk::wire(&o)), a, "{o:?}");
        }
    }

    #[test]
    fn every_kind_maps_and_the_two_sides_judge_an_answer_alike() {
        let args = [
            serde_json::json!({"question": "ok?"}),
            serde_json::json!({"question": "q", "kind": "choice", "options": [{"id": "a", "label": "A", "detail": "d"}, "B"], "default": "a", "allow_other": true}),
            serde_json::json!({"question": "q", "kind": "multi", "options": ["A", "B", "C"], "skip": false}),
            serde_json::json!({"question": "q", "kind": "list", "multiple": true, "options": ["A", "B"]}),
            serde_json::json!({"question": "q", "kind": "text"}),
        ];
        let tries = [Outcome::Skip, Outcome::Ids(vec!["yes".into()]), Outcome::Ids(vec!["a".into()]), Outcome::Ids(vec!["o1".into(), "o2".into()]), Outcome::Ids(vec![]), Outcome::Text("x".into()), Outcome::Ids(vec!["zzz".into()])];
        for a in args {
            let q = core::parse(&a).unwrap();
            let s = ask_question(q.clone());
            assert_eq!((s.question.as_str(), s.options.len(), s.default.as_str(), s.allow_other, s.skip, s.multiple), (q.question.as_str(), q.options.len(), q.default.as_str(), q.allow_other, q.skip, q.multiple));
            assert_eq!((s.takes_many(), s.takes_text()), (q.takes_many(), q.takes_text()));
            for o in &tries {
                let wire = sdk::wire(o);
                let theirs = core::validate(&q, &core::decode_wire(&wire));
                assert_eq!(s.refuse(o).is_none(), theirs.is_ok(), "{a} / {o:?}: sdk {:?} core {:?}", s.refuse(o), theirs);
            }
        }
        let q = core::parse(&serde_json::json!({"question": "q", "kind": "multi", "options": ["Alpha", "Beta"]})).unwrap();
        let s = ask_question(q.clone());
        let o = Outcome::Ids(vec!["o1".into(), "o2".into()]);
        assert_eq!(s.shown(&o), core::shown_reply(&q, &core::decode_wire(&sdk::wire(&o))));
    }
}
