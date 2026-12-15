//! The in-process way to draw a browser tab: one `Shell` per signed-in person inside the core, on a thread of its own. Only with the cargo feature
//! `inprocess-shell` (a dev build, `iyakki.ui=thread`, the QEMU harness); the image draws the tab in the program `iyakki-ui` instead (`uiscreen.rs`).

use crate::input::Input;
use crate::screen::{encode_region, changed_rect, rich_image_message, tenant_media_policy, AppRefusal, Frame, GateCommon, Gate, LoginError, Pixels, Screen};
use iyakki_shell::gfx::Gfx;
use iyakki_shell::shell::Shell;
use iyakki_shellenv::ShellEnv;
use iyakki_shell::ui::Event;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct ShellGate {
    c: GateCommon,
}

impl ShellGate {
    pub fn new(env: ShellEnv) -> ShellGate {
        ShellGate { c: GateCommon::new(env) }
    }

    /// A gate with the device keys kept in `<dir>/device-keys`, so the web front end signs in with a key from the first start; the machine's cameras
    /// come from the shell's hub.
    pub fn with_key_store(env: ShellEnv, dir: &std::path::Path) -> ShellGate {
        let cameras = iyakki_shell::apps::cameras::client_feed(&env.services.b4(), env.services.dir(), &env.audit, &env.store);
        ShellGate { c: GateCommon::with_key_store(env, dir, Some(cameras)) }
    }

    /// Turn on device-key sign-in with these enrolled keys (a session opened by a key has no password, so the vault stays locked).
    pub fn with_device_keys(mut self, keys: Arc<crate::devicekeys::DeviceKeys>) -> ShellGate {
        self.c.keys = Some(keys);
        self
    }
}

impl Gate for ShellGate {
    fn replay_file(&self) -> Option<std::path::PathBuf> {
        self.c.replay_file()
    }

    fn credential_stamp(&self, user: &str) -> crate::session::Stamp {
        self.c.credential_stamp(user)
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

    fn push_pages(&self) -> Option<std::sync::Arc<iyakki_agent::webpush_page::PushPages>> {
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
        let screen = ShellScreen::spawn(self.c.env.share(), session, String::new()).map_err(|e| LoginError::Other(e.to_string()))?;
        Ok(Box::new(screen))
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
        let session = self.c.password_session(user, password)?;
        let screen = ShellScreen::spawn(self.c.env.share(), session, password.to_string()).map_err(|e| LoginError::Other(e.to_string()))?;
        Ok(Box::new(screen))
    }
}

/// A display-list request for the shell's thread and where the answer goes.
enum AppCmd {
    Open(String, u32, u32, std::sync::mpsc::Sender<Result<String, AppRefusal>>),
    Input(String, std::sync::mpsc::Sender<Result<(String, bool), AppRefusal>>),
    Close,
    List(String, std::sync::mpsc::Sender<Result<iyakki_core_api::Listing, AppRefusal>>),
    Read(String, std::sync::mpsc::Sender<Result<Vec<u8>, AppRefusal>>),
    Save(String, Vec<u8>, std::sync::mpsc::Sender<Result<String, AppRefusal>>),
    /// The Mobile view (F-MOB-48): the device, its scope words and one call line.
    Port(String, String, String, std::sync::mpsc::Sender<Result<String, AppRefusal>>),
}

/// How long a request of display-list mode waits for the shell's thread (it answers between two frames).
const APP_WAIT: Duration = Duration::from_secs(5);

enum Cmd {
    /// D-CONN-2: from now on input only reaches the shell through `handle_limited`.
    Limit,
    App(AppCmd),
    In(Input),
    Viewing(bool),
    Stream(bool),
    Arm,
}

enum Out {
    Frame(Frame),
    Pixels(Pixels),
    Copy(String),
    Cursor(&'static str),
    /// The shell wants the text on the person's clipboard (the page reads it and sends it back as a paste).
    ReadClip,
    /// A picture the shell copied, as a tagged binary message for the page.
    Rich(Vec<u8>),
}

/// The gate of a dev build: a tab is drawn by the program `iyakki-ui` while it runs, else by a shell inside this process. Everything but the choice
/// of screen (the device keys, the client endpoint with the machine's cameras, the web service's API) is the in-process gate's.
pub struct AutoGate {
    shell: ShellGate,
    ui: crate::uiscreen::UiGate,
    broker: Arc<iyakki_websession::Broker>,
}

impl AutoGate {
    pub fn with_key_store(env: ShellEnv, dir: &std::path::Path, broker: Arc<iyakki_websession::Broker>) -> AutoGate {
        let ui = crate::uiscreen::UiGate::new(env.share(), broker.clone());
        AutoGate { shell: ShellGate::with_key_store(env, dir), ui, broker }
    }

    fn ui_draws(&self) -> bool {
        self.broker.ui_running()
    }
}

impl Gate for AutoGate {
    fn replay_file(&self) -> Option<std::path::PathBuf> {
        self.shell.replay_file()
    }
    fn credential_stamp(&self, user: &str) -> crate::session::Stamp {
        self.shell.credential_stamp(user)
    }
    fn api(&self) -> Option<&iyakki_agent::webservice::embed::Embedded> {
        self.shell.api()
    }
    fn modes(&self) -> Option<std::sync::Arc<iyakki_shared::remotemodes::ModeBook>> {
        self.shell.modes()
    }
    fn frames(&self) -> Option<std::sync::Arc<iyakki_remoteframe::RemoteFrame>> {
        self.shell.frames()
    }
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        self.shell.data_dir()
    }
    fn client_endpoint(&self) -> Option<&crate::clientsession::ClientEndpoint> {
        self.shell.client_endpoint()
    }
    fn push_pages(&self) -> Option<std::sync::Arc<iyakki_agent::webpush_page::PushPages>> {
        self.shell.push_pages()
    }
    fn vault_unlocked(&self, user: &str) -> Option<bool> {
        self.shell.vault_unlocked(user)
    }
    fn device_keys(&self, user: &str) -> Vec<[u8; 32]> {
        self.shell.device_keys(user)
    }
    fn login_key(&self, user: &str) -> Result<Box<dyn Screen>, LoginError> {
        if self.ui_draws() { self.ui.login_key(user) } else { self.shell.login_key(user) }
    }
    fn enroll_device_key(&self, user: &str, key: &str) -> Result<String, String> {
        self.shell.enroll_device_key(user, key)
    }
    fn revoke_device_key(&self, user: &str, fp: &str) -> Result<bool, String> {
        self.shell.revoke_device_key(user, fp)
    }
    fn list_device_keys(&self, user: &str) -> Vec<String> {
        self.shell.list_device_keys(user)
    }
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        if self.ui_draws() { self.ui.login(user, password) } else { self.shell.login(user, password) }
    }
}

/// A person's shell, living on a thread of its own (a shell is not something that can move between threads) and kept
/// running while nobody looks, so alarms and background work carry on.
pub struct ShellScreen {
    tx: std::sync::mpsc::Sender<Cmd>,
    rx: std::sync::mpsc::Receiver<Out>,
    user: String,
    done: Arc<AtomicBool>,
    copied: Option<String>,
    cursor: Option<&'static str>,
    read_clip: bool,
    pixels: Option<Pixels>,
    /// Messages for the page's speech synthesis; a channel of its own so a slow page never makes one get lost like a frame.
    speech: std::sync::mpsc::Receiver<String>,
    media: Arc<iyakki_agent::browsermedia::BrowserMedia>,
    rich: Option<Vec<u8>>,
}

impl ShellScreen {
    pub fn spawn(env: ShellEnv, session: iyakki_accounts::Session, password: String) -> std::io::Result<ShellScreen> {
        let (tx, cmds) = std::sync::mpsc::channel::<Cmd>();
        let (out, rx) = std::sync::mpsc::sync_channel::<Out>(4);
        let (speech_tx, speech) = std::sync::mpsc::channel::<String>();
        let done = Arc::new(AtomicBool::new(false));
        let user = session.user.clone();
        // the browser's clipboard, sound, microphone and camera for this person; the shell and the tiles find it by name
        let audit = env.audit.clone();
        let who = user.clone();
        // the tenant switch (`IYAKKI_BROWSER_MEDIA=allow|deny`; unset or anything else is deny, on a desktop as in a pod: the owner
        // decision of 2026-11-06) and the person's role decide (`iyakki-sec` media policy, default deny)
        let tenant = tenant_media_policy(std::env::var("IYAKKI_BROWSER_MEDIA").ok().as_deref());
        let policy = iyakki_agent::tenantconfig::enforce::media_policy_for_tenant(iyakki_agent::browsermedia::Policy::from_sec(&tenant, &user, session.role), &user, session.role);
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let media = iyakki_agent::browsermedia::BrowserMedia::new(policy, Arc::new(move |a, d| audit.record(&who, a, d)), Some(iyakki_agent::browsermedia::session_dir(&runtime, &user)));
        iyakki_agent::browsermedia::register(&user, media.clone());
        let unregister = user.clone();
        let flag = done.clone();
        // the shell and the renderer are stack hungry, as on the console
        std::thread::Builder::new().name("iyakki-web-shell".into()).stack_size(32 * 1024 * 1024).spawn(move || {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut shell = Shell::new(env);
                shell.set_remote(true); // a browser session never gets the login screen's power button
                shell.sign_in_checked(session, &password);
                drop(password);
                shell_loop(shell, cmds, out, speech_tx, &flag);
            }));
            if run.is_err() {
                log::error!("web: a person's shell crashed; their session ends");
            }
            iyakki_agent::browsermedia::unregister(&unregister);
            flag.store(true, Ordering::Relaxed);
        })?;
        Ok(ShellScreen { tx, rx, user, done, copied: None, cursor: None, read_clip: false, pixels: None, speech, media, rich: None })
    }
}

/// The CSS cursor name for a pointer shape.
fn css_cursor(p: iyakki_shell::ui::Pointer) -> &'static str {
    use iyakki_shell::ui::Pointer;
    match p {
        Pointer::Default => "default",
        Pointer::Hand => "pointer",
        Pointer::Text => "text",
        Pointer::Wait => "progress",
        Pointer::Crosshair => "crosshair",
        Pointer::Move => "move",
        Pointer::NotAllowed => "not-allowed",
        Pointer::ResizeH => "ew-resize",
        Pointer::ResizeV => "ns-resize",
        Pointer::Grab => "grab",
        Pointer::Help => "help",
        Pointer::Hidden => "none",
    }
}

fn shell_loop(mut shell: Shell, cmds: std::sync::mpsc::Receiver<Cmd>, out: std::sync::mpsc::SyncSender<Out>, speech: std::sync::mpsc::Sender<String>, done: &AtomicBool) {
    let voice = iyakki_agent::hostvoice::HostVoice::current();
    let mut gfx = Gfx::new(1280, 720);
    let mut last: Vec<u8> = Vec::new();
    let (mut need_full, mut dirty, mut viewing) = (true, true, false);
    // D-CONN-2: a session a resume ticket opened never answers an approval card
    let mut limited = false;
    // protocol version 2: whole pictures, only when the connection has armed us
    let (mut stream, mut armed) = (false, false);
    let (mut last_tick, mut last_render) = (Instant::now(), Instant::now());
    let mut last_cursor = "default";
    loop {
        let wait = Duration::from_millis(33).saturating_sub(last_tick.elapsed()).max(Duration::from_millis(1));
        let mut next = match cmds.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        while let Some(c) = next {
            match c {
                Cmd::App(AppCmd::Open(app, w, h, reply)) => {
                    let _ = reply.send(shell.list_app_open(&app, w, h).map_err(|e| AppRefusal::new(e.code, &e.message)));
                }
                Cmd::App(AppCmd::Input(lines, reply)) => {
                    let _ = reply.send(shell.list_app_input(&lines).map_err(|e| AppRefusal::new(e.code, &e.message)));
                }
                Cmd::App(AppCmd::Close) => {
                    shell.list_app_close();
                }
                Cmd::App(AppCmd::List(dir, reply)) => {
                    let _ = reply.send(shell.client_files_list(&dir).map_err(|e| AppRefusal::new("failed", &e)));
                }
                Cmd::App(AppCmd::Read(path, reply)) => {
                    let _ = reply.send(shell.client_files_read(&path).map_err(|e| AppRefusal::new("failed", &e)));
                }
                Cmd::App(AppCmd::Save(path, bytes, reply)) => {
                    let _ = reply.send(shell.client_files_save(&path, bytes).map_err(|e| AppRefusal::new("failed", &e)));
                }
                Cmd::App(AppCmd::Port(device, scopes, line, reply)) => {
                    let _ = reply.send(shell.client_port_call(&device, &scopes, &line).map_err(|e| AppRefusal::new("failed", &e)));
                }
                Cmd::Limit => limited = true,
                Cmd::In(Input::Raw(r)) => {
                    if let Some(e) = iyakki_shell::webinput::to_event(&r) {
                        if limited {
                            shell.handle_limited(&e);
                        } else {
                            shell.handle(&e);
                        }
                        dirty |= shell.take_stale();
                    }
                }
                Cmd::In(Input::Size(w, h)) => {
                    if (w, h) != (gfx.width(), gfx.height()) {
                        gfx.resize(w, h);
                        last.clear();
                    }
                    need_full = true;
                    dirty = true;
                }
                Cmd::In(Input::Shift(on)) => iyakki_shell::ui::set_shift_held(on),
                Cmd::In(Input::Speech(e)) => voice.event(e),
                // the connection answers these itself; they never reach the shell
                Cmd::In(Input::Hello { .. } | Input::Ack(_) | Input::Quality { .. } | Input::Ping { .. } | Input::Media { .. } | Input::AudioOut(_) | Input::Sink(_)) => {}
                Cmd::In(Input::Rich { kind, bytes }) => take_rich(kind, &bytes),
                Cmd::In(Input::Full) => {
                    need_full = true;
                    dirty = true;
                }
                Cmd::Stream(on) => {
                    stream = on;
                    armed = false;
                    dirty = true;
                }
                Cmd::Arm => armed = stream,
                Cmd::Viewing(v) => {
                    // the page is the person's speaker only while it is connected: it announces what it can do on connecting
                    if v {
                        voice.connect(iyakki_agent::hostvoice::Front::Browser);
                    } else {
                        voice.disconnect();
                    }
                    viewing = v;
                    armed &= v;
                    need_full |= v;
                    dirty |= v;
                }
            }
            next = cmds.try_recv().ok();
        }
        if last_tick.elapsed() >= Duration::from_millis(33) {
            last_tick = Instant::now();
            shell.handle(&Event::Tick);
            // an app with live pictures (the browser's full engine) asks for a redraw on the heartbeat
            dirty |= shell.take_stale();
        }
        for m in voice.take_outgoing() {
            let _ = speech.send(m.encode());
        }
        if shell.session().is_none() {
            break;
        }
        if viewing {
            let c = css_cursor(shell.pointer());
            if c != last_cursor && out.try_send(Out::Cursor(c)).is_ok() {
                last_cursor = c;
            }
            if shell.take_host_paste_request() {
                let _ = out.try_send(Out::ReadClip);
            }
            if let Some((w, h, rgba)) = iyakki_shell::ui::clipboard::take_host_image() {
                if let Some(msg) = rich_image_message(w, h, rgba) {
                    let _ = out.try_send(Out::Rich(msg));
                }
            }
            // a copy with an HTML form goes as the HTML message, which the page writes with its plain text beside it; otherwise as text
            let html = iyakki_shell::ui::clipboard::take_host_html();
            let rich_sent = html.as_deref().and_then(|h| iyakki_agent::browsermedia::BrowserMedia::clip_out(iyakki_agent::browsermedia::ClipKind::Html, h.as_bytes())).map(|m| out.try_send(Out::Rich(m)).is_ok()).unwrap_or(false);
            if let Some(t) = shell.take_host_copy().filter(|_| !rich_sent) {
                if out.try_send(Out::Copy(t)).is_err() {
                    log::debug!("web: a copied text was dropped (the page is slow)");
                }
            }
            if stream {
                if armed && (dirty || last_render.elapsed() >= Duration::from_millis(500)) {
                    dirty = false;
                    last_render = Instant::now();
                    shell.render(&mut gfx);
                    let p = Pixels { w: gfx.width(), h: gfx.height(), rgba: gfx.rgba().to_vec() };
                    if out.try_send(Out::Pixels(p)).is_ok() {
                        armed = false;
                    } else {
                        dirty = true;
                    }
                }
            } else if dirty || last_render.elapsed() >= Duration::from_millis(150) {
                dirty = false;
                last_render = Instant::now();
                shell.render(&mut gfx);
                let (w, h) = (gfx.width() as usize, gfx.height() as usize);
                let rect = if need_full { Some((0, 0, w, h)) } else { changed_rect(&last, gfx.rgba(), w, h) };
                if let Some(rect) = rect {
                    if let Some(f) = encode_region(gfx.rgba(), w, rect) {
                        match out.try_send(Out::Frame(f)) {
                            Ok(()) => {
                                need_full = false;
                                last = gfx.rgba().to_vec();
                            }
                            // the page has not caught up: send everything fresh once it has
                            Err(_) => {
                                need_full = true;
                                dirty = true;
                            }
                        }
                    }
                }
            }
        }
    }
    done.store(true, Ordering::Relaxed);
}

/// A clipboard item from the page into the shell's own clipboard history (on the shell's thread, where that history lives).
fn take_rich(kind: iyakki_agent::browsermedia::ClipKind, bytes: &[u8]) {
    use iyakki_agent::browsermedia::{BrowserMedia, ClipKind};
    use iyakki_shell::ui::clipboard;
    match kind {
        ClipKind::Html => {
            let text: String = BrowserMedia::html_as_text(&String::from_utf8_lossy(bytes)).chars().take(clipboard::MAX_BYTES).collect();
            if !text.is_empty() {
                clipboard::remember(&text);
            }
        }
        ClipKind::Image => {
            if let Ok(pm) = tiny_skia::Pixmap::decode_png(bytes) {
                if pm.width() <= 4096 && pm.height() <= 4096 {
                    let mut rgba = pm.data().to_vec();
                    // the shell keeps straight (not premultiplied) pixels
                    for p in rgba.chunks_exact_mut(4) {
                        let a = p[3] as u32;
                        if a > 0 && a < 255 {
                            for c in &mut p[..3] {
                                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                            }
                        }
                    }
                    clipboard::remember_image(pm.width(), pm.height(), rgba);
                }
            }
        }
    }
}

impl Screen for ShellScreen {
    fn user(&self) -> String {
        self.user.clone()
    }

    fn input(&mut self, i: Input) {
        let _ = self.tx.send(Cmd::In(i));
    }

    fn limit_approvals(&mut self) {
        let _ = self.tx.send(Cmd::Limit);
    }

    fn viewing(&mut self, on: bool) {
        let _ = self.tx.send(Cmd::Viewing(on));
        if !on {
            while self.rx.try_recv().is_ok() {}
        }
    }

    fn take_speech(&mut self) -> Vec<String> {
        let mut v = Vec::new();
        while let Ok(m) = self.speech.try_recv() {
            v.push(m);
        }
        v
    }

    fn set_stream(&mut self, on: bool) {
        let _ = self.tx.send(Cmd::Stream(on));
    }

    fn arm(&mut self) {
        let _ = self.tx.send(Cmd::Arm);
    }

    fn take_pixels(&mut self) -> Option<Pixels> {
        self.pixels.take()
    }

    fn step(&mut self) -> Option<Frame> {
        // wait a moment for the next piece so the server's loop is not a busy one
        match self.rx.recv_timeout(Duration::from_millis(10)) {
            Ok(Out::Frame(f)) => Some(f),
            Ok(Out::Pixels(p)) => {
                self.pixels = Some(p);
                None
            }
            Ok(Out::Copy(t)) => {
                self.copied = Some(t);
                None
            }
            Ok(Out::Cursor(c)) => {
                self.cursor = Some(c);
                None
            }
            Ok(Out::ReadClip) => {
                self.read_clip = true;
                None
            }
            Ok(Out::Rich(m)) => {
                self.rich = Some(m);
                None
            }
            Err(_) => None,
        }
    }

    fn take_copy(&mut self) -> Option<String> {
        self.copied.take()
    }

    fn take_cursor(&mut self) -> Option<&'static str> {
        self.cursor.take()
    }

    fn take_clip_request(&mut self) -> bool {
        std::mem::take(&mut self.read_clip)
    }

    fn media(&self) -> Option<Arc<iyakki_agent::browsermedia::BrowserMedia>> {
        Some(self.media.clone())
    }

    fn take_rich_copy(&mut self) -> Option<Vec<u8>> {
        self.rich.take()
    }

    fn app_open(&mut self, app: &str, w: u32, h: u32) -> Result<String, AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::Open(app.into(), w, h, tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn app_input(&mut self, lines: &str) -> Result<(String, bool), AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::Input(lines.into(), tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn app_close(&mut self) {
        let _ = self.tx.send(Cmd::App(AppCmd::Close));
    }

    fn files_list(&mut self, dir: &str) -> Result<iyakki_core_api::Listing, AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::List(dir.into(), tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn files_read(&mut self, path: &str) -> Result<Vec<u8>, AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::Read(path.into(), tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn files_save(&mut self, path: &str, bytes: Vec<u8>) -> Result<String, AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::Save(path.into(), bytes, tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn port_call(&mut self, device: &str, scopes: &str, line: &str) -> Result<String, AppRefusal> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::App(AppCmd::Port(device.into(), scopes.into(), line.into(), tx))).map_err(|_| AppRefusal::new("failed", "the shell is gone"))?;
        rx.recv_timeout(APP_WAIT).unwrap_or_else(|_| Err(AppRefusal::new("failed", "the shell did not answer in time")))
    }

    fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_and_html_from_the_page_reach_the_clipboard_history_and_pictures_go_back_as_png() {
        use iyakki_agent::browsermedia::{ClipKind, OUT_CLIP_IMAGE};
        use iyakki_shell::ui::clipboard;
        let png = tiny_skia::Pixmap::from_vec(vec![10, 20, 30, 255, 40, 50, 60, 255], tiny_skia::IntSize::from_wh(2, 1).unwrap()).unwrap().encode_png().unwrap();
        clipboard::clear();
        take_rich(ClipKind::Image, &png);
        assert_eq!(clipboard::latest_image(), Some((2, 1, vec![10, 20, 30, 255, 40, 50, 60, 255])));
        assert!(clipboard::take_host_image().is_none(), "a picture from the page is not sent back to it");
        take_rich(ClipKind::Image, b"\x89PNG garbage");
        take_rich(ClipKind::Html, b"<p>Hello <b>there</b></p>");
        assert_eq!(clipboard::latest().as_deref(), Some("Hello there"));
        clipboard::copy_image(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]);
        let (w, h, rgba) = clipboard::take_host_image().expect("a picture copied in the shell");
        let m = rich_image_message(w, h, rgba).expect("message");
        assert_eq!(m[0], OUT_CLIP_IMAGE);
        assert_eq!(&m[1..9], b"\x89PNG\r\n\x1a\n");
        assert!(rich_image_message(0, 0, vec![]).is_none());
    }
}
