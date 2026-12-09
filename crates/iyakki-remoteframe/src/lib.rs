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
pub mod download;
pub mod forms;
pub mod hosts;
pub mod pic;
pub mod write;
pub use download::{DownloadCard, Saved};
pub use forms::{FormField, FormFile, FormInfo, SubmitCard};
pub use hosts::{global, install, AllowedHosts};

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_web::{CookieStore, Fetch, Loaded, Request, Url, PIN_UNSUPPORTED};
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
pub const AUDIT_SUBMIT: &str = "remote.frame.submit";
pub const AUDIT_SUBMIT_DECLINED: &str = "remote.frame.submit.declined";
pub const AUDIT_DOWNLOAD: &str = "remote.frame.download";
pub const AUDIT_DOWNLOAD_DECLINED: &str = "remote.frame.download.declined";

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
    /// F-SDK-9997: keep a file the person said yes to in their own Downloads folder, through the core; the answer is the path relative to the person's home.
    /// The default refuses in words, so a machine that does not wire it saves nothing. The bytes are never opened or run by the frame.
    fn save_download(&self, who: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        let _ = (who, name, bytes);
        Err("this machine keeps no downloads from a frame".into())
    }
    /// F-SDK-1751: read one file of the person's own home folder (`path` is relative to it) for a form's file field, through the core: the answer is the plain
    /// file name and its bytes. The default refuses in words, so a machine that does not wire it sends no file.
    fn read_upload(&self, who: &str, path: &str) -> Result<(String, Vec<u8>), String> {
        let _ = (who, path);
        Err("this machine sends no file from a frame".into())
    }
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
pub const CODES: [&str; 12] = ["frame_bad_address", "frame_private_host", "frame_too_many", "frame_unknown", "frame_busy", "frame_rate", "frame_fetch_failed", "frame_not_a_page", "frame_bad_token", "frame_http_status", "frame_bad_form", "frame_declined"];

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
    /// The page's forms (F-SDK-1751) and the one card that waits for a yes or a no.
    forms: Vec<forms::FormPlan>,
    pending: Option<forms::Pending>,
    /// The file that waits for a yes (F-SDK-9997): set by a link whose answer was a file, cleared by the next page.
    download: Option<download::PendingDownload>,
    /// This frame's cookies: a sign-in made in it holds for its next pages, and in no other frame.
    jar: Arc<Mutex<CookieStore>>,
}

struct Fetched {
    page: Rendered,
    base: Url,
    links: HashMap<String, Url>,
    images: HashMap<String, Url>,
    forms: Vec<forms::FormPlan>,
    bytes: usize,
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
    download_budget: usize,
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
        RemoteFrame { fetch, env, tables: Mutex::new(HashMap::new()), page_budget: MAX_PAGE_BYTES, download_budget: download::MAX_DOWNLOAD_BYTES }
    }

    /// A smaller page limit than the 2 MB (a test, or a small machine).
    pub fn with_page_budget(mut self, bytes: usize) -> RemoteFrame {
        self.page_budget = bytes;
        self
    }

    /// A smaller download limit than 12 MB (a test, or a small machine).
    pub fn with_download_budget(mut self, bytes: usize) -> RemoteFrame {
        self.download_budget = bytes;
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
            table.frames.push(Frame { id: id.clone(), view: view.clone(), last: now, busy: true, page: None, base: None, links: HashMap::new(), link_order: VecDeque::new(), images: HashMap::new(), forms: Vec::new(), pending: None, download: None, jar: Arc::new(Mutex::new(CookieStore::new())) });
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
        self.navigate_request(who, id, Request::get(url), audit)
    }

    /// Load a request (a page, or a form the person said yes to) into frame `id` (already in the table and marked busy).
    fn navigate_request(&self, who: &str, id: &str, req: Request, audit: &str) -> Result<Rendered, FrameError> {
        let now = self.env.now_ms();
        let jar = lock(&self.tables).get(who).and_then(|tb| tb.frames.iter().find(|f| f.id == id)).map(|f| f.jar.clone());
        let mut file: Option<(Url, String, usize, Option<String>, Option<(String, Vec<u8>)>)> = None;
        let result = match jar {
            Some(jar) => self.rate_ok(who, now).and_then(|()| self.fetch_page(who, req, &jar, &mut file)),
            None => Err(FrameError::new("frame_unknown", "That frame was closed.")),
        };
        let mut t = lock(&self.tables);
        let frame = t.get_mut(who).and_then(|tb| tb.frames.iter_mut().find(|f| f.id == id));
        let Some(frame) = frame else { return Err(FrameError::new("frame_unknown", "That frame was closed.")) };
        frame.busy = false;
        frame.last = self.env.now_ms();
        // a file answer leaves a card behind (the page stays as it was); any other answer clears an old one
        frame.download = match (&result, file) {
            (Err(e), Some((url, content_type, bytes, disposition, resend))) if e.code == "frame_not_a_page" => token().ok().map(|card| download::PendingDownload { card, file_name: disposition.as_deref().and_then(download::disposition_name).unwrap_or_else(|| download::safe_name(&url)), url, content_type, bytes, resend }),
            _ => None,
        };
        match result {
            Ok(got) => {
                frame.page = Some(got.page.clone());
                frame.base = Some(got.base.clone());
                frame.links = got.links;
                frame.link_order = frame.links.keys().cloned().collect();
                frame.images = got.images;
                frame.forms = got.forms;
                frame.pending = None;
                drop(t);
                self.env.audit(who, audit, &format!("host={} bytes={}", got.base.host, got.bytes));
                Ok(got.page)
            }
            Err(e) => Err(e),
        }
    }

    /// `file` is set when the answer is a file within the download limit: its address, type and size (for the card).
    fn fetch_page(&self, who: &str, req: Request, jar: &Mutex<CookieStore>, file: &mut Option<(Url, String, usize, Option<String>, Option<(String, Vec<u8>)>)>) -> Result<Fetched, FrameError> {
        let mut why: Option<FrameError> = None;
        let mut sent: Option<(String, String, Vec<u8>)> = None;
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
            let host = req.url.host.clone();
            // a form answered with a file: sending it again is how the file is had (unless a redirect moved the answer elsewhere)
            sent = (req.method == "POST").then(|| (req.url.to_string(), req.content_type.clone(), req.body.clone()));
            let now = (self.env.now_ms() / 1000) as i64;
            let render = |_: &Url, html: &str| (iyakki_web::doc::from_html(html), Vec::new());
            iyakki_web::fetch::load_request(&pins, req, &allow, &render, Some(iyakki_web::fetch::Jar { store: jar, now })).map_err(|e| (host, e))
        };
        if let Some(e) = why {
            return Err(e);
        }
        match loaded {
            Err((host, e)) => Err(FrameError::new("frame_fetch_failed", format!("{host} could not be fetched: {e}"))),
            Ok(Loaded::Unsupported { url, content_type, bytes, disposition, .. }) => {
                if bytes > self.download_budget {
                    return Err(FrameError::new("frame_not_a_page", format!("That address is a file ({content_type}, {bytes} bytes), not a page; a frame shows pages only, and this file is too big for a frame to keep (the limit is {} MB).", self.download_budget >> 20)));
                }
                let resend = sent.filter(|(at, _, _)| *at == url.to_string()).map(|(_, ct, body)| (ct, body));
                *file = Some((url, content_type.clone(), bytes, disposition, resend));
                Err(FrameError::new("frame_not_a_page", format!("That address is a file ({content_type}, {bytes} bytes), not a page; a frame shows pages only. You can keep the file: the frame asks you first.")))
            }
            Ok(Loaded::Page { url: at, status, doc, source, .. }) => {
                if status >= 400 {
                    return Err(FrameError::new("frame_http_status", format!("{} answered {status}.", at.host)));
                }
                let mut rw = Tokens { base: at.clone(), links: HashMap::new(), images: HashMap::new() };
                // the view token is not known here (it is the frame's): links carry a placeholder the frame fills when it hands the document out
                let w = write::body(&doc, &mut rw, self.page_budget);
                let plans = forms::plans(&doc, &at, || token().ok());
                let mut notes = Vec::new();
                if !plans.is_empty() {
                    notes.push(format!("This page has {} form{}. Fill one in from the bar above the page: the frame asks you before it sends anything.", plans.len(), if plans.len() == 1 { "" } else { "s" }));
                } else if w.forms {
                    notes.push("This page has form fields that are not part of a form a frame can send; use the screen picture to fill them in.".to_string());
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
                Ok(Fetched { page, base: at, links: rw.links, images: rw.images, forms: plans, bytes })
            }
        }
    }

    /// The forms of the page a frame shows now (names and kinds; no hidden value, no password).
    pub fn forms(&self, who: &str, id: &str) -> Result<Vec<FormInfo>, FrameError> {
        self.with_frame(who, id, |f| Ok(f.forms.iter().map(|p| p.info.clone()).collect()))
    }

    /// Ask what sending a form would do. Nothing is sent: the typed `values` wait in the core for the answer ([`RemoteFrame::submit`]); the card has names only.
    pub fn submit_card(&self, who: &str, id: &str, form: &str, values: &[(String, String)]) -> Result<SubmitCard, FrameError> {
        self.submit_card_with_files(who, id, form, values, &[])
    }

    /// A file named by its path in the person's own home folder: the core reads it through the environment (never the page, never this library's own
    /// file access), then it is the same as [`RemoteFrame::submit_card_with_files`]. A path the core refuses is said in words and no card is made.
    pub fn submit_card_with_paths(&self, who: &str, id: &str, form: &str, values: &[(String, String)], paths: &[(String, String)]) -> Result<SubmitCard, FrameError> {
        let mut files = Vec::new();
        for (field, path) in paths {
            let (name, bytes) = self.env.read_upload(who, path).map_err(|e| FrameError::new("frame_bad_form", e))?;
            let content_type = forms::guess_type(&name).to_string();
            files.push(FormFile { field: field.clone(), name, content_type, bytes });
        }
        self.submit_card_with_files(who, id, form, values, &files)
    }

    /// Like [`RemoteFrame::submit_card`] for a form with a file field: the core hands over the person's own file for each file field (read through its
    /// home folder rules); the card names the field, never the file. A form with a file field and no file is refused in words.
    pub fn submit_card_with_files(&self, who: &str, id: &str, form: &str, values: &[(String, String)], files: &[FormFile]) -> Result<SubmitCard, FrameError> {
        let (action, post, pairs, named, info, page_host) = self.with_frame(who, id, |f| {
            if f.busy {
                return Err(FrameError::new("frame_busy", "This frame is still loading."));
            }
            let plan = f.forms.iter().find(|p| !form.is_empty() && p.info.id == form).ok_or_else(|| FrameError::new("frame_bad_form", "That form is not on this page any more."))?;
            let (pairs, named) = forms::build(plan, values, files).map_err(|e| FrameError::new("frame_bad_form", e))?;
            Ok((plan.action.clone(), plan.post, pairs, named, plan.info.clone(), f.base.as_ref().map(|u| u.host.clone()).unwrap_or_default()))
        })?;
        let pins = Pinning::new(&*self.fetch, &*self.env);
        let mut why = None;
        if !self.host_ok(who, &action.host, &pins, &mut why) {
            return Err(why.unwrap_or_else(|| FrameError::new("frame_private_host", "refused")));
        }
        let card = token()?;
        let login = info.has_password && named.iter().any(|n| info.fields.iter().any(|f| &f.name == n && f.kind == "password"));
        let out = SubmitCard { card: card.clone(), host: action.host.clone(), page_host, method: info.method.clone(), fields: named.clone(), has_password: info.has_password, login };
        self.with_frame(who, id, |f| {
            f.pending = Some(forms::Pending { card, action, post, pairs, files: files.to_vec(), fields: named, login });
            Ok(())
        })?;
        Ok(out)
    }

    /// The person's answer to a card. A card works once, yes or no. A no sends nothing and says so in words.
    pub fn submit(&self, who: &str, id: &str, card: &str, approved: bool) -> Result<Rendered, FrameError> {
        let pending = self.with_frame(who, id, |f| {
            if f.busy {
                return Err(FrameError::new("frame_busy", "This frame is still loading."));
            }
            match f.pending.take() {
                Some(p) if !card.is_empty() && p.card == card => {
                    f.busy = approved;
                    Ok(p)
                }
                other => {
                    f.pending = other;
                    Err(FrameError::new("frame_bad_token", "That question is not open any more (a card works once)."))
                }
            }
        })?;
        let host = pending.action.host.clone();
        if !approved {
            self.env.audit(who, AUDIT_SUBMIT_DECLINED, &format!("host={host}"));
            return Err(FrameError::new("frame_declined", "Nothing was sent."));
        }
        // names and hosts only: never a value
        self.env.audit(who, AUDIT_SUBMIT, &format!("host={host} method={} fields={} login={}", if pending.post { "POST" } else { "GET" }, pending.fields.join(","), if pending.login { "yes" } else { "no" }));
        let mut req = Request::get(&pending.action);
        if pending.post && !pending.files.is_empty() {
            let boundary = format!("----iyakki{}", token()?);
            req.method = "POST".into();
            req.content_type = format!("multipart/form-data; boundary={boundary}");
            req.body = forms::multipart(&boundary, &pending.pairs, &pending.files);
        } else if pending.post {
            req.method = "POST".into();
            req.content_type = "application/x-www-form-urlencoded".into();
            req.body = iyakki_web::url::form_urlencode(&pending.pairs).into_bytes();
        } else {
            let encoded = iyakki_web::url::form_urlencode(&pending.pairs);
            req.url.query = Some(encoded);
        }
        self.navigate_request(who, id, req, AUDIT_ACT)?;
        self.page(who, id)
    }

    /// F-SDK-9997: the file that waits for a yes in this frame (host, file name, size and type; nothing of the content).
    pub fn download_card(&self, who: &str, id: &str) -> Result<download::DownloadCard, FrameError> {
        self.with_frame(who, id, |f| f.download.as_ref().map(download::PendingDownload::card).ok_or_else(|| FrameError::new("frame_bad_token", "No file is waiting for your answer in this frame.")))
    }

    /// F-SDK-9997: the person's answer to a download card. A card works once, yes or no. A yes fetches the file again (the host rule at every hop, this load's resolution,
    /// this frame's cookies) and hands it to the environment to save in the person's Downloads folder; a no fetches and saves nothing. The audit line has the host and the size only.
    pub fn download(&self, who: &str, id: &str, card: &str, approved: bool) -> Result<download::Saved, FrameError> {
        let (pending, jar) = self.with_frame(who, id, |f| {
            if f.busy {
                return Err(FrameError::new("frame_busy", "This frame is still loading."));
            }
            match f.download.take() {
                Some(p) if !card.is_empty() && p.card == card => Ok((p, f.jar.clone())),
                other => {
                    f.download = other;
                    Err(FrameError::new("frame_bad_token", "That question is not open any more (a card works once)."))
                }
            }
        })?;
        let host = pending.url.host.clone();
        if !approved {
            self.env.audit(who, AUDIT_DOWNLOAD_DECLINED, &format!("host={host}"));
            return Err(FrameError::new("frame_declined", "Nothing was saved."));
        }
        self.rate_ok(who, self.env.now_ms())?;
        let mut why: Option<FrameError> = None;
        let pins = Pinning::new(&*self.fetch, &*self.env);
        let got = {
            let why = std::cell::RefCell::new(&mut why);
            let allow = |h: &str| -> bool {
                let mut r = None;
                let ok = self.host_ok(who, h, &pins, &mut r);
                if r.is_some() {
                    **why.borrow_mut() = r;
                }
                ok
            };
            let now = (self.env.now_ms() / 1000) as i64;
            let mut request = Request::get(&pending.url);
            if let Some((ct, body)) = &pending.resend {
                request.method = "POST".into();
                request.content_type = ct.clone();
                request.body = body.clone();
            }
            iyakki_web::fetch::fetch_following(&pins, request, &allow, Some(iyakki_web::fetch::Jar { store: &jar, now }))
        };
        if let Some(e) = why {
            return Err(e);
        }
        let (_, answer) = got.map_err(|e| FrameError::new("frame_fetch_failed", format!("{host} could not be fetched: {e}")))?;
        if !(200..300).contains(&answer.status) {
            return Err(FrameError::new("frame_http_status", format!("{host} answered {}.", answer.status)));
        }
        if answer.body.len() > self.download_budget {
            return Err(FrameError::new("frame_not_a_page", format!("That file is too big for a frame to keep (the limit is {} MB).", self.download_budget >> 20)));
        }
        let path = self.env.save_download(who, &pending.file_name, &answer.body).map_err(|e| FrameError::new("frame_fetch_failed", format!("The file could not be saved: {e}")))?;
        self.env.audit(who, AUDIT_DOWNLOAD, &format!("host={host} bytes={}", answer.body.len()));
        Ok(download::Saved { file_name: pending.file_name, path, bytes: answer.body.len() })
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

    /// Every request goes the pinned way when the host was resolved by this load (F-SDK-9998): a plain page, a form post and a request that carries the frame's
    /// cookies connect to the first address of the one resolution. A transport that cannot pin, a literal address and a name that did not resolve fall back to
    /// the transport's own `send`, as before.
    fn send(&self, req: &Request) -> Result<iyakki_web::Response, String> {
        if req.method.eq_ignore_ascii_case("GET") && req.cookie.is_empty() {
            return self.get(&req.url);
        }
        if addr::literal(&req.url.host).is_none() {
            if let Some(a) = self.addrs(&req.url.host).first().copied() {
                match self.inner.send_pinned(req, a) {
                    Err(e) if e == PIN_UNSUPPORTED => {}
                    r => return r,
                }
            }
        }
        self.inner.send(req)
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
    s.push_str(&format!("<p class=\"note\">Frame (experimental): {} as a plain page. No scripts, no video; a form is sent only after you say yes.</p>", write::esc(address)));
    for n in notes {
        s.push_str(&format!("<p class=\"note\">{}</p>", write::esc(n)));
    }
    s.push_str(body);
    s.push_str("</body></html>\n");
    s
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_download;
#[cfg(test)]
mod tests_forms;
