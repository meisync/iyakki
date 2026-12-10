//! The screen of a person as something a browser can look at, and the gate that signs them in: the two traits `iyakki-remote` talks to
//! ([`Screen`], [`Gate`]), the picture types and helpers, and what every gate shares.
//!
//! Who draws the picture is a choice of the core (REMOTE-CLIENT-MODES-PLAN.md section 4): [`crate::uiscreen`] asks the supervised program `iyakki-ui`
//! over the UI socket (the image; no shell in this crate), `crate::shellscreen` builds a shell inside this process (only with the cargo feature
//! `inprocess-shell`: a dev build and the QEMU harness).

use crate::input::Input;
use iyakki_accounts::AccountError;
use iyakki_shellenv::ShellEnv;
use std::sync::Arc;

#[cfg(feature = "inprocess-shell")]
pub use crate::shellscreen::{AutoGate, ShellGate, ShellScreen};

/// The gate the core's browser front end uses (`iyakki.web`, the Remote access switch in Settings). In the image's feature set: the gate that asks the
/// supervised program `iyakki-ui` to draw each tab ([`crate::uiscreen::UiGate`], over the process-wide broker of `iyakki-websession`), and no shell
/// is linked. With the feature `inprocess-shell` (a dev build): the program when it is running, else a shell inside this process, so a dev machine
/// that runs the shell as a thread of the core still serves its browser tabs.
pub fn default_gate(env: ShellEnv, dir: &std::path::Path) -> Arc<dyn Gate> {
    let broker = iyakki_websession::global();
    #[cfg(feature = "inprocess-shell")]
    {
        Arc::new(AutoGate::with_key_store(env, dir, broker))
    }
    #[cfg(not(feature = "inprocess-shell"))]
    {
        Arc::new(crate::uiscreen::UiGate::with_key_store(env, dir, broker))
    }
}
/// A piece of the picture, as a PNG, and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub png: Vec<u8>,
}

impl Frame {
    /// The message sent to the page: four little-endian u16 (x, y, width, height) and then the PNG.
    pub fn to_message(&self) -> Vec<u8> {
        let mut m = Vec::with_capacity(8 + self.png.len());
        for v in [self.x, self.y, self.w, self.h] {
            m.extend_from_slice(&(v as u16).to_le_bytes());
        }
        m.extend_from_slice(&self.png);
        m
    }
}

/// The whole picture, as RGBA (protocol version 2 codes the difference to what the page has itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// What the web server needs from a person's screen (a fake one stands in for it in the server's tests).
pub trait Screen: Send {
    fn user(&self) -> String;
    fn input(&mut self, i: Input);
    /// D-CONN-2: this session was opened by a resume ticket (a kept sign-in, no password typed): from now on its keys and clicks never answer an
    /// approval or power card or a hard ask (they are dropped while one is up, with the words in `resume::NO_APPROVALS_SENTENCE`). The default does
    /// nothing, for a screen that draws no such card.
    fn limit_approvals(&mut self) {}
    /// Someone is (or no longer is) looking: the picture is only drawn and sent while they are.
    fn viewing(&mut self, on: bool);
    /// Do whatever is due (the shell's tick, drawing) and return the part of the picture that changed.
    fn step(&mut self) -> Option<Frame>;
    /// Text the person copied inside IYAKKI, for the page to put on their clipboard.
    fn take_copy(&mut self) -> Option<String>;
    /// True once when the shell wants the text on the person's clipboard (the context menu's Paste, the clipboard history).
    fn take_clip_request(&mut self) -> bool {
        false
    }
    /// Messages for the page's speech synthesis (browser voice), JSON text, oldest first.
    fn take_speech(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The mouse pointer's CSS name when it changed since last asked (`pointer`, `text`, `default`...).
    fn take_cursor(&mut self) -> Option<&'static str> {
        None
    }
    /// Protocol version 2: from now on deliver whole pictures through [`Screen::take_pixels`] (and nothing through
    /// [`Screen::step`]), or go back to PNG pieces.
    fn set_stream(&mut self, _on: bool) {}
    /// Protocol version 2: the connection can take a picture now. It is delivered as soon as something changed (or after a
    /// moment of stillness), once per call; nothing is produced or queued without it.
    fn arm(&mut self) {}
    fn take_pixels(&mut self) -> Option<Pixels> {
        None
    }
    /// The browser hardware of this person (clipboard items, sound, microphone, camera), when the screen has any.
    fn media(&self) -> Option<Arc<iyakki_agent::browsermedia::BrowserMedia>> {
        None
    }
    /// A clipboard item (PNG or HTML) for the page to put on the browser's clipboard: a binary message, already tagged.
    fn take_rich_copy(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// Display-list mode (F-SDK-29): open an SDK app of this person's shell at a pane of `w` by `h` logical units and answer its first frame
    /// as display list text. The default refuses: a screen that is only a picture has no apps of its own.
    fn app_open(&mut self, _app: &str, _w: u32, _h: u32) -> Result<String, AppRefusal> {
        Err(AppRefusal::unsupported())
    }
    /// Display-list mode: apply a batch of the SDK's input lines to the open app; the next frame and whether the person left the app.
    fn app_input(&mut self, _lines: &str) -> Result<(String, bool), AppRefusal> {
        Err(AppRefusal::unsupported())
    }
    /// Display-list mode: close the open app (nothing when none is open).
    fn app_close(&mut self) {}
    /// File transfer (F-CLIENT-01): a folder of this person's home, through the core's files facet. The default refuses: a screen with no core has
    /// no files.
    fn files_list(&mut self, _dir: &str) -> Result<iyakki_core_api::Listing, AppRefusal> {
        Err(AppRefusal::unsupported())
    }
    /// File transfer: the bytes of one file of the home (at most `MAX_UPLOAD`).
    fn files_read(&mut self, _path: &str) -> Result<Vec<u8>, AppRefusal> {
        Err(AppRefusal::unsupported())
    }
    /// File transfer: save `bytes` as `path` in the home, through the core's change and its approval book (the person already said yes on the
    /// machine's card, which is the answer). Returns the sentence the core gives.
    fn files_save(&mut self, _path: &str, _bytes: Vec<u8>) -> Result<String, AppRefusal> {
        Err(AppRefusal::unsupported())
    }
    /// The Mobile view (F-MOB-48): answer one port call of an SDK app that runs on the client device `device`, which holds the scope words
    /// `scopes` (the session read them from the broker; never empty here). The screen checks the call's own scope, asks the core as this
    /// person and audits by names only; the answer is the Mobile view's answer text. The default refuses: a screen with no core answers no calls.
    fn port_call(&mut self, _device: &str, _scopes: &str, _line: &str) -> Result<String, AppRefusal> {
        Err(AppRefusal::new("unsupported", "this screen answers no calls of the Mobile view"))
    }
    /// The person signed out.
    fn finished(&self) -> bool;
}

/// Why a display-list request was refused: the stable word of the client protocol's `app_err` and a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRefusal {
    pub code: String,
    pub message: String,
}

impl AppRefusal {
    pub fn new(code: &str, message: &str) -> AppRefusal {
        AppRefusal { code: code.into(), message: message.into() }
    }
    pub fn unsupported() -> AppRefusal {
        AppRefusal::new("unsupported", "this screen has no apps to show in a client")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoginError {
    /// Wrong name or password (one answer for both).
    Invalid,
    /// Too many wrong tries; seconds to wait.
    Throttled(u64),
    Other(String),
}

/// A sign-in whose password the core has accepted (the throttling and the audit lines are done) and whose screen is not opened yet (F-SDK-1753): the
/// server decides the mode first, so a sign-in that is served the frame never opens a screen session in the program `iyakki-ui` (it would stay idle and
/// count toward the two a person may have).
pub trait PendingLogin: Send {
    /// The account that signed in.
    fn user(&self) -> String;
    /// Open the person's screen (the pixel mode).
    fn open(self: Box<Self>) -> Result<Box<dyn Screen>, LoginError>;
    /// The session of a person who is served something else (the frame): a screen that draws nothing and asks nothing of the program.
    fn idle(self: Box<Self>) -> Box<dyn Screen> {
        let user = self.user();
        Box::new(IdleScreen::new(&user))
    }
}

/// A [`PendingLogin`] of a gate that opens the screen at the password check (the default, and the in-process shell): `open` hands it over, `idle` drops it.
struct OpenedLogin(Box<dyn Screen>);

impl PendingLogin for OpenedLogin {
    fn user(&self) -> String {
        self.0.user()
    }
    fn open(self: Box<Self>) -> Result<Box<dyn Screen>, LoginError> {
        Ok(self.0)
    }
}

/// The screen of a session that is served the frame or the person's own browser: it holds the session (the cookie, the CSRF value, the person's name) and
/// draws nothing; no program, no framebuffer and no memory buffer is behind it.
pub struct IdleScreen {
    user: String,
}

impl IdleScreen {
    pub fn new(user: &str) -> IdleScreen {
        IdleScreen { user: user.to_string() }
    }
}

impl Screen for IdleScreen {
    fn user(&self) -> String {
        self.user.clone()
    }
    fn input(&mut self, _i: Input) {}
    fn viewing(&mut self, _on: bool) {}
    fn step(&mut self) -> Option<Frame> {
        None
    }
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    fn finished(&self) -> bool {
        false
    }
}

/// Checks a person's name and password and hands over their screen.
pub trait Gate: Send + Sync {
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError>;

    /// The password check alone (F-SDK-1753): the screen is opened later, by [`PendingLogin::open`], or never ([`PendingLogin::idle`]). The default is for a
    /// gate that cannot tell the two apart: it signs in as [`Gate::login`] does and keeps the screen it opened.
    fn begin_login(&self, user: &str, password: &str) -> Result<Box<dyn PendingLogin>, LoginError> {
        Ok(Box::new(OpenedLogin(self.login(user, password)?)))
    }

    /// What the account's credentials are right now (KI-3983): a session opened under one stamp ends when the stamp changes (a new password) or the
    /// account is gone. The default cannot tell, so sessions of such a gate only end by the idle and absolute limits.
    fn credential_stamp(&self, _user: &str) -> crate::session::Stamp {
        crate::session::Stamp::Unknown
    }

    /// Open `user`'s own vault with the typed password, on a session that holds none (a resumed one): the same password check and throttling as the
    /// sign-in, then the core's own unlock call. The default cannot, and says so.
    fn unlock_vault(&self, _user: &str, _password: &str) -> Result<(), LoginError> {
        Err(LoginError::Other("unsupported".into()))
    }

    /// Whether `user`'s own vault is open right now, opened by ANY session of that person (at the computer, on another client, or by a password
    /// sign-in on a phone). A session that was resumed without the password may use the vault for as long as this stays true (D-KEPT-SIGNIN-VAULT-1).
    /// `None`: this gate cannot tell (then nothing is refused for it).
    fn vault_unlocked(&self, _user: &str) -> Option<bool> {
        None
    }

    /// Device sign-in (`devicekeys.rs`): the Ed25519 public keys enrolled for `user` (none: unknown account, or no key). The default has none.
    fn device_keys(&self, _user: &str) -> Vec<[u8; 32]> {
        Vec::new()
    }

    /// The screen of `user` after their device key was verified. The default refuses.
    fn login_key(&self, _user: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Other("sign-in with a device key is not set up here".into()))
    }

    /// Enrol a public key (an `ssh-ed25519` line or hex) for the signed-in `user`; returns its fingerprint.
    fn enroll_device_key(&self, _user: &str, _key: &str) -> Result<String, String> {
        Err("device keys are not set up here".into())
    }

    /// Revoke one of `user`'s keys by fingerprint. True when there was one.
    fn revoke_device_key(&self, _user: &str, _fingerprint: &str) -> Result<bool, String> {
        Err("device keys are not set up here".into())
    }

    /// The fingerprints of `user`'s enrolled keys.
    fn list_device_keys(&self, _user: &str) -> Vec<String> {
        Vec::new()
    }

    /// Where the sign-in nonces are remembered across restarts (none: in memory only).
    fn replay_file(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The experimental session endpoint for clients (`/client/ws`, `/connect`). The default has none: both routes are 404.
    fn client_endpoint(&self) -> Option<&crate::clientsession::ClientEndpoint> {
        None
    }

    /// The pages a browser loads to subscribe to Web Push (`/push/sw.js`, `/push/subscribe`), answered on this same server over TLS only.
    /// The default has none (404); the shell's gate gives them, and they stay dark until an administrator has set the public name.
    fn push_pages(&self) -> Option<std::sync::Arc<iyakki_agent::webpush_page::PushPages>> {
        None
    }

    /// The web service's API (`/api/v1/...`) for the page at `/ui/`, answered on this same server. The default has none (404).
    fn api(&self) -> Option<&iyakki_agent::webservice::embed::Embedded> {
        None
    }

    /// The remote client mode picker (`/modes`, the sign-in answer, the fallback banner). The default has none: `/modes` answers 404 and a sign-in
    /// carries no mode.
    fn modes(&self) -> Option<Arc<iyakki_shared::remotemodes::ModeBook>> {
        None
    }

    /// Mode 1, the frame (`/frame/`). The default has none: every `/frame` path answers 404.
    fn frames(&self) -> Option<Arc<iyakki_remoteframe::RemoteFrame>> {
        None
    }

    /// The machine's data folder, for the route that serves the connect program when an administrator put it there.
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The five facts a computer says about itself to `GET /.well-known/iyakki` (F-MOB-60): its name, the SHA-256 of its certificate and whether client
    /// connections are on. The default reads the certificate in the data folder; a gate with no data folder answers nothing (the route is 404).
    fn discovery(&self) -> Option<Discovery> {
        let dir = self.data_dir()?;
        let fingerprint = iyakki_agent::devmode::cert_fingerprint(&dir)?.replace(':', "").to_ascii_lowercase();
        let name = iyakki_agent::avaddon::machine_name();
        Some(Discovery { name: if name.is_empty() { "iyakki".into() } else { name }, fingerprint, clients: self.client_endpoint().is_some_and(|e| e.enabled()) })
    }
}

/// What the discovery route says: no user, no address, no secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub name: String,
    /// 64 lower-case hex digits.
    pub fingerprint: String,
    pub clients: bool,
}

/// What a client's calls do in the machine: the person must still be an account of this machine (the role rules grow with the catalogue),
/// and an allowed call returns nothing yet (the capabilities are served by their own services as they join the broker).
pub(crate) struct AccountCalls(pub ShellEnv);

impl crate::clientsession::CallHandler for AccountCalls {
    fn role_allows(&self, person: &str, _capability: &str) -> bool {
        let mut store = self.0.store.lock().unwrap_or_else(|e| e.into_inner());
        store.refresh();
        store.get(person).is_some()
    }
    fn perform(&self, _person: &str, _capability: &str, _unit: Option<&str>) -> Result<String, String> {
        Ok(String::new())
    }
}

/// What both gates (the in-process shell's and the program `iyakki-ui`'s) share: the accounts of the machine, device keys, the web service's API, the
/// session endpoint for clients and the audit lines of a sign-in. Neither names a shell.
pub(crate) struct GateCommon {
    pub env: ShellEnv,
    pub keys: Option<Arc<crate::devicekeys::DeviceKeys>>,
    pub api: Option<iyakki_agent::webservice::embed::Embedded>,
    pub client: Option<crate::clientsession::ClientEndpoint>,
    pub modes: Option<Arc<iyakki_shared::remotemodes::ModeBook>>,
    pub frames: Option<Arc<iyakki_remoteframe::RemoteFrame>>,
}

impl GateCommon {
    pub fn new(env: ShellEnv) -> GateCommon {
        let api = crate::api::embedded(&env);
        GateCommon { env, keys: None, api, client: None, modes: None, frames: None }
    }

    /// Device keys kept in `<dir>/device-keys` (a damaged file is moved aside and said in the log, never overwritten), so the web front end signs in
    /// with a key from the first start. `cameras` is the machine's camera feed for the client endpoint, when the caller has one.
    pub fn with_key_store(env: ShellEnv, dir: &std::path::Path, cameras: Option<Arc<dyn iyakki_shared::clientmedia::CameraFeed>>) -> GateCommon {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut gate = GateCommon::new(env);
        gate.client = Some(gate.client_endpoint_for(dir, cameras));
        // mode 1 and the picker (experimental): the frame fetches through the machine's own web access, judged by the administrator's host list
        let frames = Arc::new(iyakki_remoteframe::RemoteFrame::new(gate.env.web.clone(), Arc::new(crate::frameenv::CoreFrameEnv::new(dir, gate.env.audit.clone()).with_downloads({
            let data = dir.to_path_buf();
            Arc::new(move |who: &str| iyakki_agent::scope::home_root_for_writes(who, &data))
        }))));
        iyakki_remoteframe::install(frames.clone());
        gate.frames = Some(frames);
        gate.modes = Some(crate::modes::book(&gate.env, dir, true));
        match crate::devicekeys::DeviceKeys::open_or_aside(dir.join("device-keys"), now) {
            Ok((keys, aside)) => {
                if let Some(a) = aside {
                    log::warn!("web: the device key file was not understood and was moved to {}; enrol the keys again", a.display());
                }
                gate.keys = Some(Arc::new(keys));
            }
            Err(e) => log::warn!("web: device keys are off: {e}"),
        }
        gate
    }

    /// The session endpoint for clients, kept in `<dir>/client`. It answers only while Settings has switched it on.
    fn client_endpoint_for(&self, dir: &std::path::Path, cameras: Option<Arc<dyn iyakki_shared::clientmedia::CameraFeed>>) -> crate::clientsession::ClientEndpoint {
        // the media half (sound, clipboard, the client's own devices), EXPERIMENTAL: a hard ask opens the approval card for the person the device is
        // signed in as (`DeviceCard`; no answer in time is a refusal), the machine's cameras come from the feed the caller gives, and the sound goes to
        // a client only for the person the machine's sound belongs to (set when someone signs in)
        let card: Arc<dyn iyakki_agent::accessbroker::broker::CardAsk> = Arc::new(iyakki_agent::clientmedia::DeviceCard::new(iyakki_agent::services::Services::from_handle(&self.env.services)));
        let mut host = iyakki_agent::clientmedia::MediaHost::shared(Some(card));
        if let Some(feed) = cameras {
            host = host.with_cameras(feed);
        }
        let media = Arc::new(host);
        let (broker, _log) = iyakki_agent::accessbroker::local(dir, Some(media.card()));
        let audit = self.env.audit.clone();
        // the person's choice of how sound reaches clients (chat tool `client_sound_mode`) holds from the start
        iyakki_agent::clientmedia::audio_routes().set_per_person(iyakki_agent::clientlink::sound_per_person(dir));
        let ep = crate::clientsession::ClientEndpoint::new(dir, broker, Arc::new(AccountCalls(self.env.share())), Arc::new(move |user: &str, action: &str, detail: &str| audit.record(user, action, detail))).with_media(media);
        // a cloud tenant's pod names its tenant: the endpoint then keeps to it (D-CLIENT-TENANT)
        match std::env::var(iyakki_agent::cloudvaultlink::ENV_TENANT) {
            Ok(t) if !t.trim().is_empty() => ep.with_tenant(t.trim()),
            _ => ep,
        }
    }

    pub fn replay_file(&self) -> Option<std::path::PathBuf> {
        self.keys.as_ref().and_then(|k| k.path()).map(|p| p.with_file_name("device-keys.replay"))
    }

    pub fn push_pages(&self) -> Option<Arc<iyakki_agent::webpush_page::PushPages>> {
        Some(iyakki_agent::webpush_page::PushPages::shared(self.env.services.dir()))
    }

    pub fn vault_unlocked(&self, user: &str) -> bool {
        iyakki_agent::services::Services::from_handle(&self.env.services).user_vault_unlocked(user)
    }

    pub fn device_keys(&self, user: &str) -> Vec<[u8; 32]> {
        self.keys.as_ref().map(|k| k.keys_of(user)).unwrap_or_default()
    }

    /// The account a verified device key signs in (an account removed since the key was enrolled has no sign-in: the same answer as a wrong key).
    pub fn key_session(&self, user: &str) -> Result<iyakki_accounts::Session, LoginError> {
        let session = {
            let mut store = self.env.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            store.refresh();
            let u = store.get(user).ok_or(LoginError::Invalid)?;
            iyakki_accounts::Session { user: u.name.clone(), role: u.role, policy: u.policy() }
        };
        self.env.audit.record(&session.user, "login.web.key", session.role.name());
        Ok(session)
    }

    /// The account a name and password sign in, with the audit lines of the web sign-in.
    pub fn password_session(&self, user: &str, password: &str) -> Result<iyakki_accounts::Session, LoginError> {
        let mut store = self.env.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        store.refresh();
        if store.is_empty() {
            return Err(LoginError::Other("This machine has no accounts yet. On the machine run: iyakki user add NAME --role admin".into()));
        }
        let r = store.authenticate(user.trim(), password);
        drop(store);
        match r {
            Ok(session) => {
                self.env.audit.record(&session.user, "login.web", session.role.name());
                Ok(session)
            }
            Err(AccountError::Throttled(s)) => Err(LoginError::Throttled(s)),
            Err(AccountError::InvalidCredentials) => {
                let shown: String = user.chars().filter(|c| c.is_ascii_graphic()).take(32).collect();
                self.env.audit.record("-", "login.failed", &format!("web {shown}"));
                Err(LoginError::Invalid)
            }
            Err(e) => Err(LoginError::Other(e.to_string())),
        }
    }

    /// The password is checked as a sign-in is (throttled, audited by name), then the person's own vault is opened by the core's unlock call.
    pub fn unlock_vault(&self, user: &str, password: &str) -> Result<(), LoginError> {
        let session = self.password_session(user, password)?;
        if session.user != user.trim() {
            return Err(LoginError::Invalid);
        }
        match self.env.services.unlock_user_vault(&session.user, password) {
            Ok(()) => {
                self.env.audit.record(&session.user, "vault.unlock.web", "");
                Ok(())
            }
            Err(e) => Err(LoginError::Other(e)),
        }
    }

    /// The stamp of an account: a digest of its password hash (never the hash itself), or `Gone`.
    pub fn credential_stamp(&self, user: &str) -> crate::session::Stamp {
        let mut store = self.env.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        store.refresh();
        match store.get(user) {
            None => crate::session::Stamp::Gone,
            Some(u) => crate::session::Stamp::Is({ use sha2::{Digest, Sha256}; Sha256::digest(u.hash.as_bytes()).iter().map(|b| format!("{b:02x}")).collect() }),
        }
    }

    pub fn enroll_device_key(&self, user: &str, key: &str) -> Result<String, String> {
        let keys = self.keys.as_ref().ok_or("device keys are not set up here")?;
        let fp = keys.enroll(user, key)?;
        self.env.audit.record(user, "devicekey.enroll", &fp);
        Ok(fp)
    }

    pub fn revoke_device_key(&self, user: &str, fp: &str) -> Result<bool, String> {
        let keys = self.keys.as_ref().ok_or("device keys are not set up here")?;
        let r = keys.revoke(user, fp)?;
        if r {
            self.env.audit.record(user, "devicekey.revoke", fp);
        }
        Ok(r)
    }

    pub fn list_device_keys(&self, user: &str) -> Vec<String> {
        self.keys.as_ref().map(|k| k.fingerprints(user)).unwrap_or_default()
    }
}

/// The tenant switch for browser media: only an explicit `allow` turns it on; unset, empty or unknown text is deny.
pub(crate) fn tenant_media_policy(setting: Option<&str>) -> iyakki_sec::media::MediaPolicy {
    iyakki_sec::media::MediaPolicy::from_setting(setting)
}


/// A picture the shell copied, as the tagged PNG message for the page (`None` when it is not a sane picture or too big).
pub fn rich_image_message(w: u32, h: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let mut data = rgba;
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    let png = tiny_skia::Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(w, h)?)?.encode_png().ok()?;
    iyakki_agent::browsermedia::BrowserMedia::clip_out(iyakki_agent::browsermedia::ClipKind::Image, &png)
}

pub use iyakki_websession::frame::changed_rect;

pub fn encode_region(data: &[u8], w: usize, rect: (usize, usize, usize, usize)) -> Option<Frame> {
    let (x, y, rw, rh) = rect;
    let mut part = Vec::with_capacity(rw * rh * 4);
    for row in y..y + rh {
        part.extend_from_slice(&data[(row * w + x) * 4..(row * w + x + rw) * 4]);
    }
    let pm = tiny_skia::Pixmap::from_vec(part, tiny_skia::IntSize::from_wh(rw as u32, rh as u32)?)?;
    Some(Frame { x: x as u32, y: y as u32, w: rw as u32, h: rh as u32, png: pm.encode_png().ok()? })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_media_is_denied_unless_the_setting_says_allow() {
        use iyakki_sec::media::Device;
        use iyakki_sec::policy::Role;
        for setting in [None, Some(""), Some("deny"), Some("yes"), Some("ALLOW?")] {
            let p = tenant_media_policy(setting);
            for d in Device::ALL {
                assert!(!p.allows("alice", Role::Admin, d), "{setting:?} must deny {d:?}");
            }
        }
        assert!(tenant_media_policy(Some(" allow ")).allows("alice", Role::Admin, Device::Mic));
    }


    #[test]
    fn a_region_is_cut_out_and_encoded_as_png() {
        let (w, h) = (6usize, 4usize);
        let mut d = vec![0u8; w * h * 4];
        for i in 0..w * h {
            d[i * 4 + 3] = 255;
            d[i * 4] = (i * 9) as u8;
        }
        let f = encode_region(&d, w, (1, 1, 3, 2)).expect("frame");
        assert_eq!((f.x, f.y, f.w, f.h), (1, 1, 3, 2));
        assert_eq!(&f.png[..8], b"\x89PNG\r\n\x1a\n");
        let msg = f.to_message();
        assert_eq!(&msg[..8], &[1, 0, 1, 0, 3, 0, 2, 0]);
        assert_eq!(&msg[8..], &f.png[..]);
    }
}
