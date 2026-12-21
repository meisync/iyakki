//! The phone's ONE inbox of questions that agents wait on (F-MOB-190..193), and the choice of the agent to talk to on a paired computer.
//!
//! Pure and protocol only: it reads what `mobile.waiting` already says per computer ([`crate::wire::Waiting`]) and builds calls that
//! already exist (`agents.tell`, the write scope). No new call name, no new right. Only a QUESTION (an agent asked something and has no card)
//! can be answered from the phone; approvals, blocked runs and every card of the machine (vault, key, update) are counted and left to the
//! computer. The computer's own Home draws the same count with [`waiting_line`].

use crate::serve::MAX_TELL;
use crate::wire::{Call, Waiting};
use iyakki_ui_sdk::agentinbox::{AgentList, Bucket};

/// The most questions the inbox lists over all computers.
pub const MAX_INBOX: usize = 100;
/// The longest computer name a line carries.
const NAME_MAX: usize = 40;

/// What a computer is in the fleet, as the phone labels it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Master,
    Slave,
    /// Not in a fleet, or a word this version does not know.
    Alone,
}

impl Role {
    /// `master`, `slave` (also `host`, the fleet's word for the same side) or anything else.
    pub fn parse(word: &str) -> Role {
        match word.trim() {
            "master" => Role::Master,
            "slave" | "host" => Role::Slave,
            _ => Role::Alone,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Role::Master => "master",
            Role::Slave => "slave",
            Role::Alone => "",
        }
    }
}

fn clean(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NAME_MAX).collect::<String>().trim().to_string()
}

/// One question an agent waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub computer: String,
    pub id: String,
    pub workspace: String,
    pub title: String,
    /// Always `question` for a listed one; kept so a call is refused by its own record, not by the list it came from.
    pub kind: String,
    /// The slave computer the run lives on when the phone reads it through the master (F-MOB-198); `id` then reads `run@host`.
    pub via: Option<String>,
}

/// The merged inbox.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Inbox {
    pub questions: Vec<Question>,
    /// Everything that waits for the person on every computer (the same number the computer's Home says).
    pub total: u32,
    /// Listed ones that only the computer may answer (approvals, blocked runs).
    pub at_machine: u32,
    /// Those listed ones themselves (names only), for the phone to say where each is answered. Never answerable from the phone.
    pub machine: Vec<Question>,
    /// Waiting runs the computers counted but did not list (the list is bounded): seen on the computer.
    pub more: u32,
}

/// Merge the per-computer answers of `mobile.waiting`, in the order given.
pub fn merge(per_computer: &[(String, Waiting)]) -> Inbox {
    let mut inbox = Inbox::default();
    for (name, w) in per_computer {
        let name = clean(name);
        inbox.total += w.count;
        inbox.more += w.count.saturating_sub(w.items.len() as u32);
        for i in &w.items {
            if i.kind == "question" {
                if inbox.questions.len() < MAX_INBOX {
                    inbox.questions.push(Question { computer: name.clone(), id: i.id.clone(), workspace: i.workspace.clone(), title: i.title.clone(), kind: i.kind.clone(), via: None });
                }
            } else {
                inbox.at_machine += 1;
                if inbox.machine.len() < MAX_INBOX {
                    inbox.machine.push(Question { computer: name.clone(), id: i.id.clone(), workspace: i.workspace.clone(), title: i.title.clone(), kind: i.kind.clone(), via: None });
                }
            }
        }
    }
    inbox
}

/// The line the phone's Home and the computer's Home both show: the SDK's one sentence.
pub fn waiting_line(i: &Inbox) -> String {
    iyakki_ui_sdk::agentinbox::waiting_phrase(i.total, i.at_machine)
}

/// F-MOB-198: a run named `run@host` is a slave's run reached through the master the phone is paired with. The last at sign splits it; a name
/// with nothing before the at sign is not a route.
pub fn split_route(id: &str) -> (&str, Option<&str>) {
    match id.rsplit_once('@') {
        Some((run, host)) if !run.is_empty() && !host.is_empty() => (run, Some(host)),
        _ => (id, None),
    }
}

fn host_name(name: &str) -> String {
    clean(name).chars().filter(|c| *c != '@').collect()
}

/// F-MOB-198: the master's own waiting list and what its slaves report waiting, as ONE inbox under the master's name: the phone pairs one
/// computer, not every slave. A slave's run is named `run@host` (the master's port reads the route); a host name loses its at signs and
/// control characters so a route cannot be forged. Cards and blocked runs of a slave are counted like the master's own.
pub fn merge_fleet(master: &str, own: &Waiting, slaves: &[(String, Waiting)]) -> Inbox {
    let mut per = vec![(master.to_string(), own.clone())];
    let mut routed = Vec::new();
    for (host, w) in slaves {
        let host = host_name(host);
        let mut w = w.clone();
        if !host.is_empty() {
            for i in &mut w.items {
                i.id = format!("{}@{}", i.id.replace('@', ""), host);
            }
        }
        routed.push((master.to_string(), w, host));
    }
    let mut inbox = merge(&per.drain(..).collect::<Vec<_>>());
    for (m, w, host) in routed {
        let part = merge(&[(m, w)]);
        inbox.total += part.total;
        inbox.at_machine += part.at_machine;
        inbox.more += part.more;
        for mut q in part.machine {
            if inbox.machine.len() < MAX_INBOX {
                q.via = (!host.is_empty()).then(|| host.clone());
                inbox.machine.push(q);
            }
        }
        for mut q in part.questions {
            if inbox.questions.len() < MAX_INBOX {
                q.via = (!host.is_empty()).then(|| host.clone());
                inbox.questions.push(q);
            }
        }
    }
    inbox
}

/// The reply to one question as the one `agents.tell` the computer already serves under the write scope.
pub fn reply_call(id: u64, q: &Question, text: &str) -> Result<Call, String> {
    if q.kind != "question" {
        return Err("This one is answered at the computer: approvals, the vault, keys and updates are never answered from the phone.".into());
    }
    let text = text.trim();
    if text.is_empty() {
        return Err("Write the reply first.".into());
    }
    if text.len() > MAX_TELL {
        return Err("That reply is too long.".into());
    }
    Ok(Call { id, name: "agents.tell".into(), args: vec![q.id.clone(), text.to_string()] })
}

/// Replies on their way: one question is answered once, whatever the finger does.
#[derive(Debug, Default)]
pub struct Outbox {
    next: u64,
    sending: Vec<(u64, String, String)>,
}

impl Outbox {
    /// `Ok(Some(call))` to send, `Ok(None)` when this question is already being answered, `Err(words)` when it cannot be.
    pub fn send(&mut self, q: &Question, text: &str) -> Result<Option<Call>, String> {
        if self.is_sending(q) {
            return Ok(None);
        }
        self.next += 1;
        let call = reply_call(self.next, q, text)?;
        self.sending.push((call.id, q.computer.clone(), q.id.clone()));
        Ok(Some(call))
    }

    /// A fresh call number for a call that is not a reply (a question to an agent).
    pub fn call_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub fn is_sending(&self, q: &Question) -> bool {
        self.sending.iter().any(|(_, c, i)| *c == q.computer && *i == q.id)
    }

    /// The computer answered the call: done or refused, the question may be answered again.
    pub fn settled(&mut self, id: u64, _done: bool) {
        self.sending.retain(|(call, _, _)| *call != id);
    }
}

/// The one outbox the screens and the notices' Reply share (F-MOB-197): a reply from either is sent once.
pub type SharedOutbox = std::rc::Rc<std::cell::RefCell<Outbox>>;

/// The notice's Reply (F-MOB-197): the same refusals and the same outbox as the screen. `kind` is the word the notice carries (`question`,
/// `approval`, `blocked`): only a question has a Reply, a card never does. `Ok(None)`: this question is already being answered.
pub fn notice_reply(out: &SharedOutbox, computer: &str, run: &str, kind: &str, text: &str) -> Result<Option<Call>, String> {
    let q = Question { computer: clean(computer), id: run.to_string(), workspace: String::new(), title: String::new(), kind: kind.to_string(), via: None };
    out.borrow_mut().send(&q, text)
}

/// An agent of a paired computer the phone may talk to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub computer: String,
    pub role: Role,
    pub run: String,
    pub title: String,
}

impl Target {
    /// `Study (master) · title`, or `Study · title` for a computer outside a fleet.
    pub fn label(&self) -> String {
        let t = if self.title.is_empty() { &self.run } else { &self.title };
        match self.role {
            Role::Alone => format!("{} · {}", self.computer, t),
            r => format!("{} ({}) · {}", self.computer, r.label(), t),
        }
    }
}

/// The agents of one computer in the order a person wants them: what waits first, then what works (latest activity first), then the finished.
pub fn pick_agents(computer: &str, role: Role, l: &AgentList) -> Vec<Target> {
    let rank = |b: Bucket| match b {
        Bucket::Waiting => 0,
        Bucket::Working => 1,
        _ => 2,
    };
    let mut runs: Vec<_> = l.runs.iter().collect();
    runs.sort_by_key(|r| (rank(r.bucket()), std::cmp::Reverse(r.last_activity)));
    runs.into_iter().map(|r| Target { computer: clean(computer), role, run: r.id.clone(), title: if r.title.trim().is_empty() { r.id.clone() } else { r.title.clone() } }).collect()
}

fn is_feature_id(s: &str) -> bool {
    let mut parts = s.split('-');
    let (f, area, n) = (parts.next(), parts.next(), parts.next());
    parts.next().is_none() && f == Some("F") && area.is_some_and(|a| !a.is_empty() && a.len() <= 16 && a.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())) && n.is_some_and(|n| !n.is_empty() && n.len() <= 6 && n.chars().all(|c| c.is_ascii_digit()))
}

/// A question to an agent, from a feature (its row id is named) or free. One `agents.tell`.
pub fn ask_call(id: u64, to: &Target, feature: Option<&str>, question: &str) -> Result<Call, String> {
    let question = question.trim();
    if question.is_empty() {
        return Err("Write the question first.".into());
    }
    let text = match feature {
        Some(f) if !is_feature_id(f) => return Err("That is not a feature id like F-MOB-190.".into()),
        Some(f) => format!("About {f}: {question}"),
        None => question.to_string(),
    };
    if text.len() > MAX_TELL {
        return Err("That question is too long.".into());
    }
    Ok(Call { id, name: "agents.tell".into(), args: vec![to.run.clone(), text] })
}
