//! The session endpoint for clients (docs/development/CLIENT-SPLIT-DESIGN.md sections 5 to 7, slice 3). EXPERIMENTAL, off by default.
//!
//! One WebSocket at `/client/ws` per client, speaking the protocol of `iyakki_core_api::client`. The order is fixed and enforced here:
//!
//! 1. `hello`: version and capabilities settled; the instance sends a random challenge for this connection.
//! 2. `enrol` (a one-time token, once; the device key and name are stored) or `auth` (the device signs the challenge with the `IYAKKI-SIG`
//!    scheme). A device key alone proves which client it is, nothing more.
//! 3. `sign_in`: the person's own password through the same gate as the browser sign-in. Only now does the connection have a person; a
//!    device key never opens a vault or gives person-level data.
//! 4. Calls go to the broker (`iyakki_core_api::broker`) with `Caller` kind `Client`, so the access log shows device name and person;
//!    input and the one picture stream (the existing tile stream, tagged as stream 1) reach and leave the person's screen.
//!
//! Safety rules, each with a test: the whole endpoint is a plain 404 while the setting is off; a token works once and expires; a
//! challenge works once on one connection; a revoked device is refused and an open session of it is closed within a second; failed
//! tokens, signatures and passwords from one address are rate limited; nothing secret is logged or audited (no token, password or signature).

use crate::picturepump::PicturePump;
use crate::input::{self, Input};
use crate::screen::{Gate, LoginError, Screen};
use crate::ws::{self, Message, Parser};
use iyakki_agent::clientlink::{self as link, AuthError, Device, TokenError};
use iyakki_core_api::broker::{client_key, Broker, Call, Caller, CallerKind};
use iyakki_core_api::client::{self as proto, ClientMsg, ErrorCode, EventRing, Resumed, ServerMsg};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod clip;
mod files;
mod media;
mod port;
mod resume;

/// Failed tokens, signatures and passwords from one address in a window before it is refused.
pub const MAX_FAILS: usize = 8;
pub const FAIL_WINDOW: Duration = Duration::from_secs(60);
/// Open client sessions at once.
pub const MAX_SESSIONS: usize = 8;
/// Wrong passwords on one connection before it is closed.
const MAX_SIGN_IN_FAILS: u32 = 5;
const EVENT_RING: usize = 256;

/// What a call does after the broker said yes, and whether the person's role allows it at all. The shell supplies the real one.
pub trait CallHandler: Send + Sync {
    /// The instance enforces the role of the signed-in person, never the client.
    fn role_allows(&self, person: &str, capability: &str) -> bool;
    fn perform(&self, person: &str, capability: &str, unit: Option<&str>) -> Result<String, String>;
}

/// Failures per address in a window; success costs nothing.
pub struct FailLimit {
    max: usize,
    window: Duration,
    seen: Mutex<HashMap<String, Vec<Instant>>>,
}

impl FailLimit {
    pub fn new(max: usize, window: Duration) -> FailLimit {
        FailLimit { max, window, seen: Mutex::new(HashMap::new()) }
    }

    fn prune(m: &mut HashMap<String, Vec<Instant>>, window: Duration) {
        let now = Instant::now();
        m.retain(|_, v| {
            v.retain(|t| now.duration_since(*t) < window);
            !v.is_empty()
        });
    }

    /// True when `who` has failed too often lately.
    pub fn blocked(&self, who: &str) -> bool {
        let Ok(mut m) = self.seen.lock() else { return true };
        Self::prune(&mut m, self.window);
        m.get(who).is_some_and(|v| v.len() >= self.max)
    }

    pub fn fail(&self, who: &str) {
        let Ok(mut m) = self.seen.lock() else { return };
        Self::prune(&mut m, self.window);
        if m.len() < 10_000 || m.contains_key(who) {
            m.entry(who.to_string()).or_default().push(Instant::now());
        }
    }
}

struct Open {
    /// Listed in the compat report while the session is open.
    _live: iyakki_agent::compatreport::LiveGuard,
    device: String,
    kill: Arc<AtomicBool>,
    /// The device counts as online (Settings, Connect a client) while the session is open.
    _online: link::OnlineGuard,
}

pub struct ClientEndpoint {
    data: PathBuf,
    broker: Arc<Broker>,
    calls: Arc<dyn CallHandler>,
    audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>,
    fails: FailLimit,
    ring: Mutex<EventRing>,
    open: Mutex<HashMap<u64, Open>>,
    next_open: AtomicU64,
    /// The media half (sound, clipboard, camera frames, the client's own devices); none: those messages answer `unsupported`.
    media: Option<Arc<iyakki_agent::clientmedia::MediaHost>>,
    /// The cloud tenant this endpoint serves (one pod per tenant, docs/development/CLOUD-MULTITENANT-PLAN.md section 3.1); none on a machine.
    tenant: Option<String>,
    /// How long a signed-in connection may say nothing (not even the pong that every WebSocket peer answers a ping with) before the computer closes
    /// it and frees its screen. A phone that lost its network or went to sleep never closes its end; without this, each such connection held one of
    /// the person's few screens for ever and the next sign-in was refused (owner bug 39).
    idle: Duration,
}

/// The default of [`ClientEndpoint::with_idle`].
pub const IDLE_CLOSE: Duration = Duration::from_secs(75);

fn now_secs() -> i64 {
    iyakki_agent::clock::now_unix()
}

impl ClientEndpoint {
    /// `audit(person, action, detail)` is the audit log of the instance. Nothing secret is ever passed to it.
    pub fn new(data: &Path, broker: Arc<Broker>, calls: Arc<dyn CallHandler>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>) -> ClientEndpoint {
        ClientEndpoint::with_limit(data, broker, calls, audit, FailLimit::new(MAX_FAILS, FAIL_WINDOW))
    }

    /// How long a connection may be silent before it is closed (the computer pings every third of it).
    pub fn with_idle(mut self, idle: Duration) -> ClientEndpoint {
        self.idle = idle;
        self
    }

    /// One line of the audit log from the web front end (a refused browser sign-in names the reason in words; never a secret).
    pub fn note(&self, person: &str, action: &str, detail: &str) {
        (self.audit)(person, action, detail)
    }

    pub fn with_limit(data: &Path, broker: Arc<Broker>, calls: Arc<dyn CallHandler>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>, fails: FailLimit) -> ClientEndpoint {
        ClientEndpoint { data: data.to_path_buf(), broker, calls, audit, fails, ring: Mutex::new(EventRing::new(EVENT_RING)), open: Mutex::new(HashMap::new()), next_open: AtomicU64::new(1), media: None, tenant: None, idle: IDLE_CLOSE }
    }

    /// Serve the media half too (EXPERIMENTAL): the hello then offers `audio.out`, `clipboard.text`, `camera.frames`, `client.camera` and
    /// `client.microphone`. The broker of this endpoint should ask its hard asks through `media.card()`.
    pub fn with_media(mut self, media: Arc<iyakki_agent::clientmedia::MediaHost>) -> ClientEndpoint {
        self.media = Some(media);
        self
    }

    /// Serve one cloud tenant (D-CLIENT-TENANT): the links, the devices and the tokens live in this tenant's own data folder, so another
    /// tenant's endpoint never knows them; every audit line says which tenant; and a device belongs to the person who made its link, so another
    /// person of the tenant cannot sign in on it (each person adds their own devices).
    pub fn with_tenant(mut self, tenant: &str) -> ClientEndpoint {
        let clean: String = tenant.chars().filter(|c| c.is_ascii_graphic()).take(64).collect();
        let audit = self.audit.clone();
        let t = clean.clone();
        self.audit = Arc::new(move |who: &str, action: &str, detail: &str| audit(who, action, &format!("{detail} tenant={t}")));
        self.tenant = Some(clean);
        self
    }

    /// The tenant this endpoint serves, if it is a cloud one.
    pub fn tenant(&self) -> Option<&str> {
        self.tenant.as_deref()
    }

    /// The experimental switch (Settings, Remote access). Off: every route of the endpoint answers 404.
    pub fn enabled(&self) -> bool {
        link::enabled(&self.data)
    }

    /// An event for `audience` (a person's name, or empty for every signed-in person), kept for resuming. Returns its sequence number.
    pub fn publish(&self, audience: &str, topic: &str, body: &str) -> u64 {
        self.ring.lock().unwrap_or_else(|e| e.into_inner()).push(audience, topic, body)
    }

    /// Sessions open now.
    pub fn open_sessions(&self) -> usize {
        self.open.lock().map(|m| m.len()).unwrap_or(0)
    }

    /// Revoke a device and close its open sessions now (a revoke made by another program is seen within a second).
    pub fn revoke(&self, id: &str, by: &str) -> Result<bool, String> {
        let done = link::revoke_device(&self.data, id, now_secs())?;
        if done {
            (self.audit)(by, "client.revoke", id);
        }
        if let Ok(m) = self.open.lock() {
            for o in m.values().filter(|o| o.device == id) {
                o.kill.store(true, Ordering::Relaxed);
            }
        }
        Ok(done)
    }

    fn register(&self, device: &str) -> Option<(u64, Arc<AtomicBool>)> {
        let mut m = self.open.lock().ok()?;
        if m.len() >= MAX_SESSIONS {
            return None;
        }
        let id = self.next_open.fetch_add(1, Ordering::Relaxed);
        let kill = Arc::new(AtomicBool::new(false));
        m.insert(id, Open { _live: iyakki_agent::compatreport::note_live("session", &format!("device {}", device.chars().take(8).collect::<String>()), &format!("client protocol {}", iyakki_core_api::client::PROTOCOL_VERSION)), device: device.to_string(), kill: kill.clone(), _online: link::session_online(device) });
        Some((id, kill))
    }

    fn unregister(&self, id: u64) {
        if let Ok(mut m) = self.open.lock() {
            m.remove(&id);
        }
    }

    /// Carry one client over `conn` (a WebSocket already upgraded; reads must time out after a few milliseconds instead of blocking).
    /// `peer` is the address for rate limiting. Returns when either side ends the session.
    pub fn serve<S: Read + Write>(&self, conn: &mut S, gate: &dyn Gate, peer: &str, stop: &dyn Fn() -> bool) {
        let mut s = Session::new(self, peer);
        s.run(conn, gate, stop);
        // the machine's speakers come back, the leases go and the client's devices vanish, before the session number is given up
        s.media_teardown();
        if let Some((id, _)) = s.open.take() {
            self.unregister(id);
        }
        if let Some(screen) = s.screen.as_mut() {
            if s.app.take().is_some() {
                screen.app_close();
            }
            screen.viewing(false);
        }
        if std::mem::take(&mut s.counted_screen) {
            iyakki_agent::appevent_extra::screen_client_closed();
        }
        if let Some(d) = &s.device {
            (self.audit)(s.person.as_deref().unwrap_or(""), "client.session.end", &format!("{} {}", d.name, d.id));
        }
    }
}


struct Session<'a> {
    ep: &'a ClientEndpoint,
    peer: &'a str,
    negotiated: bool,
    challenge: Option<String>,
    device: Option<Device>,
    open: Option<(u64, Arc<AtomicBool>)>,
    person: Option<String>,
    screen: Option<Box<dyn Screen>>,
    pump: Option<PicturePump>,
    sent_seq: u64,
    sign_in_fails: u32,
    out: Vec<u8>,
    close: bool,
    /// What `hello` agreed on.
    agreed: Vec<String>,
    media: media::MediaState,
    /// This session was counted as one that sees the screen (undone when it ends).
    counted_screen: bool,
    /// The SDK app shown in display-list mode, if one is open (`app_open`).
    app: Option<String>,
    /// File transfer (`files.rs`): the upload and the download that are going.
    files: files::FileState,
    /// F-SDK-6501: the `mode` of the hello, as sent (only a request; read against the mode book after the sign-in, when the person is known).
    asked_mode: Option<String>,
    /// The Mobile view (`port.rs`): "off for this device" was audited already (once per session, not for every call).
    port_off_said: bool,
    /// The live feed of the Mobile view (F-MOB-121): this phone asked `mobile.watch on`; the digest it was told last, when it may be told next
    /// (ms on the session's clock) and how many it was told (for the audit).
    watching: bool,
    /// When this session last put the "turn on the Mobile view" card in front of the person (F-MOB-125).
    ask_at: Option<std::time::Instant>,
    watch_digest: Option<String>,
    watch_next: u64,
    watch_pushed: u32,
    /// D-CONN-1: this session was opened with the person's PASSWORD (it may ask to be kept signed in).
    by_password: bool,
    /// D-CONN-1: this session was opened by a resume ticket: no password, the vault stays locked, no `work.approve`.
    resumed: bool,
    /// D-CONN-1: the sign-out mark of the device when it was proven; a different one later ends the session.
    signout0: u64,
    /// A resumed session: whether the person's vault was open at the last look (none until the first look), to say it once when that changes.
    vault_was: Option<bool>,
    /// The last time anything came from the client, and when the computer last pinged it (a silent connection is closed after `ep.idle`).
    last_rx: Instant,
    last_ping: Instant,
}

fn say(out: &mut Vec<u8>, m: &ServerMsg) {
    out.extend(ws::text_frame(&proto::encode_server(m)));
}

/// A message of the display-list mode (`proto::AppMsg`).
fn say_app(out: &mut Vec<u8>, m: &proto::AppMsg) {
    out.extend(ws::text_frame(&proto::encode_app(m)));
}

impl<'a> Session<'a> {
    fn new(ep: &'a ClientEndpoint, peer: &'a str) -> Session<'a> {
        Session { ep, peer, negotiated: false, challenge: None, device: None, open: None, person: None, screen: None, pump: None, sent_seq: 0, sign_in_fails: 0, out: Vec::new(), close: false, agreed: Vec::new(), media: media::MediaState::default(), counted_screen: false, app: None, files: Default::default(), asked_mode: None, port_off_said: false, watching: false, ask_at: None, watch_digest: None, watch_next: 0, watch_pushed: 0, by_password: false, resumed: false, signout0: 0, vault_was: None, last_rx: Instant::now(), last_ping: Instant::now() }
    }

    /// Say why and end the connection.
    fn refuse(&mut self, code: ErrorCode, message: &str) {
        say(&mut self.out, &ServerMsg::Error { code, message: message.into() });
        self.close = true;
    }

    /// Say why, and carry on.
    fn complain(&mut self, code: ErrorCode, message: &str) {
        say(&mut self.out, &ServerMsg::Error { code, message: message.into() });
    }

    fn run<S: Read + Write>(&mut self, conn: &mut S, gate: &dyn Gate, stop: &dyn Fn() -> bool) {
        // text messages are held to MAX_TEXT (a clipboard to MAX_CLIPBOARD_MESSAGE) by `decode_client`; the bound here is for the largest binary message, one camera frame
        let mut parser = Parser::new(proto::MAX_CLIPBOARD_MESSAGE.max(proto::media::MAX_CAMERA_FRAME) + 1024);
        let mut buf = vec![0u8; 16 * 1024];
        let t0 = Instant::now();
        let mut last_check = Instant::now();
        let hello_deadline = Duration::from_secs(20);
        loop {
            if stop() {
                return;
            }
            let now = t0.elapsed().as_millis() as u64;
            match conn.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => {
                    self.last_rx = Instant::now();
                    parser.push(&buf[..n])
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
                Err(_) => return,
            }
            loop {
                match parser.next() {
                    Ok(Some(Message::Text(t))) => match proto::decode_client(&t) {
                        Ok(m) => self.on_message(m, gate, now),
                        Err(e) => self.refuse(e.code, &e.message),
                    },
                    Ok(Some(Message::Ping(p))) => self.out.extend(ws::pong_frame(&p)),
                    Ok(Some(Message::Close)) => {
                        let _ = flush(conn, &mut self.out);
                        let _ = conn.write_all(&ws::close_frame());
                        return;
                    }
                    // a client's own microphone and camera (only after an accepted offer); anything else is not used
                    Ok(Some(Message::Binary(b))) => self.client_binary(&b),
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(_) => {
                        self.refuse(ErrorCode::BadMessage, "that is not a valid WebSocket message");
                        break;
                    }
                }
                if self.close {
                    break;
                }
            }
            if !self.close && self.device.is_none() && t0.elapsed() > hello_deadline {
                self.refuse(ErrorCode::Closed, "too slow");
            }
            // a connection that has said nothing (not even the pong to the computer's ping) for the idle time is dead: it is closed and its screen freed
            if !self.close && self.device.is_some() {
                if self.last_rx.elapsed() >= self.ep.idle {
                    let who = self.person.clone().unwrap_or_default();
                    let dev = self.device.as_ref().map(|d| format!("{} ({})", d.name, d.id)).unwrap_or_default();
                    (self.ep.audit)(&who, "client.session.idle", &format!("{dev}: nothing was heard for {} s, so the connection was closed and its screen freed", self.ep.idle.as_secs()));
                    self.close = true;
                } else if self.last_ping.elapsed() >= self.ep.idle / 3 {
                    self.last_ping = Instant::now();
                    self.out.extend(ws::frame(0x9, &[]));
                }
            }
            // a revoke (from Settings, another program, or this endpoint) or switching the setting off ends the session within a second
            if !self.close && (self.open.as_ref().is_some_and(|(_, k)| k.load(Ordering::Relaxed)) || last_check.elapsed() >= Duration::from_secs(1)) {
                last_check = Instant::now();
                if let Some(d) = &self.device {
                    let gone = self.open.as_ref().is_some_and(|(_, k)| k.load(Ordering::Relaxed)) || link::get_device(&self.ep.data, &d.id).is_none_or(|x| !x.active());
                    if gone {
                        say(&mut self.out, &ServerMsg::Bye { reason: "revoked".into() });
                        self.close = true;
                    } else if link::resume::signout_mark(&self.ep.data, &d.id) != self.signout0 {
                        // "Sign out this device" or "Sign out everywhere" (D-CONN-1): the session ends, the device stays added
                        say(&mut self.out, &ServerMsg::Bye { reason: "signed_out".into() });
                        self.close = true;
                    } else {
                        link::touch_device(&self.ep.data, &d.id, now_secs());
                    }
                }
                if !self.close && self.resumed {
                    self.watch_vault(gate);
                }
                if !self.close && !self.ep.enabled() {
                    say(&mut self.out, &ServerMsg::Bye { reason: "disabled".into() });
                    self.close = true;
                }
            }
            if !self.close {
                self.pump_screen(now);
                self.pump_events();
                self.pump_watch(now);
                self.pump_media();
                self.pump_files();
            }
            if self.close {
                self.out.extend(ws::close_frame());
                let _ = flush(conn, &mut self.out);
                return;
            }
            if !flush(conn, &mut self.out) {
                return;
            }
        }
    }

    fn on_message(&mut self, m: ClientMsg, gate: &dyn Gate, now_ms: u64) {
        if !self.negotiated && !matches!(m, ClientMsg::Hello { .. } | ClientMsg::Bye) {
            return self.refuse(ErrorCode::BadSequence, "say hello first");
        }
        match m {
            ClientMsg::Hello { v, min_v, offered, needed, mode, .. } => {
                if self.negotiated {
                    return self.refuse(ErrorCode::BadSequence, "hello was already said");
                }
                let mut server: Vec<&str> = proto::cap::SERVER.to_vec();
                // display-list mode (ADDITIVE): offered to every client; a screen with no apps of its own answers `unsupported`
                server.extend_from_slice(proto::cap::SERVER_UI);
                // the Mobile view's port calls (ADDITIVE, F-MOB-48): offered to every client; a device nobody switched it on for is answered `off`
                server.extend_from_slice(proto::cap::SERVER_PORTS);
                // scrolled pictures as copies (ADDITIVE, KI-5480): agreed only with a client that offers it
                server.extend_from_slice(proto::cap::SERVER_PICTURE);
                if self.ep.media.is_some() {
                    server.extend_from_slice(proto::cap::SERVER_MEDIA);
                    // file transfer rides on the media half's cards and broker
                    server.extend_from_slice(proto::cap::SERVER_FILES);
                    // the clipboard list rides on the media half's cards and broker too
                    server.extend_from_slice(proto::cap::SERVER_CLIP);
                }
                match proto::negotiate(v, min_v, &offered, &needed, &server) {
                    Ok(caps) => match link::new_challenge() {
                        Ok(ch) => {
                            self.agreed = caps.clone();
                            // F-SDK-6501: kept short; it is read (and never believed) only after the sign-in
                            self.asked_mode = mode.map(|m| m.chars().take(32).collect());
                            self.negotiated = true;
                            self.challenge = Some(ch.clone());
                            say(&mut self.out, &ServerMsg::HelloOk { v: proto::PROTOCOL_VERSION.min(v), caps, challenge: ch, tile: crate::codec::TILE as u32, max_message: proto::MAX_TEXT, deprecations: iyakki_core_api::compat::deprecations().into_iter().map(|d| d.name).collect() });
                        }
                        Err(_) => self.refuse(ErrorCode::Internal, "the instance has no random numbers"),
                    },
                    Err(e) => self.refuse(e.code, &e.message),
                }
            }
            ClientMsg::Enrol { token, public, name } => self.enrol(&token, &public, &name),
            ClientMsg::Auth { authorization } => self.auth(&authorization),
            ClientMsg::SignIn { user, password } => self.sign_in(gate, &user, &password),
            ClientMsg::Call { id, capability, unit } => self.call(id, &capability, unit.as_deref()),
            ClientMsg::Input { msg } => self.input(&msg),
            ClientMsg::PictureOpen { deflate } => {
                let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
                screen.set_stream(true);
                screen.viewing(true);
                let mut pump = PicturePump::new(now_ms, deflate);
                pump.st.set_copy(deflate && self.agreed.iter().any(|c| c == proto::cap::PICTURE_COPY));
                self.pump = Some(pump);
                say(&mut self.out, &ServerMsg::PictureOk);
            }
            ClientMsg::Ack { seq } => {
                if let Some(p) = self.pump.as_mut() {
                    p.ctl.on_ack(seq, now_ms);
                }
            }
            ClientMsg::Resume { last_seq } => {
                let Some(person) = self.person.clone() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
                let r = self.ep.ring.lock().unwrap_or_else(|e| e.into_inner());
                match r.since(last_seq, &person) {
                    Resumed::Events(v) => {
                        say(&mut self.out, &ServerMsg::ResumeOk { from: last_seq, count: v.len() as u64 });
                        self.sent_seq = last_seq;
                    }
                    Resumed::Gap { oldest } => {
                        say(&mut self.out, &ServerMsg::ResumeGap { oldest });
                        self.sent_seq = r.latest();
                    }
                }
            }
            ClientMsg::Ping { ts } => say(&mut self.out, &ServerMsg::Pong { ts }),
            ClientMsg::Bye => self.close = true,
            ClientMsg::AudioOpen { side } => self.audio_open(side),
            ClientMsg::AudioClose => self.audio_close(),
            ClientMsg::ClipboardPut { text, confirmed } => self.clipboard_put(&text, confirmed),
            ClientMsg::ClipboardGet { confirmed } => self.clipboard_get(confirmed),
            ClientMsg::CameraList => self.camera_list(),
            ClientMsg::CameraOpen { unit } => self.camera_open(&unit),
            ClientMsg::CameraClose { unit } => self.camera_close(&unit),
            ClientMsg::OfferOpen { kind } => self.offer_open(&kind),
            ClientMsg::OfferClose { kind } => self.offer_close(&kind),
            ClientMsg::AppOpen { app, w, h } => self.app_open(&app, w, h),
            ClientMsg::AppInput { lines } => self.app_input(&lines),
            ClientMsg::AppClose => self.app_close("closed"),
            ClientMsg::FileList { dir } => self.file_list(&dir),
            ClientMsg::FileStatus => self.file_status(),
            ClientMsg::FileGet { id, path } => self.file_get(id, &path, 0),
            ClientMsg::FileGetFrom { id, path, from } => self.file_get(id, &path, from),
            ClientMsg::FilePut { id, path, size } => self.file_put(id, &path, size),
            ClientMsg::FileEnd { id } => self.file_end(id),
            ClientMsg::FileCancel { id } => self.file_cancel(id),
            ClientMsg::ClipList => self.clip_list(),
            ClientMsg::ClipOffer { text, set } => self.clip_offer(&text, set),
            ClientMsg::ClipGet { id } => self.clip_get(id),
            ClientMsg::ClipSet { id } => self.clip_set(id),
            ClientMsg::PortCall { line } => self.port_call(&line, now_ms),
            ClientMsg::Keep => self.keep(gate),
            ClientMsg::KeepOff => self.keep_off(),
            ClientMsg::TicketSignIn { ticket } => self.ticket_sign_in(gate, &ticket),
            ClientMsg::UnlockVault { password } => self.unlock_vault(gate, &password),
            // a message of a type a newer client added: ignored and reported (charter rule 2), the connection goes on
            ClientMsg::Unknown => self.complain(ErrorCode::Unsupported, "this instance does not know that message type (the client is newer)"),
        }
    }

    fn enrol(&mut self, token: &str, public: &str, name: &str) {
        if self.device.is_some() {
            return self.refuse(ErrorCode::BadSequence, "this connection is already a known device");
        }
        if self.ep.fails.blocked(self.peer) {
            return self.refuse(ErrorCode::RateLimited, "too many failed tries, wait a minute");
        }
        let now = now_secs();
        let by = match link::redeem_token(&self.ep.data, token, now) {
            Ok(by) => by,
            Err(e) => {
                self.ep.fails.fail(self.peer);
                let (code, words) = match e {
                    TokenError::Unknown => (ErrorCode::TokenUnknown, "that link is not known"),
                    TokenError::Expired => (ErrorCode::TokenExpired, "that link has expired: make a new one in Settings"),
                    TokenError::Used => (ErrorCode::TokenUsed, "that link was used already: make a new one in Settings"),
                };
                (self.ep.audit)("", "client.enrol.refused", code.as_str());
                return self.refuse(code, words);
            }
        };
        match link::enrol_device(&self.ep.data, name, public, &by, now) {
            Ok(dev) => {
                (self.ep.audit)(&by, "client.enrol", &format!("{} {}", dev.name, dev.id));
                match link::new_challenge() {
                    Ok(ch) => {
                        self.challenge = Some(ch.clone());
                        say(&mut self.out, &ServerMsg::Enrolled { device: dev.id, challenge: ch });
                    }
                    Err(_) => self.refuse(ErrorCode::Internal, "the instance has no random numbers"),
                }
            }
            // the token is spent; make a new link
            Err(e) => {
                (self.ep.audit)(&by, "client.enrol.refused", &format!("{name}: {e}"));
                self.refuse(ErrorCode::BadEnrolment, &e)
            }
        }
    }

    fn auth(&mut self, authorization: &str) {
        // a challenge is used once, whatever came of it
        let Some(challenge) = self.challenge.take() else { return self.refuse(ErrorCode::Replayed, "that challenge was used already") };
        if self.device.is_some() {
            return self.refuse(ErrorCode::BadSequence, "this connection is already a known device");
        }
        if self.ep.fails.blocked(self.peer) {
            (self.ep.audit)("", "client.auth.refused", "too many failed tries from this address: it must wait a minute");
            return self.refuse(ErrorCode::RateLimited, "Too many failed tries from this address. Wait a minute, then try again.");
        }
        let Some(parsed) = iyakki_link::sigscheme::parse_authorization(authorization) else {
            self.ep.fails.fail(self.peer);
            (self.ep.audit)("", "client.auth.refused", "the device's answer was not understood");
            return self.refuse(ErrorCode::BadMessage, "that answer is not understood");
        };
        let Some(dev) = link::get_device(&self.ep.data, &parsed.id) else {
            self.ep.fails.fail(self.peer);
            (self.ep.audit)("", "client.auth.refused", &format!("the computer does not know the device {} (forgotten or never paired)", parsed.id));
            return self.refuse(ErrorCode::DeviceUnknown, "This computer does not know this phone any more. Pair it again with a new link from Settings.");
        };
        if !dev.active() {
            self.ep.fails.fail(self.peer);
            (self.ep.audit)("", "client.auth.refused", &format!("the device {} ({}) was removed on this computer", dev.name, dev.id));
            return self.refuse(ErrorCode::DeviceRevoked, "This phone was removed on the computer. Pair it again with a new link from Settings.");
        }
        let now = now_secs();
        if let Err(e) = link::verify_answer(&dev, authorization, &challenge, now.max(0) as u64) {
            self.ep.fails.fail(self.peer);
            (self.ep.audit)("", "client.auth.refused", &format!("the key of the device {} ({}) did not match", dev.name, dev.id));
            let (code, words) = match e {
                AuthError::Malformed => (ErrorCode::BadMessage, "that answer is not understood"),
                AuthError::BadSignature => (ErrorCode::BadSignature, "that signature does not match"),
            };
            return self.refuse(code, words);
        }
        let Some(reg) = self.ep.register(&dev.id) else { return self.refuse(ErrorCode::RateLimited, "too many clients are connected") };
        link::touch_device(&self.ep.data, &dev.id, now);
        self.signout0 = link::resume::signout_mark(&self.ep.data, &dev.id);
        self.open = Some(reg);
        // a connection of a known device goes to the activity log (name and id, never a key or ticket), not onto a page as a row
        (self.ep.audit)("", "client.connect", &format!("{} {}", dev.name, dev.id));
        say(&mut self.out, &ServerMsg::Authed { device: dev.id.clone(), name: dev.name.clone() });
        self.device = Some(dev);
    }

    /// F-SDK-6501: a client that asked for a mode in its hello is told, once, right after its sign-in, which mode it gets. The mode book decides
    /// (`ModeBook::resolve`): a mode the machine or this person's readiness does not allow is never served, the answer carries the stable code and the
    /// mode the book falls back to, and the fallback is audited by the book (names only). A word the book does not know is no mode (the answer says
    /// `mode_unknown` and does not repeat the word); a machine with no mode book says `mode_not_built`. Nothing is stored: the request holds for this
    /// sign-in only. A client that asked nothing gets nothing, so an older client sees the old messages.
    fn answer_mode(&mut self, gate: &dyn Gate, person: &str) {
        use iyakki_shared::remotemodes::{Code, Mode};
        let Some(word) = self.asked_mode.take() else { return };
        let asked = Mode::parse(&word);
        let msg = match (gate.modes(), asked) {
            (None, _) => ServerMsg::Mode { requested: asked.map_or(String::new(), |m| m.name().into()), served: None, code: Some(Code::NotBuilt.as_str().into()) },
            (Some(book), None) => ServerMsg::Mode { requested: String::new(), served: book.resolve(person, None).served.map(|m| m.name().into()), code: Some("mode_unknown".into()) },
            (Some(book), Some(asked)) => {
                let res = book.resolve(person, Some(asked));
                ServerMsg::Mode { requested: asked.name().into(), served: res.served.map(|m| m.name().into()), code: res.fallback.map(|f| f.banner.code.as_str().into()) }
            }
        };
        say(&mut self.out, &msg);
    }

    fn sign_in(&mut self, gate: &dyn Gate, user: &str, password: &str) {
        let Some(dev) = self.device.clone() else { return self.refuse(ErrorCode::NotAuthenticated, "prove the device first") };
        if self.person.is_some() {
            return self.complain(ErrorCode::BadSequence, "already signed in");
        }
        if self.ep.fails.blocked(self.peer) {
            (self.ep.audit)("", "client.signin.refused", &format!("{} ({}): too many failed tries from this address, it must wait a minute", dev.name, dev.id));
            return self.refuse(ErrorCode::RateLimited, "Too many failed tries from this address. Wait a minute, then try again.");
        }
        // a cloud tenant: a device belongs to the person who made its link (checked before the password is looked at, so nothing is learnt)
        if self.ep.tenant.is_some() && dev.by != user.trim() {
            (self.ep.audit)("", "client.signin.refused", &format!("{} ({}): the device was added by another person of this tenant", dev.name, dev.id));
            return self.complain(ErrorCode::RoleDenied, "This phone was paired by another person of this tenant. Pair it again with your own link from Settings.");
        }
        match gate.login(user, password) {
            Ok(screen) => {
                let person = user.trim().to_string();
                (self.ep.audit)(&person, "client.signin", &format!("{} {}", dev.name, dev.id));
                self.sent_seq = self.ep.ring.lock().unwrap_or_else(|e| e.into_inner()).latest();
                self.screen = Some(screen);
                // a client device now sees the screen: apps that listen for `sharing.changed` are told (F-SDK-203)
                iyakki_agent::appevent_extra::screen_client_opened();
                self.counted_screen = true;
                say(&mut self.out, &ServerMsg::SignedIn { person: person.clone() });
                self.answer_mode(gate, &person);
                self.person = Some(person);
                self.by_password = true;
            }
            Err(LoginError::Invalid) => {
                self.ep.fails.fail(self.peer);
                self.sign_in_fails += 1;
                (self.ep.audit)("", "client.signin.refused", &format!("{} ({}): wrong name or password", dev.name, dev.id));
                if self.sign_in_fails >= MAX_SIGN_IN_FAILS {
                    self.refuse(ErrorCode::SignInRefused, "The name or the password is wrong. Check both and try again.");
                } else {
                    self.complain(ErrorCode::SignInRefused, "The name or the password is wrong. Check both and try again.");
                }
            }
            Err(LoginError::Throttled(s)) => {
                (self.ep.audit)("", "client.signin.refused", &format!("{} ({}): too many wrong passwords for this account, it must wait {s} s", dev.name, dev.id));
                self.complain(ErrorCode::RateLimited, &format!("Too many wrong passwords. Wait {s} seconds, then try again."))
            }
            Err(LoginError::Other(why)) => {
                // the reason goes to the log in words (the core's own sentence holds no secret); the phone gets a sentence and one action
                (self.ep.audit)("", "client.signin.refused", &format!("{} ({}): the computer could not open the screen: {why}", dev.name, dev.id));
                self.complain(ErrorCode::Internal, &format!("The computer could not open your screen: {}", resume::plain(&why)))
            }
        }
    }

    fn call(&mut self, id: u64, capability: &str, unit: Option<&str>) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        if capability.is_empty() || capability.len() > 64 || unit.is_some_and(|u| u.len() > 200) {
            return self.complain(ErrorCode::BadMessage, "that call is not understood");
        }
        let err = |code: &str, message: String| ServerMsg::CallErr { id, code: code.into(), message };
        if !self.ep.calls.role_allows(&person, capability) {
            (self.ep.audit)(&person, "client.call.refused", &format!("{capability} role {}", dev.id));
            return say(&mut self.out, &err(ErrorCode::RoleDenied.as_str(), "your role does not allow that".into()));
        }
        let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: dev.id.clone() }, person: person.clone(), device: dev.name.clone() };
        let r = self.ep.broker.decide(&Call { caller: &caller, capability, unit, label: unit.unwrap_or("") });
        match r {
            Ok(()) => match self.ep.calls.perform(&person, capability, unit) {
                Ok(detail) => say(&mut self.out, &ServerMsg::CallOk { id, detail }),
                Err(e) => say(&mut self.out, &err("failed", e)),
            },
            Err(d) => say(&mut self.out, &err(d.code(), d.to_string())),
        }
    }

    fn input(&mut self, msg: &str) {
        let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        match input::parse(msg) {
            // only keys, mouse, size and "send the whole picture again"; a client cannot switch on the microphone or camera of the screen
            Some(i @ (Input::Raw(_) | Input::Size(..) | Input::Shift(_))) => screen.input(i),
            Some(Input::Full) => {
                if let Some(p) = self.pump.as_mut() {
                    p.st.reset();
                }
                screen.input(Input::Full);
            }
            Some(_) => self.complain(ErrorCode::Unsupported, "that input is not available to a client"),
            None => self.complain(ErrorCode::BadMessage, "that input is not understood"),
        }
    }

    fn app_err(&mut self, code: &str, message: &str) {
        say_app(&mut self.out, &proto::AppMsg::AppErr { code: code.into(), message: message.into() });
    }

    /// One frame of the open app to the client; a list over the bound is refused in words (the app is closed: it cannot be shown here).
    fn app_frame(&mut self, app: &str, text: String) {
        if text.len() > proto::MAX_APP_LIST {
            self.app_close("too_big");
            return self.app_err("too_big", "that app's picture is too big to send");
        }
        say_app(&mut self.out, &proto::AppMsg::AppList { app: app.into(), text });
    }

    fn app_open(&mut self, app: &str, w: u32, h: u32) {
        if self.person.is_none() {
            return self.complain(ErrorCode::NotSignedIn, "sign in first");
        }
        if !self.agreed.iter().any(|c| c == proto::cap::DISPLAY_LIST) {
            return self.app_err("unsupported", "the display-list mode was not agreed in hello");
        }
        if app.is_empty() || app.len() > 64 || !app.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
            return self.app_err("bad_request", "that app name is not understood");
        }
        let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        match screen.app_open(app, w, h) {
            Ok(text) => {
                self.app = Some(app.to_string());
                let who = self.person.clone().unwrap_or_default();
                (self.ep.audit)(&who, "client.app.open", app);
                self.app_frame(app, text);
            }
            Err(e) => self.app_err(&e.code, &e.message),
        }
    }

    fn app_input(&mut self, lines: &str) {
        let Some(app) = self.app.clone() else { return self.app_err("not_open", "no app is open") };
        let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        match screen.app_input(lines) {
            Ok((text, left)) => {
                if left {
                    // the person left the app with Back: the last frame is still sent, then the app is over
                    self.app_frame(&app, text);
                    self.app = None;
                    say_app(&mut self.out, &proto::AppMsg::AppClosed { app, reason: "left".into() });
                } else {
                    self.app_frame(&app, text);
                }
            }
            Err(e) => self.app_err(&e.code, &e.message),
        }
    }

    /// Close the open app (the client asked, or it cannot be shown): the machine's picture carries on.
    fn app_close(&mut self, reason: &str) {
        let Some(app) = self.app.take() else { return self.app_err("not_open", "no app is open") };
        if let Some(screen) = self.screen.as_mut() {
            screen.app_close();
        }
        let who = self.person.clone().unwrap_or_default();
        (self.ep.audit)(&who, "client.app.close", &app);
        say_app(&mut self.out, &proto::AppMsg::AppClosed { app, reason: reason.into() });
    }

    fn pump_screen(&mut self, now: u64) {
        let Some(screen) = self.screen.as_mut() else { return };
        let _ = screen.step();
        if screen.finished() {
            say(&mut self.out, &ServerMsg::Bye { reason: "signed_out".into() });
            self.close = true;
            return;
        }
        let Some(p) = self.pump.as_mut() else { return };
        if let Some(msg) = p.turn(&mut **screen, now) {
            self.out.extend(ws::binary_frame(&proto::binary(proto::STREAM_PICTURE, &msg)));
        }
    }

    fn pump_events(&mut self) {
        let Some(person) = self.person.clone() else { return };
        let r = self.ep.ring.lock().unwrap_or_else(|e| e.into_inner());
        if r.latest() == self.sent_seq {
            return;
        }
        match r.since(self.sent_seq, &person) {
            Resumed::Events(v) => {
                for k in v {
                    say(&mut self.out, &ServerMsg::Event { seq: k.seq, topic: k.topic, body: k.body });
                }
            }
            Resumed::Gap { oldest } => say(&mut self.out, &ServerMsg::ResumeGap { oldest }),
        }
        self.sent_seq = r.latest();
    }
}

fn flush<S: Write>(conn: &mut S, out: &mut Vec<u8>) -> bool {
    if out.is_empty() {
        return true;
    }
    let r = conn.write_all(out).and_then(|_| conn.flush()).is_ok();
    out.clear();
    r
}

/// The approval-book key of a device, for tools that grant it capabilities.
pub fn approval_key(device_id: &str) -> String {
    client_key(device_id)
}
