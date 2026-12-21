//! The chat tools of the SDK apps that are open on the screen, served to the person's assistant (F-SDK-2480, F-SDK-1605, D-APPTOOLS-01).
//!
//! An SDK app writes `tool_specs` and `run_tool` (PDF, Voice, Inbox, Tales, STORE and the rest) and the app lives in the screen program, while the
//! assistant's tool list and the approval card belong to the core. This facet is the bridge, and the core is on top of it at every step:
//!
//! * **The program serves, the core decides.** The screen program tells the core which tools its open apps offer ([`AppTools::publish`], again whenever the
//!   list changes) and then asks, as it polls ([`AppTools::next_call`]), whether the assistant called one; it answers the call with [`AppTools::answer`].
//!   Nothing flows from the core to the program except through that poll, so the socket stays a socket of calls from the program to the core.
//! * **The core merges.** [`ToolBroker::listed`] is what the core adds to the assistant's list for one person: every tool name carries the app's id as a prefix
//!   (`pdf__pdf_view_open`), so an app can never take the name of another app or of one of the account's own tools; a tool the program declares as asking is
//!   asked on the core's card; a program that is not connected (it did not publish or poll for [`AWAY_MS`]) offers nothing, and the tools are simply absent.
//! * **No more rights than the person.** The lists are per person and a person only reaches their own (the served object holds the signed-in account to
//!   argument 0, also on the raw wire); the run engine offers a tool only for an app the person's policy allows and the call is made as that person; the
//!   program cannot approve its own call, because the card belongs to the run engine and the answer of an app is untrusted text, like any tool output
//!   that comes from outside. A name, a schema or a description that does not fit the limits below is refused in words, not cut quietly.
//! * **Audited by names.** One audit line per call names the app and the tool, never the arguments or the answer.
//!
//! The broker is pure (a clock and locks); the fake core and the real core hold the same one, so the rules are the same everywhere.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The version of this facet. Additive changes only.
pub const APP_TOOLS_FACET_VERSION: u32 = 1;
/// Most tools one person's open apps may offer together.
pub const MAX_TOOLS: usize = 400;
/// Apps whose tools a full list never loses to the others, in this order after the program's own (KI-36802: 231 tools were published, 150 taken, and the
/// PDF, Board, Tales and chat-mode tools were among the left-out ones, so an outside agent never saw them). Then come all the other apps.
pub const PRIORITY_APPS: [&str; 6] = ["pdf", "tales", "board", "chat", "settings", "dash"];
/// The longest a description is (a longer one is refused).
pub const MAX_DESCRIPTION: usize = 600;
/// The longest the JSON Schema text of a tool's arguments is.
pub const MAX_SCHEMA: usize = 4096;
/// The longest the arguments of a call are.
pub const MAX_ARGS: usize = 16 * 1024;
/// The longest an app's answer is (a longer one is cut at a character, with a note).
pub const MAX_ANSWER: usize = 32 * 1024;
/// Calls of one person that may wait for the program at the same time.
pub const MAX_WAITING: usize = 8;
/// How long a call waits for the app's answer.
pub const CALL_WAIT_MS: u64 = 30_000;
/// The program counts as connected only while it published or polled this recently.
pub const AWAY_MS: u64 = 6_000;
/// What a core that takes no tools from the program says.
pub const NO_APP_TOOLS: &str = "this core takes no tools from the screen program";
/// The app id of the screen program's own tools (`shell__app_open`, `shell__tales_show`): taken first, so a full list of apps never leaves them out (KI-32100).
pub const SHELL_APP: &str = "shell";
/// The text between an app's id and a tool's name in the name the assistant sees.
pub const SEPARATOR: &str = "__";

/// What [`select`] makes of a published list: the tools taken, in the order of the list the assistant sees, and the names (`app__tool`) of those left out
/// (a tool that does not fit the limits, a repeat, or one beyond [`MAX_TOOLS`]).
pub struct Selection {
    pub taken: Vec<ProgramTool>,
    pub dropped: Vec<String>,
}

/// The rank of an app in a full list: the program's own first, then [`PRIORITY_APPS`], then the rest in the order given.
fn rank(app: &str) -> usize {
    if app == SHELL_APP {
        0
    } else {
        PRIORITY_APPS.iter().position(|a| *a == app).map_or(PRIORITY_APPS.len() + 1, |i| i + 1)
    }
}

/// Which tools of a published list are taken: the ones that fit the limits and are not repeated, the program's own and the priority apps first, up to [`MAX_TOOLS`].
pub fn select(tools: &[ProgramTool]) -> Selection {
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut keep = vec![false; tools.len()];
    let mut dropped: Vec<String> = Vec::new();
    let mut count = 0usize;
    let mut order: Vec<usize> = (0..tools.len()).collect();
    order.sort_by_key(|i| rank(&tools[*i].app)); // stable: the order inside an app stays
    for i in order {
        let t = &tools[i];
        if check_tool(t).is_some() || !seen.insert((t.app.clone(), t.name.clone())) || count >= MAX_TOOLS {
            dropped.push(prefixed(&t.app, &t.name));
            continue;
        }
        keep[i] = true;
        count += 1;
    }
    // the list keeps the order the program gave it
    let taken: Vec<ProgramTool> = tools.iter().zip(&keep).filter(|(_, k)| **k).map(|(t, _)| t.clone()).collect();
    Selection { taken, dropped }
}

/// The names left out, for one audit line: the first thirty, then how many more.
pub fn words(left: &[String]) -> String {
    let more = left.len().saturating_sub(30);
    let shown = left.iter().take(30).map(String::as_str).collect::<Vec<_>>().join(", ");
    if more > 0 { format!("{shown} and {more} more") } else { shown }
}

/// One tool of an open app as the program declares it. `schema` is JSON Schema text of the arguments object; `ask` means the person is asked first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramTool {
    pub app: String,
    pub name: String,
    pub description: String,
    pub schema: String,
    pub ask: bool,
}

/// One call the assistant made, waiting for the program to run it in the app. `tool` is the app's own name for it (no prefix); `args` is JSON text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub app: String,
    pub tool: String,
    pub args: String,
}

/// The program's side: tell the core what the open apps offer, take the calls, answer them. Every call is for one person (argument 0 on the wire).
pub trait AppTools: Send + Sync {
    /// Replace the list of this person's open apps' tools. Returns how many were taken; a tool that does not fit the limits is left out and the number tells.
    fn publish(&self, _user: &str, _tools: &[ProgramTool]) -> Result<usize, String> {
        Err(NO_APP_TOOLS.into())
    }
    /// The next call waiting for this person's apps, if any. Asking also says the program is there.
    fn next_call(&self, _user: &str) -> Option<ToolCall> {
        None
    }
    /// The app's answer to a call that was handed out (a sentence, or why it failed).
    fn answer(&self, _user: &str, _id: &str, _result: Result<String, String>) -> Result<(), String> {
        Err(NO_APP_TOOLS.into())
    }
}

/// The default of a core that takes no tools from the program.
#[derive(Default)]
pub struct NoAppTools;
impl AppTools for NoAppTools {}

/// The core's side: what is offered to the assistant of one person, and a call into the app.
pub trait OfferedTools: Send + Sync {
    /// The tools the person's open apps offer now, with the names the assistant sees (`app__tool`). Empty when the program is not connected.
    fn listed(&self, user: &str) -> Vec<ProgramTool>;
    /// Call one of the listed tools by the name the assistant sees; waits for the app's answer.
    fn call(&self, user: &str, name: &str, args: &str) -> Result<String, String>;
}

/// A word that can be part of a tool name: letters, digits, `_` and `-`.
fn word_ok(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The name the assistant sees for the tool `tool` of the app `app`.
pub fn prefixed(app: &str, tool: &str) -> String {
    format!("{app}{SEPARATOR}{tool}")
}

/// Why a tool does not fit, or `None` when it does.
pub fn check_tool(t: &ProgramTool) -> Option<String> {
    let who = format!("{}: {}", t.app, t.name);
    if !word_ok(&t.app) || t.app.len() > 32 || t.app.contains(SEPARATOR) {
        return Some(format!("{who}: an app id is letters, digits, _ and - (at most 32, no double underscore)"));
    }
    if !word_ok(&t.name) || prefixed(&t.app, &t.name).len() > 64 {
        return Some(format!("{who}: a tool name is letters, digits, _ and -, and with the app's id at most 64 characters"));
    }
    if t.description.chars().count() > MAX_DESCRIPTION {
        return Some(format!("{who}: the description is at most {MAX_DESCRIPTION} characters"));
    }
    if t.schema.len() > MAX_SCHEMA {
        return Some(format!("{who}: the schema is at most {MAX_SCHEMA} bytes"));
    }
    match serde_json::from_str::<serde_json::Value>(&t.schema) {
        Ok(v) if v.is_object() => None,
        _ => Some(format!("{who}: the schema is a JSON object")),
    }
}

struct Slot {
    tools: Vec<ProgramTool>,
    seen_ms: u64,
    queue: VecDeque<ToolCall>,
    /// Calls handed to the program or waiting in the queue: only these can be answered.
    open: BTreeSet<String>,
    answers: BTreeMap<String, Result<String, String>>,
}

impl Slot {
    fn new() -> Slot {
        Slot { tools: Vec::new(), seen_ms: 0, queue: VecDeque::new(), open: BTreeSet::new(), answers: BTreeMap::new() }
    }
}

#[derive(Default)]
struct Inner {
    next: u64,
    users: BTreeMap<String, Slot>,
    audit: Vec<String>,
}

/// The rules of the facet in one place: the program's side ([`AppTools`]) and the core's side ([`OfferedTools`]) over one set of lists.
pub struct ToolBroker {
    inner: Mutex<Inner>,
    cv: Condvar,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    wait: Duration,
}

impl Default for ToolBroker {
    fn default() -> ToolBroker {
        ToolBroker::new()
    }
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The broker of this program (the core's end and the program's end of one process share it).
pub fn shared() -> Arc<ToolBroker> {
    static_broker().clone()
}

/// [`shared`] as a reference (what a core's `app_tools()` hands out).
pub fn shared_ref() -> &'static ToolBroker {
    static_broker()
}

fn static_broker() -> &'static Arc<ToolBroker> {
    static B: OnceLock<Arc<ToolBroker>> = OnceLock::new();
    B.get_or_init(|| Arc::new(ToolBroker::new()))
}

impl ToolBroker {
    pub fn new() -> ToolBroker {
        ToolBroker { inner: Mutex::new(Inner::default()), cv: Condvar::new(), clock: Arc::new(wall_ms), wait: Duration::from_millis(CALL_WAIT_MS) }
    }

    /// A broker with the time told by `clock` (milliseconds) and a call that gives up after `wait` (a test).
    pub fn with_clock(clock: Arc<dyn Fn() -> u64 + Send + Sync>, wait: Duration) -> ToolBroker {
        ToolBroker { inner: Mutex::new(Inner::default()), cv: Condvar::new(), clock, wait }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The audit lines so far (names only).
    pub fn audit(&self) -> Vec<String> {
        self.lock().audit.clone()
    }

    fn log(g: &mut Inner, line: String) {
        g.audit.push(line);
        if g.audit.len() > 200 {
            g.audit.remove(0);
        }
    }

    /// Why each tool of a list that does not fit is refused, in words (what [`AppTools::publish`] counts).
    pub fn problems(tools: &[ProgramTool]) -> Vec<String> {
        tools.iter().filter_map(check_tool).collect()
    }
}

impl AppTools for ToolBroker {
    fn publish(&self, user: &str, tools: &[ProgramTool]) -> Result<usize, String> {
        let now = (self.clock)();
        let Selection { taken, dropped } = select(tools);
        let refused = dropped.len();
        let mut g = self.lock();
        let slot = g.users.entry(user.to_string()).or_insert_with(Slot::new);
        slot.seen_ms = now;
        let changed = slot.tools != taken;
        slot.tools = taken;
        let n = slot.tools.len();
        if changed || refused > 0 {
            Self::log(&mut g, format!("publish {user}: {n} tools, {refused} left out{}", if refused > 0 { format!(" ({})", words(&dropped)) } else { String::new() }));
        }
        Ok(n)
    }

    fn next_call(&self, user: &str) -> Option<ToolCall> {
        let now = (self.clock)();
        let mut g = self.lock();
        let slot = g.users.entry(user.to_string()).or_insert_with(Slot::new);
        slot.seen_ms = now;
        slot.queue.pop_front()
    }

    fn answer(&self, user: &str, id: &str, result: Result<String, String>) -> Result<(), String> {
        let mut g = self.lock();
        let Some(slot) = g.users.get_mut(user) else { return Err("no call of yours is waiting".into()) };
        if !slot.open.contains(id) {
            return Err("no call of yours is waiting under that id".into());
        }
        let result = result.map(|s| cut(s, MAX_ANSWER)).map_err(|e| cut(e, 2000));
        slot.answers.insert(id.to_string(), result);
        drop(g);
        self.cv.notify_all();
        Ok(())
    }
}

fn cut(s: String, max: usize) -> String {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [the answer was cut]", &s[..end])
}

impl OfferedTools for ToolBroker {
    fn listed(&self, user: &str) -> Vec<ProgramTool> {
        let now = (self.clock)();
        let g = self.lock();
        let Some(slot) = g.users.get(user) else { return Vec::new() };
        if now.saturating_sub(slot.seen_ms) > AWAY_MS {
            return Vec::new();
        }
        slot.tools.iter().map(|t| ProgramTool { name: prefixed(&t.app, &t.name), ..t.clone() }).collect()
    }

    fn call(&self, user: &str, name: &str, args: &str) -> Result<String, String> {
        if args.len() > MAX_ARGS {
            return Err(format!("the arguments are at most {MAX_ARGS} bytes"));
        }
        if !args.is_empty() && serde_json::from_str::<serde_json::Value>(args).is_err() {
            return Err("the arguments are JSON text".into());
        }
        let listed = self.listed(user);
        let Some(tool) = listed.iter().find(|t| t.name == name) else {
            return Err(format!("{name} is not offered by an open app (the app may have been closed)"));
        };
        let (app, own) = (tool.app.clone(), name[tool.app.len() + SEPARATOR.len()..].to_string());
        let id = {
            let mut g = self.lock();
            g.next += 1;
            let id = format!("tc{}", g.next);
            let slot = g.users.entry(user.to_string()).or_insert_with(Slot::new);
            if slot.open.len() >= MAX_WAITING {
                return Err("too many tool calls are waiting for the screen: try again in a moment".into());
            }
            slot.open.insert(id.clone());
            slot.queue.push_back(ToolCall { id: id.clone(), app: app.clone(), tool: own.clone(), args: args.to_string() });
            id
        };
        let deadline = Instant::now() + self.wait;
        let mut g = self.lock();
        let result = loop {
            if let Some(r) = g.users.get_mut(user).and_then(|s| s.answers.remove(&id)) {
                break r;
            }
            let now = Instant::now();
            if now >= deadline {
                break Err(format!("{app} did not answer in time"));
            }
            g = self.cv.wait_timeout(g, deadline - now).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        };
        if let Some(slot) = g.users.get_mut(user) {
            slot.open.remove(&id);
            slot.queue.retain(|c| c.id != id);
            slot.answers.remove(&id);
        }
        Self::log(&mut g, format!("call {user} {app}:{own} {}", if result.is_ok() { "done" } else { "failed" }));
        result
    }
}

#[cfg(test)]
#[path = "apptools_tests.rs"]
mod tests;
