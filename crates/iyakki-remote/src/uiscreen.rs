//! A browser tab drawn by the program `iyakki-ui` instead of by a shell inside the core (F-SDK-1420, mode 2 of
//! docs/development/REMOTE-CLIENT-MODES-PLAN.md): [`UiGate`] implements [`Gate`] and [`UiScreen`] implements [`Screen`] over the core's broker of
//! browser sessions (`iyakki-websession`). This file names no shell.
//!
//! The way a person's screen is made:
//! 1. the person signs in at the core (password or device key, the accounts and throttling of the machine, the audit lines as ever);
//! 2. the core asks the broker for a session: a random session id, a single-use token minted for exactly that account, a command queued for the
//!    program. The program takes the command with `poll`, redeems the token with the core and draws the person's screen into a memory buffer;
//! 3. the picture is a file per session (`iyakki_websession::frame`), the program says "frame ready" with a message in the wire format of
//!    `iyakki-webview::proto`, [`UiScreen::step`] reads the changed part of the file and hands the server a PNG piece or the whole picture;
//! 4. keys and mouse go the other way as the browser named them; the program maps them (`iyakki_shell::webinput`);
//! 5. the clipboard text, the pointer shape, the speech, the display-list apps and the file transfer are messages of the same session.
//!
//! The machine's cameras are offered to a client from the hub the core builds (F-SDK-1442, `uicameras.rs`). The page's own devices (F-SDK-1441): the
//! page's connection and its [`BrowserMedia`] live here in the core (registered by person, so the core's mixer sends the page its sound and the end of a
//! session switches the devices off); what the page delivers (microphone sound, camera pictures, clipboard items, the state of each switch) goes to the
//! program as one `Op::Media` message and what a tile there asks of the page (show the Allow button, switch off, the sign's click) comes back as
//! `Report::Media`. What is not carried yet is named, not hidden (row F-SDK-1443): a tab of another account than the person at the screen.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_agent::browsermedia::{BrowserMedia, ClipKind, Exported, Kind, Policy};
use iyakki_websession::wire::{css_cursor, unhex};
use iyakki_websession::{AppReply, AppReq, Broker, MediaAsk, Op, OpenError, Report, SendError};

use crate::input::Input;
use crate::screen::{encode_region, rich_image_message, AppRefusal, Frame, Gate, GateCommon, LoginError, PendingLogin, Pixels, Screen};
use iyakki_shellenv::ShellEnv;

/// How long a request of the display-list mode or the file transfer waits for the program (it answers between two frames).
const APP_WAIT: Duration = Duration::from_secs(5);
/// The size a session starts with, until the page says its own.
const START: (u32, u32) = (1280, 720);

impl From<OpenError> for LoginError {
    fn from(e: OpenError) -> LoginError {
        LoginError::Other(e.to_string())
    }
}

/// The gate of the image: signs people in at the core and opens their screen in the program `iyakki-ui`.
pub struct UiGate {
    c: GateCommon,
    broker: Arc<Broker>,
}

impl UiGate {
    pub fn new(env: ShellEnv, broker: Arc<Broker>) -> UiGate {
        UiGate { c: GateCommon::new(env), broker }
    }

    /// A gate with the device keys kept in `<dir>/device-keys` and the client endpoint in `<dir>/client`. The machine's cameras are offered to a
    /// client from the camera hub the CORE builds (F-SDK-1442, [`crate::uicameras`]); when it cannot be built the reason is in the log and the
    /// endpoint says the machine has no camera.
    pub fn with_key_store(env: ShellEnv, dir: &std::path::Path, broker: Arc<Broker>) -> UiGate {
        let cameras = crate::uicameras::machine_feed(&env);
        UiGate { c: GateCommon::with_key_store(env, dir, cameras), broker }
    }

    pub fn with_device_keys(mut self, keys: Arc<crate::devicekeys::DeviceKeys>) -> UiGate {
        self.c.keys = Some(keys);
        self
    }

    fn screen(&self, session: iyakki_accounts::Session, password: Option<String>) -> Result<Box<dyn Screen>, LoginError> {
        let role = session.role;
        let s = UiScreen::open(self.broker.clone(), &session.user, role, password)?;
        Ok(Box::new(s))
    }
}

/// A password the core accepted, whose screen the program has not been asked for yet (F-SDK-1753).
struct UiPending {
    broker: Arc<Broker>,
    session: iyakki_accounts::Session,
    password: String,
}

impl PendingLogin for UiPending {
    fn user(&self) -> String {
        self.session.user.clone()
    }
    fn open(self: Box<Self>) -> Result<Box<dyn Screen>, LoginError> {
        let s = UiScreen::open(self.broker.clone(), &self.session.user, self.session.role, Some(self.password.clone()))?;
        Ok(Box::new(s))
    }
}

impl Gate for UiGate {
    fn replay_file(&self) -> Option<std::path::PathBuf> {
        self.c.replay_file()
    }

    fn credential_stamp(&self, user: &str) -> crate::session::Stamp {
        self.c.credential_stamp(user)
    }

    fn begin_login(&self, user: &str, password: &str) -> Result<Box<dyn PendingLogin>, LoginError> {
        // the core checks the password itself; the broker (and with it the program) is asked for a screen only when the server wants one
        let session = self.c.password_session(user, password)?;
        Ok(Box::new(UiPending { broker: self.broker.clone(), session, password: password.to_string() }))
    }

    fn api(&self) -> Option<&iyakki_agent::webservice::embed::Embedded> {
        self.c.api.as_ref()
    }

    fn modes(&self) -> Option<std::sync::Arc<iyakki_shared::remotemodes::ModeBook>> {
        self.c.modes.clone()
    }

    fn frames(&self) -> Option<std::sync::Arc<iyakki_remoteframe::RemoteFrame>> {
        self.c.frames.clone()
    }

    fn data_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.c.env.data_dir().to_path_buf())
    }

    fn client_endpoint(&self) -> Option<&crate::clientsession::ClientEndpoint> {
        self.c.client.as_ref()
    }

    fn push_pages(&self) -> Option<Arc<iyakki_agent::webpush_page::PushPages>> {
        self.c.push_pages()
    }

    fn vault_unlocked(&self, user: &str) -> Option<bool> {
        Some(self.c.vault_unlocked(user))
    }
    fn device_keys(&self, user: &str) -> Vec<[u8; 32]> {
        self.c.device_keys(user)
    }

    fn login_key(&self, user: &str) -> Result<Box<dyn Screen>, LoginError> {
        let session = self.c.key_session(user)?;
        // no password was typed: the person's vault stays locked, as for a key sign-in always
        self.screen(session, None)
    }

    fn unlock_vault(&self, user: &str, password: &str) -> Result<(), LoginError> {
        self.c.unlock_vault(user, password)
    }

    fn enroll_device_key(&self, user: &str, key: &str) -> Result<String, String> {
        self.c.enroll_device_key(user, key)
    }

    fn revoke_device_key(&self, user: &str, fp: &str) -> Result<bool, String> {
        self.c.revoke_device_key(user, fp)
    }

    fn list_device_keys(&self, user: &str) -> Vec<String> {
        self.c.list_device_keys(user)
    }

    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        // the core checks the password itself (the throttling and the audit lines are the machine's); the program never sees a wrong one
        let session = self.c.password_session(user, password)?;
        self.screen(session, Some(password.to_string()))
    }
}

/// One browser tab's screen, drawn by the program.
pub struct UiScreen {
    broker: Arc<Broker>,
    session: String,
    account: String,
    media: Arc<BrowserMedia>,
    /// What the program's mirror of the page's devices already holds.
    exported: Exported,
    reader: Option<iyakki_websession::frame::FrameReader>,
    stream: bool,
    /// Whether the whole picture must be sent next (the first one, after a resize or a request).
    need_full: bool,
    pixels: Option<Pixels>,
    copied: Option<String>,
    cursor: Option<&'static str>,
    read_clip: bool,
    speech: Vec<String>,
    rich: Option<Vec<u8>>,
    replies: HashMap<u64, AppReply>,
    next_id: u64,
    /// A picture that was announced while a request waited for its answer: read at the next `step`.
    held: Option<iyakki_websession::FrameReady>,
    done: bool,
    ended: Option<String>,
}

impl UiScreen {
    /// Open the screen of `account` (already signed in by the core). `password` goes to the program once, to open the person's vault.
    pub fn open(broker: Arc<Broker>, account: &str, role: iyakki_sec::policy::Role, password: Option<String>) -> Result<UiScreen, LoginError> {
        let session = broker.open(account, password, START.0, START.1)?;
        // the page's own devices: the tenant switch and the role decide as for an in-process shell (default deny); each switch is the person's own click
        let tenant = crate::screen::tenant_media_policy(std::env::var("IYAKKI_BROWSER_MEDIA").ok().as_deref());
        let policy = iyakki_agent::tenantconfig::enforce::media_policy_for_tenant(Policy::from_sec(&tenant, account, role), account, role);
        let (b, who) = (broker.clone(), account.to_string());
        let media = BrowserMedia::new(policy, Arc::new(move |a, d| b.note(&who, a, d)), None);
        media.enable_export();
        iyakki_agent::browsermedia::register(account, media.clone());
        Ok(UiScreen {
            exported: Exported::default(),
            broker,
            session,
            account: account.to_string(),
            media,
            reader: None,
            stream: false,
            need_full: true,
            pixels: None,
            copied: None,
            cursor: None,
            read_clip: false,
            speech: Vec::new(),
            rich: None,
            replies: HashMap::new(),
            next_id: 1,
            held: None,
            done: false,
            ended: None,
        })
    }

    /// The session id (its first eight characters appear in the audit log).
    pub fn session_id(&self) -> &str {
        &self.session
    }

    fn send(&mut self, op: Op) {
        match self.broker.send(&self.session, &self.account, op) {
            Ok(()) => {}
            Err(SendError::Closed(why)) => self.end(&why),
            Err(SendError::Unknown) => self.end("the session is gone"),
            Err(e @ SendError::Full) => log::warn!("web: {e}"),
            Err(e) => {
                // another account's session or a refused message: never happens for a screen that holds its own id; said loudly if it does
                log::error!("web: a screen could not send to its session: {e}");
                self.end("the session could not be reached");
            }
        }
    }

    /// A tile in the program asks something of the page's devices: the core decides (the policy, the person's click in the page) and audits it by name.
    fn media_ask(&mut self, ask: MediaAsk) {
        let parse = |k: &str| Kind::parse(k);
        match ask {
            MediaAsk::Request(k) => match parse(&k) {
                Some(kind) => {
                    // the page is asked to show its Allow button; nothing is switched on here
                    let _ = self.media.request(kind);
                }
                None => self.refuse_ask("a request for a device that does not exist"),
            },
            MediaAsk::Off(k) => match parse(&k) {
                Some(kind) => {
                    let _ = self.media.set(kind, false);
                }
                None => self.refuse_ask("a switch-off for a device that does not exist"),
            },
            MediaAsk::StopCapture => {
                self.media.stop_capture();
            }
        }
    }

    fn refuse_ask(&self, why: &str) {
        log::warn!("web: the screen program sent {why}");
        self.broker.note(&self.account, "web.session.refused", &format!("session={} {why}", Broker::short(&self.session)));
    }

    /// What the page's devices delivered since the last time goes to the program as one message. A message the program's queue could not take now is
    /// not lost (the cursor stays where it was); the sound in it is, and that is said.
    fn pump_media(&mut self) {
        let Some((delta, next)) = self.media.export(&self.exported) else { return };
        let had_sound = !delta.mic.is_empty();
        match self.broker.send(&self.session, &self.account, Op::Media(delta)) {
            Ok(()) => self.exported = next,
            Err(SendError::Full) => {
                if had_sound {
                    log::warn!("web: the screen program is not keeping up; some microphone sound was dropped");
                }
            }
            Err(SendError::Closed(why)) => self.end(&why),
            Err(SendError::Unknown) => self.end("the session is gone"),
            Err(e) => {
                log::error!("web: a screen could not send the page's devices to its session: {e}");
                self.end("the session could not be reached");
            }
        }
    }

    fn end(&mut self, why: &str) {
        if !self.done {
            self.done = true;
            self.ended = Some(why.to_string());
        }
    }

    /// What the screen program reported, and the picture file read when a picture is ready. Returns the PNG piece of a picture in piece mode.
    fn absorb(&mut self, reports: Vec<Report>) -> Option<Frame> {
        let mut ready: Option<iyakki_websession::FrameReady> = None;
        for r in reports {
            match r {
                Report::Frame(f) => {
                    ready = Some(match ready.take() {
                        Some(earlier) => earlier.merged(&f).unwrap_or(f),
                        None => f,
                    })
                }
                Report::Cursor(id) => self.cursor = Some(css_cursor(id)),
                Report::Copy(t) => self.copied = Some(t),
                Report::ClipRequest => self.read_clip = true,
                Report::Speech(v) => self.speech.extend(v),
                Report::RichCopy { kind, w, h, hex } => {
                    let Some(bytes) = unhex(&hex) else {
                        self.broker.note(&self.account, "web.session.refused", "a rich copy was not hex");
                        continue;
                    };
                    let message = match kind.as_str() {
                        "image" if bytes.len() <= iyakki_agent::browsermedia::MAX_CLIP_IMAGE => rich_image_message(w, h, bytes),
                        "html" => BrowserMedia::clip_out(ClipKind::Html, &bytes),
                        _ => None,
                    };
                    if message.is_some() {
                        self.rich = message;
                    }
                }
                Report::Reply { id, reply } => {
                    self.replies.insert(id, reply);
                }
                Report::Media(ask) => self.media_ask(ask),
                Report::Finished(why) => self.end(&why),
            }
        }
        ready.and_then(|f| self.read_picture(f))
    }

    fn read_picture(&mut self, f: iyakki_websession::FrameReady) -> Option<Frame> {
        let (w, h, rects) = match f.parts() {
            Ok(p) => p,
            Err(e) => {
                self.broker.note(&self.account, "web.session.refused", &format!("a frame message was damaged: {e}"));
                return None;
            }
        };
        if self.reader.is_none() {
            match iyakki_websession::frame::FrameReader::open(self.broker.frame_dir(), &self.session) {
                Ok(r) => self.reader = Some(r),
                Err(e) => {
                    self.lose_picture(&format!("the picture file could not be opened: {e}"));
                    return None;
                }
            }
        }
        let reader = self.reader.as_ref()?;
        let full = (0, 0, w, h);
        if self.stream {
            return match reader.read_all() {
                Ok((head, rgba)) => {
                    self.need_full = false;
                    self.pixels = Some(Pixels { w: head.w, h: head.h, rgba });
                    None
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(e) => {
                    self.lose_picture(&format!("the picture could not be read: {e}"));
                    None
                }
            };
        }
        let r = if self.need_full {
            full
        } else {
            match rects.into_iter().reduce(iyakki_webview::proto::Rect::union) {
                Some(r) if !r.is_empty() => (r.x, r.y, r.w, r.h),
                _ => return None,
            }
        };
        match reader.read_rect(Some(r)) {
            Ok((head, px)) => {
                let (x0, y0) = (r.0.min(head.w), r.1.min(head.h));
                let (rw, rh) = (r.0.saturating_add(r.2).min(head.w) - x0, r.1.saturating_add(r.3).min(head.h) - y0);
                if rw == 0 || rh == 0 {
                    return None;
                }
                let mut frame = encode_region(&px, rw as usize, (0, 0, rw as usize, rh as usize))?;
                frame.x = x0;
                frame.y = y0;
                self.need_full = false;
                Some(frame)
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
            Err(e) => {
                self.lose_picture(&format!("the picture could not be read: {e}"));
                None
            }
        }
    }

    /// A picture that cannot be read is the end of the session with a reason in the audit log and the log, never a frozen page.
    fn lose_picture(&mut self, why: &str) {
        log::error!("web: {why}");
        self.broker.note(&self.account, "web.session.lost", &format!("session={} {why}", Broker::short(&self.session)));
        self.broker.close(&self.session, &self.account);
        self.end(why);
    }

    /// Send a request of the display-list mode or the file transfer and wait for the program's answer.
    fn ask(&mut self, req: AppReq) -> Result<AppReply, AppRefusal> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(Op::App { id, req });
        let deadline = Instant::now() + APP_WAIT;
        loop {
            if let Some(r) = self.replies.remove(&id) {
                return match r {
                    AppReply::Refused { code, message } => Err(AppRefusal { code, message }),
                    ok => Ok(ok),
                };
            }
            if self.done {
                return Err(AppRefusal::new("failed", "the screen program ended this session"));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // a program that is gone is said to be gone, not slow
                match self.broker.take(&self.session, &self.account, Duration::ZERO) {
                    Ok(reports) => {
                        let _ = self.absorb(reports.into_iter().filter(|r| !matches!(r, Report::Frame(_))).collect());
                    }
                    Err(e) => self.end(&e.to_string()),
                }
                if self.done {
                    return Err(AppRefusal::new("failed", "the screen program ended this session"));
                }
                return Err(AppRefusal::new("failed", "the screen program did not answer in time"));
            }
            match self.broker.take(&self.session, &self.account, left.min(Duration::from_millis(50))) {
                Ok(reports) => {
                    // a picture announced while we wait is read at the next `step`
                    let mut rest = Vec::new();
                    for r in reports {
                        match r {
                            Report::Frame(f) => {
                                self.held = Some(match self.held.take() {
                                    Some(earlier) => earlier.merged(&f).unwrap_or(f),
                                    None => f,
                                })
                            }
                            other => rest.push(other),
                        }
                    }
                    let _ = self.absorb(rest);
                }
                Err(SendError::Closed(why)) => self.end(&why),
                Err(e) => self.end(&e.to_string()),
            }
        }
    }
}

impl Drop for UiScreen {
    fn drop(&mut self) {
        // the page's devices end with its window (a second window of the same person keeps its own entry)
        iyakki_agent::browsermedia::unregister_if(&self.account, &self.media);
        let _ = self.media.stop_capture();
        self.broker.close(&self.session, &self.account);
    }
}

impl Screen for UiScreen {
    fn user(&self) -> String {
        self.account.clone()
    }

    fn limit_approvals(&mut self) {
        self.send(Op::NoApprovals);
    }

    fn input(&mut self, i: Input) {
        match i {
            Input::Raw(r) => self.send(Op::Input(r)),
            Input::Size(w, h) => {
                self.need_full = true;
                self.send(Op::Size(w, h));
            }
            Input::Shift(on) => self.send(Op::Shift(on)),
            Input::Full => {
                self.need_full = true;
                self.send(Op::Full);
            }
            Input::Speech(e) => self.send(Op::Speech(e.encode())),
            // the connection answers these itself; they never reach the screen
            Input::Hello { .. } | Input::Ack(_) | Input::Quality { .. } | Input::Ping { .. } | Input::Media { .. } | Input::AudioOut(_) | Input::Sink(_) => {}
            // a clipboard item the page sent is kept by the media state (limits, policy, audit) and goes to the program in the next media message
            Input::Rich { .. } => self.pump_media(),
        }
    }

    fn viewing(&mut self, on: bool) {
        // the page's devices switched on or off with the connection reach the program before it hears that nobody looks
        self.pump_media();
        self.send(Op::Viewing(on));
        if on {
            self.need_full = true;
        } else {
            // nobody looks: what was drawn meanwhile is not worth keeping (the end of the session is still seen by `finished`)
            let _ = self.broker.take(&self.session, &self.account, Duration::ZERO);
            self.held = None;
        }
    }

    fn step(&mut self) -> Option<Frame> {
        self.pump_media();
        // wait a moment for the next piece so the server's loop is not a busy one
        match self.broker.take(&self.session, &self.account, Duration::from_millis(10)) {
            Ok(mut reports) => {
                if let Some(h) = self.held.take() {
                    reports.insert(0, Report::Frame(h));
                }
                self.absorb(reports)
            }
            Err(SendError::Closed(why)) => {
                self.end(&why);
                None
            }
            Err(e) => {
                self.end(&e.to_string());
                None
            }
        }
    }

    fn take_copy(&mut self) -> Option<String> {
        self.copied.take()
    }

    fn take_clip_request(&mut self) -> bool {
        std::mem::take(&mut self.read_clip)
    }

    fn take_speech(&mut self) -> Vec<String> {
        std::mem::take(&mut self.speech)
    }

    fn take_cursor(&mut self) -> Option<&'static str> {
        self.cursor.take()
    }

    fn set_stream(&mut self, on: bool) {
        self.stream = on;
        self.need_full = true;
        self.send(Op::Stream(on));
    }

    fn arm(&mut self) {
        self.send(Op::Arm);
    }

    fn take_pixels(&mut self) -> Option<Pixels> {
        self.pixels.take()
    }

    fn media(&self) -> Option<Arc<BrowserMedia>> {
        Some(self.media.clone())
    }

    fn take_rich_copy(&mut self) -> Option<Vec<u8>> {
        self.rich.take()
    }

    fn app_open(&mut self, app: &str, w: u32, h: u32) -> Result<String, AppRefusal> {
        match self.ask(AppReq::Open { app: app.into(), w, h })? {
            AppReply::Text(frame) => Ok(frame),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn app_input(&mut self, lines: &str) -> Result<(String, bool), AppRefusal> {
        match self.ask(AppReq::Input { lines: lines.into() })? {
            AppReply::Input { frame, left } => Ok((frame, left)),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn app_close(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        self.send(Op::App { id, req: AppReq::Close });
    }

    fn files_list(&mut self, dir: &str) -> Result<iyakki_core_api::Listing, AppRefusal> {
        match self.ask(AppReq::List { dir: dir.into() })? {
            AppReply::Listing(l) => Ok(l),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn files_read(&mut self, path: &str) -> Result<Vec<u8>, AppRefusal> {
        match self.ask(AppReq::Read { path: path.into() })? {
            AppReply::Bytes { hex } => unhex(&hex).ok_or_else(|| AppRefusal::new("failed", "the screen program sent a file that is not hex")),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn files_save(&mut self, path: &str, bytes: Vec<u8>) -> Result<String, AppRefusal> {
        match self.ask(AppReq::Save { path: path.into(), hex: iyakki_websession::wire::hex(&bytes) })? {
            AppReply::Saved(s) => Ok(s),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn port_call(&mut self, device: &str, scopes: &str, line: &str) -> Result<String, AppRefusal> {
        match self.ask(AppReq::Port { device: device.into(), scopes: scopes.into(), line: line.into() })? {
            AppReply::Text(answer) => Ok(answer),
            other => Err(AppRefusal::new("failed", &format!("the screen program answered {other:?}"))),
        }
    }

    fn finished(&self) -> bool {
        self.done || self.broker.finished(&self.session)
    }
}
