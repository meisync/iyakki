//! The phone's side of the agent inbox port. An SDK port is asked while a frame is drawn, and the network cannot be waited for there, so
//! [`RemoteAgents`] never waits: a read puts a call in the out queue (once, while none of its kind is on its way) and answers from what
//! the computer said last, or with "Asking the computer..." before the first answer; a write is put in the queue and its outcome is told
//! when it arrives ([`Link::take_said`]). The page takes the queued lines ([`Link::take_out`]), carries them, and hands the answers back
//! ([`Link::put`]). The phone checks its scopes first only to spare a round trip; the computer's check is the one that counts.

use crate::scope::{needed, ScopeSet};
use crate::wire::{digest_read, agents_read, hits_read, prefs_body, spaces_read, subtasks_read, talk_read, templates_read, unesc, Answer, Call, CODE_UNAVAILABLE};
use iyakki_ui_sdk::agentinbox::{AgentList, AgentsPort, InboxPrefs, StartTemplate, Subtask, TalkHit, TalkLine};
use iyakki_ui_sdk::work::{WorkError, WorkLine, WorkspaceRun};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// What a read says before the computer's first answer.
pub const ASKING: &str = "Asking the computer...";
/// What a write says at once (the outcome follows).
pub const SENT: &str = "Sent to the computer.";
/// The most calls that wait in the queue, and the most conversations kept.
const MAX_QUEUE: usize = 64;
const MAX_TALKS: usize = 32;

/// What goes between the page and the ports of one computer.
#[derive(Default)]
pub struct Link {
    pub(crate) scopes: ScopeSet,
    next: u64,
    out: Vec<String>,
    /// The calls on their way: number, then name and first argument.
    waiting: BTreeMap<u64, (String, String)>,
    agents: Option<Result<AgentList, String>>,
    spaces: Option<Vec<WorkspaceRun>>,
    talks: Vec<(String, Vec<TalkLine>)>,
    prefs: InboxPrefs,
    /// The subtasks of the runs looked at (F-IDE-150), the saved starts (F-IDE-141), and the last search with what it found (`None`: the
    /// computer cannot search, the inbox looks in what it has read).
    subtasks: Vec<(String, Vec<Subtask>)>,
    templates: Option<Vec<StartTemplate>>,
    found: Option<(String, Option<Vec<TalkHit>>)>,
    said: Vec<String>,
    /// What the computer said last about its background work (F-MOB-14).
    digest: Option<WorkLine>,
    /// The answers of the two browsers (F-MOB-180), see `remote_browse`.
    pub(crate) browse: crate::remote_browse::Kept,
    /// Round trips answered, for the measurements.
    answered: u64,
}

pub type Shared = Rc<RefCell<Link>>;

impl Link {
    /// A link for a device that the computer said holds `scopes`.
    pub fn shared(scopes: ScopeSet) -> Shared {
        Rc::new(RefCell::new(Link { scopes, ..Link::default() }))
    }

    pub fn scopes(&self) -> ScopeSet {
        self.scopes
    }

    pub(crate) fn spaces_said(&self) -> Option<Vec<WorkspaceRun>> {
        self.spaces.clone()
    }

    pub(crate) fn pending(&self, name: &str, arg: &str) -> bool {
        self.waiting.values().any(|(n, a)| n == name && a == arg)
    }

    pub(crate) fn ask(&mut self, name: &str, args: &[&str]) {
        if self.waiting.len() >= MAX_QUEUE {
            return;
        }
        self.next += 1;
        // the key of a call is its first argument (the run), but a browser's question is told apart by all its arguments (a folder of a workspace)
        let key = if name.starts_with("browse.") || name.starts_with("features.") { args.join("\t") } else { args.first().copied().unwrap_or("").to_string() };
        self.waiting.insert(self.next, (name.to_string(), key));
        self.out.push(Call { id: self.next, name: name.to_string(), args: args.iter().map(|a| a.to_string()).collect() }.line());
    }

    /// Ask the computer which scopes it holds for this device (once at the start; the answer replaces what the link was made with).
    pub fn ask_scopes(&mut self) {
        if !self.pending(crate::scope::SCOPES_CALL, "") {
            self.ask(crate::scope::SCOPES_CALL, &[]);
        }
    }

    /// A read: asked once while none is on its way.
    pub(crate) fn read(&mut self, name: &str, arg: &str) {
        if !self.pending(name, arg) {
            if arg.is_empty() {
                self.ask(name, &[]);
            } else {
                self.ask(name, &[arg]);
            }
        }
    }

    /// The call lines to carry to the computer, oldest first.
    pub fn take_out(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }

    /// An answer from the computer. One this link did not ask for, or cannot read, changes nothing.
    pub fn put(&mut self, text: &str) {
        let Ok(a) = Answer::parse(text) else { return };
        let Some((name, arg)) = self.waiting.remove(&a.id) else { return };
        if name != a.name {
            return;
        }
        self.answered += 1;
        match (name.as_str(), a.result) {
            (crate::scope::SCOPES_CALL, Ok(body)) => self.scopes = ScopeSet::parse(body.first().map(String::as_str).unwrap_or("")),
            (crate::scope::SCOPES_CALL, Err(_)) => {}
            ("agents.agents", Ok(body)) => self.agents = Some(Ok(agents_read(&body))),
            ("agents.agents", Err((_, why))) => self.agents = Some(Err(why)),
            (crate::scope::WORK_DIGEST_CALL, Ok(body)) => self.digest = Some(digest_read(&body)),
            (crate::scope::WORK_DIGEST_CALL, Err(_)) => {}
            ("agents.workspaces", Ok(body)) => self.spaces = Some(spaces_read(&body)),
            ("agents.talk", Ok(body)) => {
                self.talks.retain(|(id, _)| *id != arg);
                self.talks.push((arg, talk_read(&body)));
                if self.talks.len() > MAX_TALKS {
                    self.talks.remove(0);
                }
            }
            ("agents.prefs", Ok(body)) => self.prefs = crate::wire::prefs_read(&body),
            ("agents.subtasks", Ok(body)) => {
                self.subtasks.retain(|(id, _)| *id != arg);
                self.subtasks.push((arg, subtasks_read(&body)));
                if self.subtasks.len() > MAX_TALKS {
                    self.subtasks.remove(0);
                }
            }
            ("agents.templates", Ok(body)) => self.templates = Some(templates_read(&body)),
            ("agents.search_talk", Ok(body)) => self.found = Some((arg, Some(hits_read(&body)))),
            // a computer that cannot search: remembered for these words, so they are not asked again and again
            ("agents.search_talk", Err((code, _))) if code == CODE_UNAVAILABLE => self.found = Some((arg, None)),
            // a read that was refused changes nothing on the screen and is not a sentence for the person
            ("agents.subtasks" | "agents.templates" | "agents.search_talk", Err(_)) => {}
            ("agents.tell_subtask", Ok(body)) => {
                self.said.push(body.first().map(|l| unesc(l)).unwrap_or_default());
                self.read("agents.subtasks", &arg);
            }
            ("agents.tell" | "agents.pause" | "agents.resume" | "agents.cancel" | "agents.answer", Ok(body)) => {
                self.said.push(body.first().map(|l| unesc(l)).unwrap_or_default());
                // what changed is read again at once
                self.read("agents.agents", "");
                self.read("agents.talk", &arg);
            }
            (n, r) if n.starts_with("browse.") || n.starts_with("features.") => self.browse.put(n, &arg, r, &mut self.said),
            (_, Err((_, why))) => self.said.push(why),
            _ => {}
        }
    }

    /// The connection ended: nothing that waits will be answered.
    pub fn dropped(&mut self) {
        self.waiting.clear();
        self.out.clear();
    }

    /// The outcomes of the person's writes since the last call (the computer's own sentences), for the page to show.
    pub fn take_said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.said)
    }

    pub fn answered(&self) -> u64 {
        self.answered
    }

    /// The names of the calls on their way, oldest first (for the page's measurements and the tests).
    pub fn waiting_names(&self) -> Vec<String> {
        self.waiting.values().map(|(n, _)| n.clone()).collect()
    }
}

/// The agent inbox port of a computer, on the phone.
pub struct RemoteAgents {
    link: Shared,
}

impl RemoteAgents {
    pub fn new(link: Shared) -> RemoteAgents {
        RemoteAgents { link }
    }

    fn write(&mut self, name: &str, args: &[&str]) -> Result<String, WorkError> {
        let mut l = self.link.borrow_mut();
        if let Some(s) = needed(name).filter(|s| !l.scopes.has(*s)) {
            return Err(WorkError::Refused(s.lacking().to_string()));
        }
        l.ask(name, args);
        Ok(SENT.to_string())
    }
}

impl AgentsPort for RemoteAgents {
    /// The digest of the computer's background work: asked again at each read (it moves) but one at a time, answered with what was said last.
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        let mut l = self.link.borrow_mut();
        if !l.scopes.has(crate::scope::Scope::WorkRead) {
            return Err(WorkError::Refused(crate::scope::Scope::WorkRead.lacking().to_string()));
        }
        l.read(crate::scope::WORK_DIGEST_CALL, "");
        l.digest.clone().ok_or_else(|| WorkError::Refused(ASKING.to_string()))
    }
    fn agents(&mut self) -> Result<AgentList, WorkError> {
        let mut l = self.link.borrow_mut();
        if !l.scopes.has(crate::scope::Scope::WorkRead) {
            return Err(WorkError::Refused(crate::scope::Scope::WorkRead.lacking().to_string()));
        }
        l.read("agents.agents", "");
        match &l.agents {
            Some(Ok(list)) => Ok(list.clone()),
            Some(Err(why)) => Err(WorkError::Refused(why.clone())),
            None => Err(WorkError::Refused(ASKING.to_string())),
        }
    }
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        let mut l = self.link.borrow_mut();
        l.read("agents.workspaces", "");
        Ok(l.spaces.clone().unwrap_or_default())
    }
    fn talk(&mut self, id: &str) -> Result<Vec<TalkLine>, WorkError> {
        let mut l = self.link.borrow_mut();
        l.read("agents.talk", id);
        Ok(l.talks.iter().find(|(run, _)| run == id).map(|(_, t)| t.clone()).unwrap_or_default())
    }
    fn tell(&mut self, id: &str, text: &str) -> Result<String, WorkError> {
        if text.trim().is_empty() {
            return Err(WorkError::Refused("write the message first".into()));
        }
        self.write("agents.tell", &[id, text])
    }
    fn answer(&mut self, id: &str, card: &str, allow: bool) -> Result<String, WorkError> {
        self.write("agents.answer", &[id, card, if allow { "allow" } else { "deny" }])
    }
    fn pause(&mut self, id: &str) -> Result<String, WorkError> {
        self.write("agents.pause", &[id])
    }
    fn resume(&mut self, id: &str) -> Result<String, WorkError> {
        self.write("agents.resume", &[id])
    }
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.write("agents.cancel", &[id])
    }
    /// The subtasks of one run: what the computer said last (none before its first answer).
    fn subtasks(&mut self, id: &str) -> Result<Vec<Subtask>, WorkError> {
        let mut l = self.link.borrow_mut();
        l.read("agents.subtasks", id);
        Ok(l.subtasks.iter().find(|(run, _)| run == id).map(|(_, t)| t.clone()).unwrap_or_default())
    }
    fn tell_subtask(&mut self, id: &str, subtask: &str, text: &str) -> Result<String, WorkError> {
        if text.trim().is_empty() {
            return Err(WorkError::Refused("write the message first".into()));
        }
        self.write("agents.tell_subtask", &[id, subtask, text])
    }
    /// The saved starts, to read: asked once, then what the computer said. A phone keeps none and starts none (the port's own
    /// `Unavailable` for `set_templates` and `start_template` stays).
    fn templates(&mut self) -> Result<Vec<StartTemplate>, WorkError> {
        let mut l = self.link.borrow_mut();
        if l.templates.is_none() {
            l.read("agents.templates", "");
        }
        Ok(l.templates.clone().unwrap_or_default())
    }
    /// The computer searches its conversations. Until it answered for THESE words the inbox is told `Unavailable` and looks in what it has
    /// read; the same when the computer cannot search.
    fn search_talk(&mut self, query: &str) -> Result<Vec<TalkHit>, WorkError> {
        let mut l = self.link.borrow_mut();
        match &l.found {
            Some((q, Some(hits))) if q == query => return Ok(hits.clone()),
            Some((q, None)) if q == query => return Err(WorkError::Unavailable),
            _ => {}
        }
        if !query.trim().is_empty() && query.len() <= crate::serve::MAX_SEARCH && !l.pending("agents.search_talk", query) {
            l.ask("agents.search_talk", &[query]);
        }
        Err(WorkError::Unavailable)
    }
    /// The inbox's pins and snoozes: what the computer said last (asked once at the start).
    fn prefs(&mut self) -> Result<InboxPrefs, WorkError> {
        let mut l = self.link.borrow_mut();
        if l.answered == 0 {
            l.read("agents.prefs", "");
        }
        Ok(l.prefs.clone())
    }
    fn set_prefs(&mut self, p: &InboxPrefs) -> Result<(), WorkError> {
        let body = prefs_body(p);
        let mut l = self.link.borrow_mut();
        if let Some(s) = needed("agents.set_prefs").filter(|s| !l.scopes.has(*s)) {
            return Err(WorkError::Refused(s.lacking().to_string()));
        }
        l.prefs = p.clone();
        // the three body lines travel as they are (the call line escapes them once more and gives them back unchanged)
        l.ask("agents.set_prefs", &body.iter().map(String::as_str).collect::<Vec<_>>());
        Ok(())
    }
}
