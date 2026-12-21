//! The fake embedded assistant: a scripted model, no network, every decision recorded. It follows the same rules as the real one (limits
//! from `iyakki_core_api::assistant`, a session belongs to one person, an app tool that asks waits for the person, a tool the app did not
//! declare is a failure the model is told) so a test of an SDK app against it means the same thing as against the device.

use iyakki_core_api::assistant::{check_context, check_message, check_spec, AppToolSpec, AssistEvent, Assistant, Choice, ContextItem, HistoryEntry, HistoryRole, SessionInfo, SessionSpec, ToolApproval, ApprovalsMode, AGENT_ITEM, APPROVALS_ITEM, is_ask_always};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

/// One turn of the scripted model: some text, and optionally a tool it asks for (the app's plain tool name and the arguments as JSON text).
#[derive(Clone, Debug)]
pub struct FakeTurn {
    pub text: String,
    pub call: Option<(String, String)>,
}

impl FakeTurn {
    pub fn say(text: &str) -> FakeTurn {
        FakeTurn { text: text.into(), call: None }
    }
    pub fn call(text: &str, tool: &str, args: &str) -> FakeTurn {
        FakeTurn { text: text.into(), call: Some((tool.into(), args.into())) }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Idle,
    Running,
    Approval(String),
    Answer(String),
}

struct Session {
    user: String,
    app: String,
    conversation: String,
    tools: Vec<AppToolSpec>,
    context: Vec<ContextItem>,
    model: Option<String>,
    role: Option<String>,
    out: VecDeque<AssistEvent>,
    phase: Phase,
    history: Vec<HistoryEntry>,
    n_calls: usize,
    open: bool,
    /// The call that waits (for the person or the app): its tool name and arguments.
    pending: BTreeMap<String, (String, String)>,
    /// The approval mode and the agent switch the person set with the reserved items (F-SDK-7416).
    approvals: ApprovalsMode,
    agent_off: bool,
}

impl Session {
    fn pending_of(&self, call: &str) -> (String, String) {
        self.pending.get(call).cloned().unwrap_or_default()
    }
}

#[derive(Default)]
struct State {
    sessions: BTreeMap<String, Session>,
    script: VecDeque<FakeTurn>,
    audit: Vec<String>,
    /// What the model was shown at each `send`: the context items as `kind name: text`, the model and the role.
    seen: Vec<String>,
    next: u32,
    refuse_open: Option<String>,
    /// F-SDK-8303: the core lists no model (an offline computer or none set up); `models` answers empty.
    no_models: bool,
    /// KI-37600: the list is the one default row with the cost `no model set up`, as the real core lists it when nothing is set up.
    no_model_set_up: bool,
    /// The people who kept Auto-approve safe.
    kept: Vec<String>,
    /// F-IDE-42: this computer is a trusted dev computer (what the core knows; a test sets it).
    trusted: bool,
    /// F-SDK-8900: more models `models` lists after the two test ones (a typed one, to see the fields travel).
    extra_models: Vec<Choice>,
    /// F-SDK-7501: the seconds the waiting card has left (a test sets it; `None`: the core says nothing about time).
    approval_left: Option<u64>,
    /// F-SDK-624d: what the made-up core answers to the ask for a picture, by address.
    pictures: Vec<(String, iyakki_core_api::assistant::AnswerPicture)>,
}

#[derive(Default)]
pub struct FakeAssistant {
    st: Mutex<State>,
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeAssistant {
    pub fn new() -> FakeAssistant {
        FakeAssistant::default()
    }

    /// F-IDE-42: say that this computer is (or is no longer) a trusted dev computer. Hands-off is refused while it is not.
    pub fn set_hands_off_trusted(&self, on: bool) {
        lock(&self.st).trusted = on;
    }

    /// F-SDK-8900: list one more model after the two test ones. To remove: this method, the field and its use in `models`.
    pub fn add_model(&self, c: Choice) {
        lock(&self.st).extra_models.push(c);
    }

    /// F-SDK-7501: say how many seconds the waiting card has left (`None`: say nothing). To remove: this method, the field and `approval_left` below.
    pub fn set_approval_left(&self, secs: Option<u64>) {
        lock(&self.st).approval_left = secs;
    }

    /// F-SDK-624d: what the core answers when a window asks for the picture of `url` (an address not set is `NotOffered`). To remove: this method, the field and `picture` below.
    pub fn set_picture(&self, url: &str, answer: iyakki_core_api::assistant::AnswerPicture) {
        let mut st = lock(&self.st);
        st.pictures.retain(|(u, _)| u != url);
        st.pictures.push((url.to_string(), answer));
    }

    /// The account of every session that was opened (a test checks WHO the assistant ran as).
    pub fn session_users(&self) -> Vec<String> {
        lock(&self.st).sessions.values().map(|s| s.user.clone()).collect()
    }

    /// The turns the model will take, in order, over all the sessions (what a real model would decide).
    pub fn script(&self, turns: Vec<FakeTurn>) {
        lock(&self.st).script = turns.into();
    }

    /// The audit lines the core wrote (`assistant.open sample main`, `assistant.tool sample add_note approved by user`...).
    pub fn audit(&self) -> Vec<String> {
        lock(&self.st).audit.clone()
    }

    /// What the model was shown at each message.
    pub fn seen(&self) -> Vec<String> {
        lock(&self.st).seen.clone()
    }

    /// F-SDK-8303: make `models` answer empty (`true`) or the two test models again (`false`). To remove: delete this method, the field and the check in `models`.
    pub fn set_no_model_set_up(&self, on: bool) {
        lock(&self.st).no_model_set_up = on;
    }

    pub fn set_no_models(&self, on: bool) {
        lock(&self.st).no_models = on;
    }

    pub fn refuse_open(&self, why: Option<&str>) {
        lock(&self.st).refuse_open = why.map(str::to_string);
    }
}

/// The approval mode and the agent switch the reserved items carry, refused in a sentence when a word is none of the known ones.
fn settings_of(items: &[ContextItem]) -> Result<(Option<ApprovalsMode>, Option<bool>), String> {
    let mode = match items.iter().find(|c| c.name == APPROVALS_ITEM) {
        Some(c) => Some(ApprovalsMode::parse(&c.text).ok_or("the approval mode is ask, session or kept")?),
        None => None,
    };
    let agent = match items.iter().find(|c| c.name == AGENT_ITEM) {
        Some(c) => match c.text.trim() {
            "on" => Some(true),
            "off" => Some(false),
            _ => return Err("the agent switch is on or off".into()),
        },
        None => None,
    };
    Ok((mode, agent))
}

/// The sentence a window gets when it asks for Hands-off on a computer that is not a trusted dev computer (F-IDE-42).
const HANDS_OFF_REFUSED: &str = "Hands-off is only available on a trusted dev computer; the mode did not change.";

impl State {
    /// Apply the settings to a session: the mode `kept` is kept for the person, every change is one audit line of names.
    fn apply(&mut self, id: &str, mode: Option<ApprovalsMode>, agent: Option<bool>) {
        let Some(s) = self.sessions.get_mut(id) else { return };
        let (user, app) = (s.user.clone(), s.app.clone());
        if let Some(m) = mode.filter(|m| *m != s.approvals) {
            s.approvals = m;
            self.kept.retain(|u| u != &user);
            if m == ApprovalsMode::Kept {
                self.kept.push(user.clone());
            }
            self.audit.push(format!("assistant.approvals {app} {}", m.word()));
        }
        if let Some(on) = agent {
            let s = self.sessions.get_mut(id).expect("session");
            if on == s.agent_off {
                s.agent_off = !on;
                self.audit.push(format!("assistant.agent {app} {}", if on { "on" } else { "off" }));
            }
        }
    }

    fn advance(&mut self, id: &str) {
        loop {
            let Some(turn) = self.script.pop_front() else {
                let s = self.sessions.get_mut(id).expect("session");
                s.out.push_back(AssistEvent::Final { text: "(the scripted model has nothing more to say)".into() });
                s.phase = Phase::Idle;
                return;
            };
            let s = self.sessions.get_mut(id).expect("session");
            if !turn.text.is_empty() {
                s.out.push_back(AssistEvent::Partial { text: turn.text.clone() });
            }
            let Some((tool, args)) = turn.call else {
                s.out.push_back(AssistEvent::Final { text: turn.text.clone() });
                s.history.push(HistoryEntry { role: HistoryRole::Assistant, text: turn.text });
                s.phase = Phase::Idle;
                return;
            };
            s.n_calls += 1;
            let call = format!("call-{}", s.n_calls);
            let Some(spec) = s.tools.iter().find(|t| t.name == tool).cloned() else {
                s.out.push_back(AssistEvent::ToolResult { call, tool: tool.clone(), ok: false, text: format!("unknown tool `{tool}`") });
                continue;
            };
            s.pending.insert(call.clone(), (tool.clone(), args.clone()));
            s.out.push_back(AssistEvent::ToolRequest { call: call.clone(), tool: tool.clone(), args: args.clone() });
            if s.agent_off {
                s.out.push_back(AssistEvent::ToolResult { call, tool: tool.clone(), ok: false, text: "the agent is off for this conversation".into() });
                continue;
            }
            let skip = s.approvals.auto() && spec.approval == ToolApproval::Ask && !is_ask_always(&tool);
            match spec.approval {
                ToolApproval::Ask if skip => {
                    let app = s.app.clone();
                    s.out.push_back(AssistEvent::Decision { call: call.clone(), tool: tool.clone(), approved: true, by: "auto-approve".into() });
                    s.out.push_back(AssistEvent::ToolCall { call: call.clone(), tool: tool.clone(), args });
                    s.phase = Phase::Answer(call);
                    self.audit.push(format!("assistant.tool {app} {tool} approved by auto-approve"));
                }
                ToolApproval::Ask => {
                    s.out.push_back(AssistEvent::Approval { call: call.clone(), tool: tool.clone(), summary: format!("{}: {}", s.app, spec.description), detail: args });
                    s.phase = Phase::Approval(call);
                }
                ToolApproval::Safe => {
                    s.out.push_back(AssistEvent::Decision { call: call.clone(), tool: tool.clone(), approved: true, by: "auto".into() });
                    s.out.push_back(AssistEvent::ToolCall { call: call.clone(), tool, args });
                    s.phase = Phase::Answer(call);
                }
            }
            return;
        }
    }
}

impl Assistant for FakeAssistant {
    fn models(&self, _: &str) -> Vec<Choice> {
        if lock(&self.st).no_models {
            return Vec::new();
        }
        if lock(&self.st).no_model_set_up {
            return vec![Choice { id: "default".into(), label: "Settings model".into(), cost: iyakki_ui_sdk::assistant::COST_NO_MODEL.into(), ..Default::default() }];
        }
        let mut v = vec![Choice { id: "scripted".into(), label: "Scripted test model".into(), ..Default::default() }, Choice { id: "second".into(), label: "Second test model".into(), ..Default::default() }];
        v.extend(lock(&self.st).extra_models.iter().cloned());
        v
    }

    fn roles(&self, _: &str) -> Vec<Choice> {
        vec![Choice { id: "assistant".into(), label: "Assistant".into(), ..Default::default() }, Choice { id: "concise".into(), label: "Concise".into(), ..Default::default() }]
    }

    fn open(&self, user: &str, app: &str, spec: &SessionSpec) -> Result<SessionInfo, String> {
        check_spec(app, spec)?;
        check_context(&spec.context)?;
        let (mode, agent) = settings_of(&spec.context)?;
        if mode == Some(ApprovalsMode::HandsOff) && !lock(&self.st).trusted {
            return Err(HANDS_OFF_REFUSED.into());
        }
        let mut st = lock(&self.st);
        if let Some(why) = st.refuse_open.clone() {
            return Err(why);
        }
        let existing = st.sessions.iter().find(|(_, s)| s.user == user && s.app == app && s.conversation == spec.conversation).map(|(k, _)| k.clone());
        st.audit.push(format!("assistant.open {app} {}", spec.conversation));
        if let Some(id) = existing {
            let s = st.sessions.get_mut(&id).unwrap();
            s.tools = spec.tools.clone();
            s.context = spec.context.iter().filter(|c| c.name != APPROVALS_ITEM && c.name != AGENT_ITEM).cloned().collect();
            s.open = true;
            st.apply(&id, mode, agent);
            return Ok(SessionInfo { id, resumed: true });
        }
        st.next += 1;
        let id = format!("fake-session-{}", st.next);
        let approvals = if st.kept.iter().any(|u| u == user) { ApprovalsMode::Kept } else { ApprovalsMode::Ask };
        st.sessions.insert(id.clone(), Session { user: user.into(), app: app.into(), conversation: spec.conversation.clone(), tools: spec.tools.clone(), context: spec.context.iter().filter(|c| c.name != APPROVALS_ITEM && c.name != AGENT_ITEM).cloned().collect(), model: spec.model.clone(), role: spec.role.clone(), out: VecDeque::new(), phase: Phase::Idle, history: Vec::new(), n_calls: 0, open: true, pending: BTreeMap::new(), approvals, agent_off: false });
        st.apply(&id, mode, agent);
        Ok(SessionInfo { id, resumed: false })
    }

    fn set_context(&self, user: &str, session: &str, context: &[ContextItem]) -> Result<(), String> {
        check_context(context)?;
        let (mode, agent) = settings_of(context)?;
        if mode == Some(ApprovalsMode::HandsOff) && !lock(&self.st).trusted {
            return Err(HANDS_OFF_REFUSED.into());
        }
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user).ok_or("no such session")?;
        s.context = context.iter().filter(|c| c.name != APPROVALS_ITEM && c.name != AGENT_ITEM).cloned().collect();
        st.apply(session, mode, agent);
        Ok(())
    }

    fn choose(&self, user: &str, session: &str, model: Option<&str>, role: Option<&str>) -> Result<(), String> {
        let models = self.models(user);
        let roles = self.roles(user);
        if model.is_some_and(|m| !models.iter().any(|c| c.id == m)) {
            return Err("that model is not one of the choices".into());
        }
        if role.is_some_and(|r| !roles.iter().any(|c| c.id == r)) {
            return Err("that role is not one of the choices".into());
        }
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user).ok_or("no such session")?;
        if let Some(m) = model {
            s.model = Some(m.into());
        }
        if let Some(r) = role {
            s.role = Some(r.into());
        }
        Ok(())
    }

    fn send(&self, user: &str, session: &str, text: &str) -> Result<(), String> {
        check_message(text)?;
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user && s.open).ok_or("no such session")?;
        if s.phase != Phase::Idle {
            return Err("the assistant is still answering the last message".into());
        }
        s.history.push(HistoryEntry { role: HistoryRole::User, text: text.into() });
        s.phase = Phase::Running;
        let shown = format!("model={} role={} context=[{}]", s.model.as_deref().unwrap_or("default"), s.role.as_deref().unwrap_or("default"), s.context.iter().map(|c| format!("{} {}: {}", c.kind.word(), c.name, c.text)).collect::<Vec<_>>().join(" | "));
        st.seen.push(shown);
        st.advance(session);
        Ok(())
    }

    fn poll(&self, user: &str, session: &str) -> Vec<AssistEvent> {
        let mut st = lock(&self.st);
        match st.sessions.get_mut(session).filter(|s| s.user == user) {
            Some(s) => s.out.drain(..).collect(),
            None => Vec::new(),
        }
    }

    fn decide(&self, user: &str, session: &str, call: &str, approve: bool) -> Result<(), String> {
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user).ok_or("no such session")?;
        if s.phase != Phase::Approval(call.to_string()) {
            return Err("no approval is waiting for that call".into());
        }
        let app = s.app.clone();
        let (tool, args) = s.pending_of(call);
        s.out.push_back(AssistEvent::Decision { call: call.into(), tool: tool.clone(), approved: approve, by: "user".into() });
        if approve {
            s.out.push_back(AssistEvent::ToolCall { call: call.into(), tool: tool.clone(), args });
            s.phase = Phase::Answer(call.into());
        } else {
            s.out.push_back(AssistEvent::ToolResult { call: call.into(), tool: tool.clone(), ok: false, text: "the person did not allow it".into() });
            s.phase = Phase::Running;
        }
        st.audit.push(format!("assistant.tool {app} {tool} {} by user", if approve { "approved" } else { "denied" }));
        if !approve {
            st.advance(session);
        }
        Ok(())
    }

    fn answer(&self, user: &str, session: &str, call: &str, ok: bool, text: &str) -> Result<(), String> {
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user).ok_or("no such session")?;
        if s.phase != Phase::Answer(call.to_string()) {
            return Err("no tool call is waiting for that answer".into());
        }
        let (tool, _) = s.pending_of(call);
        s.out.push_back(AssistEvent::ToolResult { call: call.into(), tool: tool.clone(), ok, text: text.into() });
        s.history.push(HistoryEntry { role: HistoryRole::Tool, text: text.into() });
        s.phase = Phase::Running;
        let app = s.app.clone();
        st.audit.push(format!("assistant.tool {app} {tool} ran {}", if ok { "ok" } else { "failed" }));
        st.advance(session);
        Ok(())
    }

    fn cancel(&self, user: &str, session: &str) -> Result<(), String> {
        let mut st = lock(&self.st);
        let s = st.sessions.get_mut(session).filter(|s| s.user == user).ok_or("no such session")?;
        if s.phase != Phase::Idle {
            s.out.push_back(AssistEvent::Stopped { reason: "stopped by the person".into() });
            s.phase = Phase::Idle;
        }
        Ok(())
    }

    fn history(&self, user: &str, session: &str) -> Vec<HistoryEntry> {
        lock(&self.st).sessions.get(session).filter(|s| s.user == user).map(|s| s.history.clone()).unwrap_or_default()
    }

    fn approvals_kept(&self, user: &str) -> bool {
        lock(&self.st).kept.iter().any(|u| u == user)
    }

    fn hands_off_offered(&self, _user: &str) -> bool {
        lock(&self.st).trusted
    }

    fn approval_left(&self, user: &str, session: &str, call: &str) -> Option<u64> {
        let st = lock(&self.st);
        let s = st.sessions.get(session).filter(|s| s.user == user)?;
        if s.phase == Phase::Approval(call.to_string()) { st.approval_left } else { None }
    }

    fn picture(&self, user: &str, session: &str, url: &str) -> iyakki_core_api::assistant::AnswerPicture {
        let st = lock(&self.st);
        if !st.sessions.get(session).is_some_and(|s| s.user == user) {
            return iyakki_core_api::assistant::AnswerPicture::NotOffered;
        }
        st.pictures.iter().find(|(u, _)| u == url).map_or(iyakki_core_api::assistant::AnswerPicture::NotOffered, |(_, a)| a.clone())
    }

    fn close(&self, user: &str, session: &str) {
        if let Some(s) = lock(&self.st).sessions.get_mut(session).filter(|s| s.user == user) {
            s.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::assistant::ToolApproval;

    fn spec() -> SessionSpec {
        SessionSpec {
            conversation: "c".into(),
            tools: vec![AppToolSpec { name: "add".into(), description: "Add".into(), schema: "{\"type\":\"object\"}".into(), approval: ToolApproval::Ask }],
            ..Default::default()
        }
    }

    fn item(name: &str, text: &str) -> ContextItem {
        ContextItem { kind: iyakki_core_api::assistant::ContextKind::Other, name: name.into(), text: text.into() }
    }

    fn two_tools() -> SessionSpec {
        let mut s = spec();
        s.tools.push(AppToolSpec { name: "chat_approvals_set".into(), description: "Mode".into(), schema: "{\"type\":\"object\"}".into(), approval: ToolApproval::Ask });
        s
    }

    #[test]
    fn auto_approve_skips_the_card_of_a_tool_that_asks_but_never_of_one_the_policy_asks_about_every_time() {
        let a = FakeAssistant::new();
        a.script(vec![FakeTurn::call("", "add", "{}"), FakeTurn::call("", "chat_approvals_set", "{}")]);
        let s = a.open("u", "app", &two_tools()).unwrap();
        a.set_context("u", &s.id, &[item(APPROVALS_ITEM, "session")]).unwrap();
        a.send("u", &s.id, "go").unwrap();
        let ev = a.poll("u", &s.id);
        assert!(!ev.iter().any(|e| matches!(e, AssistEvent::Approval { .. })), "the safe ask is skipped: {ev:?}");
        assert!(ev.iter().any(|e| matches!(e, AssistEvent::Decision { by, .. } if by == "auto-approve")));
        a.answer("u", &s.id, "call-1", true, "ok").unwrap();
        let ev = a.poll("u", &s.id);
        assert!(ev.iter().any(|e| matches!(e, AssistEvent::Approval { tool, .. } if tool == "chat_approvals_set")), "the ask-always tool still asks: {ev:?}");
        assert!(a.audit().iter().any(|l| l == "assistant.approvals app session") && a.audit().iter().any(|l| l == "assistant.tool app add approved by auto-approve"));
    }

    #[test]
    fn the_kept_mode_is_kept_for_the_person_new_sessions_start_with_it_and_a_bad_word_changes_nothing() {
        let a = FakeAssistant::new();
        let s = a.open("u", "app", &spec()).unwrap();
        assert!(a.set_context("u", &s.id, &[item(APPROVALS_ITEM, "always")]).unwrap_err().contains("ask, session or kept"));
        assert!(!a.approvals_kept("u"));
        a.set_context("u", &s.id, &[item(APPROVALS_ITEM, "kept")]).unwrap();
        assert!(a.approvals_kept("u") && !a.approvals_kept("v"));
        let mut other = spec();
        other.conversation = "c2".into();
        a.script(vec![FakeTurn::call("", "add", "{}")]);
        let second = a.open("u", "app", &other).unwrap();
        a.send("u", &second.id, "go").unwrap();
        assert!(!a.poll("u", &second.id).iter().any(|e| matches!(e, AssistEvent::Approval { .. })), "the new session started with the kept mode");
        a.set_context("u", &second.id, &[item(APPROVALS_ITEM, "ask")]).unwrap();
        assert!(!a.approvals_kept("u"));
    }

    #[test]
    fn with_the_agent_off_a_tool_call_is_a_failure_the_model_is_told() {
        let a = FakeAssistant::new();
        a.script(vec![FakeTurn::call("", "add", "{}"), FakeTurn::say("done")]);
        let s = a.open("u", "app", &spec()).unwrap();
        a.set_context("u", &s.id, &[item(AGENT_ITEM, "off")]).unwrap();
        a.send("u", &s.id, "go").unwrap();
        let ev = a.poll("u", &s.id);
        assert!(ev.iter().any(|e| matches!(e, AssistEvent::ToolResult { ok: false, text, .. } if text.contains("agent is off"))) && !ev.iter().any(|e| matches!(e, AssistEvent::Approval { .. })), "{ev:?}");
    }

    #[test]
    fn the_fake_follows_the_core_rules_for_approval_answers_owners_and_cancel() {
        let a = FakeAssistant::new();
        a.script(vec![FakeTurn::call("", "add", "{}"), FakeTurn::say("done"), FakeTurn::call("", "add", "{}")]);
        let s = a.open("u", "app", &spec()).unwrap();
        assert!(a.open("v", "app", &spec()).unwrap().id != s.id, "another person gets a session of their own");
        a.send("u", &s.id, "go").unwrap();
        assert!(a.send("u", &s.id, "again").is_err(), "busy");
        assert!(a.answer("u", &s.id, "call-1", true, "x").is_err(), "no answer before the person decided");
        assert!(a.decide("v", &s.id, "call-1", true).is_err(), "not the owner");
        a.decide("u", &s.id, "call-1", true).unwrap();
        a.answer("u", &s.id, "call-1", true, "ok").unwrap();
        let ev = a.poll("u", &s.id);
        assert!(matches!(ev.last(), Some(AssistEvent::Final { text }) if text == "done"), "{ev:?}");
        a.send("u", &s.id, "more").unwrap();
        a.cancel("u", &s.id).unwrap();
        assert!(matches!(a.poll("u", &s.id).last(), Some(AssistEvent::Stopped { .. })));
        assert_eq!(a.audit()[0], "assistant.open app c");
        assert!(a.audit().iter().any(|l| l == "assistant.tool app add approved by user"));
        assert_eq!(a.history("u", &s.id).first().map(|h| h.text.as_str()), Some("go"));
    }

    // F-IDE-42 (written before the variant): the fake follows the real core's rule for the fourth word.
    #[test]
    fn hands_off_is_refused_where_the_computer_is_not_a_trusted_dev_computer_accepted_where_it_is_and_never_kept() {
        let a = FakeAssistant::new();
        let s = a.open("u", "app", &spec()).unwrap();
        assert!(!a.hands_off_offered("u"));
        let e = a.set_context("u", &s.id, &[item(APPROVALS_ITEM, "handsoff")]).unwrap_err();
        assert!(e.contains("trusted dev computer"), "{e}");
        assert!(a.audit().iter().all(|l| !l.contains("handsoff")), "a refusal changes nothing and writes nothing: {:?}", a.audit());
        a.set_hands_off_trusted(true);
        assert!(a.hands_off_offered("u"));
        a.set_context("u", &s.id, &[item(APPROVALS_ITEM, "handsoff")]).unwrap();
        assert!(a.audit().iter().any(|l| l == "assistant.approvals app handsoff"));
        assert!(!a.approvals_kept("u"), "Hands-off lasts the session: it is never kept for the person");
        // the trust going away drops it: the next reading of the mode skips no card
        a.set_hands_off_trusted(false);
        assert!(!a.hands_off_offered("u"));
    }

    // F-SDK-7501 (written before the call): the fake says the seconds a test set for the card that waits, for the person who owns the session, and
    // nothing for another call, another person or a card that was answered.
    #[test]
    fn the_time_left_of_a_waiting_card_is_the_one_a_test_set_and_only_for_the_owner_and_the_call_that_waits() {
        let a = FakeAssistant::new();
        a.script(vec![FakeTurn::call("adding", "add", "{}")]);
        let s = a.open("u", "app", &spec()).unwrap();
        assert_eq!(a.approval_left("u", &s.id, "c1"), None, "no card waits yet");
        a.send("u", &s.id, "go").unwrap();
        let call = a.poll("u", &s.id).into_iter().find_map(|e| if let AssistEvent::Approval { call, .. } = e { Some(call) } else { None }).expect("a card waits");
        assert_eq!(a.approval_left("u", &s.id, &call), None, "a core that was told nothing about time says nothing");
        a.set_approval_left(Some(42));
        assert_eq!(a.approval_left("u", &s.id, &call), Some(42));
        assert_eq!(a.approval_left("v", &s.id, &call), None, "another person's session is like an unknown one");
        assert_eq!(a.approval_left("u", &s.id, "other"), None, "only the call that waits");
        a.decide("u", &s.id, &call, true).unwrap();
        assert_eq!(a.approval_left("u", &s.id, &call), None, "an answered card has no time left");
    }

    // F-SDK-624d (written before the call): the fake answers the picture a test set, for the person who owns the session only; nothing otherwise.
    #[test]
    fn the_picture_of_an_address_is_the_one_a_test_set_and_only_for_the_owner_of_the_session() {
        use iyakki_core_api::assistant::AnswerPicture;
        let a = FakeAssistant::new();
        let s = a.open("u", "app", &spec()).unwrap();
        assert_eq!(a.picture("u", &s.id, "https://e.org/a.png"), AnswerPicture::NotOffered, "a core that was told nothing offers nothing");
        a.set_picture("https://e.org/a.png", AnswerPicture::Pending);
        assert_eq!(a.picture("u", &s.id, "https://e.org/a.png"), AnswerPicture::Pending);
        a.set_picture("https://e.org/a.png", AnswerPicture::Ready { width: 1, height: 1, rgba: vec![1, 2, 3, 4] });
        assert!(matches!(a.picture("u", &s.id, "https://e.org/a.png"), AnswerPicture::Ready { width: 1, .. }), "a new answer replaces the old");
        assert_eq!(a.picture("v", &s.id, "https://e.org/a.png"), AnswerPicture::NotOffered, "another person's session is like an unknown one");
        assert_eq!(a.picture("u", &s.id, "https://e.org/b.png"), AnswerPicture::NotOffered);
    }
}
