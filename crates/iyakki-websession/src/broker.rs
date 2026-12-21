//! The core's table of browser sessions: who may open one, what the program may do for it, and when it ends.
//!
//! The rules (docs/development/REMOTE-CLIENT-MODES-PLAN.md section 4, "Security"):
//! * only the core opens a session ([`Broker::open`]), after it signed the person in itself; it mints a random session id and a random token for
//!   exactly that session and account. The program redeems the token ([`Broker::redeem`]) before it draws anything: one use, [`TOKEN_TTL`], the
//!   account named must be the one the token was minted for. A forged or repeated token opens nothing.
//! * a session belongs to the account that opened it: every later call names the account, and another account is refused ([`SendError::NotYours`]),
//!   on the core's side (what a screen may send) and on the program's side (what a report may claim).
//! * at most [`PER_PERSON`] sessions per person and [`PER_MACHINE`] per machine; a refusal says which and why.
//! * the program must be there: no `poll` for [`UI_SILENT`] means every open session ends loudly (a report, an audit line), never a frozen picture.
//! * open and close are audited; a password, a token and typed text are never in an audit line.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crate::wire::{Cmd, Op, Report};

pub const PER_PERSON: usize = 2;
pub const PER_MACHINE: usize = 8;
/// How long the program has to redeem a token.
pub const TOKEN_TTL: Duration = Duration::from_secs(30);
/// How long the program may stay away from `poll` before its sessions are given up.
pub const UI_SILENT: Duration = Duration::from_secs(5);
/// The most commands waiting for the program (a flood of input is dropped with a line, never grown without end).
const MAX_CMDS: usize = 4096;
/// The most reports kept for a screen that is slow to read them.
const MAX_REPORTS: usize = 256;

/// The account name of the mirror of the program's own screen (F-FLEET-32, [`Broker::open_mirror`]). It starts with a character no account name
/// may hold, so it can never be a person's session and a person's session can never be taken for it.
pub const MIRROR_ACCOUNT: &str = "@display";

/// `(who, event, what)`: one line of the audit log.
pub type AuditFn = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The program `iyakki-ui` is not asking for work: nothing could draw the screen.
    UiNotRunning,
    TooManyForPerson(usize),
    TooManyOnMachine(usize),
    /// The machine has no random numbers to mint a token from; no session is opened without one.
    NoRandom(String),
    /// The folder of the picture files cannot be made: the program could not draw into it, so no session is opened (KI-3945).
    NoPictureFolder(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::UiNotRunning => write!(f, "The screen program (iyakki-ui) is not running, so there is nothing to draw your screen. The machine's own screen shows the same: try again in a moment."),
            OpenError::TooManyForPerson(n) => write!(f, "You already have {n} browser windows open on this machine (the most is {PER_PERSON}). Close one first."),
            OpenError::TooManyOnMachine(n) => write!(f, "This machine already serves {n} browser windows (the most is {PER_MACHINE}). Try again when one has closed."),
            OpenError::NoRandom(e) => write!(f, "The machine cannot make a safe session code ({e}); no session is opened without one."),
            OpenError::NoPictureFolder(e) => write!(f, "The machine cannot make the folder for the screen pictures ({e}); no session is opened without it."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    Unknown,
    /// The session is another account's.
    NotYours,
    Closed(String),
    /// Only [`Broker::open`] makes an `Open`.
    Refused(&'static str),
    Full,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Unknown => write!(f, "there is no such browser session"),
            SendError::NotYours => write!(f, "that browser session belongs to another account"),
            SendError::Closed(why) => write!(f, "the browser session ended: {why}"),
            SendError::Refused(why) => write!(f, "{why}"),
            SendError::Full => write!(f, "the screen program is not keeping up; input was dropped"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Minted, not yet redeemed.
    Pending,
    Open,
    Closed,
}

struct Slot {
    account: String,
    token: Option<(String, u64)>,
    phase: Phase,
    why: String,
    reports: VecDeque<Report>,
    /// A `Closed` slot is dropped once its reports were read (or at the next reaping when nobody reads them).
    closed_at: u64,
}

#[derive(Default)]
struct State {
    slots: HashMap<String, Slot>,
    cmds: VecDeque<Cmd>,
    last_poll: Option<u64>,
}

pub struct Broker {
    dir: std::path::PathBuf,
    st: Mutex<State>,
    cv: Condvar,
    audit: Mutex<AuditFn>,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    random: Arc<dyn Fn(usize) -> Result<Vec<u8>, String> + Send + Sync>,
}

fn urandom(n: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut b = vec![0u8; n];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(b)
}

fn mono_ms() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// The one broker of this process: the core's browser server and the UI socket's `WebSessions` object share it.
pub fn global() -> Arc<Broker> {
    static B: OnceLock<Arc<Broker>> = OnceLock::new();
    B.get_or_init(|| Arc::new(Broker::new(std::path::PathBuf::from(crate::frame::DEFAULT_DIR)))).clone()
}

impl Broker {
    pub fn new(dir: std::path::PathBuf) -> Broker {
        Broker {
            dir,
            st: Mutex::new(State::default()),
            cv: Condvar::new(),
            audit: Mutex::new(Arc::new(|who: &str, event: &str, what: &str| log::info!("web session: {event} {who} {what}"))),
            clock: Arc::new(mono_ms),
            random: Arc::new(urandom),
        }
    }

    /// The audit log of the core (until set, the lines go to the log).
    pub fn set_audit(&self, f: AuditFn) {
        *self.audit.lock().unwrap_or_else(PoisonError::into_inner) = f;
    }

    /// A clock in milliseconds and a source of random bytes, for tests.
    pub fn with_parts(mut self, clock: Arc<dyn Fn() -> u64 + Send + Sync>, random: Arc<dyn Fn(usize) -> Result<Vec<u8>, String> + Send + Sync>) -> Broker {
        self.clock = clock;
        self.random = random;
        self
    }

    pub fn frame_dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// The folder of the picture files exists (made by the core, owner only) before a session is opened: the program creates its file in it and the core
    /// reads from it. Nothing else made it on the image, so every pixel session ended at once with "No such file or directory" (KI-3945).
    fn ensure_frame_dir(&self) -> Result<(), String> {
        use std::os::unix::fs::DirBuilderExt;
        match std::fs::symlink_metadata(&self.dir) {
            Ok(m) if m.is_dir() => return Ok(()),
            Ok(_) => return Err(format!("{} is not a folder", self.dir.display())),
            Err(_) => {}
        }
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn say(&self, who: &str, event: &str, what: &str) {
        let f = self.audit.lock().unwrap_or_else(PoisonError::into_inner).clone();
        f(who, event, what);
    }

    /// One line of the core's audit log from the core's own screen code (a picture file that could not be read, a session that ended).
    pub fn note(&self, who: &str, event: &str, what: &str) {
        self.say(who, event, what);
    }

    pub fn short(session: &str) -> &str {
        &session[..session.len().min(8)]
    }

    fn alive(&self, st: &State) -> bool {
        st.last_poll.is_some_and(|t| (self.clock)().saturating_sub(t) < UI_SILENT.as_millis() as u64)
    }

    /// Closes what cannot go on (the program left, a token ran out) and forgets what was closed long ago. Returns the audit lines to write once
    /// the lock is let go.
    fn reap(&self, st: &mut State) -> Vec<(String, String, String)> {
        let now = (self.clock)();
        let alive = self.alive(st);
        let mut lines = Vec::new();
        for (id, s) in st.slots.iter_mut() {
            match s.phase {
                Phase::Pending if s.token.as_ref().is_some_and(|(_, exp)| now >= *exp) => {
                    s.phase = Phase::Closed;
                    s.token = None;
                    s.why = "the screen program did not take the session in time".into();
                    s.reports.push_back(Report::Finished(s.why.clone()));
                    s.closed_at = now;
                    lines.push((s.account.clone(), "web.session.expired".to_string(), format!("session={}", Self::short(id))));
                }
                Phase::Pending | Phase::Open if !alive => {
                    s.phase = Phase::Closed;
                    s.token = None;
                    s.why = "the screen program stopped answering".into();
                    s.reports.push_back(Report::Finished(s.why.clone()));
                    s.closed_at = now;
                    lines.push((s.account.clone(), "web.session.lost".to_string(), format!("session={} the screen program stopped answering", Self::short(id))));
                }
                _ => {}
            }
        }
        // what waits for a program that is gone is not kept (F-FLEET-21: typed keys and a password of an open command are never retained): only the
        // closes stay, so a program that comes back ends what it still draws
        if !alive {
            let slots = &st.slots;
            st.cmds.retain(|c| matches!(c.op, Op::Close) || slots.get(&c.session).is_some_and(|s| s.phase != Phase::Closed));
        }
        // closed sessions nobody reads any more go after a minute
        st.slots.retain(|_, s| s.phase != Phase::Closed || now.saturating_sub(s.closed_at) < 60_000);
        lines
    }

    fn flush(&self, lines: Vec<(String, String, String)>) {
        for (who, event, what) in lines {
            self.say(&who, &event, &what);
        }
    }

    // ------------------------------------------------------------------------------------------------ the core's side

    /// A person signed in (the core checked their password or device key itself): open a session for them and queue the command for the program.
    /// Returns the session id the screen holds. `password` goes to the program once and nowhere else.
    pub fn open(&self, account: &str, password: Option<String>, w: u32, h: u32) -> Result<String, OpenError> {
        let (session, token) = {
            let r = (self.random)(32).map_err(OpenError::NoRandom)?;
            if r.len() < 32 {
                return Err(OpenError::NoRandom("too few random bytes".into()));
            }
            (crate::wire::hex(&r[..16]), crate::wire::hex(&r[16..32]))
        };
        self.ensure_frame_dir().map_err(OpenError::NoPictureFolder)?;
        let mut g = self.lock();
        let st = &mut *g;
        let mut lines = self.reap(st);
        let verdict = if !self.alive(st) {
            Err((OpenError::UiNotRunning, "the screen program is not running".to_string()))
        } else {
            // the mirror of the machine's own screen is not a person's browser window: it is not counted here
            let live = |s: &&Slot| s.phase != Phase::Closed && s.account != MIRROR_ACCOUNT;
            let mine = st.slots.values().filter(live).filter(|s| s.account == account).count();
            let all = st.slots.values().filter(live).count();
            if mine >= PER_PERSON {
                Err((OpenError::TooManyForPerson(mine), format!("{mine} windows already open")))
            } else if all >= PER_MACHINE {
                Err((OpenError::TooManyOnMachine(all), format!("{all} windows on the machine")))
            } else {
                Ok(())
            }
        };
        match verdict {
            Err((e, why)) => {
                drop(g);
                self.flush(lines);
                self.say(account, "web.session.refused", &why);
                Err(e)
            }
            Ok(()) => {
                let now = (self.clock)();
                st.slots.insert(session.clone(), Slot { account: account.to_string(), token: Some((token.clone(), now + TOKEN_TTL.as_millis() as u64)), phase: Phase::Pending, why: String::new(), reports: VecDeque::new(), closed_at: 0 });
                st.cmds.push_back(Cmd { session: session.clone(), op: Op::Open { account: account.to_string(), token, password, w, h } });
                lines.push((account.to_string(), "web.session.open".to_string(), format!("session={} {w}x{h}", Self::short(&session))));
                drop(g);
                self.flush(lines);
                Ok(session)
            }
        }
    }

    /// F-FLEET-32: ask the program to mirror its OWN screen (what it draws on this machine's display) into a session's picture file, for the fleet's
    /// display host. One mirror at a time: an earlier one is closed first. No account is signed in and no password travels; the session belongs to
    /// [`MIRROR_ACCOUNT`], which no person can be. Refused while the program is not asking for work (nothing would draw).
    pub fn open_mirror(&self) -> Result<String, OpenError> {
        let (session, token) = {
            let r = (self.random)(32).map_err(OpenError::NoRandom)?;
            if r.len() < 32 {
                return Err(OpenError::NoRandom("too few random bytes".into()));
            }
            (crate::wire::hex(&r[..16]), crate::wire::hex(&r[16..32]))
        };
        self.ensure_frame_dir().map_err(OpenError::NoPictureFolder)?;
        let mut g = self.lock();
        let st = &mut *g;
        let mut lines = self.reap(st);
        if !self.alive(st) {
            drop(g);
            self.flush(lines);
            self.say(MIRROR_ACCOUNT, "display.screen.refused", "the screen program is not running");
            return Err(OpenError::UiNotRunning);
        }
        let now = (self.clock)();
        let old: Vec<String> = st.slots.iter().filter(|(_, s)| s.account == MIRROR_ACCOUNT && s.phase != Phase::Closed).map(|(id, _)| id.clone()).collect();
        for id in old {
            if let Some(s) = st.slots.get_mut(&id) {
                s.phase = Phase::Closed;
                s.token = None;
                s.why = "replaced by a new mirror".into();
                s.closed_at = now;
            }
            st.cmds.retain(|c| c.session != id);
            st.cmds.push_back(Cmd { session: id, op: Op::Close });
        }
        st.slots.insert(session.clone(), Slot { account: MIRROR_ACCOUNT.to_string(), token: Some((token.clone(), now + TOKEN_TTL.as_millis() as u64)), phase: Phase::Pending, why: String::new(), reports: VecDeque::new(), closed_at: 0 });
        st.cmds.push_back(Cmd { session: session.clone(), op: Op::Mirror { token } });
        lines.push((MIRROR_ACCOUNT.to_string(), "display.screen.open".to_string(), format!("session={}", Self::short(&session))));
        drop(g);
        self.flush(lines);
        Ok(session)
    }

    /// Whether `session` is redeemed and running (the program took it and has not ended it).
    pub fn is_open(&self, session: &str) -> bool {
        let mut g = self.lock();
        let st = &mut *g;
        let lines = self.reap(st);
        let r = st.slots.get(session).is_some_and(|s| s.phase == Phase::Open);
        drop(g);
        self.flush(lines);
        r
    }

    /// Whether `session` is waiting for the program or running: `false` once it is over (closed, lost, never taken).
    pub fn is_live(&self, session: &str) -> bool {
        let mut g = self.lock();
        let st = &mut *g;
        let lines = self.reap(st);
        let r = st.slots.get(session).is_some_and(|s| s.phase != Phase::Closed);
        drop(g);
        self.flush(lines);
        r
    }

    /// One thing for the session's screen. Only the account that owns the session may send; `Open` is made by [`Broker::open`] alone.
    pub fn send(&self, session: &str, account: &str, op: Op) -> Result<(), SendError> {
        if matches!(op, Op::Open { .. } | Op::Mirror { .. }) {
            return Err(SendError::Refused("a session is opened by the core's sign-in, not by a message"));
        }
        let mut g = self.lock();
        let st = &mut *g;
        let lines = self.reap(st);
        let verdict = match st.slots.get(session) {
            None => Err(SendError::Unknown),
            Some(s) if s.account != account => Err(SendError::NotYours),
            Some(s) if s.phase == Phase::Closed => Err(SendError::Closed(s.why.clone())),
            Some(_) if st.cmds.len() >= MAX_CMDS => Err(SendError::Full),
            Some(_) => Ok(()),
        };
        if verdict.is_ok() {
            // pointer moves overtaken by the next one are not worth sending
            // a message of the page's devices that finds one still waiting for the program joins it (bounded, so a slow program never grows the queue)
            if let (Op::Media(later), Some(last)) = (&op, st.cmds.back_mut()) {
                if let (true, Op::Media(earlier)) = (last.session == session, &mut last.op) {
                    earlier.merge(later.clone());
                    drop(g);
                    self.flush(lines);
                    return verdict;
                }
            }
            let merged = match (&op, st.cmds.back_mut()) {
                (Op::Input(crate::wire::RawInput::MouseMove(..)), Some(last)) if last.session == session && matches!(last.op, Op::Input(crate::wire::RawInput::MouseMove(..))) => {
                    last.op = op.clone();
                    true
                }
                _ => false,
            };
            if !merged {
                st.cmds.push_back(Cmd { session: session.to_string(), op });
            }
        }
        drop(g);
        self.flush(lines);
        verdict
    }

    /// The reports of the session, waiting up to `wait` for the first one. An empty answer is "nothing yet"; `Err(Closed)` is the end, with the reason.
    pub fn take(&self, session: &str, account: &str, wait: Duration) -> Result<Vec<Report>, SendError> {
        let deadline = (self.clock)() + wait.as_millis() as u64;
        let mut g = self.lock();
        let mut lines = Vec::new();
        let out = loop {
            let st = &mut *g;
            lines.extend(self.reap(st));
            let Some(s) = st.slots.get_mut(session) else { break Err(SendError::Unknown) };
            if s.account != account {
                break Err(SendError::NotYours);
            }
            if !s.reports.is_empty() {
                break Ok(s.reports.drain(..).collect());
            }
            if s.phase == Phase::Closed {
                break Err(SendError::Closed(s.why.clone()));
            }
            let now = (self.clock)();
            if now >= deadline {
                break Ok(Vec::new());
            }
            g = self.cv.wait_timeout(g, Duration::from_millis((deadline - now).min(50))).unwrap_or_else(PoisonError::into_inner).0;
        };
        drop(g);
        self.flush(lines);
        out
    }

    /// The person's screen is done with the session (they signed out or the browser went): tell the program, forget the session.
    pub fn close(&self, session: &str, account: &str) {
        let mut g = self.lock();
        let st = &mut *g;
        let now = (self.clock)();
        let closed = match st.slots.get_mut(session) {
            Some(s) if s.account == account && s.phase != Phase::Closed => {
                s.phase = Phase::Closed;
                s.token = None;
                s.why = "closed".into();
                s.closed_at = now;
                true
            }
            _ => false,
        };
        if closed {
            st.cmds.push_back(Cmd { session: session.to_string(), op: Op::Close });
        }
        drop(g);
        self.cv.notify_all();
        if closed {
            self.say(account, "web.session.close", &format!("session={}", Self::short(session)));
        }
    }

    /// True when the session is over (closed, or the program is gone), with the reports read first by [`Broker::take`].
    pub fn finished(&self, session: &str) -> bool {
        let mut g = self.lock();
        let st = &mut *g;
        let lines = self.reap(st);
        let r = st.slots.get(session).is_none_or(|s| s.phase == Phase::Closed && s.reports.is_empty());
        drop(g);
        self.flush(lines);
        r
    }

    /// `(account, session short id, phase word)` of every live session, for the status the person's chat tool shows.
    pub fn list(&self) -> Vec<(String, String, &'static str)> {
        let st = self.lock();
        let mut v: Vec<_> = st.slots.iter().filter(|(_, s)| s.phase != Phase::Closed).map(|(id, s)| (s.account.clone(), Self::short(id).to_string(), if s.phase == Phase::Open { "open" } else { "opening" })).collect();
        v.sort();
        v
    }

    /// Whether the program has asked for work lately (for the doctor and the status line).
    pub fn ui_running(&self) -> bool {
        let st = self.lock();
        self.alive(&st)
    }

    /// The core's supervisor says the screen program ended (it was killed or crashed; it is started again at once). Every session that was open or waiting for it
    /// ends loudly now: a report to the page and one `web.session.lost` line each. The program's silence rule ([`UI_SILENT`]) cannot see this, because the new program asks for
    /// work again within a second (KI-49501).
    pub fn program_gone(&self, why: &str) {
        let mut g = self.lock();
        let st = &mut *g;
        let now = (self.clock)();
        let mut lines = Vec::new();
        for (id, s) in st.slots.iter_mut() {
            if matches!(s.phase, Phase::Pending | Phase::Open) {
                s.phase = Phase::Closed;
                s.token = None;
                s.why = why.to_string();
                s.reports.push_back(Report::Finished(s.why.clone()));
                s.closed_at = now;
                lines.push((s.account.clone(), "web.session.lost".to_string(), format!("session={} {why}", Self::short(id))));
            }
        }
        // what waits for the old program is not kept; only the closes stay
        let slots = &st.slots;
        st.cmds.retain(|c| matches!(c.op, Op::Close) || slots.get(&c.session).is_some_and(|s| s.phase != Phase::Closed));
        drop(g);
        self.flush(lines);
    }

    // ------------------------------------------------------------------------------------------------ the program's side (served over the UI socket)

    /// The program asks for work: everything queued, oldest first (at most 256). Every call is also "I am here".
    pub fn poll(&self) -> Vec<Cmd> {
        let mut g = self.lock();
        let st = &mut *g;
        st.last_poll = Some((self.clock)());
        let lines = self.reap(st);
        let n = st.cmds.len().min(256);
        let v: Vec<Cmd> = st.cmds.drain(..n).collect();
        drop(g);
        self.flush(lines);
        v
    }

    /// The program checks that a session it was told to open is real: the token minted for this session and this account, once.
    pub fn redeem(&self, session: &str, account: &str, token: &str) -> Result<(), String> {
        let mut g = self.lock();
        let st = &mut *g;
        let mut lines = self.reap(st);
        let now = (self.clock)();
        let verdict: Result<(), &str> = match st.slots.get_mut(session) {
            None => Err("there is no such session"),
            Some(s) if s.phase != Phase::Pending => Err("the session was opened already or is over"),
            Some(s) if s.account != account => Err("the token is for another account"),
            // a refused token is spent too: a guess cannot be tried again for the same session
            Some(s) => match s.token.take() {
                None => Err("the token was used"),
                Some((_, exp)) if now >= exp => Err("the token ran out"),
                Some((t, _)) if !same(&t, token) => Err("the token is not the one minted for this session"),
                Some(_) => {
                    s.phase = Phase::Open;
                    Ok(())
                }
            },
        };
        if let Err(why) = verdict {
            lines.push((account.to_string(), "web.session.refused".to_string(), format!("redeem: {why}")));
        }
        drop(g);
        self.flush(lines);
        verdict.map_err(str::to_string)
    }

    /// A report of the program about a session it redeemed. A session the program never redeemed, or one of another account, takes nothing.
    pub fn report(&self, session: &str, account: &str, r: Report) -> Result<(), String> {
        let mut g = self.lock();
        let st = &mut *g;
        let mut lines = self.reap(st);
        let now = (self.clock)();
        // Err(message, audited)
        let out: Result<(), (String, bool)> = match st.slots.get_mut(session) {
            None => Err(("there is no such session".to_string(), false)),
            Some(s) if s.account != account => Err(("that session belongs to another account".to_string(), false)),
            Some(s) if s.phase == Phase::Pending => Err(("the session was not redeemed".to_string(), false)),
            Some(s) if s.phase == Phase::Closed => Err((format!("the session is over: {}", s.why), false)),
            Some(s) => match r {
                Report::Frame(f) => match s.reports.back_mut() {
                    Some(Report::Frame(prev)) => prev.merged(&f).map(|m| *prev = m).map_err(|e| (e, true)),
                    _ => f.parts().map(|_| s.reports.push_back(Report::Frame(f))).map_err(|e| (e, true)),
                },
                Report::Finished(why) => {
                    // the reason the program gave is said once in the audit log (KI-3945: a tab that ended at once left no line about why)
                    log::info!("web session {} ended: {why}", Self::short(session));
                    lines.push((account.to_string(), "web.session.ended".to_string(), format!("session={} {why}", Self::short(session))));
                    s.reports.push_back(Report::Finished(why.clone()));
                    s.phase = Phase::Closed;
                    s.why = why;
                    s.closed_at = now;
                    Ok(())
                }
                other => {
                    if s.reports.len() >= MAX_REPORTS {
                        s.reports.pop_front();
                    }
                    s.reports.push_back(other);
                    Ok(())
                }
            },
        };
        drop(g);
        self.flush(lines);
        self.cv.notify_all();
        match out {
            Ok(()) => Ok(()),
            Err((m, audited)) => {
                if audited {
                    self.say(account, "web.session.refused", &format!("session={} report: {m}", Self::short(session)));
                }
                Err(m)
            }
        }
    }
}

/// Equal without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{FrameReady, RawInput};
    use iyakki_webview::proto::Rect;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Rig {
        b: Broker,
        now: Arc<AtomicU64>,
        lines: Arc<Mutex<Vec<String>>>,
    }

    fn rig() -> Rig {
        let now = Arc::new(AtomicU64::new(1_000));
        let n2 = now.clone();
        let counter = Arc::new(AtomicU64::new(1));
        let b = Broker::new("/tmp/iyk-none".into()).with_parts(
            Arc::new(move || n2.load(Ordering::SeqCst)),
            Arc::new(move |n| {
                let c = counter.fetch_add(1, Ordering::SeqCst);
                Ok((0..n).map(|i| (c as u8).wrapping_mul(31).wrapping_add(i as u8)).collect())
            }),
        );
        let lines = Arc::new(Mutex::new(Vec::new()));
        let l2 = lines.clone();
        b.set_audit(Arc::new(move |who, ev, what| l2.lock().unwrap().push(format!("{who} {ev} {what}"))));
        Rig { b, now, lines }
    }

    impl Rig {
        fn tick(&self, ms: u64) {
            self.now.fetch_add(ms, Ordering::SeqCst);
        }
        fn audit(&self) -> String {
            self.lines.lock().unwrap().join("\n")
        }
        /// The program asks for work and finds the open command of the last session.
        fn open_and_redeem(&self, account: &str) -> String {
            self.b.poll();
            let s = self.b.open(account, Some("pw".into()), 1280, 720).unwrap();
            let cmds = self.b.poll();
            let Op::Open { account: a, token, .. } = &cmds.iter().find(|c| c.session == s).unwrap().op else { panic!("no open command") };
            self.b.redeem(&s, a, token).unwrap();
            s
        }
    }

    fn frame(seq: u64, x: u32) -> Report {
        Report::Frame(FrameReady::new(seq, 100, 100, &[Rect::new(x, 0, 10, 10)]))
    }

    #[test]
    fn nothing_opens_while_the_screen_program_is_not_asking_for_work_and_the_person_is_told() {
        let r = rig();
        let e = r.b.open("ann", None, 800, 600).unwrap_err();
        assert_eq!(e, OpenError::UiNotRunning);
        assert!(e.to_string().contains("not running"));
        assert!(r.audit().contains("web.session.refused"), "{}", r.audit());
        r.b.poll();
        assert!(r.b.open("ann", None, 800, 600).is_ok());
        // the program goes quiet: no new session, and the old one ends loudly
        r.tick(UI_SILENT.as_millis() as u64 + 1);
        assert_eq!(r.b.open("bob", None, 800, 600).unwrap_err(), OpenError::UiNotRunning);
        assert!(r.audit().contains("web.session.lost"), "{}", r.audit());
    }

    /// KI-49501 (test first; red: no `program_gone`). A program that is killed and started again polls again within a second, so the silence rule
    /// (`UI_SILENT`) never ends the old pages: the core, which supervises the program, says when it died.
    #[test]
    fn when_the_supervisor_says_the_program_died_every_open_session_ends_loudly_even_if_it_polls_again_at_once() {
        let r = rig();
        r.b.poll();
        let s = r.open_and_redeem("ann");
        let pending = r.b.open("bob", None, 800, 600).unwrap();
        r.b.program_gone("the screen program stopped and was started again");
        r.b.poll();      // the new program asks for work at once: the silence rule would never fire
        assert!(!r.b.is_live(&s) && !r.b.is_live(&pending), "both old sessions are over");
        let a = r.audit();
        assert!(a.contains("ann web.session.lost") && a.contains("bob web.session.lost") && a.contains("started again"), "{a}");
        assert!(matches!(r.b.take(&s, "ann", std::time::Duration::from_millis(1)), Ok(v) if v.iter().any(|x| matches!(x, Report::Finished(_)))), "the page is told");
        // a new sign-in after the restart is a new session
        assert!(r.b.open("ann", None, 800, 600).is_ok());
        // nothing open: nothing is said
        let n = r.audit().matches("web.session.lost").count();
        let r2 = rig();
        r2.b.poll();
        r2.b.program_gone("x");
        assert_eq!(r2.audit().matches("web.session.lost").count(), 0);
        assert_eq!(n, 2);
    }

    #[test]
    fn a_core_minted_token_opens_exactly_one_session_for_exactly_one_account_and_once() {
        let r = rig();
        r.b.poll();
        let s = r.b.open("ann", Some("pw".into()), 1280, 720).unwrap();
        let cmds = r.b.poll();
        assert_eq!(cmds.len(), 1);
        let Op::Open { account, token, password, w, h } = cmds[0].op.clone() else { panic!() };
        assert_eq!((account.as_str(), password.as_deref(), w, h), ("ann", Some("pw"), 1280, 720));
        assert_eq!(token.len(), 32);
        // another account with the right token is refused and spends nothing; a wrong guess spends the token, so the right one is then too late
        assert!(r.b.redeem(&s, "bob", &token).is_err(), "another account");
        assert!(r.b.redeem(&s, "ann", &"0".repeat(32)).is_err(), "a wrong token");
        assert!(r.b.redeem(&s, "ann", &token).unwrap_err().contains("used"), "a refused guess spends the token");
        // the right token once; the second time it is refused
        let r2 = rig();
        let s2 = r2.open_and_redeem("ann");
        assert!(r2.b.report(&s2, "ann", Report::Cursor(1)).is_ok(), "after the redeem the program may report");
        let s3 = r2.b.open("ann", None, 800, 600).unwrap();
        let Op::Open { token: t3, .. } = r2.b.poll().into_iter().find(|c| c.session == s3).unwrap().op else { panic!() };
        // a token of another session never opens this one, and the session it was minted for is still its own
        assert!(r2.b.redeem(&s2, "ann", &t3).is_err());
        assert!(r2.b.redeem(&s3, "ann", &t3).is_ok());
        assert!(r2.b.redeem(&s3, "ann", &t3).is_err(), "single use");
        assert!(r.audit().contains("web.session.refused"));
        assert!(!r.audit().contains(&token) && !r.audit().contains("pw"), "no secret in the audit log: {}", r.audit());
    }

    #[test]
    fn a_token_that_ran_out_opens_nothing_and_the_session_ends_with_a_reason() {
        let r = rig();
        r.b.poll();
        let s = r.b.open("ann", None, 800, 600).unwrap();
        let Op::Open { token, .. } = r.b.poll()[0].op.clone() else { panic!() };
        r.tick(TOKEN_TTL.as_millis() as u64 + 1);
        r.b.poll();
        assert!(r.b.redeem(&s, "ann", &token).is_err());
        match r.b.take(&s, "ann", Duration::ZERO) {
            Ok(v) => assert!(matches!(v.as_slice(), [Report::Finished(w)] if w.contains("in time"))),
            Err(e) => panic!("{e}"),
        }
        assert!(r.audit().contains("web.session.expired"));
    }

    #[test]
    fn a_session_is_the_account_s_own_on_the_core_s_side_and_on_the_program_s_side() {
        let r = rig();
        let s = r.open_and_redeem("ann");
        // the core's side: bob's screen cannot send to, read from, or close ann's session
        assert_eq!(r.b.send(&s, "bob", Op::Full), Err(SendError::NotYours));
        assert_eq!(r.b.take(&s, "bob", Duration::ZERO), Err(SendError::NotYours));
        r.b.close(&s, "bob");
        assert!(!r.b.finished(&s), "bob closed nothing");
        // the program's side: a report that names another account is refused
        assert!(r.b.report(&s, "bob", Report::Copy("x".into())).is_err());
        assert!(r.b.report(&s, "ann", Report::Copy("x".into())).is_ok());
        // an unknown session
        assert_eq!(r.b.send("nosuchsession0000", "ann", Op::Full), Err(SendError::Unknown));
        // `Open` cannot be sent as a message
        assert!(matches!(r.b.send(&s, "ann", Op::Open { account: "bob".into(), token: String::new(), password: None, w: 1, h: 1 }), Err(SendError::Refused(_))));
    }

    #[test]
    fn a_report_for_a_session_the_program_never_redeemed_takes_nothing() {
        let r = rig();
        r.b.poll();
        let s = r.b.open("ann", None, 800, 600).unwrap();
        assert!(r.b.report(&s, "ann", Report::Copy("x".into())).unwrap_err().contains("not redeemed"));
        assert!(r.b.report("deadbeefdeadbeef", "ann", Report::ClipRequest).is_err());
    }

    #[test]
    fn two_windows_per_person_and_eight_per_machine_and_each_refusal_says_which() {
        let r = rig();
        r.b.poll();
        r.b.open("ann", None, 800, 600).unwrap();
        r.b.open("ann", None, 800, 600).unwrap();
        let e = r.b.open("ann", None, 800, 600).unwrap_err();
        assert_eq!(e, OpenError::TooManyForPerson(2));
        assert!(e.to_string().contains("2 browser windows"));
        for who in ["b", "c", "d"] {
            r.b.open(who, None, 800, 600).unwrap();
            r.b.open(who, None, 800, 600).unwrap();
        }
        let e = r.b.open("e", None, 800, 600).unwrap_err();
        assert_eq!(e, OpenError::TooManyOnMachine(8));
        assert!(e.to_string().contains("8 browser windows"));
        // a window closed frees its place
        let (acct, short, _) = r.b.list().remove(0);
        let id = r.b.lock().slots.keys().find(|k| k.starts_with(&short)).unwrap().clone();
        r.b.close(&id, &acct);
        assert!(r.b.open("e", None, 800, 600).is_ok());
        assert!(r.audit().contains("web.session.close"));
    }

    #[test]
    fn pictures_ready_in_a_row_merge_and_input_reaches_the_program_in_order_with_moves_merged() {
        let r = rig();
        let s = r.open_and_redeem("ann");
        r.b.report(&s, "ann", frame(1, 0)).unwrap();
        r.b.report(&s, "ann", frame(2, 50)).unwrap();
        r.b.report(&s, "ann", Report::Cursor(2)).unwrap();
        let got = r.b.take(&s, "ann", Duration::ZERO).unwrap();
        assert_eq!(got.len(), 2, "two frames became one, the cursor is its own report: {got:?}");
        let Report::Frame(f) = &got[0] else { panic!() };
        assert_eq!(f.seq, 2);
        assert_eq!(f.parts().unwrap().2, vec![Rect::new(0, 0, 60, 10)]);
        r.b.send(&s, "ann", Op::Input(RawInput::MouseMove(1, 1))).unwrap();
        r.b.send(&s, "ann", Op::Input(RawInput::MouseMove(2, 2))).unwrap();
        r.b.send(&s, "ann", Op::Input(RawInput::MouseDown(2, 2))).unwrap();
        r.b.send(&s, "ann", Op::Input(RawInput::MouseMove(3, 3))).unwrap();
        let ops: Vec<Op> = r.b.poll().into_iter().map(|c| c.op).collect();
        assert_eq!(ops, vec![Op::Input(RawInput::MouseMove(2, 2)), Op::Input(RawInput::MouseDown(2, 2)), Op::Input(RawInput::MouseMove(3, 3))]);
    }

    #[test]
    fn a_damaged_frame_message_is_refused_with_an_audit_line() {
        let r = rig();
        let s = r.open_and_redeem("ann");
        let e = r.b.report(&s, "ann", Report::Frame(FrameReady { seq: 1, body: "00".into() })).unwrap_err();
        assert!(!e.is_empty());
        assert!(r.audit().contains("report:"), "{}", r.audit());
    }

    #[test]
    fn the_program_ending_a_session_closes_it_after_its_last_reports_are_read() {
        let r = rig();
        let s = r.open_and_redeem("ann");
        r.b.report(&s, "ann", Report::Copy("last words".into())).unwrap();
        r.b.report(&s, "ann", Report::Finished("signed out".into())).unwrap();
        assert!(!r.b.finished(&s), "reports still waiting");
        let got = r.b.take(&s, "ann", Duration::ZERO).unwrap();
        assert_eq!(got.len(), 2);
        assert!(r.b.finished(&s));
        assert_eq!(r.b.take(&s, "ann", Duration::ZERO), Err(SendError::Closed("signed out".into())));
        assert!(r.b.send(&s, "ann", Op::Full).is_err(), "nothing is sent to a closed session");
        assert!(r.b.report(&s, "ann", Report::Cursor(1)).is_err());
    }

    #[test]
    fn the_program_ending_a_session_says_why_in_the_audit_log() {
        // KI-3945: a tab that ended within a second left only `bye` on the page and no line at all about the reason
        let r = rig();
        let s = r.open_and_redeem("ann");
        r.b.report(&s, "ann", Report::Finished("the screen program could not reach the core for this window".into())).unwrap();
        let a = r.audit();
        assert!(a.contains("ann web.session.ended"), "{a}");
        assert!(a.contains("could not reach the core"), "the reason is in the line: {a}");
        assert!(a.contains(Broker::short(&s)), "{a}");
    }

    #[test]
    fn the_core_makes_the_folder_of_the_picture_files_before_it_opens_a_session_and_the_program_can_draw_into_it() {
        // KI-3945: on the image nothing made /run/iyakki/web, so the program's first file failed with "No such file or directory" and every window ended at once
        use std::os::unix::fs::PermissionsExt;
        let base = std::path::PathBuf::from("/tmp").join(format!("iyk-wsb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("web");
        let r = rig();
        let b = Broker::new(dir.clone()).with_parts(Arc::new(|| 1_000), Arc::new(|n| Ok((0..n).map(|i| i as u8 + 1).collect())));
        drop(r);
        b.poll();
        assert!(!dir.exists(), "nothing there before the first window");
        let s = b.open("ann", None, 800, 600).unwrap();
        assert!(dir.is_dir(), "the core made the folder");
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700, "owner only");
        let w = crate::frame::FrameWriter::create(&dir, &s).expect("the program can create its picture file in the core's folder");
        drop(w);
        // a second window finds it and goes on; a file where the folder should be is refused with the reason
        assert!(b.open("ann", None, 800, 600).is_ok());
        let file = base.join("not-a-folder");
        std::fs::write(&file, b"x").unwrap();
        let c = Broker::new(file.clone());
        c.poll();
        assert!(matches!(c.open("ann", None, 800, 600), Err(OpenError::NoPictureFolder(_))));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn closing_tells_the_program_and_is_audited_once() {
        let r = rig();
        let s = r.open_and_redeem("ann");
        r.b.close(&s, "ann");
        r.b.close(&s, "ann");
        let ops: Vec<Op> = r.b.poll().into_iter().map(|c| c.op).collect();
        assert_eq!(ops, vec![Op::Close]);
        assert_eq!(r.audit().matches("web.session.close").count(), 1);
    }

    #[test]
    fn a_machine_without_random_numbers_opens_no_session() {
        let r = rig();
        let b = Broker::new("/tmp/iyk-none".into()).with_parts(Arc::new(|| 0), Arc::new(|_| Err("no /dev/urandom".into())));
        b.poll();
        assert!(matches!(b.open("ann", None, 1, 1), Err(OpenError::NoRandom(_))));
        drop(r);
    }

    // ---- F-FLEET-32: the mirror of the program's own screen

    #[test]
    fn the_mirror_of_the_own_screen_is_one_session_of_no_person_with_a_single_use_token_and_is_not_counted_as_a_window() {
        let r = rig();
        assert_eq!(r.b.open_mirror().unwrap_err(), OpenError::UiNotRunning, "nothing would draw it");
        r.b.poll();
        // the person's two windows are open: the mirror is not one of them
        r.open_and_redeem("ann");
        r.open_and_redeem("ann");
        let m = r.b.open_mirror().unwrap();
        let cmds = r.b.poll();
        let Op::Mirror { token } = &cmds.iter().find(|c| c.session == m).unwrap().op else { panic!("no mirror command") };
        assert!(!format!("{cmds:?}").contains(token.as_str()), "the token is in no debug line");
        // a person's name cannot redeem it; a guessed token spends the session's token, so the real one opens nothing after it
        assert!(r.b.redeem(&m, "ann", token).is_err(), "the mirror is no person's session");
        assert!(r.b.redeem(&m, MIRROR_ACCOUNT, "00000000000000000000000000000000").is_err());
        assert!(r.b.redeem(&m, MIRROR_ACCOUNT, token).is_err(), "a refused token is spent too");
        assert!(!r.b.is_open(&m));
        // a new mirror replaces it: one at a time, the old one is told to close
        let m2 = r.b.open_mirror().unwrap();
        let cmds = r.b.poll();
        assert!(cmds.iter().any(|c| c.session == m && c.op == Op::Close), "{cmds:?}");
        let Op::Mirror { token } = &cmds.iter().find(|c| c.session == m2).unwrap().op else { panic!("no mirror command") };
        r.b.redeem(&m2, MIRROR_ACCOUNT, token).unwrap();
        assert!(r.b.is_open(&m2) && r.b.is_live(&m2) && !r.b.is_live(&m));
        // a person's session is never the mirror's, and the mirror's is never a person's
        assert_eq!(r.b.send(&m2, "ann", Op::MirrorRate(15)), Err(SendError::NotYours));
        assert_eq!(r.b.send(&m2, MIRROR_ACCOUNT, Op::MirrorRate(15)), Ok(()));
        assert!(matches!(r.b.send(&m2, MIRROR_ACCOUNT, Op::Mirror { token: "x".into() }), Err(SendError::Refused(_))), "only the core's own call opens one");
        // a third window is still refused for the person's own two, not because of the mirror
        assert_eq!(r.b.open("bob", None, 800, 600).map(|_| ()), Ok(()), "the mirror does not use up the machine's windows");
        let a = r.audit();
        assert!(a.contains("@display display.screen.open"), "{a}");
    }

    #[test]
    fn what_was_typed_for_a_program_that_went_away_is_dropped_not_kept() {
        let r = rig();
        r.b.poll();
        let m = r.b.open_mirror().unwrap();
        let cmds = r.b.poll();
        let Op::Mirror { token } = &cmds[0].op else { panic!() };
        r.b.redeem(&m, MIRROR_ACCOUNT, token).unwrap();
        for c in "canary-secret".chars() {
            r.b.send(&m, MIRROR_ACCOUNT, Op::Input(RawInput::Key { key: c.to_string(), code: None, ctrl: false, alt: false, shift: false })).unwrap();
        }
        // the program stops asking: the session is lost, and the keys that waited for it are gone with it
        r.tick(UI_SILENT.as_millis() as u64 + 1);
        assert!(!r.b.is_live(&m));
        let left = r.b.poll();
        assert!(!left.iter().any(|c| matches!(c.op, Op::Input(_))), "typed keys of a lost session are not kept for later: {left:?}");
        assert!(!r.audit().contains("canary"), "{}", r.audit());
    }
}
