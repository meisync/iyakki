//! The listener: one thread per connection, TLS when an identity is given, a handful of routes, and the WebSocket that
//! carries the screen.

use crate::adapt::Choice;
use crate::picturepump::PicturePump;
use crate::codec::Level;
use crate::http::{self, Parse, Request, Response};
use crate::input::{self, Input};
use crate::page;
use crate::screen::{Gate, LoginError};
use crate::session::{self, RateLimit, Sessions, COOKIE};
use crate::ws::{self, Message, Parser};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 128;
const MAX_WS_MESSAGE: usize = iyakki_agent::browsermedia::MAX_CLIP_IMAGE + 64 * 1024;
const FIRST_BYTES_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Config {
    pub addr: String,
    pub tls: Option<Arc<rustls::ServerConfig>>,
}

struct Shared {
    gate: Arc<dyn Gate>,
    sessions: Sessions,
    logins: RateLimit,
    /// Looks at the discovery answer per address in a minute (F-MOB-60): a scan of a network asks each host once or twice.
    discovery: RateLimit,
    replay: crate::devicekeys::Replay,
    tls: Option<Arc<rustls::ServerConfig>>,
    open: AtomicUsize,
    stop: AtomicBool,
}

pub struct Server {
    shared: Arc<Shared>,
    addr: SocketAddr,
}

enum Conn {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
}

impl Conn {
    fn tcp(&self) -> &TcpStream {
        match self {
            Conn::Plain(s) => s,
            Conn::Tls(s) => &s.sock,
        }
    }
}

impl Read for Conn {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(b),
            Conn::Tls(s) => s.read(b),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(b),
            Conn::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            Conn::Tls(s) => s.flush(),
        }
    }
}

impl Server {
    pub fn start(cfg: Config, gate: Arc<dyn Gate>) -> std::io::Result<Server> {
        let listener = TcpListener::bind(&cfg.addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let replay = match gate.replay_file() {
            Some(p) => crate::devicekeys::Replay::persistent(p, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())),
            None => crate::devicekeys::Replay::new(),
        };
        let shared = Arc::new(Shared { gate, sessions: Sessions::new(), logins: RateLimit::new(10), discovery: RateLimit::new(DISCOVERY_PER_MINUTE), replay, tls: cfg.tls, open: AtomicUsize::new(0), stop: AtomicBool::new(false) });
        // the device's domain listener may ask this server who a `members` route's cookie belongs to (F-DOMAIN-05)
        iyakki_agent::cloudmembers::register(Arc::new(DesktopSessions(Arc::downgrade(&shared))));
        let s = shared.clone();
        std::thread::Builder::new().name("iyakki-web-accept".into()).spawn(move || accept_loop(listener, s))?;
        Ok(Server { shared, addr })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn sessions(&self) -> usize {
        self.shared.sessions.count()
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// A handle that closes this server without holding the `Server` value: the listener stops accepting within a moment and open sessions end at their
    /// next step. For a front end whose value is never dropped (started at boot), so Remote access Stop can close it (KI-3964).
    pub fn stopper(&self) -> Box<dyn Fn() + Send + Sync> {
        let shared = Arc::downgrade(&self.shared);
        Box::new(move || {
            if let Some(s) = shared.upgrade() {
                s.stop.store(true, Ordering::Relaxed);
            }
        })
    }
}

/// Lets the domain listener ask the desktop's browser server whose session cookie a request carried (`iyakki_agent::cloudmembers`).
/// Holds the server weakly: once it is dropped or stopped the listener stops accepting its cookies. A desktop session belongs to the
/// person who signed in on this computer and to no cloud tenant, so a tenant route never accepts it.
struct DesktopSessions(std::sync::Weak<Shared>);

impl iyakki_agent::cloudmembers::SessionLookup for DesktopSessions {
    fn user_of(&self, token: &str) -> Option<String> {
        self.0.upgrade()?.find_session(token).map(|f| f.user)
    }
    fn tenant_of(&self, _token: &str) -> Option<String> {
        None
    }
    fn alive(&self) -> bool {
        self.0.upgrade().is_some_and(|s| !s.stop.load(Ordering::Relaxed))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    while !shared.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if shared.open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    continue; // drop it: refusing is cheaper than serving it
                }
                shared.open.fetch_add(1, Ordering::Relaxed);
                let s = shared.clone();
                let spawned = std::thread::Builder::new().name("iyakki-web-conn".into()).stack_size(8 * 1024 * 1024).spawn(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| connection(stream, peer, &s)));
                    if r.is_err() {
                        log::error!("web: a connection handler crashed");
                    }
                    s.open.fetch_sub(1, Ordering::Relaxed);
                });
                if spawned.is_err() {
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn read_request(conn: &mut Conn) -> Result<Request, Option<Response>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let started = Instant::now();
    loop {
        match http::parse(&buf) {
            Parse::Done(r) => return Ok(r),
            Parse::Bad(code, msg) => return Err(Some(Response::error(code, msg))),
            Parse::Incomplete => {}
        }
        if started.elapsed() > FIRST_BYTES_TIMEOUT {
            return Err(None);
        }
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(None),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

fn connection(stream: TcpStream, peer: SocketAddr, shared: &Shared) {
    // a socket accepted from a non-blocking listener is non-blocking too on macOS and the BSDs (not on Linux): the TLS code below expects to block
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(FIRST_BYTES_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut conn = match &shared.tls {
        Some(cfg) => match rustls::ServerConnection::new(cfg.clone()) {
            Ok(c) => Conn::Tls(Box::new(rustls::StreamOwned::new(c, stream))),
            Err(_) => return,
        },
        None => Conn::Plain(stream),
    };
    let req = match read_request(&mut conn) {
        Ok(r) => r,
        Err(Some(resp)) => {
            let _ = conn.write_all(&resp.to_bytes());
            return;
        }
        Err(None) => return,
    };
    if req.wants_websocket() {
        websocket(conn, &req, peer, shared);
        return;
    }
    let resp = route(&req, peer, shared);
    let _ = conn.write_all(&resp.to_bytes());
    let _ = conn.flush();
    if let Conn::Tls(t) = &mut conn {
        t.conn.send_close_notify();
        let _ = t.flush();
    }
}

/// The page may only be driven from the address it was served from.
fn same_origin(req: &Request) -> bool {
    match (req.header("origin"), req.header("host")) {
        (None, _) => true, // not sent by browsers for plain same-site GETs
        (Some(o), Some(h)) => o.split_once("://").is_some_and(|(scheme, rest)| origin_host(scheme, rest) == origin_host(scheme, h)),
        (Some(_), None) => false,
    }
}

/// A host as written by an origin or a Host header, made comparable: lower case, and the port of the scheme (443 for https, 80 for http) left
/// out. A phone app's web view or a relay may write the default port into one of the two and not the other; the same address is not a foreign one.
fn origin_host(scheme: &str, host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let default = match scheme.to_ascii_lowercase().as_str() {
        "https" | "wss" => ":443",
        "http" | "ws" => ":80",
        _ => return host,
    };
    host.strip_suffix(default).map_or(host.clone(), str::to_string)
}

impl Shared {
    /// A line of the audit log for a refused browser or phone sign-in: the reason in words, never a password, key or token.
    fn note_refused(&self, req: &Request, peer: SocketAddr, reason: &str) {
        let Some(ep) = self.gate.client_endpoint() else { return };
        let ua = req.header("user-agent").unwrap_or("").chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(60).collect::<String>();
        ep.note("", "web.signin.refused", &format!("from {} ({ua}): {reason}", peer.ip()));
    }

    /// The session of a cookie, ended when the account's password changed or the account was removed since sign-in (KI-3983).
    fn find_session(&self, token: &str) -> Option<session::Found> {
        self.sessions.find_checked(token, &|u| self.gate.credential_stamp(u))
    }

    fn bind_credentials(&self, token: &str, user: &str) {
        if let session::Stamp::Is(v) = self.gate.credential_stamp(user) {
            self.sessions.bind_credentials(token, &v);
        }
    }
}

fn cookie_header(token: &str, secure: bool) -> String {
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict{}", if secure { "; Secure" } else { "" })
}

/// Answers of the discovery path an address may ask for in a minute.
pub const DISCOVERY_PER_MINUTE: usize = 30;

fn discovery_answer(sh: &Shared, peer: SocketAddr) -> Response {
    if !sh.discovery.allow(&peer.ip().to_string()) {
        return Response::error(429, "too many looks, wait a minute");
    }
    // a computer whose person switched the answer off (Settings, Remote access, Find computers) answers nothing: the route is as if it were not there
    if sh.gate.data_dir().is_some_and(|dir| !iyakki_shared::clientlink::discovery_on(&dir)) {
        return Response::error(404, "not found");
    }
    match sh.gate.discovery() {
        Some(d) => Response::json(200, &serde_json::json!({ "product": "IYAKKI", "version": env!("CARGO_PKG_VERSION"), "name": d.name, "fingerprint": d.fingerprint, "clients": d.clients })).header("Cache-Control", "no-store"),
        None => Response::error(404, "not found"),
    }
}

fn route(req: &Request, peer: SocketAddr, sh: &Shared) -> Response {
    let secure = sh.tls.is_some();
    let session = req.cookie(COOKIE).and_then(|t| sh.find_session(t));
    match (req.method.as_str(), req.path.as_str()) {
        // the page may use this device's camera and microphone (and play sound): said out loud, so no default of a browser can differ
        ("GET", "/") => Response::html(page::INDEX).header("Permissions-Policy", page::PERMISSIONS_POLICY),
        ("GET", "/decoder.js") => Response::new(200, "text/javascript; charset=utf-8", page::DECODER_JS),
        ("GET", "/media.js") => Response::new(200, "text/javascript; charset=utf-8", page::MEDIA_JS),
        ("GET", "/secreteye.js") => Response::new(200, "text/javascript; charset=utf-8", page::SECRETEYE_JS),
        ("GET", "/healthz") => Response::new(200, "text/plain", "ok"),
        // find computers (F-MOB-60): five facts, no secret, no cookie, rate limited; a gate with no data folder has nothing to say
        ("GET", "/.well-known/iyakki") => discovery_answer(sh, peer),
        // the connect program, only if an administrator put a signed copy here, else the release page (404 while client connections are off)
        ("GET", "/connect/download") => match sh.gate.client_endpoint().filter(|e| e.enabled()).zip(sh.gate.data_dir()) {
            Some((_, dir)) => crate::connectdl::serve(&dir, iyakki_agent::dlmanifest::builtin_key().as_ref()),
            None => Response::error(404, "not found"),
        },
        // the remote client modes: what is ready, the person's choice (experimental, off by default)
        ("GET", "/modes") => match sh.gate.modes() {
            Some(book) => Response::json(200, &crate::modes::json(&book, session.as_ref().map_or("", |s| s.user.as_str()))),
            None => Response::error(404, "not found"),
        },
        ("POST", "/modes") => {
            let Some(book) = sh.gate.modes() else { return Response::error(404, "not found") };
            let Some(s) = session.as_ref() else { return Response::error(401, "not signed in") };
            if !same_origin(req) || !req.header("x-csrf").is_some_and(|c| session::same(c, &s.csrf)) {
                return Response::error(403, "not allowed from here");
            }
            let v = match crate::http::json_body("remote-server" , &req.body) { Ok(v) => v, Err(r) => return r };
            let word = v.get("mode").and_then(|m| m.as_str()).unwrap_or("");
            let mode = if word == "default" {
                None
            } else {
                match iyakki_shared::remotemodes::Mode::parse(word) {
                    Some(m) => Some(m),
                    None => return Response::error(400, "send {\"mode\": \"frame\", \"pixel\", \"browser\" or \"default\"}"),
                }
            };
            match book.set_person(&s.user, mode) {
                Ok(st) => Response::json(200, &serde_json::to_value(st).unwrap_or_default()),
                Err(e) => Response::error(400, &e.to_string()),
            }
        }
        // mode 1, the frame (experimental): a page of ours, a sandboxed document made from the page model, links and pictures through tokens
        (_, p) if crate::frameroutes::owns(p) => match sh.gate.frames() {
            Some(frames) => crate::frameroutes::handle(req, session.as_ref().map(|s| (s.user.as_str(), s.csrf.as_str())), same_origin(req), &frames),
            None => Response::error(404, "not found"),
        },
        // the page behind a client's one-time link (experimental): 404 while the setting is off
        ("GET", p) if p == "/connect" || p.starts_with("/connect/") => match sh.gate.client_endpoint().filter(|e| e.enabled()) {
            Some(_) => crate::clientpage::serve(p).unwrap_or_else(|| Response::error(404, "not found")),
            None => Response::error(404, "not found"),
        },
        ("GET", "/api/session") => match session {
            Some(s) => Response::json(200, &serde_json::json!({ "user": s.user, "csrf": s.csrf })),
            None => Response::error(401, "not signed in"),
        },
        ("POST", "/api/login") => {
            if !same_origin(req) {
                sh.note_refused(req, peer, &format!("the page was opened from another address than it posts to (origin {}, host {})", req.header("origin").unwrap_or("-"), req.header("host").unwrap_or("-")));
                return Response::error(403, "not allowed from here");
            }
            if req.header("content-type").is_none_or(|c| !c.starts_with("application/json")) {
                sh.note_refused(req, peer, "the sign-in was not sent as JSON");
                return Response::error(403, "not allowed from here");
            }
            if !sh.logins.allow(&peer.ip().to_string()) {
                sh.note_refused(req, peer, "too many tries from this address, it must wait a minute");
                return Response::error(429, "too many tries, wait a minute");
            }
            let v = match crate::http::json_body("remote-server" , &req.body) { Ok(v) => v, Err(r) => return r };
            let (Some(user), Some(pass)) = (v.get("user").and_then(|x| x.as_str()), v.get("password").and_then(|x| x.as_str())) else {
                return Response::error(400, "name and password are needed");
            };
            let asked = v.get("mode").and_then(|m| m.as_str()).and_then(iyakki_shared::remotemodes::Mode::parse);
            // the password first, then the mode, then (only for the screen picture) the screen: a sign-in that is served the frame opens no screen session in the
            // program (F-SDK-1753, KI-1810)
            match sh.gate.begin_login(user, pass) {
                Ok(pending) => {
                    let mode = sh.gate.modes().map(|book| crate::modes::sign_in_answer(&book, user.trim(), asked));
                    let screen = if mode.as_ref().is_some_and(|m| m["served"] == "frame") { Ok(pending.idle()) } else { pending.open() };
                    match screen.map_err(|e| match e {
                        LoginError::Other(e) => e,
                        other => format!("{other:?}"),
                    }).and_then(|screen| sh.sessions.create(user.trim(), screen)) {
                        Ok((token, csrf)) => {
                            sh.bind_credentials(&token, user.trim());
                            let mut answer = serde_json::json!({ "user": user.trim(), "csrf": csrf });
                            // which mode this sign-in gets, and the banner when it is not the one asked for (never a silent fallback)
                            if let Some(m) = mode {
                                answer["mode"] = m;
                            }
                            Response::json(200, &answer).header("Set-Cookie", &cookie_header(&token, secure))
                        }
                        Err(e) => Response::error(503, &e),
                    }
                }
                Err(LoginError::Invalid) => {
                    sh.note_refused(req, peer, "wrong name or password");
                    Response::error(401, "wrong name or password")
                }
                Err(LoginError::Throttled(s)) => {
                    sh.note_refused(req, peer, &format!("too many wrong passwords for this account, wait {s} s"));
                    Response::error(429, &format!("too many wrong passwords, try again in {s} s"))
                }
                Err(LoginError::Other(e)) => {
                    sh.note_refused(req, peer, &format!("the computer could not open the screen: {e}"));
                    Response::error(503, &e)
                }
            }
        }
        // device sign-in (devicekeys.rs): an Ed25519 signature instead of a password, the same session token after it
        ("POST", "/api/login-key") => {
            if !sh.logins.allow(&peer.ip().to_string()) {
                return Response::error(429, "too many tries, wait a minute");
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let refused = || Response::error(401, crate::devicekeys::REFUSED);
            let Some(h) = req.header("authorization") else { return refused() };
            // the answer to the person is one word for every case (no account or key is revealed); the log says it was refused, from where
            let Ok((user, key)) = crate::devicekeys::verify_sign_in(h, &req.body, now, &|u| sh.gate.device_keys(u), &sh.replay) else {
                sh.note_refused(req, peer, "the device key was not accepted (not enrolled, wrong account, old or repeated request, or the replay file cannot be written)");
                return refused();
            };
            match sh.gate.login_key(&user) {
                Ok(screen) => match sh.sessions.create_via(&user, screen, Some(iyakki_link::sigscheme::fingerprint(&key))) {
                    Ok((token, csrf)) => {
                        sh.bind_credentials(&token, &user);
                        Response::json(200, &serde_json::json!({ "user": user, "csrf": csrf })).header("Set-Cookie", &cookie_header(&token, secure))
                    }
                    Err(e) => Response::error(503, &e),
                },
                Err(LoginError::Invalid | LoginError::Throttled(_)) => refused(),
                Err(LoginError::Other(e)) => Response::error(503, &e),
            }
        }
        // enrolling and revoking a device key: by a signed-in person (cookie, CSRF value, this origin), for their own account only
        ("GET", "/api/device-keys") => match session {
            Some(s) => Response::json(200, &serde_json::json!({ "keys": sh.gate.list_device_keys(&s.user) })),
            None => Response::error(401, "not signed in"),
        },
        ("POST", "/api/device-keys" | "/api/device-keys/revoke") => {
            let Some(s) = session else { return Response::error(401, "not signed in") };
            if !same_origin(req) || !req.header("x-csrf").is_some_and(|c| session::same(c, &s.csrf)) {
                return Response::error(403, "not allowed from here");
            }
            let v = match crate::http::json_body("remote-server" , &req.body) { Ok(v) => v, Err(r) => return r };
            if req.path == "/api/device-keys" {
                let Some(key) = v.get("key").and_then(|k| k.as_str()) else { return Response::error(400, "send {\"key\": \"ssh-ed25519 AAAA...\"}") };
                return match sh.gate.enroll_device_key(&s.user, key) {
                    Ok(fp) => Response::json(200, &serde_json::json!({ "fingerprint": fp })),
                    Err(e) => Response::error(400, &e),
                };
            }
            let Some(fp) = v.get("fingerprint").and_then(|k| k.as_str()) else { return Response::error(400, "send {\"fingerprint\": \"SHA256:...\"}") };
            match sh.gate.revoke_device_key(&s.user, fp) {
                Ok(true) => Response::json(200, &serde_json::json!({ "revoked": true, "sessions_ended": sh.sessions.end_via_key(&s.user, fp) })),
                Ok(false) => Response::error(404, "no such key"),
                Err(e) => Response::error(400, &e),
            }
        }
        ("POST", "/api/logout") => {
            let Some(token) = req.cookie(COOKIE) else { return Response::error(401, "not signed in") };
            match session {
                Some(s) if same_origin(req) && req.header("x-csrf").is_some_and(|c| session::same(c, &s.csrf)) => {
                    sh.sessions.end(token);
                    if let Some(api) = sh.gate.api() {
                        api.forget(token);
                    }
                    Response::json(200, &serde_json::json!({ "ok": true })).header("Set-Cookie", &format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict"))
                }
                Some(_) => Response::error(403, "not allowed from here"),
                None => Response::error(401, "not signed in"),
            }
        }
        // the Web Push pages (F-INBOX-09): a service worker and the subscribe page a person's own browser loads, with the one-time link the person's
        // chat tool made (the link, not a session, is the proof). TLS only (a service worker needs a secure origin), and dark (503) until an
        // administrator has set the public name; nothing else under /push is answered
        (_, p) if iyakki_agent::webpush_page::owns(p) => {
            let Some(pages) = sh.gate.push_pages().filter(|_| secure) else { return Response::error(404, "not found") };
            if req.method == "POST" && (!same_origin(req) || req.header("origin").is_none()) {
                return Response::error(403, "not allowed from here");
            }
            if !matches!(req.method.as_str(), "GET" | "POST") {
                return Response::error(405, "method not allowed");
            }
            let full = match req.query.get("t") {
                Some(t) => format!("{}?t={t}", req.path),
                None => req.path.clone(),
            };
            let r = pages.handle(&req.method, &full, &req.body);
            let mut out = Response::new(r.status, r.content_type, r.body).header("Cache-Control", "no-store").header("X-Content-Type-Options", "nosniff").header("Referrer-Policy", "no-referrer").header("Strict-Transport-Security", "max-age=31536000");
            if req.path.ends_with("/sw.js") {
                out = out.header("Service-Worker-Allowed", "/push/");
            }
            out
        }
        // the web UI's own files (plain HTML, CSS and JS compiled in): no sign-in, nothing private in them, GET only
        (_, p) if iyakki_agent::webservice::ui::is_ui_path(p) => {
            let r = iyakki_agent::webservice::ui::serve(req).unwrap_or_else(|| Response::error(404, "not found"));
            if secure { r.header("Strict-Transport-Security", "max-age=31536000") } else { r }
        }
        // webhooks: a program's request to start a flow; the secret address (and its signature) is the proof, not a session (agent crate, hooks.rs)
        (_, p) if iyakki_agent::webservice::embed::owns_hook(p) => {
            let Some(api) = sh.gate.api() else { return Response::error(404, "not found") };
            let r = api.handle(req, peer.ip(), None);
            if secure { r.header("Strict-Transport-Security", "max-age=31536000") } else { r }
        }
        // the web service's API for that page, behind the same sign-in: its own login, or this server's session (embed.rs)
        (_, p) if iyakki_agent::webservice::embed::owns(p) => {
            let Some(api) = sh.gate.api() else { return Response::error(404, "not found") };
            let cookie = req.cookie(COOKIE);
            let desk = cookie.zip(session.as_ref()).map(|(c, s)| iyakki_agent::webservice::embed::DesktopSession { cookie: c, user: &s.user, csrf: &s.csrf });
            let mut r = api.handle(req, peer.ip(), desk);
            // signing out from the page ends the desktop session too, so a reload does not sign back in
            if req.path == "/api/v1/logout" && req.method == "POST" && r.status == 200 {
                if let Some(c) = cookie {
                    sh.sessions.end(c);
                    api.forget(c);
                    r = r.header("Set-Cookie", &format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict"));
                }
            }
            if secure { r.header("Strict-Transport-Security", "max-age=31536000") } else { r }
        }
        // the sign-in relay page (a login waiting for a code to be pasted from a phone): answered only to the local network
        ("GET" | "POST", p) if p.starts_with("/login/") => crate::relay::respond(req, peer.ip()).unwrap_or_else(|| Response::error(404, "not found")),
        ("GET" | "POST", _) => Response::error(404, "not found"),
        _ => Response::error(405, "method not allowed"),
    }
}

fn websocket(mut conn: Conn, req: &Request, peer: SocketAddr, sh: &Shared) {
    let refuse = |conn: &mut Conn, r: Response| {
        let _ = conn.write_all(&r.to_bytes());
    };
    // clients (experimental, clientsession.rs): their own sign-in, not the page's cookie
    if req.path == iyakki_core_api::client::WS_PATH {
        return client_socket(conn, req, peer, sh);
    }
    if req.method != "GET" || !same_origin(req) {
        return refuse(&mut conn, Response::error(403, "not allowed from here"));
    }
    let Some(found) = req.cookie(COOKIE).and_then(|t| sh.find_session(t)) else {
        return refuse(&mut conn, Response::error(401, "not signed in"));
    };
    if !req.query.get("csrf").is_some_and(|c| session::same(c, &found.csrf)) {
        return refuse(&mut conn, Response::error(403, "not allowed from here"));
    }
    let Some(key) = req.header("sec-websocket-key") else { return refuse(&mut conn, Response::error(400, "no key")) };
    // one person's screen is watched from one place at a time
    let Ok(mut screen) = found.screen.try_lock() else {
        return refuse(&mut conn, Response::error(409, "this session is already open in another window"));
    };
    let hello = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", ws::accept_key(key));
    if conn.write_all(hello.as_bytes()).is_err() {
        return;
    }
    let _ = conn.tcp().set_read_timeout(Some(Duration::from_millis(5)));
    let _ = conn.tcp().set_write_timeout(Some(Duration::from_secs(5)));
    screen.viewing(true);
    let media = screen.media();
    if let Some(m) = &media {
        m.connection(true);
    }
    let finished = serve_screen(&mut conn, &mut **screen, sh);
    // whatever the page supplied (microphone, camera, sound) ends with its connection
    if let Some(m) = &media {
        m.connection(false);
    }
    screen.viewing(false);
    if finished {
        drop(screen);
        if let Some(t) = req.cookie(COOKIE) {
            sh.sessions.end(t);
        }
    }
}

/// The WebSocket of a client: a plain 404 while the setting is off, then the endpoint's own checks (device, then person).
fn client_socket(mut conn: Conn, req: &Request, peer: SocketAddr, sh: &Shared) {
    let Some(ep) = sh.gate.client_endpoint().filter(|e| e.enabled()) else {
        let _ = conn.write_all(&Response::error(404, "not found").to_bytes());
        return;
    };
    let refuse = |conn: &mut Conn, r: Response| {
        let _ = conn.write_all(&r.to_bytes());
    };
    if req.method != "GET" || !same_origin(req) {
        return refuse(&mut conn, Response::error(403, "not allowed from here"));
    }
    let Some(key) = req.header("sec-websocket-key") else { return refuse(&mut conn, Response::error(400, "no key")) };
    let hello = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", ws::accept_key(key));
    if conn.write_all(hello.as_bytes()).is_err() {
        return;
    }
    let _ = conn.tcp().set_read_timeout(Some(Duration::from_millis(5)));
    let _ = conn.tcp().set_write_timeout(Some(Duration::from_secs(5)));
    ep.serve(&mut conn, &*sh.gate, &peer.ip().to_string(), &|| sh.stop.load(Ordering::Relaxed));
}

/// Protocol version 2 state of one connection (present once the page said `hello`).
struct V2 {
    pic: PicturePump,
    last_stats: u64,
    last_level: Level,
    last_pong: u64,
}

/// What the server speaks: the page's `hello` may ask for less, never for more.
const PROTOCOL_VERSION: u32 = 2;

/// Carry one person's screen over the connection until it closes. True when the person signed out.
fn serve_screen(conn: &mut Conn, screen: &mut dyn crate::screen::Screen, sh: &Shared) -> bool {
    let mut parser = Parser::new(MAX_WS_MESSAGE);
    let mut buf = vec![0u8; 16 * 1024];
    let t0 = Instant::now();
    let mut v2: Option<V2> = None;
    let media = screen.media();
    // everything one pass of the loop wants to say goes out in one write (small messages are batched, one packet)
    let mut outbox: Vec<u8> = Vec::new();
    loop {
        if sh.stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = t0.elapsed().as_millis() as u64;
        match conn.read(&mut buf) {
            Ok(0) => return false,
            Ok(n) => parser.push(&buf[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            Err(_) => return false,
        }
        loop {
            match parser.next() {
                Ok(Some(Message::Text(t))) => {
                    let Some(i) = input::parse(&t) else { continue };
                    match i {
                        Input::Hello { v, deflate } => {
                            let version = v.min(PROTOCOL_VERSION);
                            if version >= 2 && v2.is_none() {
                                let pic = PicturePump::new(now, deflate);
                                let level = pic.ctl.level();
                                v2 = Some(V2 { pic, last_stats: now, last_level: level, last_pong: 0 });
                                screen.set_stream(true);
                            }
                            let m = serde_json::json!({ "t": "hello_ok", "v": if v2.is_some() { version } else { 1 }, "tile": crate::codec::TILE, "levels": Level::ALL.map(|l| l.name()), "max_message": MAX_WS_MESSAGE });
                            outbox.extend(ws::text_frame(&m.to_string()));
                        }
                        Input::Ack(n) => {
                            if let Some(v) = v2.as_mut() {
                                v.pic.ctl.on_ack(n, now);
                            }
                        }
                        Input::Quality { level, saver } => {
                            if let Some(v) = v2.as_mut() {
                                v.pic.ctl.set_choice(level.map_or(Choice::Auto, Choice::Fixed), saver);
                            }
                        }
                        Input::Ping { ts, rtt } => {
                            // at most about twenty answers a second: a flood of pings costs the server little
                            if now.saturating_sub(v2.as_ref().map_or(0, |v| v.last_pong)) >= 50 || v2.is_none() {
                                if let Some(v) = v2.as_mut() {
                                    v.last_pong = now;
                                    if let Some(r) = rtt {
                                        v.pic.ctl.on_rtt(r);
                                    }
                                }
                                outbox.extend(ws::text_frame(&format!(r#"{{"t":"pong","ts":{ts}}}"#)));
                            }
                        }
                        Input::Media { kind, on } => {
                            if let Some(m) = &media {
                                if m.set(kind, on).is_err() {
                                    outbox.extend(ws::text_frame(&iyakki_agent::browsermedia::BrowserMedia::denial_json(kind)));
                                }
                            }
                        }
                        Input::AudioOut(on) => {
                            if let Some(m) = &media {
                                m.set_audio_out(on);
                            }
                        }
                        Input::Sink(mode) => {
                            if let Some(m) = &media {
                                m.set_sink_mode(mode);
                            }
                        }
                        Input::Rich { .. } => {}
                        Input::Full => {
                            if let Some(v) = v2.as_mut() {
                                v.pic.st.reset();
                            }
                            screen.input(Input::Full);
                        }
                        other => {
                            if let (Some(v), Input::Raw(e)) = (v2.as_mut(), &other) {
                                use iyakki_websession::RawInput;
                                if matches!(e, RawInput::Key { .. } | RawInput::MouseDown(..) | RawInput::MouseUp(..) | RawInput::MouseRight(..) | RawInput::Scroll(_) | RawInput::Paste(_)) {
                                    v.pic.ctl.on_input();
                                }
                            }
                            screen.input(other);
                        }
                    }
                }
                Ok(Some(Message::Ping(p))) => outbox.extend(ws::pong_frame(&p)),
                Ok(Some(Message::Close)) => {
                    let _ = flush(conn, &mut outbox);
                    let _ = send(conn, ws::close_frame());
                    return false;
                }
                Ok(Some(Message::Binary(b))) => {
                    // the page's microphone, camera and clipboard items; the media state checks, limits and audits them
                    use iyakki_agent::browsermedia::Accepted;
                    if let Some(m) = &media {
                        if let Accepted::Clip(kind) = m.binary(&b) {
                            screen.input(Input::Rich { kind, bytes: b[1..].to_vec() });
                        }
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => {
                    let _ = send(conn, ws::close_frame());
                    return false;
                }
            }
        }
        // the picture: PNG pieces for a page that did not say hello, otherwise tiles of the difference
        let legacy = screen.step();
        match v2.as_mut() {
            None => {
                if let Some(frame) = legacy {
                    outbox.extend(ws::binary_frame(&frame.to_message()));
                }
            }
            Some(v) => {
                if let Some(msg) = v.pic.turn(screen, now) {
                    outbox.extend(ws::binary_frame(&msg));
                }
                let level = v.pic.ctl.level();
                if level != v.last_level || now.saturating_sub(v.last_stats) >= 1000 {
                    v.last_level = level;
                    v.last_stats = now;
                    outbox.extend(ws::text_frame(&v.pic.ctl.stats_json().to_string()));
                }
            }
        }
        if let Some(c) = screen.take_cursor() {
            outbox.extend(ws::text_frame(&serde_json::json!({ "t": "cursor", "c": c }).to_string()));
        }
        for m in screen.take_speech() {
            outbox.extend(ws::text_frame(&m));
        }
        if let Some(m) = &media {
            // (state messages go to a page that said hello; an older page knows nothing of them)
            if v2.is_some() {
                for t in m.take_messages() {
                    outbox.extend(ws::text_frame(&t));
                }
            }
            // sound and clipboard items are binary messages that only a version 2 page understands (it has said hello)
            if v2.is_some() {
                for a in m.take_audio() {
                    outbox.extend(ws::binary_frame(&a));
                }
                if let Some(r) = screen.take_rich_copy() {
                    outbox.extend(ws::binary_frame(&r));
                }
            }
        }
        if screen.take_clip_request() {
            outbox.extend(ws::text_frame(r#"{"t":"readclip"}"#));
        }
        if let Some(text) = screen.take_copy() {
            outbox.extend(ws::text_frame(&serde_json::json!({ "t": "copy", "s": text }).to_string()));
        }
        let done = screen.finished();
        if done {
            outbox.extend(ws::text_frame(r#"{"t":"bye"}"#));
            outbox.extend(ws::close_frame());
        }
        if !flush(conn, &mut outbox) {
            return false;
        }
        if done {
            return true;
        }
    }
}

fn send(conn: &mut Conn, bytes: Vec<u8>) -> bool {
    conn.write_all(&bytes).and_then(|_| conn.flush()).is_ok()
}

/// Write everything waiting in one go.
fn flush(conn: &mut Conn, outbox: &mut Vec<u8>) -> bool {
    if outbox.is_empty() {
        return true;
    }
    let r = conn.write_all(outbox).and_then(|_| conn.flush()).is_ok();
    outbox.clear();
    r
}

#[cfg(test)]
mod origin_tests {
    use super::origin_host;

    #[test]
    fn the_default_port_and_the_case_of_a_host_do_not_make_a_foreign_origin() {
        assert_eq!(origin_host("https", "Iyakki-30ed15.local:443"), origin_host("https", "iyakki-30ed15.local"));
        assert_eq!(origin_host("http", "10.0.0.5:80"), origin_host("http", "10.0.0.5"));
        assert_ne!(origin_host("https", "10.0.0.5:8443"), origin_host("https", "10.0.0.5"));
        assert_ne!(origin_host("http", "10.0.0.5:443"), origin_host("http", "10.0.0.5"));
    }
}
