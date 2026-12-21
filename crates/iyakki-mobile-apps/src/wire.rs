//! One port call and its answer as text. A call is one line, `call ID NAME` and its arguments, tab-separated; an answer is `ok ID NAME`
//! followed by the body's lines, or `no ID NAME CODE` and a sentence. A tab, a line break and a backslash inside a value are written
//! `\t`, `\n` and `\\`, so a value never breaks the framing. Bounded on both ends.

use iyakki_ui_sdk::agentinbox::{AgentList, AgentRun, InboxPrefs, StartTemplate, Subtask, TalkHit, TalkLine};
use iyakki_ui_sdk::work::WorkspaceRun;

/// The longest call line and answer taken, the most arguments, the most rows of a body.
pub const MAX_CALL: usize = 16 * 1024;
pub const MAX_ANSWER: usize = 512 * 1024;
pub const MAX_ARGS: usize = 8;
pub const MAX_ROWS: usize = 500;

/// The stable codes of a refusal.
pub const CODE_SCOPE: &str = "scope";
pub const CODE_UNKNOWN: &str = "unknown";
pub const CODE_BAD: &str = "bad_request";
pub const CODE_REFUSED: &str = "refused";
pub const CODE_UNAVAILABLE: &str = "unavailable";

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

pub fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some(other) => o.push(other),
            None => {}
        }
    }
    o
}

/// One call of a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: u64,
    /// `agents.talk`.
    pub name: String,
    pub args: Vec<String>,
}

impl Call {
    pub fn line(&self) -> String {
        let mut l = format!("call {} {}", self.id, self.name);
        for a in &self.args {
            l.push('\t');
            l.push_str(&esc(a));
        }
        l
    }

    /// Read a call line; the sentence says what is wrong with one that cannot be read.
    pub fn parse(line: &str) -> Result<Call, String> {
        if line.len() > MAX_CALL {
            return Err("the call is too long".into());
        }
        if line.contains('\n') {
            return Err("a call is one line".into());
        }
        let mut fields = line.split('\t');
        let head: Vec<&str> = fields.next().unwrap_or("").split(' ').collect();
        let (id, name) = match head.as_slice() {
            ["call", id, name] => (id.parse::<u64>().map_err(|_| "the call has no number".to_string())?, *name),
            _ => return Err("that is not a call".into()),
        };
        if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_') {
            return Err("the call has no name".into());
        }
        let args: Vec<String> = fields.map(unesc).collect();
        if args.len() > MAX_ARGS {
            return Err("the call has too many arguments".into());
        }
        Ok(Call { id, name: name.to_string(), args })
    }
}

/// The answer to a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    pub name: String,
    /// The body's lines, or the code and the sentence of a refusal.
    pub result: Result<Vec<String>, (String, String)>,
}

impl Answer {
    pub fn ok(call: &Call, body: Vec<String>) -> Answer {
        Answer { id: call.id, name: call.name.clone(), result: Ok(body) }
    }

    pub fn no(id: u64, name: &str, code: &str, sentence: &str) -> Answer {
        Answer { id, name: name.to_string(), result: Err((code.to_string(), sentence.to_string())) }
    }

    pub fn text(&self) -> String {
        match &self.result {
            Ok(body) => {
                let mut t = format!("ok {} {}", self.id, self.name);
                for l in body {
                    t.push('\n');
                    t.push_str(l);
                }
                t
            }
            Err((code, sentence)) => format!("no {} {} {}\t{}", self.id, self.name, code, esc(sentence)),
        }
    }

    pub fn parse(text: &str) -> Result<Answer, String> {
        if text.len() > MAX_ANSWER {
            return Err("the answer is too long".into());
        }
        let mut lines = text.split('\n');
        let first = lines.next().unwrap_or("");
        let (head, tail) = first.split_once('\t').unwrap_or((first, ""));
        let f: Vec<&str> = head.split(' ').collect();
        match f.as_slice() {
            ["ok", id, name] => Ok(Answer { id: id.parse().map_err(|_| "the answer has no number".to_string())?, name: name.to_string(), result: Ok(lines.take(MAX_ROWS + 1).map(str::to_string).collect()) }),
            ["no", id, name, code] => Ok(Answer { id: id.parse().map_err(|_| "the answer has no number".to_string())?, name: name.to_string(), result: Err((code.to_string(), unesc(tail))) }),
            _ => Err("that is not an answer".into()),
        }
    }
}

pub(crate) fn row(fields: &[String]) -> String {
    fields.iter().map(|f| esc(f)).collect::<Vec<_>>().join("\t")
}

pub(crate) fn cells(line: &str) -> Vec<String> {
    line.split('\t').map(unesc).collect()
}

pub(crate) fn num<T: std::str::FromStr + Default>(c: &[String], i: usize) -> T {
    c.get(i).and_then(|v| v.parse().ok()).unwrap_or_default()
}

pub(crate) fn word(c: &[String], i: usize) -> String {
    c.get(i).cloned().unwrap_or_default()
}

/// The runs: the core's clock on the first line, then one run a line. A field added later goes at the end; an older reader skips it.
pub fn agents_body(l: &AgentList) -> Vec<String> {
    let mut out = vec![l.now.to_string()];
    for r in l.runs.iter().take(MAX_ROWS) {
        let (card, card_line) = r.card.clone().unwrap_or_default();
        out.push(row(&[
            r.id.clone(), r.workspace.clone(), r.folder.clone(), r.title.clone(), r.kind.clone(), r.state.clone(), r.waits_for.clone(), card, card_line, r.pct.to_string(), r.steps_done.to_string(),
            r.steps_total.to_string(), r.started.to_string(), r.last_activity.to_string(), r.ended.to_string(), r.cost_cents.to_string(), r.tokens.to_string(), (r.paused as u8).to_string(), r.last_text.clone(), r.agent.clone(), r.model.clone(),
        ]));
    }
    out
}

pub fn agents_read(body: &[String]) -> AgentList {
    let now = body.first().and_then(|n| n.parse().ok()).unwrap_or(0);
    let runs = body.iter().skip(1).take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| AgentRun {
        id: word(&c, 0), workspace: word(&c, 1), folder: word(&c, 2), title: word(&c, 3), kind: word(&c, 4), state: word(&c, 5), waits_for: word(&c, 6),
        card: (!word(&c, 7).is_empty()).then(|| (word(&c, 7), word(&c, 8))), pct: num(&c, 9), steps_done: num(&c, 10), steps_total: num(&c, 11), started: num(&c, 12), last_activity: num(&c, 13),
        ended: num(&c, 14), cost_cents: num(&c, 15), tokens: num(&c, 16), paused: word(&c, 17) == "1", last_text: word(&c, 18), agent: word(&c, 19), model: word(&c, 20),
    }).collect();
    AgentList { now, runs }
}

pub fn spaces_body(v: &[WorkspaceRun]) -> Vec<String> {
    v.iter().take(MAX_ROWS).map(|w| row(&[w.session.clone(), w.running.to_string(), w.queued.to_string(), w.waiting.to_string(), (w.open as u8).to_string(), (w.keep as u8).to_string(), w.held.clone(), w.folder.clone()])).collect()
}

pub fn spaces_read(body: &[String]) -> Vec<WorkspaceRun> {
    body.iter().take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| WorkspaceRun { session: word(&c, 0), running: num(&c, 1), queued: num(&c, 2), waiting: num(&c, 3), open: word(&c, 4) == "1", keep: word(&c, 5) == "1", held: word(&c, 6), folder: word(&c, 7) }).collect()
}

pub fn talk_body(v: &[TalkLine]) -> Vec<String> {
    v.iter().rev().take(MAX_ROWS).rev().map(|t| row(&[t.who.clone(), t.text.clone()])).collect()
}

pub fn talk_read(body: &[String]) -> Vec<TalkLine> {
    body.iter().take(MAX_ROWS).map(|l| cells(l)).map(|c| TalkLine { who: word(&c, 0), text: word(&c, 1) }).collect()
}

/// The inbox's own keeping: three lines (the pinned runs, the snoozed ones as `id=second`, the recent workspaces).
pub fn prefs_body(p: &InboxPrefs) -> Vec<String> {
    vec![row(&p.pins), row(&p.snoozed.iter().map(|(id, t)| format!("{id}={t}")).collect::<Vec<_>>()), row(&p.recents)]
}

pub fn prefs_read(body: &[String]) -> InboxPrefs {
    let list = |i: usize| body.get(i).map(|l| cells(l)).unwrap_or_default().into_iter().filter(|s| !s.is_empty()).collect::<Vec<String>>();
    InboxPrefs { pins: list(0), snoozed: list(1).into_iter().filter_map(|s| s.rsplit_once('=').and_then(|(id, t)| t.parse().ok().map(|t| (id.to_string(), t)))).collect(), recents: list(2) }
}

/// The subtasks of one run (F-IDE-150), one a line.
pub fn subtasks_body(v: &[Subtask]) -> Vec<String> {
    v.iter().take(MAX_ROWS).map(|t| row(&[t.id.clone(), t.title.clone(), t.state.clone(), t.waits_for.clone(), t.owner.clone()])).collect()
}

pub fn subtasks_read(body: &[String]) -> Vec<Subtask> {
    body.iter().take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| Subtask { id: word(&c, 0), title: word(&c, 1), state: word(&c, 2), waits_for: word(&c, 3), owner: word(&c, 4) }).collect()
}

/// The runs whose conversation holds the words asked for (F-IDE-139): the run and the line found.
pub fn hits_body(v: &[TalkHit]) -> Vec<String> {
    v.iter().take(MAX_ROWS).map(|h| row(&[h.id.clone(), h.snippet.clone()])).collect()
}

pub fn hits_read(body: &[String]) -> Vec<TalkHit> {
    body.iter().take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| TalkHit { id: word(&c, 0), snippet: word(&c, 1) }).collect()
}

/// The person's saved starts (F-IDE-141), one a line.
pub fn templates_body(v: &[StartTemplate]) -> Vec<String> {
    v.iter().take(MAX_ROWS).map(|t| row(&[t.id.clone(), t.workspace.clone(), t.title.clone(), t.goal.clone()])).collect()
}

pub fn templates_read(body: &[String]) -> Vec<StartTemplate> {
    body.iter().take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| StartTemplate { id: word(&c, 0), workspace: word(&c, 1), title: word(&c, 2), goal: word(&c, 3) }).collect()
}

/// The most titles one `mobile.waiting` answer carries (the count is always the true one).
pub const MAX_WAITING: usize = 20;

/// One run that waits for the person, as the phone's notice needs it: the names only, never a conversation line or a card's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingItem {
    pub id: String,
    pub workspace: String,
    pub title: String,
    /// `approval` (a card waits), `question` (the agent asks) or `blocked`.
    pub kind: String,
}

/// What `mobile.waiting` says (F-MOB-120): a digest of every run's visible state (it moves when anything of an agent moves, so the phone asks
/// again and redraws only then; the core's clock is not in it), the core's clock, how many runs wait for the person (snoozed ones not
/// counted) and the first [`MAX_WAITING`] of them.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Waiting {
    pub digest: String,
    pub now: i64,
    pub count: u32,
    pub items: Vec<WaitingItem>,
}

/// A short stable digest (FNV-1a, 64 bit, 16 hex digits) of what the phone can see of the runs.
pub fn runs_digest(l: &AgentList, snoozed: &[(String, i64)], waiting: usize) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |s: &str| {
        for b in s.bytes().chain(std::iter::once(0x1f)) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for r in &l.runs {
        for f in [&r.id, &r.state, &r.waits_for, &r.last_text, &r.title] {
            eat(f);
        }
        eat(&format!("{} {} {} {} {} {}", r.last_activity, r.pct, r.steps_done, r.steps_total, r.paused, r.card.as_ref().map(|c| c.0.as_str()).unwrap_or("")));
    }
    for (id, until) in snoozed {
        eat(&format!("{id}={until}"));
    }
    // a snooze that ran out brings a run back into the waiting list without any run changing
    eat(&format!("w{waiting}"));
    format!("{h:016x}")
}

pub fn waiting_body(l: &AgentList, snoozed: &[(String, i64)]) -> Vec<String> {
    use iyakki_ui_sdk::agentinbox::{Bucket, Wait};
    let mine: Vec<&AgentRun> = l.runs.iter().filter(|r| r.bucket() == Bucket::Waiting && !snoozed.iter().any(|(id, until)| *id == r.id && *until > l.now)).collect();
    let mut out = vec![row(&[runs_digest(l, snoozed, mine.len()), l.now.to_string(), mine.len().to_string()])];
    for r in mine.iter().take(MAX_WAITING) {
        let kind = match r.wait() {
            Wait::Approval => "approval",
            Wait::Blocked => "blocked",
            _ => "question",
        };
        out.push(row(&[r.id.clone(), r.workspace.clone(), r.title.clone(), kind.to_string()]));
    }
    out
}

pub fn waiting_read(body: &[String]) -> Waiting {
    let head = body.first().map(|l| cells(l)).unwrap_or_default();
    let items = body.iter().skip(1).take(MAX_WAITING).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| WaitingItem { id: word(&c, 0), workspace: word(&c, 1), title: word(&c, 2), kind: word(&c, 3) }).collect();
    Waiting { digest: word(&head, 0), now: num(&head, 1), count: num(&head, 2), items }
}

/// What `mobile.work_digest` says (F-MOB-14): one row of numbers (running, queued, waiting, blocked, failed, cost in cents, kill switch 1 or 0) and
/// then one line a workspace that keeps working after sign-out. Counts and names only: no goal, no progress text, no card words.
pub fn digest_body(l: &iyakki_ui_sdk::work::WorkLine) -> Vec<String> {
    let mut out = vec![row(&[l.running.to_string(), l.queued.to_string(), l.waiting.to_string(), l.blocked.to_string(), l.failed.to_string(), l.cost_cents.to_string(), if l.killed { "1" } else { "0" }.to_string()])];
    out.extend(l.kept.iter().take(MAX_WAITING).map(|k| row(std::slice::from_ref(k))));
    out
}

pub fn digest_read(body: &[String]) -> iyakki_ui_sdk::work::WorkLine {
    let head = body.first().map(|l| cells(l)).unwrap_or_default();
    iyakki_ui_sdk::work::WorkLine {
        running: num(&head, 0),
        queued: num(&head, 1),
        waiting: num(&head, 2),
        blocked: num(&head, 3),
        failed: num(&head, 4),
        cost_cents: num(&head, 5),
        killed: word(&head, 6) == "1",
        kept: body.iter().skip(1).take(MAX_WAITING).map(|l| word(&cells(l), 0)).filter(|k| !k.is_empty()).collect(),
    }
}

/// The longest computer name the home screen line carries.
const HOME_NAME_MAX: usize = 40;

/// One line a paired computer for the phone's home screen: what waits for the person first, then what is blocked, running and queued.
pub fn home_digest_line(name: &str, l: &iyakki_ui_sdk::work::WorkLine) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(HOME_NAME_MAX).collect();
    if l.killed {
        return format!("{name}: the kill switch is on, nothing runs");
    }
    let parts: Vec<String> = [(l.waiting, "waiting for you"), (l.blocked, "blocked"), (l.running, "running"), (l.queued, "queued"), (l.failed, "failed")].iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect();
    if parts.is_empty() {
        format!("{name}: nothing in the background")
    } else {
        format!("{name}: {}", parts.join(", "))
    }
}

/// What `mobile.fleet_role` says (F-MOB-194): one word, `master`, `slave` or `none`. The core's `host` is the fleet's word for a slave; any other
/// word a later core might add is `none`, so the phone never shows a role it does not know.
pub fn fleet_role_body(word: &str) -> Vec<String> {
    vec![match word.trim() {
        "master" => "master",
        "slave" | "host" => "slave",
        _ => "none",
    }
    .to_string()]
}

pub fn fleet_role_read(body: &[String]) -> String {
    body.first().map(|l| unesc(l)).unwrap_or_default()
}
