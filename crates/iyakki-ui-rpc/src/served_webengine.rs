//! The full web engine served by the core (KI-1095, `docs/development/WEB-ENGINE-SERVED-PLAN.md`): the Browser tile of the UI program asks the core whether an
//! engine is offered and for a session; the core starts and supervises the helper, the program shows the frames and sends input and script requests.
//! Objects: `CoreWebEngine` (the machine's engine, data calls and `open`) and one `CoreWebSession` per tab.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (nobody signed in: refused). `open` names the person as argument 0, held by
//!   `served_auth::RULES` to that account. A session belongs to the account that opened it: when another account is signed in on the connection, every
//!   call is refused and the session is closed. Objects are per connection, and a connection that ends closes all its sessions.
//! * What: the program names no path, program, environment or person; the spec has a size, a scale, a zoom, a host, a site-app id and two tuning
//!   values the core knows by name. The core decides the helper, the profile folder (one per person, never shared across accounts), the environment
//!   and the hosts the account may open.
//! * Messages: the program's input is the protocol's own message, decoded again in the core. `Hello`, `Ack`, `Quit` and `ScreenSource` are the core's own
//!   and refused; `Navigate` goes through the account's policy; a script is at most 64 KB; extension snapshots at most 1 MB; at most 400 messages and 1 MB
//!   between two polls.
//! * Limits: 8 sessions per person, 16 on the machine.
//! * Audit: `webengine.open`, `webengine.address`, `webengine.script`, `webengine.refused`, `webengine.end` (names and kinds, never an address, a
//!   page, a script or typed text).
//! * Frames: the dirty part of the picture as base64 BGRA rows, at most 1 MiB of pixels per poll (the rest stays pending, a slow program skips frames).
//!   The fast path (`poll_fast`, F-SDK-1411) names a block of the connection instead: the program asks `bulk.get` for it and the core hands over a
//!   sealed memory file (SCM_RIGHTS) with the rows of the changed part; the name is a core-made secret bound to the connection and to the account
//!   signed in on it, and a change of the sign-in revokes it.
//! * Content filter (F-SDK-1410): the spec hands the rule list as data; the core checks it (a JSON array, at most 16 MiB) and writes it into the
//!   person's own profile folder. What happened is told in the session's notes (`facts`), never dropped.
//! * Purpose (F-SDK-1413): a media page reaches this machine only (the core fixes the hosts and judges every address); a browser or agent page
//!   gets the hosts of the account.
//! * Safe graphics (F-SDK-1412): after a page of the person ended within 20 s of its start, `fall_back_to_software` (once, within two minutes) asks
//!   the core to remember the card for software drawing; the answer is the words, the core audits them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use iyakki_agent_api::{EngineSpec, EngineStatus, GraphicsFallback, Purpose, WebEngineHost, MAX_FILTER_JSON};
use iyakki_webview::proto::{Rect, ToHelper};
use iyakki_webview::view::{b64_decode, b64_encode, message_of, unframe};
use iyakki_webview::{Event, View};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE_ENGINE: &str = "CoreWebEngine";
const IFACE_SESSION: &str = "CoreWebSession";

/// Sessions one person may hold open, and the machine in all.
pub const MAX_SESSIONS_PER_PERSON: usize = 8;
pub const MAX_SESSIONS: usize = 16;
/// The most pixels (bytes) one poll carries; the rest of a picture waits for the next poll.
pub const MAX_FRAME_BYTES: usize = 1 << 20;
/// The most messages and bytes the program may send between two polls of one session.
pub const MAX_MESSAGES_PER_POLL: usize = 400;
pub const MAX_BYTES_PER_POLL: usize = 1 << 20;
const MAX_SCRIPT: usize = 64 * 1024;
const MAX_SCRIPT_MS: u32 = 60_000;
const MAX_EXTENSIONS: usize = 1 << 20;
const MAX_URL: usize = 4096;
/// A page that ended within this long of its start died "at its start" (the graphics fall back may follow), and the fall back may be asked for within
/// the second window.
const EARLY_END: Duration = Duration::from_secs(20);
const FALL_BACK_WINDOW: Duration = Duration::from_secs(120);
/// The most bytes one block of the fast path may carry (the sealed memory file of the transport has the same limit).
const MAX_BLOCK: usize = 64 * 1024 * 1024;

/// What the core makes the engine's objects from: the engine of this machine and the data folder (the profile folders live in it).
#[derive(Clone)]
pub struct WebEngineOf {
    pub host: Arc<dyn WebEngineHost>,
    pub data: PathBuf,
    counts: Arc<Counts>,
}

impl WebEngineOf {
    pub fn new(host: Arc<dyn WebEngineHost>, data: PathBuf) -> WebEngineOf {
        WebEngineOf { host, data, counts: Arc::new(Counts::default()) }
    }
}

#[derive(Default)]
struct Counts {
    total: AtomicUsize,
    per: Mutex<HashMap<String, usize>>,
    /// When a page of a person last ended at its start (the graphics fall back is allowed only after that, once).
    early: Mutex<HashMap<String, Instant>>,
}

impl Counts {
    fn take(&self, who: &str) -> Result<(), String> {
        let mut per = self.per.lock().unwrap_or_else(PoisonError::into_inner);
        let mine = per.entry(who.to_string()).or_default();
        if *mine >= MAX_SESSIONS_PER_PERSON {
            return Err(format!("you already have {MAX_SESSIONS_PER_PERSON} pages open in the full web engine: close one first"));
        }
        if self.total.load(Ordering::Relaxed) >= MAX_SESSIONS {
            return Err(format!("this computer already runs {MAX_SESSIONS} full web engines: close one first"));
        }
        *mine += 1;
        self.total.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn give(&self, who: &str) {
        let mut per = self.per.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = per.get_mut(who) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                per.remove(who);
            }
            let _ = self.total.try_update(Ordering::Relaxed, Ordering::Relaxed, |t| Some(t.saturating_sub(1)));
        }
    }
    fn note_early_end(&self, who: &str) {
        self.early.lock().unwrap_or_else(PoisonError::into_inner).insert(who.to_string(), Instant::now());
    }
    /// Take the permission to fall back (once per early end, within two minutes).
    fn take_early_end(&self, who: &str) -> bool {
        self.early.lock().unwrap_or_else(PoisonError::into_inner).remove(who).is_some_and(|at| at.elapsed() < FALL_BACK_WINDOW)
    }
    fn of(&self, who: &str) -> usize {
        self.per.lock().unwrap_or_else(PoisonError::into_inner).get(who).copied().unwrap_or(0)
    }
}

/// What a poll answers: the helper's events (each one a framed protocol message, base64), the part of the picture that changed, why the helper is gone
/// (told once) and the size the engine was last asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Polled {
    pub events: Vec<String>,
    pub frame: Option<FramePart>,
    pub exited: Option<String>,
    pub size_wanted: (u32, u32),
}

/// A rectangle of the picture (picture pixels) with its rows of BGRA, premultiplied, base64; `w` and `h` are the size of the whole picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FramePart {
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
    pub rw: u32,
    pub rh: u32,
    pub data: String,
}

/// What `poll_fast` answers: the same as [`Polled`] without the pixels; the changed part of the picture is a block to ask `bulk.get` for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PolledFast {
    pub events: Vec<String>,
    pub block: Option<BlockRef>,
    pub exited: Option<String>,
    pub size_wanted: (u32, u32),
}

/// A block of the picture: the name to ask `bulk.get` for (the rows of the rectangle, BGRA premultiplied, packed) and where it goes; `w` and `h` are
/// the size of the whole picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockRef {
    pub name: String,
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
    pub rw: u32,
    pub rh: u32,
}

/// How a send went: how many messages the core took and the sentences of the first refusals.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SendReport {
    pub accepted: usize,
    pub refused: Vec<String>,
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's engine as the object `CoreWebEngine`.
pub fn serve_core_webengine(of: WebEngineOf) -> Obj {
    Obj::Served(Arc::new(EngineObj { of }))
}

pub(crate) fn serve_webengine_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_webengine" => crate::served::ServedParts::need(&root.parts.webengine, "web engine").and_then(|of| ser(&reg.add(serve_core_webengine(of)))),
        _ => return None,
    })
}

fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("webengine.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

struct EngineObj {
    of: WebEngineOf,
}

impl Served for EngineObj {
    fn iface(&self) -> &'static str {
        "CoreWebEngine"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let h = &self.of.host;
        match method {
            "offered" => acting(reg).and_then(|_| ser(&h.offered())),
            "platform_note" => acting(reg).and_then(|_| ser(&h.platform_note())),
            "full_by_default" => de::<(String,)>(a).and_then(|(host,)| acting(reg).and_then(|_| ser(&h.full_by_default(&host)))),
            "missing_engine_banner" => de::<(String, bool, bool)>(a).and_then(|(host, gave_up, offered)| acting(reg).and_then(|_| ser(&h.missing_engine_banner(&host, gave_up, offered)))),
            "sessions" => acting(reg).and_then(|me| ser(&self.of.counts.of(&me))),
            "died_at_start" => de::<(Vec<String>, String, bool)>(a).and_then(|(log, why, ready)| acting(reg).and_then(|_| ser(&h.died_at_start(&log[..log.len().min(200)], &why.chars().take(300).collect::<String>(), ready)))),
            "status" => acting(reg).and_then(|me| {
                let mut st = h.status(&me);
                st.pages = self.of.counts.of(&me).max(st.pages);
                ser(&st)
            }),
            "fall_back_to_software" => de::<(String,)>(a).and_then(|(reason,)| {
                let me = acting(reg)?;
                let r = self.fall_back(&me, &reason);
                match &r {
                    Ok(notes) => {
                        for n in notes {
                            if let Some(line) = &n.audit {
                                audit_line(reg, "graphics", &me, &format!("software drawing from now on: {}", line.chars().take(300).collect::<String>()));
                            }
                        }
                        if notes.iter().all(|n| n.audit.is_none()) {
                            audit_line(reg, "graphics", &me, "software drawing from now on");
                        }
                    }
                    Err(e) => audit_line(reg, "graphics", &me, &format!("the fall back to software drawing was refused: {e}")),
                }
                r.and_then(|n| ser(&n))
            }),
            "allowed" => de::<(String,)>(a).and_then(|(url,)| {
                let me = acting(reg)?;
                let r = reg.policy_of(&me).and_then(|p| h.allowed(&p, &url));
                audit_line(reg, "address", &me, &match &r {
                    Ok(_) => "the address was allowed".to_string(),
                    Err(e) => format!("the address was refused: {e}"),
                });
                ser(&r)
            }),
            "open" => de::<(String, EngineSpec)>(a).and_then(|(user, spec)| {
                let r = self.open(reg, &user, spec);
                match &r {
                    Ok(_) => audit_line(reg, "open", &user, "a page opened in the full engine: done"),
                    Err(e) => audit_line(reg, "open", &user, &format!("a page opened in the full engine: refused: {e}")),
                }
                r.and_then(|id| ser(&id))
            }),
            other => Err(format!("{IFACE_ENGINE} has no call {other}")),
        }
    }
}

impl EngineObj {
    /// The graphics fall back (F-SDK-1412): only for a person one of whose pages ended at its start a moment ago, once; the core remembers the card.
    fn fall_back(&self, me: &str, reason: &str) -> Result<Vec<GraphicsFallback>, String> {
        if !self.of.counts.take_early_end(me) {
            return Err("no page of yours stopped right after it started a moment ago, so nothing was changed".into());
        }
        let reason: String = reason.chars().filter(|c| !c.is_control()).take(200).collect();
        self.of.host.fall_back_to_software(&self.of.data, me, &reason)
    }

    fn open(&self, reg: &Registry<'_>, user: &str, mut spec: EngineSpec) -> Result<u64, String> {
        let me = acting(reg)?;
        if me != user {
            return Err(format!("{me} is signed in on this connection and may not act as {user}"));
        }
        if !self.of.host.offered() {
            return Err(iyakki_shared::webengine::NOT_INSTALLED.to_string());
        }
        // the program names no environment of the engine: the filter's own variables are dropped, the rule list it hands over is data the core checks
        // and writes itself (F-SDK-1410), the tuning is cleaned by the engine's own list
        spec.filter_env.clear();
        let mut head_notes = Vec::new();
        if let Some(j) = spec.filter_json.take() {
            if j.len() > MAX_FILTER_JSON {
                audit_line(reg, "filter", &me, "a rule list was refused: too big");
                head_notes.push(format!("Ad blocking is not applied in this page: the rule list is too big ({} MB at most).", MAX_FILTER_JSON >> 20));
            } else {
                match filter_check(&j) {
                    Ok(n) => {
                        audit_line(reg, "filter", &me, &format!("a rule list of {n} rules ({} bytes) was handed over", j.len()));
                        spec.filter_json = Some(j);
                    }
                    Err(e) => {
                        audit_line(reg, "filter", &me, &format!("a rule list was refused: {e}"));
                        head_notes.push(format!("Ad blocking is not applied in this page: {e}."));
                    }
                }
            }
        }
        spec.site = spec.site.filter(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')));
        spec.host.truncate(253);
        let policy = reg.policy_of(&me)?;
        self.of.counts.take(&me)?;
        // the hosts the page may reach are the core's to decide: a media page reaches this machine only
        let hosts = if spec.purpose == Purpose::Media { vec!["127.0.0.1".to_string()] } else { policy.net_hosts.clone() };
        let started = self.of.host.start(&self.of.data, &me, &spec, hosts);
        let view = match started {
            Ok(v) => v,
            Err(e) => {
                self.of.counts.give(&me);
                return Err(e);
            }
        };
        let mut notes = head_notes;
        notes.extend(view.notes());
        for n in &notes {
            audit_line(reg, "note", &me, &n.chars().take(200).collect::<String>());
        }
        let id = reg.add(Obj::Served(Arc::new_cyclic(|weak| SessionObj {
            me: weak.clone(),
            owner: me.clone(),
            policy,
            purpose: spec.purpose,
            conn: reg.conn,
            started: Instant::now(),
            notes,
            token: Mutex::new(None),
            audit: reg.side().audit,
            host: self.of.host.clone(),
            counts: self.of.counts.clone(),
            inner: Mutex::new(Inner { log: Vec::new(), ready: false, view: Some(view), pending: None, last_size: (0, 0), msgs: 0, bytes: 0, exit_told: false }),
        })));
        if id == 0 {
            // too many objects on the connection: the session object was never kept, so it ended with the `add`; its drop gave the count back
            return Err("this connection holds too many objects".into());
        }
        Ok(id)
    }
}

/// What one gather of a session produced.
#[derive(Default)]
struct Gathered {
    events: Vec<String>,
    exited: Option<String>,
    size_wanted: (u32, u32),
    size: (u32, u32),
    part: Option<Rect>,
}

/// The blocks of the fast path: the secret name, the connection it was made on and the session. The name is asked for with `bulk.get` on the same
/// connection; the sign-in of the connection changing, the connection ending or the session ending removes it.
struct BlockEntry {
    conn: u64,
    session: Weak<SessionObj>,
}

const MAX_BLOCK_NAMES: usize = 4096;

fn blocks() -> &'static Mutex<HashMap<String, BlockEntry>> {
    static B: std::sync::OnceLock<Mutex<HashMap<String, BlockEntry>>> = std::sync::OnceLock::new();
    B.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Revoke every block name of a connection: its sign-in changed, or it ended.
pub(crate) fn revoke_conn(conn: u64) {
    blocks().lock().unwrap_or_else(PoisonError::into_inner).retain(|_, e| e.conn != conn);
}

/// Is the secret of this block name (`web.<secret>.…`) held now? (for tests)
pub fn block_is_open(name: &str) -> bool {
    name.strip_prefix("web.").and_then(|r| r.split('.').next()).is_some_and(|t| blocks().lock().unwrap_or_else(PoisonError::into_inner).contains_key(t))
}

/// 128 random bits as hex, from the kernel.
fn secret_name() -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The bytes of a block `web.<name>.<x>.<y>.<w>.<h>` asked for with `bulk.get` on connection `conn` (the transport calls this for every block name;
/// `None` means the name is not a web block). A name of another connection, a revoked name, a guessed one or one whose session has ended is the same
/// answer for all: no such block.
pub fn web_block(conn: u64, name: &str) -> Option<Result<Vec<u8>, String>> {
    let rest = name.strip_prefix("web.")?;
    const NONE: &str = "this core has no block of that name";
    let parts: Vec<&str> = rest.split('.').collect();
    let [token, x, y, w, h] = parts[..] else { return Some(Err(NONE.into())) };
    let nums: Option<Vec<u32>> = [x, y, w, h].iter().map(|n| n.parse().ok()).collect();
    let Some(n) = nums else { return Some(Err(NONE.into())) };
    let session = {
        let table = blocks().lock().unwrap_or_else(PoisonError::into_inner);
        match table.get(token) {
            Some(e) if e.conn == conn => e.session.upgrade(),
            _ => None,
        }
    };
    let Some(session) = session else { return Some(Err(NONE.into())) };
    Some(session.block(Rect::new(n[0], n[1], n[2], n[3])))
}

/// The address of a media page: this machine only.
fn media_address(url: &str) -> Result<String, String> {
    let u = url.trim();
    if u.len() > MAX_URL || u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("that address cannot be opened".into());
    }
    if u.starts_with("http://") && iyakki_sec::url_host(u).as_deref() == Some("127.0.0.1") {
        Ok(u.to_string())
    } else {
        Err("a video page may open only this computer's own address".into())
    }
}

/// A rule list of the content filter: a JSON array with at least one rule. The number of rules.
fn filter_check(json: &str) -> Result<usize, String> {
    match serde_json::from_str::<Value>(json) {
        Ok(Value::Array(a)) if !a.is_empty() => Ok(a.len()),
        Ok(Value::Array(_)) => Err("the rule list is empty".into()),
        Ok(_) => Err("the rule list is not a list of rules".into()),
        Err(_) => Err("the rule list is not valid".into()),
    }
}

struct Inner {
    /// What the helper said (the last lines) and whether it had drawn: the core itself judges whether it died at its start on the graphics card.
    log: Vec<String>,
    ready: bool,
    view: Option<Box<dyn View>>,
    pending: Option<Rect>,
    last_size: (u32, u32),
    msgs: usize,
    bytes: usize,
    exit_told: bool,
}

struct SessionObj {
    /// This object itself, for the table of blocks.
    me: Weak<SessionObj>,
    owner: String,
    policy: iyakki_sec::policy::Policy,
    purpose: Purpose,
    conn: u64,
    started: Instant,
    /// What the start did that the person is told (the filter, the drawing mode): the program reads them once with `facts`.
    notes: Vec<String>,
    /// The secret name of this session's blocks (fast path), made at the first `poll_fast`.
    token: Mutex<Option<String>>,
    audit: Option<iyakki_shared::gitkeys::AuditFn>,
    host: Arc<dyn WebEngineHost>,
    counts: Arc<Counts>,
    inner: Mutex<Inner>,
}

impl Drop for SessionObj {
    fn drop(&mut self) {
        if let Some(t) = self.token.lock().unwrap_or_else(PoisonError::into_inner).take() {
            blocks().lock().unwrap_or_else(PoisonError::into_inner).remove(&t);
        }
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if g.view.take().is_some() {
            self.line("end", "the connection ended");
        }
        self.counts.give(&self.owner);
    }
}

impl SessionObj {
    fn line(&self, call: &str, what: &str) {
        if let Some(f) = &self.audit {
            f(&format!("webengine.{call}"), &format!("{} via the UI program: {what}", self.owner));
        }
    }

    /// The account signed in on the connection must be the owner; if it is not, the session is closed and the call refused.
    fn owner_only(&self, reg: &Registry<'_>) -> Result<(), String> {
        let me = acting(reg)?;
        if me == self.owner {
            return Ok(());
        }
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if g.view.take().is_some() {
            self.line("end", "closed: another account is signed in on the connection");
        }
        Err(format!("{me} is signed in on this connection and may not use {}'s page", self.owner))
    }

    /// One message of the program: decoded again, judged, sent. Err is the sentence of the refusal.
    fn one(&self, g: &mut Inner, blob: &str) -> Result<bool, String> {
        let raw = b64_decode(blob).ok_or("the message is not base64")?;
        g.msgs += 1;
        g.bytes += raw.len();
        if g.msgs > MAX_MESSAGES_PER_POLL || g.bytes > MAX_BYTES_PER_POLL {
            return Err("too many messages between two polls".into());
        }
        let (ty, payload) = unframe(&raw)?;
        let m = ToHelper::decode(ty, payload).map_err(|e| e.to_string())?;
        let m = match m {
            ToHelper::Hello(_) | ToHelper::Ack(_) | ToHelper::Quit => return Err("that message is the core's own".into()),
            ToHelper::ScreenSource(_) => return Err("a program may not name a file for the engine".into()),
            ToHelper::Navigate(url) => {
                if url.len() > MAX_URL {
                    return Err("that address is too long".into());
                }
                let allowed = if self.purpose == Purpose::Media { media_address(&url) } else { self.host.allowed(&self.policy, &url) };
                self.line("address", &match &allowed {
                    Ok(_) => "the address was allowed".to_string(),
                    Err(e) => format!("the address was refused: {e}"),
                });
                ToHelper::Navigate(allowed?)
            }
            ToHelper::Script { id, js, timeout_ms } => {
                if js.len() > MAX_SCRIPT {
                    return Err("that script is too long".into());
                }
                self.line("script", &format!("a script of {} bytes", js.len()));
                ToHelper::Script { id, js, timeout_ms: timeout_ms.min(MAX_SCRIPT_MS) }
            }
            ToHelper::Extensions(b) => {
                if raw.len() > MAX_EXTENSIONS {
                    return Err("that extension snapshot is too big".into());
                }
                ToHelper::Extensions(b)
            }
            other => other,
        };
        let live = g.view.as_mut().ok_or("the engine is closed")?;
        Ok(live.send(m))
    }

    fn send(&self, blobs: Vec<String>) -> Result<SendReport, String> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if g.view.is_none() {
            return Err("the engine is closed".into());
        }
        let mut report = SendReport::default();
        for b in &blobs {
            match self.one(&mut g, b) {
                Ok(_) => report.accepted += 1,
                Err(e) => {
                    if report.refused.len() < 3 {
                        report.refused.push(e.clone());
                    }
                    self.line("refused", &format!("a message was refused: {e}"));
                }
            }
        }
        Ok(report)
    }

    /// What the helper did since the last poll and which part of the picture goes to the program now. `whole` takes the whole pending part (the fast
    /// path carries it as a block); otherwise at most [`MAX_FRAME_BYTES`] of rows (the rest stays pending, a slow program skips frames).
    fn gather(&self, g: &mut Inner, need_full: bool, whole: bool) -> Result<Gathered, String> {
        g.msgs = 0;
        g.bytes = 0;
        let Some(view) = g.view.as_mut() else {
            return Err("the engine is closed".into());
        };
        let events = view.poll();
        let dirty = view.take_dirty();
        let size = view.frame_size();
        let size_wanted = view.size_wanted();
        let mut out = Gathered { size, size_wanted, ..Gathered::default() };
        let mut exited = None;
        for e in &events {
            match e {
                Event::Exited(why) => exited = Some(why.clone()),
                Event::Frame => {}
                Event::Log(l) => {
                    if g.log.len() >= 60 {
                        g.log.remove(0);
                    }
                    g.log.push(l.chars().take(300).collect());
                    if let Some(m) = message_of(e) {
                        out.events.push(b64_encode(&m.encode()));
                    }
                }
                other => {
                    if matches!(other, Event::Ready { .. }) {
                        g.ready = true;
                    }
                    if let Some(m) = message_of(other) {
                        out.events.push(b64_encode(&m.encode()));
                    }
                }
            }
        }
        // the part of the picture to send now
        let full = Rect::new(0, 0, size.0, size.1);
        if need_full || size != g.last_size {
            g.pending = Some(full);
            g.last_size = size;
        } else if let Some(d) = dirty {
            g.pending = Some(g.pending.map_or(d, |p| p.union(d)));
        }
        if let (Some(p), true) = (g.pending, size.0 > 0 && size.1 > 0) {
            let p = p.clip(size.0, size.1);
            if p.is_empty() {
                g.pending = None;
            } else if whole {
                let rows = (MAX_BLOCK / (p.w as usize * 4).max(1)).clamp(1, p.h as usize) as u32;
                out.part = Some(Rect::new(p.x, p.y, p.w, rows));
                g.pending = if rows < p.h { Some(Rect::new(p.x, p.y + rows, p.w, p.h - rows)) } else { None };
            } else {
                let row = p.w as usize * 4;
                let rows = (MAX_FRAME_BYTES / row.max(1)).clamp(1, p.h as usize) as u32;
                out.part = Some(Rect::new(p.x, p.y, p.w, rows));
                g.pending = if rows < p.h { Some(Rect::new(p.x, p.y + rows, p.w, p.h - rows)) } else { None };
            }
        }
        if let (Some(why), false) = (exited, g.exit_told) {
            g.exit_told = true;
            self.line("end", "the helper ended");
            // a page that died right after its start on the graphics card: the person may now ask the core to fall back to software drawing
            if self.started.elapsed() < EARLY_END && self.host.died_at_start(&g.log, &why, g.ready) {
                self.counts.note_early_end(&self.owner);
            }
            out.exited = Some(why);
        }
        Ok(out)
    }

    /// The rows of `r` of the current picture, packed (BGRA premultiplied).
    fn rows_of(g: &Inner, r: Rect, size: (u32, u32)) -> Vec<u8> {
        let row = r.w as usize * 4;
        let stride = size.0 as usize * 4;
        let px = g.view.as_ref().map(|v| v.pixels()).unwrap_or(&[]);
        let mut data = Vec::with_capacity(row * r.h as usize);
        for y in r.y..r.y + r.h {
            let o = y as usize * stride + r.x as usize * 4;
            match px.get(o..o + row) {
                Some(b) => data.extend_from_slice(b),
                None => data.resize(data.len() + row, 0),
            }
        }
        data
    }

    fn poll(&self, need_full: bool) -> Result<Polled, String> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let got = self.gather(&mut g, need_full, false)?;
        let mut out = Polled { size_wanted: got.size_wanted, events: got.events, exited: got.exited, frame: None };
        if let Some(part) = got.part {
            let data = Self::rows_of(&g, part, got.size);
            out.frame = Some(FramePart { w: got.size.0, h: got.size.1, x: part.x, y: part.y, rw: part.w, rh: part.h, data: b64_encode(&data) });
        }
        Ok(out)
    }

    /// The fast path (F-SDK-1411): the same as `poll`, and the changed part of the picture is a block of this connection the program asks `bulk.get`
    /// for. The name is a secret the core made for this session; it is revoked when the sign-in of the connection changes.
    fn poll_fast(&self, need_full: bool) -> Result<PolledFast, String> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let got = self.gather(&mut g, need_full, true)?;
        let mut out = PolledFast { size_wanted: got.size_wanted, events: got.events, exited: got.exited, block: None };
        if let Some(part) = got.part {
            let token = self.token_for_blocks()?;
            out.block = Some(BlockRef { name: format!("web.{token}.{}.{}.{}.{}", part.x, part.y, part.w, part.h), w: got.size.0, h: got.size.1, x: part.x, y: part.y, rw: part.w, rh: part.h });
        }
        Ok(out)
    }

    /// The secret name of this session's blocks: made once, and made again after a revocation.
    fn token_for_blocks(&self) -> Result<String, String> {
        let mut t = self.token.lock().unwrap_or_else(PoisonError::into_inner);
        let mut table = blocks().lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(name) = t.as_ref() {
            if table.contains_key(name) {
                return Ok(name.clone());
            }
        }
        if table.len() >= MAX_BLOCK_NAMES {
            return Err("the core holds too many frame blocks".into());
        }
        let name = secret_name().map_err(|e| format!("the core could not make a block name: {e}"))?;
        table.insert(name.clone(), BlockEntry { conn: self.conn, session: self.me.clone() });
        *t = Some(name.clone());
        Ok(name)
    }

    /// The bytes of one block: the rows of a rectangle of the current picture.
    fn block(&self, r: Rect) -> Result<Vec<u8>, String> {
        let g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let size = g.view.as_ref().map(|v| v.frame_size()).ok_or("the engine is closed")?;
        if r.w == 0 || r.h == 0 || r.x.saturating_add(r.w) > size.0 || r.y.saturating_add(r.h) > size.1 {
            return Err("that part is not inside the picture".into());
        }
        if r.w as usize * r.h as usize * 4 > MAX_BLOCK {
            return Err("that part is too big for one block".into());
        }
        Ok(Self::rows_of(&g, r, size))
    }

    fn facts(&self) -> Vec<String> {
        self.notes.clone()
    }

    /// The speaker of this page as the core reads it, in words (no process id).
    fn sound_look(&self, playing: bool) -> Option<WSound> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.view.as_mut()?.sound_look(playing).map(WSound::from)
    }

    /// End the idle program the core itself finds holding the speaker of this page; the program names nothing.
    fn sound_end_holder(&self) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let ended = g.view.as_mut().is_some_and(|v| v.sound_end_holder());
        if ended {
            self.line("sound", "an idle program that held the speaker of the page was ended");
        }
        ended
    }

    /// The answer "Stop it" about a program that plays on the speaker of this page (F-SDK-3203): the program names it, the core finds it again.
    fn sound_stop_holder(&self, name: &str) -> Result<String, String> {
        let r = {
            let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            g.view.as_mut().ok_or_else(|| "the page is closed".to_string())?.sound_stop_holder(name)
        };
        self.line("sound", &match &r {
            Ok(_) => "a program that played on the speaker of the page was ended, as the person asked".to_string(),
            Err(e) => format!("a program that played on the speaker of the page was not ended: {}", e.chars().take(80).collect::<String>()),
        });
        r
    }

    fn close(&self) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let was = g.view.take().is_some();
        if was {
            self.line("end", "closed by the program");
        }
        was
    }
}

impl Served for SessionObj {
    fn iface(&self) -> &'static str {
        "CoreWebSession"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        self.owner_only(reg)?;
        match method {
            "send" => de::<(Vec<String>,)>(a).and_then(|(blobs,)| self.send(blobs).and_then(|r| ser(&r))),
            "poll" => de::<(bool,)>(a).and_then(|(need_full,)| self.poll(need_full).and_then(|p| ser(&p))),
            "poll_fast" => de::<(bool,)>(a).and_then(|(need_full,)| self.poll_fast(need_full).and_then(|p| ser(&p))),
            "facts" => ser(&self.facts()),
            // F-SDK-1800: the sound doctor of the program asks the core what the page's speaker looks like (the core owns the helper)
            "sound_look" => de::<(bool,)>(a).and_then(|(playing,)| ser(&self.sound_look(playing))),
            "sound_end_holder" => ser(&self.sound_end_holder()),
            "sound_stop_holder" => de::<(String,)>(a).and_then(|(name,)| ser(&self.sound_stop_holder(&name))),
            "close" => ser(&self.close()),
            other => Err(format!("{IFACE_SESSION} has no call {other}")),
        }
    }
}

/// The speaker of a page in words, as it crosses the socket (F-SDK-1800).
#[derive(Serialize, Deserialize)]
struct WSound {
    /// `closed`, `idle` or `running`.
    engine: String,
    /// The name of another program that holds the speaker, and whether it plays.
    holder: Option<(String, bool)>,
}

impl From<iyakki_webview::view::SoundLook> for WSound {
    fn from(l: iyakki_webview::view::SoundLook) -> WSound {
        use iyakki_webview::view::SoundEngine;
        let engine = match l.engine {
            SoundEngine::Closed => "closed",
            SoundEngine::Idle => "idle",
            SoundEngine::Running => "running",
        };
        WSound { engine: engine.into(), holder: l.holder.map(|h| (h.name.chars().take(64).collect(), h.running)) }
    }
}

impl From<WSound> for iyakki_webview::view::SoundLook {
    fn from(w: WSound) -> iyakki_webview::view::SoundLook {
        use iyakki_webview::view::{SoundEngine, SoundHolder};
        iyakki_webview::view::SoundLook {
            engine: match w.engine.as_str() {
                "running" => SoundEngine::Running,
                "idle" => SoundEngine::Idle,
                _ => SoundEngine::Closed,
            },
            holder: w.holder.map(|(name, running)| SoundHolder { name, running }),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// The core's web engine as the program has it. Every call asks the core; a failure is said once per distinct sentence in the program's log and never
/// turned into "no engine" without the reason.
pub struct RemoteWebEngine {
    rpc: Rpc,
    obj: u64,
    last: Mutex<Option<String>>,
    /// The last answer to `offered` and when it came: the tile asks at every draw, the core is asked at most every two seconds.
    offered_at: Mutex<Option<(std::time::Instant, bool)>>,
}

impl RemoteWebEngine {
    /// Ask the core for its engine object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteWebEngine>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([]))?;
        Ok(Arc::new(RemoteWebEngine { rpc: rpc.clone(), obj, last: Mutex::new(None), offered_at: Mutex::new(None) }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        let r = self.rpc.call::<T>(IFACE_ENGINE, self.obj, method, args);
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match &r {
            Ok(_) => *last = None,
            Err(e) if last.as_deref() != Some(e.as_str()) => {
                eprintln!("iyakki-ui: web engine {method}: the core did not answer: {e}");
                *last = Some(e.clone());
            }
            Err(_) => {}
        }
        r
    }

    pub fn offered(&self) -> bool {
        let mut c = self.offered_at.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, v)) = *c {
            if at.elapsed() < std::time::Duration::from_secs(2) {
                return v;
            }
        }
        let v = self.ask::<bool>("offered", json!([])).unwrap_or(false);
        *c = Some((std::time::Instant::now(), v));
        v
    }
    pub fn platform_note(&self) -> Option<String> {
        self.ask::<Option<String>>("platform_note", json!([])).unwrap_or(None)
    }
    pub fn allowed(&self, url: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("allowed", json!([url]))?
    }
    pub fn full_by_default(&self, host: &str) -> bool {
        self.ask::<bool>("full_by_default", json!([host])).unwrap_or(false)
    }
    pub fn missing_engine_banner(&self, host: &str, reader_gave_up: bool, offered: bool) -> Option<(String, String)> {
        self.ask::<Option<(String, String)>>("missing_engine_banner", json!([host, reader_gave_up, offered])).unwrap_or(None)
    }
    /// Did the helper die at its start on the graphics card (the core's own rule over what the page's log said)?
    pub fn died_at_start(&self, log: &[String], why: &str, ready: bool) -> bool {
        self.ask::<bool>("died_at_start", json!([log, why, ready])).unwrap_or(false)
    }
    pub fn sessions(&self) -> usize {
        self.ask::<usize>("sessions", json!([])).unwrap_or(0)
    }
    /// Start one session for `user`; the view is the tab's end of it.
    pub fn open(&self, user: &str, spec: &EngineSpec) -> Result<Box<dyn View>, String> {
        let id = self.rpc.call::<u64>(IFACE_ENGINE, self.obj, "open", json!([user, spec]))?;
        let mut view = RemoteEngineView::new(self.rpc.clone(), id, spec.size);
        // what the start did that the person is told (the filter, the drawing mode): asked once; a core that cannot say gives no notes
        view.notes = self.rpc.call::<Vec<String>>(IFACE_SESSION, id, "facts", json!([])).unwrap_or_default();
        Ok(Box::new(view))
    }
    /// The graphics fall back after a page of this person ended at its start: the core's words (status, toast, audit), or why nothing changed.
    pub fn fall_back_to_software(&self, _user: &str, reason: &str) -> Result<Vec<iyakki_agent_api::GraphicsFallback>, String> {
        self.ask::<Vec<iyakki_agent_api::GraphicsFallback>>("fall_back_to_software", json!([reason]))
    }
    /// What the chat tool `web_engine_status` says: the core's own answer.
    pub fn status(&self) -> Result<EngineStatus, String> {
        self.ask::<EngineStatus>("status", json!([]))
    }
}

/// The tab's end of one served session: the picture is kept here, messages are queued and go with the next poll, and what the core says arrives as the
/// same events a started helper gives.
pub struct RemoteEngineView {
    rpc: Rpc,
    obj: u64,
    outbox: Vec<String>,
    pixels: Vec<u8>,
    size: (u32, u32),
    dirty: Option<Rect>,
    want: (u32, u32),
    gone: Option<String>,
    need_full: bool,
    last_err: Option<String>,
    notes: Vec<String>,
    /// The fast path (a block over `bulk.get`) is tried first; once it fails the slow path (base64 in the calls) carries the pictures and the program
    /// is told once, in words.
    fast: bool,
}

impl RemoteEngineView {
    fn new(rpc: Rpc, obj: u64, want: (u32, u32)) -> RemoteEngineView {
        RemoteEngineView { rpc, obj, outbox: Vec::new(), pixels: Vec::new(), size: (0, 0), dirty: None, want, gone: None, need_full: true, last_err: None, notes: Vec::new(), fast: true }
    }

    /// The fast path failed: say so (the program's log and the tile's log line), ask for the whole picture on the slow path and stay on it.
    fn slow_from_now(&mut self, why: &str, out: &mut Vec<Event>) {
        self.fast = false;
        self.need_full = true;
        let words = format!("The fast picture path is not available ({why}); the slower path carries this page's pictures.");
        eprintln!("iyakki-ui: web engine: {words}");
        out.push(Event::Log(words));
    }

    fn take_events(&mut self, events: Vec<String>, out: &mut Vec<Event>) {
        for b in events {
            if let Some(e) = b64_decode(&b).and_then(|raw| unframe(&raw).ok().and_then(|(ty, pl)| iyakki_webview::FromHelper::decode(ty, pl).ok())).and_then(iyakki_webview::view::event_of) {
                out.push(e);
            }
        }
    }

    /// One poll on the fast path. `Ok(false)` says the fast path cannot be used (the caller goes on with the slow one in the same call).
    fn poll_fast(&mut self, out: &mut Vec<Event>) -> Result<bool, String> {
        let p = match self.rpc.call::<PolledFast>(IFACE_SESSION, self.obj, "poll_fast", json!([self.need_full])) {
            Ok(p) => p,
            Err(e) if e.contains("has no call poll_fast") || e.contains("no_bulk") || e.contains("Only a unix socket") => {
                self.slow_from_now(&e, out);
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        self.last_err = None;
        self.need_full = false;
        self.take_events(p.events, out);
        if let Some(b) = &p.block {
            let got = self.rpc.bulk_get(&b.name);
            match got {
                Ok(data) if self.apply_raw(b.w, b.h, b.x, b.y, b.rw, b.rh, &data) => out.push(Event::Frame),
                Ok(_) => self.need_full = true, // a part that does not fit: ask for the whole picture again, never draw a torn one
                Err(e) => {
                    // the block could not be had: the picture of this poll is asked again whole on the slow path, never skipped silently
                    self.slow_from_now(&e, out);
                }
            }
        }
        if let Some(why) = p.exited {
            self.gone = Some(why.clone());
            out.push(Event::Exited(why));
        }
        Ok(true)
    }

    fn lost(&mut self, what: &str, e: String) -> Option<Event> {
        if self.last_err.as_deref() != Some(e.as_str()) {
            eprintln!("iyakki-ui: web engine {what}: the core did not answer: {e}");
            self.last_err = Some(e.clone());
        }
        if self.gone.is_none() {
            self.gone = Some(format!("the core did not answer for the web engine: {e}"));
            return self.gone.clone().map(Event::Exited);
        }
        None
    }

    fn apply(&mut self, f: &FramePart) -> bool {
        let Some(data) = b64_decode(&f.data) else { return false };
        self.apply_raw(f.w, f.h, f.x, f.y, f.rw, f.rh, &data)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_raw(&mut self, w: u32, h: u32, x: u32, y: u32, rw: u32, rh: u32, data: &[u8]) -> bool {
        if w == 0 || h == 0 || rw == 0 || rh == 0 || x.saturating_add(rw) > w || y.saturating_add(rh) > h || data.len() != rw as usize * rh as usize * 4 {
            return false;
        }
        if w > 16384 || h > 16384 {
            return false;
        }
        if self.size != (w, h) || self.pixels.len() != w as usize * h as usize * 4 {
            self.pixels = vec![0; w as usize * h as usize * 4];
            self.size = (w, h);
        }
        let stride = w as usize * 4;
        let row = rw as usize * 4;
        for (i, src) in data.chunks(row).enumerate() {
            let o = (y as usize + i) * stride + x as usize * 4;
            self.pixels[o..o + row].copy_from_slice(src);
        }
        let r = Rect::new(x, y, rw, rh);
        self.dirty = Some(self.dirty.map_or(r, |d| d.union(r)));
        true
    }
}

impl Drop for RemoteEngineView {
    fn drop(&mut self) {
        let _ = self.rpc.call::<bool>(IFACE_SESSION, self.obj, "close", json!([]));
        self.rpc.release(self.obj);
    }
}

impl View for RemoteEngineView {
    fn send(&mut self, m: ToHelper) -> bool {
        if self.gone.is_some() {
            return false;
        }
        if let ToHelper::Resize { w, h } = &m {
            if (*w, *h) == self.want {
                return true;
            }
            self.want = (*w, *h);
        }
        self.outbox.push(b64_encode(&m.encode()));
        true
    }

    fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if self.gone.is_some() {
            return out;
        }
        if !self.outbox.is_empty() {
            let blobs = std::mem::take(&mut self.outbox);
            match self.rpc.call::<SendReport>(IFACE_SESSION, self.obj, "send", json!([blobs])) {
                Ok(r) => {
                    for why in r.refused {
                        out.push(Event::Log(format!("the core refused a message of this page: {why}")));
                    }
                }
                Err(e) => {
                    out.extend(self.lost("send", e));
                    return out;
                }
            }
        }
        if self.fast {
            match self.poll_fast(&mut out) {
                Ok(true) => return out,
                Ok(false) => {}
                Err(e) => {
                    out.extend(self.lost("poll", e));
                    return out;
                }
            }
        }
        match self.rpc.call::<Polled>(IFACE_SESSION, self.obj, "poll", json!([self.need_full])) {
            Ok(p) => {
                self.last_err = None;
                self.need_full = false;
                self.take_events(p.events, &mut out);
                if let Some(f) = &p.frame {
                    if self.apply(f) {
                        out.push(Event::Frame);
                    } else {
                        // a part that does not fit: ask for the whole picture again, never draw a torn one
                        self.need_full = true;
                    }
                }
                if let Some(why) = p.exited {
                    self.gone = Some(why.clone());
                    out.push(Event::Exited(why));
                }
            }
            Err(e) => out.extend(self.lost("poll", e)),
        }
        out
    }

    fn notes(&self) -> Vec<String> {
        self.notes.clone()
    }
    fn frame_path(&self) -> &'static str {
        if self.fast {
            "fast"
        } else {
            "slow"
        }
    }

    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn frame_size(&self) -> (u32, u32) {
        self.size
    }
    fn take_dirty(&mut self) -> Option<Rect> {
        self.dirty.take()
    }
    fn size_wanted(&self) -> (u32, u32) {
        self.want
    }
    fn pid(&self) -> Option<u32> {
        None
    }
    fn shm_path(&self) -> PathBuf {
        PathBuf::new()
    }
    fn sound_look(&mut self, playing: bool) -> Option<iyakki_webview::view::SoundLook> {
        if self.gone.is_some() {
            return None;
        }
        // a core that cannot say (an older one, or a helper it does not own) gives nothing; the doctor then has nothing to look at, never a made-up state
        self.rpc.call::<Option<WSound>>(IFACE_SESSION, self.obj, "sound_look", json!([playing])).ok().flatten().map(Into::into)
    }
    fn sound_end_holder(&mut self) -> bool {
        self.gone.is_none() && self.rpc.call::<bool>(IFACE_SESSION, self.obj, "sound_end_holder", json!([])).unwrap_or(false)
    }
    fn sound_stop_holder(&mut self, name: &str) -> Result<String, String> {
        if self.gone.is_some() {
            return Err("the page is closed".into());
        }
        self.rpc.call::<Result<String, String>>(IFACE_SESSION, self.obj, "sound_stop_holder", json!([name])).map_err(|e| e.to_string())?
    }
}

/// Every call of the core's engine objects (the guard compares it with the arms of `serve`).
#[cfg(test)]
pub(crate) const SERVED: &[&str] = &["offered", "platform_note", "full_by_default", "missing_engine_banner", "sessions", "died_at_start", "status", "fall_back_to_software", "allowed", "open", "send", "poll", "poll_fast", "facts", "sound_look", "sound_end_holder", "sound_stop_holder", "close"];

#[cfg(test)]
mod guard {
    #[test]
    fn every_call_of_the_engine_has_an_arm_and_open_has_a_rule() {
        let this = include_str!("served_webengine.rs");
        for m in super::SERVED {
            assert!(this.contains(&format!("\"{m}\" =>")), "{m} has no arm");
        }
        assert!(crate::served_auth::RULES.iter().any(|r| r.iface == "CoreWebEngine" && r.method == "open" && r.user == Some(0)), "CoreWebEngine::open has no rule");
    }
}

#[cfg(test)]
mod rules {
    use super::*;

    #[test]
    fn a_rule_list_is_a_json_array_with_a_rule_and_a_media_page_may_open_this_machine_only() {
        assert_eq!(filter_check("[{\"a\":1},{\"b\":2}]"), Ok(2));
        for (bad, why) in [("[]", "empty"), ("{}", "not a list"), ("\"x\"", "not a list"), ("[1,", "not valid"), ("", "not valid")] {
            assert!(filter_check(bad).unwrap_err().contains(why), "{bad}");
        }
        assert_eq!(media_address("http://127.0.0.1:4100/play.html"), Ok("http://127.0.0.1:4100/play.html".to_string()));
        let long = format!("http://127.0.0.1/{}", "a".repeat(5000));
        for bad in ["https://127.0.0.1/", "http://localhost/", "http://127.0.0.1.example.com/", "http://127.0.0.1:80/a b", "file:///the/file", "ftp://127.0.0.1/", "http://user@evil.example/", long.as_str()] {
            assert!(media_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_secret_name_is_128_random_bits_and_a_name_that_is_not_ours_is_not_answered() {
        let (a, b) = (secret_name().unwrap(), secret_name().unwrap());
        assert!(a.len() == 32 && a.bytes().all(|c| c.is_ascii_hexdigit()) && a != b);
        assert!(web_block(1, "settings.all").is_none(), "other blocks are the transport's");
        for bad in ["web.", "web.x", "web.x.1.2.3", "web.x.1.2.3.4.5", "web.x.a.b.c.d"] {
            assert!(web_block(1, bad).is_some_and(|r| r.is_err()), "{bad}");
        }
        assert!(!block_is_open("web.nothing.0.0.1.1") && !block_is_open("nope"));
    }
}
