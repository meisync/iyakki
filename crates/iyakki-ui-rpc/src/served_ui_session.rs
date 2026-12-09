//! The media player and the embedded browser of SDK apps, served over the core's socket (F-SDK-723 part 2, D-SPLIT-10-FACETS): the `Core` facets
//! `media` and `browser` as the objects `CoreMedia` and `CoreBrowser`.
//!
//! * Who: every call names the account as argument 0, and the gate of `served_login` holds it to the one signed in on the connection
//!   (`served_auth::RULES`). A session id of another person is refused by the core like an unknown one (the facets' own rule), so a program
//!   cannot reach a session it did not open as that person.
//! * What the core judges: the address, the known-bad list, the person's tenant policy, the switch of the person, the approval of a stream (the
//!   core asks on the person's screen; `decide` answers it), the limits on sessions and sizes. The program only draws what it is handed: the
//!   page as a display list, the picture as pixels.
//! * Audit: switching the facet, opening and closing a session, a navigation (its kind, never the address text), an answer to a prompt or an
//!   approval are lines of the core's audit log with the person, by names and kinds. Never an address, a page or a frame.
//! * Sizes: a frame crosses as a download when it is bigger than a line (`Rpc::call` spools it); the pixels travel as base64 text.

use std::sync::Arc;

use iyakki_core_api::browsersession::{BrowserResult, FindState, Frame, Input, Navigate, OpenSpec, PageState, Prompt, SessionId};
use iyakki_core_api::media::{MediaEntry, MediaEvent, MediaFrame, MediaSession, MediaSpec};
use iyakki_core_api::{BrowserError, BrowserSessions, Core, Media};
use iyakki_shared::b64::{b64_decode, base64_encode};
use iyakki_shared::gitkeys::AuditFn;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_ui_state::Link;
use crate::{de, ser, Obj, Registry, Rpc};

fn word(ok: bool) -> &'static str {
    if ok {
        "done"
    } else {
        "refused"
    }
}

// ---------------------------------------------------------------------------------------------------------------- media

/// The wire form of a picture: the pixels as base64 text.
#[derive(Serialize, Deserialize)]
struct WFrame {
    seq: u64,
    pts_ms: u64,
    width: u32,
    height: u32,
    rgba: String,
}

/// The core's media player as the object `CoreMedia`; `audit` gets a line for each switch, open and answer.
pub fn serve_core_media(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(MediaObj { core, audit }))
}

struct MediaObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for MediaObj {
    fn iface(&self) -> &'static str {
        "CoreMedia"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let m = self.core.media();
        let log = |what: &str, user: &str, detail: String, ok: bool| (self.audit)(what, &format!("{user} {detail} via the UI program: {}", word(ok)));
        match method {
            "enabled" => de::<(String,)>(a).and_then(|(u,)| ser(&m.enabled(&u))),
            "set_enabled" => de::<(String, bool)>(a).and_then(|(u, on)| {
                let r = m.set_enabled(&u, on);
                log("media.enabled", &u, if on { "on".into() } else { "off".into() }, r.is_ok());
                ser(&r)
            }),
            "open_sessions" => de::<(String,)>(a).and_then(|(u,)| ser(&m.open_sessions(&u))),
            "list_home" => de::<(String,)>(a).and_then(|(u,)| ser(&m.list_home(&u))),
            "open" => de::<(String, String, MediaSpec)>(a).and_then(|(u, app, spec)| {
                let r = iyakki_core_api::media::check_spec(&app, &spec).and_then(|_| m.open(&u, &app, &spec));
                log("media.open", &u, format!("{app} {}", spec.source.audit_kind()), r.is_ok());
                ser(&r)
            }),
            "decide" => de::<(String, String, bool)>(a).and_then(|(u, s, allow)| {
                let r = m.decide(&u, &s, allow);
                log("media.decide", &u, format!("{s} {}", if allow { "yes" } else { "no" }), r.is_ok());
                ser(&r)
            }),
            "play" => de::<(String, String)>(a).and_then(|(u, s)| ser(&m.play(&u, &s))),
            "pause" => de::<(String, String)>(a).and_then(|(u, s)| ser(&m.pause(&u, &s))),
            "seek" => de::<(String, String, u64)>(a).and_then(|(u, s, ms)| ser(&m.seek(&u, &s, ms))),
            "set_rate" => de::<(String, String, u32)>(a).and_then(|(u, s, p)| ser(&iyakki_core_api::media::check_rate(p).and_then(|_| m.set_rate(&u, &s, p)))),
            "set_volume" => de::<(String, String, u32)>(a).and_then(|(u, s, p)| ser(&iyakki_core_api::media::check_volume(p).and_then(|_| m.set_volume(&u, &s, p)))),
            "set_mute" => de::<(String, String, bool)>(a).and_then(|(u, s, mute)| ser(&m.set_mute(&u, &s, mute))),
            "select_track" => de::<(String, String, u32)>(a).and_then(|(u, s, t)| ser(&m.select_track(&u, &s, t))),
            "poll" => de::<(String, String)>(a).and_then(|(u, s)| ser(&m.poll(&u, &s))),
            "frame" => de::<(String, String, u64)>(a).and_then(|(u, s, after)| {
                ser(&m.frame(&u, &s, after).map(|f| f.map(|f| WFrame { seq: f.seq, pts_ms: f.pts_ms, width: f.width, height: f.height, rgba: base64_encode(&f.rgba) })))
            }),
            "close" => de::<(String, String)>(a).and_then(|(u, s)| {
                m.close(&u, &s);
                log("media.close", &u, s, true);
                ser(&())
            }),
            other => Err(format!("CoreMedia has no call {other}")),
        }
    }
}

/// `Media` over the connection. A core that does not answer has no player: nothing is enabled, an open is refused with the reason.
pub struct RemoteMedia(Link);

/// The UI's end of a served `CoreMedia`.
pub fn remote_media(rpc: &Rpc, obj: u64) -> Arc<RemoteMedia> {
    Arc::new(RemoteMedia(Link { rpc: rpc.clone(), obj }))
}

impl RemoteMedia {
    fn res<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CoreMedia", m, args)?
    }
}

impl Media for RemoteMedia {
    fn enabled(&self, user: &str) -> bool {
        self.0.ask::<bool>("CoreMedia", "enabled", json!([user])).unwrap_or(false)
    }
    fn set_enabled(&self, user: &str, on: bool) -> Result<(), String> {
        self.res("set_enabled", json!([user, on]))
    }
    fn open_sessions(&self, user: &str) -> usize {
        self.0.ask::<usize>("CoreMedia", "open_sessions", json!([user])).unwrap_or(0)
    }
    fn list_home(&self, user: &str) -> Vec<MediaEntry> {
        self.0.ask::<Vec<MediaEntry>>("CoreMedia", "list_home", json!([user])).unwrap_or_default()
    }
    fn open(&self, user: &str, app: &str, spec: &MediaSpec) -> Result<MediaSession, String> {
        iyakki_core_api::media::check_spec(app, spec)?;
        self.res("open", json!([user, app, spec]))
    }
    fn decide(&self, user: &str, session: &str, allow: bool) -> Result<(), String> {
        self.res("decide", json!([user, session, allow]))
    }
    fn play(&self, user: &str, session: &str) -> Result<(), String> {
        self.res("play", json!([user, session]))
    }
    fn pause(&self, user: &str, session: &str) -> Result<(), String> {
        self.res("pause", json!([user, session]))
    }
    fn seek(&self, user: &str, session: &str, ms: u64) -> Result<(), String> {
        self.res("seek", json!([user, session, ms]))
    }
    fn set_rate(&self, user: &str, session: &str, permille: u32) -> Result<(), String> {
        self.res("set_rate", json!([user, session, permille]))
    }
    fn set_volume(&self, user: &str, session: &str, percent: u32) -> Result<(), String> {
        self.res("set_volume", json!([user, session, percent]))
    }
    fn set_mute(&self, user: &str, session: &str, mute: bool) -> Result<(), String> {
        self.res("set_mute", json!([user, session, mute]))
    }
    fn select_track(&self, user: &str, session: &str, track: u32) -> Result<(), String> {
        self.res("select_track", json!([user, session, track]))
    }
    fn poll(&self, user: &str, session: &str) -> Vec<MediaEvent> {
        self.0.ask::<Vec<MediaEvent>>("CoreMedia", "poll", json!([user, session])).unwrap_or_default()
    }
    fn frame(&self, user: &str, session: &str, after: u64) -> Result<Option<MediaFrame>, String> {
        let f: Option<WFrame> = self.res("frame", json!([user, session, after]))?;
        match f {
            None => Ok(None),
            Some(f) => {
                let px = b64_decode(&f.rgba).ok_or_else(|| "the core sent a picture that is not valid base64".to_string())?;
                if px.len() as u64 != u64::from(f.width) * u64::from(f.height) * 4 || u64::from(f.width) * u64::from(f.height) > u64::from(iyakki_core_api::media::MAX_FRAME_PIXELS) {
                    return Err("the core sent a picture whose size does not fit its pixels".into());
                }
                Ok(Some(MediaFrame { seq: f.seq, pts_ms: f.pts_ms, width: f.width, height: f.height, rgba: Arc::new(px) }))
            }
        }
    }
    fn close(&self, user: &str, session: &str) {
        let _ = self.0.ask::<()>("CoreMedia", "close", json!([user, session]));
    }
}

// ---------------------------------------------------------------------------------------------------------------- browser

/// The core's embedded browser sessions as the object `CoreBrowser`; `audit` gets a line for each switch, open, close, navigation and answer.
pub fn serve_core_browser(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(BrowserObj { core, audit }))
}

struct BrowserObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

fn nav_kind(n: &Navigate) -> &'static str {
    match n {
        Navigate::Url(_) => "address",
        Navigate::Html { .. } => "html",
        Navigate::Back => "back",
        Navigate::Forward => "forward",
        Navigate::Reload => "reload",
        Navigate::Stop => "stop",
    }
}

impl Served for BrowserObj {
    fn iface(&self) -> &'static str {
        "CoreBrowser"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let b = self.core.browser();
        let log = |what: &str, user: &str, detail: String, ok: bool| (self.audit)(what, &format!("{user} {detail} via the UI program: {}", word(ok)));
        match method {
            "enabled" => de::<(String,)>(a).and_then(|(u,)| ser(&b.enabled(&u))),
            "set_enabled" => de::<(String, bool)>(a).and_then(|(u, on)| {
                let r = b.set_enabled(&u, on);
                log("browser.enabled", &u, if on { "on".into() } else { "off".into() }, r.is_ok());
                ser(&r)
            }),
            "open_views" => de::<(String,)>(a).and_then(|(u,)| ser(&b.open_views(&u))),
            "open" => de::<(String, String, OpenSpec)>(a).and_then(|(u, app, spec)| {
                let r = iyakki_core_api::assistant::check_app(&app).map_err(BrowserError::Invalid).and_then(|_| b.open(&u, &app, &spec));
                log("browser.open", &u, app, r.is_ok());
                ser(&r)
            }),
            "close" => de::<(String, String, SessionId)>(a).and_then(|(u, app, id)| {
                b.close(&u, &app, id);
                log("browser.close", &u, app, true);
                ser(&())
            }),
            "navigate" => de::<(String, String, SessionId, Navigate)>(a).and_then(|(u, app, id, nav)| {
                let r = b.navigate(&u, &app, id, &nav);
                log("browser.navigate", &u, format!("{app} {}", nav_kind(&nav)), r.is_ok());
                ser(&r)
            }),
            "input" => de::<(String, String, SessionId, Input)>(a).and_then(|(u, app, id, input)| ser(&b.input(&u, &app, id, &input))),
            "find" => de::<(String, String, SessionId, String, bool)>(a).and_then(|(u, app, id, q, fwd)| ser(&b.find(&u, &app, id, &q, fwd))),
            "state" => de::<(String, String, SessionId)>(a).and_then(|(u, app, id)| ser(&b.state(&u, &app, id))),
            "frame" => de::<(String, String, SessionId, u64)>(a).and_then(|(u, app, id, since)| ser(&b.frame(&u, &app, id, since))),
            "prompts" => de::<(String, String, SessionId)>(a).and_then(|(u, app, id)| ser(&b.prompts(&u, &app, id))),
            "waiting_prompts" => de::<(String,)>(a).and_then(|(u,)| ser(&b.waiting_prompts(&u))),
            "answer_prompt" => de::<(String, String, SessionId, u64, bool)>(a).and_then(|(u, app, id, prompt, allow)| {
                let r = b.answer_prompt(&u, &app, id, prompt, allow);
                log("browser.prompt", &u, format!("{app} {prompt} {}", if allow { "yes" } else { "no" }), r.is_ok());
                ser(&r)
            }),
            other => Err(format!("CoreBrowser has no call {other}")),
        }
    }
}

/// `BrowserSessions` over the connection. A core that does not answer has no embedded browser (the trait's own sentence).
pub struct RemoteBrowser(Link);

/// The UI's end of a served `CoreBrowser`.
pub fn remote_browser(rpc: &Rpc, obj: u64) -> Arc<RemoteBrowser> {
    Arc::new(RemoteBrowser(Link { rpc: rpc.clone(), obj }))
}

impl RemoteBrowser {
    /// An answer of the core, or the sentence that the core did not answer (a broken connection is an unavailable browser, never a silent success).
    fn res<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> BrowserResult<T> {
        self.0.ask::<BrowserResult<T>>("CoreBrowser", m, args).map_err(BrowserError::Unavailable)?
    }
}

impl BrowserSessions for RemoteBrowser {
    fn enabled(&self, user: &str) -> bool {
        self.0.ask::<bool>("CoreBrowser", "enabled", json!([user])).unwrap_or(false)
    }
    fn set_enabled(&self, user: &str, on: bool) -> BrowserResult<()> {
        self.res("set_enabled", json!([user, on]))
    }
    fn open_views(&self, user: &str) -> usize {
        self.0.ask::<usize>("CoreBrowser", "open_views", json!([user])).unwrap_or(0)
    }
    fn open(&self, user: &str, app: &str, spec: &OpenSpec) -> BrowserResult<SessionId> {
        self.res("open", json!([user, app, spec]))
    }
    fn close(&self, user: &str, app: &str, id: SessionId) {
        let _ = self.0.ask::<()>("CoreBrowser", "close", json!([user, app, id]));
    }
    fn navigate(&self, user: &str, app: &str, id: SessionId, nav: &Navigate) -> BrowserResult<()> {
        self.res("navigate", json!([user, app, id, nav]))
    }
    fn input(&self, user: &str, app: &str, id: SessionId, input: &Input) -> BrowserResult<()> {
        self.res("input", json!([user, app, id, input]))
    }
    fn find(&self, user: &str, app: &str, id: SessionId, query: &str, forward: bool) -> BrowserResult<FindState> {
        self.res("find", json!([user, app, id, query, forward]))
    }
    fn state(&self, user: &str, app: &str, id: SessionId) -> BrowserResult<PageState> {
        self.res("state", json!([user, app, id]))
    }
    fn frame(&self, user: &str, app: &str, id: SessionId, since: u64) -> BrowserResult<Option<Frame>> {
        self.res("frame", json!([user, app, id, since]))
    }
    fn prompts(&self, user: &str, app: &str, id: SessionId) -> Vec<Prompt> {
        self.0.ask::<Vec<Prompt>>("CoreBrowser", "prompts", json!([user, app, id])).unwrap_or_default()
    }
    fn waiting_prompts(&self, user: &str) -> Vec<iyakki_core_api::browsersession::WaitingPrompt> {
        self.0.ask::<Vec<iyakki_core_api::browsersession::WaitingPrompt>>("CoreBrowser", "waiting_prompts", json!([user])).unwrap_or_default()
    }
    fn answer_prompt(&self, user: &str, app: &str, id: SessionId, prompt: u64, allow: bool) -> BrowserResult<()> {
        self.res("answer_prompt", json!([user, app, id, prompt, allow]))
    }
}
