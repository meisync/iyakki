//! `RemoteFrame`: mode 1 of the remote client (F-SDK-1422, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 3). The core fetches a page for a signed-in
//! person with the loader of `iyakki-web` and hands the browser a document it can draw safely: the page model written as plain HTML ([`write`]) with
//! no script and no inline style, a fixed style sheet, links and pictures rewritten to tokens of the frame so the browser never contacts the target
//! site, and a content security policy ([`CSP_DOCUMENT`]) that would stop anything else.
//!
//! The facet is five calls over a table of frames per person: [`RemoteFrame::open`], [`RemoteFrame::page`], [`RemoteFrame::act`],
//! [`RemoteFrame::close`] and [`RemoteFrame::status`]. Every call names the person (the core's bound one) and a frame is only ever reached by
//! its own person; the browser reaches a frame's document and pictures by the frame's unguessable view token ([`RemoteFrame::view`],
//! [`RemoteFrame::image`]) because a sandboxed frame without scripts carries no cookie.
//!
//! * Addresses: only `http` and `https`. A private or local address (a literal, a local name, or a name that resolves to one, at every redirect) is
//!   refused with the code `frame_private_host` unless an administrator allowed that host ([`FrameEnv::host_allowed`]); the refusal is audited.
//! * Limits: 8 frames per person, 2 MB of page per frame, 30 fetches a minute per person, one fetch in flight per frame, closed after 10 minutes idle,
//!   pictures at most 1.5 MB and only PNG, JPEG, GIF and WebP by their first bytes (an SVG can carry script, so it is never re-served).
//! * Audit lines hold names only: the person is the actor, the detail the host and the byte count, never the path, the query or the page.
//! * No forms and no scripts: a page that needs them says so in words ([`Rendered::notes`]) and points to the screen picture.

pub mod addr;
pub mod hosts;
pub mod pic;
pub mod write;
pub use hosts::{global, install, AllowedHosts};

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_web::{Fetch, Loaded, Url, PIN_UNSUPPORTED};
use serde::{Deserialize, Serialize};

pub const MAX_FRAMES_PER_PERSON: usize = 8;
pub const MAX_PAGE_BYTES: usize = 2_000_000;
pub const MAX_IMAGE_BYTES: usize = 1_500_000;
pub const IDLE_MS: u64 = 10 * 60 * 1000;
pub const FETCHES_PER_MINUTE: usize = 30;
const MAX_TOKENS: usize = 4000;

/// The policy of a frame's document (it may load only our style sheet and pictures from this machine, run nothing, and be framed only by us).
pub const CSP_DOCUMENT: &str = "default-src 'none'; img-src 'self'; style-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; sandbox";
/// The policy of the frame's outer page (our own script and style sheet, the document frame, calls to our own routes).
pub const CSP_SHELL: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub const AUDIT_OPEN: &str = "remote.frame.open";
pub const AUDIT_ACT: &str = "remote.frame.act";
pub const AUDIT_CLOSE: &str = "remote.frame.close";
pub const AUDIT_REFUSED: &str = "remote.frame.refused";

/// What the core says about the machine.
pub trait FrameEnv: Send + Sync {
    /// Did an administrator allow this private or local host?
    fn host_allowed(&self, host: &str) -> bool;
    /// The addresses a name resolves to (empty: unknown; a literal address needs no resolving).
    fn resolve(&self, host: &str) -> Vec<IpAddr>;
    /// One audit line (names only).
    fn audit(&self, who: &str, action: &str, detail: &str);
    /// Milliseconds on a clock that only goes forward.
    fn now_ms(&self) -> u64;
}

/// A refusal with a stable code and words for a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameError {
    pub code: &'static str,
    pub message: String,
}

impl FrameError {
    fn new(code: &'static str, message: impl Into<String>) -> FrameError {
        FrameError { code, message: message.into() }
    }
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for FrameError {}

/// Every code a frame answers with.
pub const CODES: [&str; 10] = ["frame_bad_address", "frame_private_host", "frame_too_many", "frame_unknown", "frame_busy", "frame_rate", "frame_fetch_failed", "frame_not_a_page", "frame_bad_token", "frame_http_status"];

/// A page ready for the browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub title: String,
    /// Where the page is, without the query or the fragment (what an address bar shows).
    pub address: String,
    /// The whole document.
    pub html: String,
    /// What the frame did not do, in words.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub id: String,
    /// The token the browser's frame loads the document with (`/frame/view?v=`).
    pub view: String,
    pub page: Rendered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameInfo {
    pub id: String,
    pub host: String,
    pub idle_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameStatus {
    pub experimental: String,
    pub frames: Vec<FrameInfo>,
    pub max_frames: usize,
}

struct Frame {
    id: String,
    view: String,
    last: u64,
    busy: bool,
    page: Option<Rendered>,
    /// The page's own address, for resolving the pictures it names.
    base: Option<Url>,
    links: HashMap<String, Url>,
    link_order: VecDeque<String>,
    images: HashMap<String, Url>,
}

#[derive(Default)]
struct Table {
    frames: Vec<Frame>,
    fetches: VecDeque<u64>,
}

pub struct RemoteFrame {
    fetch: Arc<dyn Fetch>,
    env: Arc<dyn FrameEnv>,
    tables: Mutex<HashMap<String, Table>>,
    page_budget: usize,
}

fn token() -> Result<String, FrameError> {
    let mut b = [0u8; 16];
    iyakki_sec::random_fill(&mut b).map_err(|_| FrameError::new("frame_fetch_failed", "this machine has no random numbers to make a safe address with"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// What an address bar shows: the scheme, host and path.
fn shown(u: &Url) -> String {
    format!("{}://{}{}{}", if u.https { "https" } else { "http" }, u.host, u.port.map(|p| format!(":{p}")).unwrap_or_default(), u.path)
}

/// `example.org/x` is read as `https://example.org/x`; any other scheme is refused by the address parser.
fn parse_address(text: &str) -> Result<Url, FrameError> {
    let t = text.trim();
    // a scheme the person typed is kept (and refused when it is not http or https); a bare `host`, `host:port` or `host/path` is read as https
    let scheme = t.split_once(':').filter(|(s, rest)| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && !rest.chars().take_while(|c| *c != '/').all(|c| c.is_ascii_digit()) || rest.starts_with("//"));
    let full = if t.contains("://") || scheme.is_some() { t.to_string() } else { format!("https://{t}") };
    Url::parse(&full).map_err(|e| FrameError::new("frame_bad_address", e))
}

fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF8") {
        Some("image/gif")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RemoteFrame {
    pub fn new(fetch: Arc<dyn Fetch>, env: Arc<dyn FrameEnv>) -> RemoteFrame {
        RemoteFrame { fetch, env, tables: Mutex::new(HashMap::new()), page_budget: MAX_PAGE_BYTES }
    }

    /// A smaller page limit than the 2 MB (a test, or a small machine).
    pub fn with_page_budget(mut self, bytes: usize) -> RemoteFrame {
        self.page_budget = bytes;
        self
    }

    fn sweep(&self, t: &mut HashMap<String, Table>, now: u64, who: Option<&str>) {
        for (p, table) in t.iter_mut() {
            let before = table.frames.len();
            table.frames.retain(|f| f.busy || now.saturating_sub(f.last) < IDLE_MS);
            for _ in table.frames.len()..before {
                self.env.audit(p, AUDIT_CLOSE, "idle");
            }
        }
        t.retain(|p, table| !table.frames.is_empty() || Some(p.as_str()) == who || !table.fetches.is_empty());
    }

    /// Open a frame on an address.
    pub fn open(&self, who: &str, address: &str) -> Result<Opened, FrameError> {
        let url = parse_address(address)?;
        let now = self.env.now_ms();
        let (id, view) = {
            let mut t = lock(&self.tables);
            self.sweep(&mut t, now, Some(who));
            let table = t.entry(who.to_string()).or_default();
            if table.frames.len() >= MAX_FRAMES_PER_PERSON {
                return Err(FrameError::new("frame_too_many", format!("You already have {MAX_FRAMES_PER_PERSON} frames open; close one first.")));
            }
            let (id, view) = (token()?, token()?);
            table.frames.push(Frame { id: id.clone(), view: view.clone(), last: now, busy: true, page: None, base: None, links: HashMap::new(), link_order: VecDeque::new(), images: HashMap::new() });
            (id, view)
        };
        match self.navigate(who, &id, &url, AUDIT_OPEN) {
            Ok(page) => Ok(Opened { id, view, page }),
            Err(e) => {
                // a frame that never showed anything is not kept
                let mut t = lock(&self.tables);
                if let Some(table) = t.get_mut(who) {
                    table.frames.retain(|f| f.id != id);
                }
                Err(e)
            }
        }
    }

    fn rate_ok(&self, who: &str, now: u64) -> Result<(), FrameError> {
        let mut t = lock(&self.tables);
        let table = t.entry(who.to_string()).or_default();
        while table.fetches.front().is_some_and(|x| now.saturating_sub(*x) > 60_000) {
            table.fetches.pop_front();
        }
        if table.fetches.len() >= FETCHES_PER_MINUTE {
            return Err(FrameError::new("frame_rate", "Too many pages in a minute; wait a little."));
        }
        table.fetches.push_back(now);
        Ok(())
    }

    /// The host rule at one address of a load (the first and every redirect). The reason of a refusal goes in `why`.
    fn host_ok(&self, who: &str, host: &str, pins: &Pinning<'_>, why: &mut Option<FrameError>) -> bool {
        let mut private = addr::looks_private(host);
        if !private && addr::literal(host).is_none() {
            // the answer of THIS load's one resolution (F-SDK-6500): the connection goes to the same address
            private = pins.addrs(host).into_iter().any(addr::private_ip);
        }
        if private && !self.env.host_allowed(host) {
            self.env.audit(who, AUDIT_REFUSED, &format!("host={host} reason=private"));
            *why = Some(FrameError::new("frame_private_host", format!("{host} is on this machine or a private network, so a frame will not fetch it. An administrator can allow one host (chat tool remote_frame_allow_host).")));
            return false;
        }
        true
    }

    /// Load `url` into frame `id` (already in the table and marked busy).
    fn navigate(&self, who: &str, id: &str, url: &Url, audit: &str) -> Result<Rendered, FrameError> {
        let now = self.env.now_ms();
        let result = self.rate_ok(who, now).and_then(|()| self.fetch_page(who, url));
        let mut t = lock(&self.tables);
        let frame = t.get_mut(who).and_then(|tb| tb.frames.iter_mut().find(|f| f.id == id));
        let Some(frame) = frame else { return Err(FrameError::new("frame_unknown", "That frame was closed.")) };
        frame.busy = false;
        frame.last = self.env.now_ms();
        match result {
            Ok((page, base, links, images, bytes)) => {
                frame.page = Some(page.clone());
                frame.base = Some(base.clone());
                frame.links = links;
                frame.link_order = frame.links.keys().cloned().collect();
                frame.images = images;
                drop(t);
                self.env.audit(who, audit, &format!("host={} bytes={bytes}", base.host));
                Ok(page)
            }
            Err(e) => Err(e),
        }
    }

    #[allow(clippy::type_complexity)]
    fn fetch_page(&self, who: &str, url: &Url) -> Result<(Rendered, Url, HashMap<String, Url>, HashMap<String, Url>, usize), FrameError> {
        let mut why: Option<FrameError> = None;
        let pins = Pinning::new(&*self.fetch, &*self.env);
        let loaded = {
            let why = std::cell::RefCell::new(&mut why);
            let allow = |h: &str| -> bool {
                let mut r = None;
                let ok = self.host_ok(who, h, &pins, &mut r);
                if r.is_some() {
                    **why.borrow_mut() = r;
                }
                ok
            };
            iyakki_web::load(&pins, url, &allow)
        };
        if let Some(e) = why {
            return Err(e);
        }
        match loaded {
            Err(e) => Err(FrameError::new("frame_fetch_failed", format!("{} could not be fetched: {e}", url.host))),
            Ok(Loaded::Unsupported { content_type, bytes, .. }) => Err(FrameError::new("frame_not_a_page", format!("That address is a file ({content_type}, {bytes} bytes), not a page; a frame shows pages only."))),
            Ok(Loaded::Page { url: at, status, doc, source, .. }) => {
                if status >= 400 {
                    return Err(FrameError::new("frame_http_status", format!("{} answered {status}.", at.host)));
                }
                let mut rw = Tokens { base: at.clone(), links: HashMap::new(), images: HashMap::new() };
                // the view token is not known here (it is the frame's): links carry a placeholder the frame fills when it hands the document out
                let w = write::body(&doc, &mut rw, self.page_budget);
                let mut notes = Vec::new();
                if w.forms {
                    notes.push("This page has form fields. A frame does not send forms; use the screen picture to fill them in.".to_string());
                }
                if w.cut {
                    notes.push("The page was longer than a frame shows ({} KB) and was cut.".replace("{}", &(self.page_budget / 1000).to_string()));
                }
                let text_len: usize = doc.blocks.iter().map(|b| if let iyakki_web::Block::Text(t) = b { t.spans.iter().map(|s| s.text.len()).sum() } else { 0 }).sum();
                if source.to_ascii_lowercase().contains("<script") && text_len < 200 {
                    notes.push("This page needs scripts, which a frame never runs. Use the screen picture to see it.".to_string());
                }
                let title = if doc.title.trim().is_empty() { at.host.clone() } else { doc.title.trim().chars().take(200).collect() };
                let address = shown(&at);
                let html = document(&title, &address, &notes, &w.body);
                let bytes = html.len();
                let page = Rendered { title, address, html, notes };
                Ok((page, at, rw.links, rw.images, bytes))
            }
        }
    }

    fn with_frame<T>(&self, who: &str, id: &str, f: impl FnOnce(&mut Frame) -> Result<T, FrameError>) -> Result<T, FrameError> {
        let now = self.env.now_ms();
        let mut t = lock(&self.tables);
        self.sweep(&mut t, now, Some(who));
        let frame = t.get_mut(who).and_then(|tb| tb.frames.iter_mut().find(|fr| fr.id == id)).ok_or_else(|| FrameError::new("frame_unknown", "No such frame (it may have closed after 10 minutes without use)."))?;
        frame.last = now;
        f(frame)
    }

    /// The page a frame shows now (the document with its links as the frame's own addresses).
    pub fn page(&self, who: &str, id: &str) -> Result<Rendered, FrameError> {
        self.with_frame(who, id, |f| f.page.clone().map(|p| Rendered { html: p.html.replace(VIEW_MARK, &f.view), ..p }).ok_or_else(|| FrameError::new("frame_unknown", "That frame shows nothing yet.")))
    }

    /// Show a frame of this person again (the address bar's list).
    pub fn reopen(&self, who: &str, id: &str) -> Result<Opened, FrameError> {
        let page = self.page(who, id)?;
        let view = self.with_frame(who, id, |f| Ok(f.view.clone()))?;
        Ok(Opened { id: id.to_string(), view, page })
    }

    /// Follow a link of the frame's page by its one-use token.
    pub fn act(&self, who: &str, id: &str, link: &str) -> Result<Rendered, FrameError> {
        let url = self.with_frame(who, id, |f| {
            if f.busy {
                return Err(FrameError::new("frame_busy", "This frame is still loading."));
            }
            let u = f.links.remove(link).ok_or_else(|| FrameError::new("frame_bad_token", "That link is not on this page any more (a link works once)."))?;
            f.link_order.retain(|k| k != link);
            f.busy = true;
            Ok(u)
        })?;
        self.navigate(who, id, &url, AUDIT_ACT)?;
        self.page(who, id)
    }

    pub fn close(&self, who: &str, id: &str) -> Result<(), FrameError> {
        let mut t = lock(&self.tables);
        let table = t.get_mut(who).ok_or_else(|| FrameError::new("frame_unknown", "No such frame."))?;
        let n = table.frames.len();
        table.frames.retain(|f| f.id != id);
        if table.frames.len() == n {
            return Err(FrameError::new("frame_unknown", "No such frame."));
        }
        drop(t);
        self.env.audit(who, AUDIT_CLOSE, "closed");
        Ok(())
    }

    pub fn status(&self, who: &str) -> FrameStatus {
        let now = self.env.now_ms();
        let mut t = lock(&self.tables);
        self.sweep(&mut t, now, Some(who));
        let frames = t.get(who).map(|tb| tb.frames.iter().map(|f| FrameInfo { id: f.id.clone(), host: f.base.as_ref().map(|u| u.host.clone()).unwrap_or_default(), idle_s: now.saturating_sub(f.last) / 1000 }).collect()).unwrap_or_default();
        FrameStatus { experimental: "Experimental, off by default".into(), frames, max_frames: MAX_FRAMES_PER_PERSON }
    }

    fn by_view<T>(&self, view: &str, f: impl FnOnce(&str, &mut Frame) -> Result<T, FrameError>) -> Result<T, FrameError> {
        let now = self.env.now_ms();
        let mut t = lock(&self.tables);
        self.sweep(&mut t, now, None);
        for (who, table) in t.iter_mut() {
            if let Some(fr) = table.frames.iter_mut().find(|fr| !view.is_empty() && fr.view == view) {
                fr.last = now;
                return f(who, fr);
            }
        }
        Err(FrameError::new("frame_bad_token", "That frame address is not valid (it may have closed)."))
    }

    /// The document of the frame the browser's own frame element loads (`/frame/view?v=`).
    pub fn view(&self, view: &str) -> Result<String, FrameError> {
        self.by_view(view, |_, f| f.page.as_ref().map(|p| p.html.replace(VIEW_MARK, &f.view)).ok_or_else(|| FrameError::new("frame_unknown", "That frame shows nothing yet.")))
    }

    /// Follow a link from the browser (`/frame/go?v=&t=`): the view token finds the frame and so the person; the link token works once.
    pub fn go(&self, view: &str, link: &str) -> Result<(), FrameError> {
        let (who, id) = self.by_view(view, |who, f| Ok((who.to_string(), f.id.clone())))?;
        self.act(&who, &id, link).map(|_| ())
    }

    /// A picture of the frame's page (`/frame/img?v=&t=`): fetched and checked here, never by the browser.
    pub fn image(&self, view: &str, tok: &str) -> Result<(&'static str, Vec<u8>), FrameError> {
        let (who, url) = self.by_view(view, |who, f| f.images.get(tok).cloned().map(|u| (who.to_string(), u)).ok_or_else(|| FrameError::new("frame_bad_token", "That picture is not on this page.")))?;
        self.rate_ok(&who, self.env.now_ms())?;
        let mut why = None;
        let pins = Pinning::new(&*self.fetch, &*self.env);
        if !self.host_ok(&who, &url.host, &pins, &mut why) {
            return Err(why.unwrap_or_else(|| FrameError::new("frame_private_host", "refused")));
        }
        let r = pins.get(&url).map_err(|e| FrameError::new("frame_fetch_failed", format!("{} could not be fetched: {e}", url.host)))?;
        if r.status != 200 {
            return Err(FrameError::new("frame_http_status", format!("{} answered {}.", url.host, r.status)));
        }
        if r.body.len() > MAX_IMAGE_BYTES {
            return Err(FrameError::new("frame_not_a_page", "That picture is larger than a frame passes on (1.5 MB)."));
        }
        sniff_image(&r.body).ok_or_else(|| FrameError::new("frame_not_a_page", "That is not a PNG, JPEG, GIF or WebP picture."))?;
        // drawn again by the core (F-SDK-1752): the person's browser gets a PNG this crate wrote, never a byte of the fetched file
        let (w, h, png) = pic::reencode(&r.body).map_err(|e| FrameError::new("frame_not_a_page", e))?;
        self.env.audit(&who, "remote.frame.image", &format!("host={} bytes={} sent={}x{}", url.host, r.body.len(), w, h));
        Ok(("image/png", png))
    }
}

/// One load's resolver and transport in one (F-SDK-6500): a name is resolved ONCE through `FrameEnv::resolve`, the private-range check reads that
/// answer, and the connection goes to the first address of the same answer through `Fetch::get_pinned` (the host name stays for TLS and the
/// `Host` header), for the page, its redirects and its pictures. A transport that cannot pin (`PIN_UNSUPPORTED`), a literal address (nothing
/// to resolve) and a name that does not resolve (unknown) fall back to the plain `get`, as before. To remove: use `self.fetch` and `self.env`
/// directly again.
struct Pinning<'a> {
    inner: &'a dyn Fetch,
    env: &'a dyn FrameEnv,
    seen: Mutex<HashMap<String, Vec<IpAddr>>>,
}

impl<'a> Pinning<'a> {
    fn new(inner: &'a dyn Fetch, env: &'a dyn FrameEnv) -> Pinning<'a> {
        Pinning { inner, env, seen: Mutex::new(HashMap::new()) }
    }

    /// The addresses of `host`, asked of the environment the first time only.
    fn addrs(&self, host: &str) -> Vec<IpAddr> {
        let key = host.to_ascii_lowercase();
        if let Some(a) = lock(&self.seen).get(&key) {
            return a.clone();
        }
        let a = self.env.resolve(host);
        lock(&self.seen).insert(key, a.clone());
        a
    }
}

impl Fetch for Pinning<'_> {
    fn get(&self, url: &Url) -> Result<iyakki_web::Response, String> {
        if addr::literal(&url.host).is_none() {
            if let Some(a) = self.addrs(&url.host).first().copied() {
                match self.inner.get_pinned(url, a) {
                    Err(e) if e == PIN_UNSUPPORTED => {}
                    r => return r,
                }
            }
        }
        self.inner.get(url)
    }
}

/// Where the frame's own view token goes in a stored document.
const VIEW_MARK: &str = "{{view}}";

struct Tokens {
    base: Url,
    links: HashMap<String, Url>,
    images: HashMap<String, Url>,
}

impl write::Rewriter for Tokens {
    fn link(&mut self, href: &str) -> Option<String> {
        if self.links.len() >= MAX_TOKENS {
            return None;
        }
        let u = self.base.join(href).ok()?.without_fragment();
        let t = token().ok()?;
        self.links.insert(t.clone(), u);
        Some(format!("/frame/go?v={VIEW_MARK}&t={t}"))
    }

    fn image(&mut self, src: &str) -> Option<String> {
        if self.images.len() >= MAX_TOKENS || src.trim_start().to_ascii_lowercase().starts_with("data:") {
            return None;
        }
        let u = self.base.join(src).ok()?;
        let t = token().ok()?;
        self.images.insert(t.clone(), u);
        Some(format!("/frame/img?v={VIEW_MARK}&t={t}"))
    }
}

/// The whole document: our own head, a note line, the written body.
fn document(title: &str, address: &str, notes: &[String], body: &str) -> String {
    let mut s = String::with_capacity(body.len() + 600);
    s.push_str("<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"no-referrer\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
    s.push_str(&format!("<title>{}</title><link rel=\"stylesheet\" href=\"/frame/style.css\"></head><body>", write::esc(title)));
    s.push_str(&format!("<p class=\"note\">Frame (experimental): {} as a plain page. No scripts, no video, no forms.</p>", write::esc(address)));
    for n in notes {
        s.push_str(&format!("<p class=\"note\">{}</p>", write::esc(n)));
    }
    s.push_str(body);
    s.push_str("</body></html>\n");
    s
}

#[cfg(test)]
mod tests;
