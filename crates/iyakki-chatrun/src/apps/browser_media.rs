//! Camera and microphone for pages in the full web engine (docs/development/BROWSER-MEDIA-DEVICES.md): the policy that decides a
//! request, the small per-person store of what the person said about a site, the question ("Allow meet.example to use your camera?")
//! and the indicator text. The helper only asks (`FromHelper::PermissionRequest`) and obeys the answer (`ToHelper::PermissionAnswer`);
//! it denies on silence. Nothing here touches a device: the engine opens it after an allow.
//!
//! Each kind is its own question and its own memory: microphone, camera and screen share. A request for several is asked one kind at
//! a time. Rules (the first that applies wins): the page must be a secure origin (https, or http on localhost); a tab in the
//! background never gets a device; a kind the person blocked stays blocked until they remove it in Settings; a kind they allowed
//! (always, or while the site is open) is allowed without asking; the device list alone (`enumerateDevices` names) is shown only to a
//! site that already has a device; everything else is a question. **Screen share is stricter**: it is asked every time, the
//! answers are "this time only", "Block this site" and "Not now", and an allow is never remembered (not for the session either):
//! the screen shows everything open on this computer. Audit lines name the host and the kind, never anything seen or heard.

use std::collections::BTreeMap;
use std::path::PathBuf;

use iyakki_webview::proto::media_kind::{CAMERA, DEVICE_LIST, MICROPHONE, SCREEN};

use super::chat_port::UserData;
use crate::ui::Key;

/// Button ids (`Event::Tab`) in the browser.
pub const TAB_ONCE: usize = 17;
pub const TAB_WHILE_OPEN: usize = 18;
pub const TAB_ALWAYS: usize = 19;
pub const TAB_BLOCK: usize = 20;
pub const TAB_NOT_NOW: usize = 21;
/// The microphone chooser in the microphone question (a select box; the key M does the same).
pub const TAB_MIC: usize = 27;
/// The camera chooser in the camera question (a select box; the key C does the same).
pub const TAB_CAM: usize = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Say no without asking; the text is for the audit line.
    Deny(&'static str),
    /// Ask about this one kind (a `media_kind` bit); the others of the request are asked after it.
    Ask(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This request only.
    Once,
    /// Until the person leaves the site (or closes the browser).
    WhileOpen,
    /// Remembered for this person.
    Always,
    /// Remembered no: the site is not asked again until the person removes it.
    Block,
    /// No, this time (Esc).
    NotNow,
}

/// Keys 1 to 4 (a screen share has only 1 = this time only and 4 = block); Esc is "not now".
pub fn answer_for_key(k: &Key, screen: bool) -> Option<Answer> {
    let a = match k {
        Key::Char('1') => Answer::Once,
        Key::Char('2') => Answer::WhileOpen,
        Key::Char('3') => Answer::Always,
        Key::Char('4') => Answer::Block,
        Key::Esc => Answer::NotNow,
        _ => return None,
    };
    (!screen || matches!(a, Answer::Once | Answer::Block | Answer::NotNow)).then_some(a)
}

pub fn answer_for_tab(n: usize) -> Option<Answer> {
    match n {
        TAB_ONCE => Some(Answer::Once),
        TAB_WHILE_OPEN => Some(Answer::WhileOpen),
        TAB_ALWAYS => Some(Answer::Always),
        TAB_BLOCK => Some(Answer::Block),
        TAB_NOT_NOW => Some(Answer::NotNow),
        _ => None,
    }
}

/// "camera", "microphone", "screen", "camera and microphone", "camera, microphone and screen".
pub fn kinds_words(kinds: u8) -> String {
    let mut w = Vec::new();
    if kinds & CAMERA != 0 {
        w.push("camera");
    }
    if kinds & MICROPHONE != 0 {
        w.push("microphone");
    }
    if kinds & SCREEN != 0 {
        w.push("screen");
    }
    match w.len() {
        0 => "devices".into(),
        1 => w[0].into(),
        n => format!("{} and {}", w[..n - 1].join(", "), w[n - 1]),
    }
}

/// The text of the indicator while a page captures ("Camera on", "Microphone + screen on", ...), `None` when nothing is.
pub fn indicator(capturing: u8) -> Option<String> {
    let k = capturing & (CAMERA | MICROPHONE | SCREEN);
    if k == 0 {
        return None;
    }
    let mut w = Vec::new();
    for (bit, word) in [(CAMERA, "Camera"), (MICROPHONE, "Microphone"), (SCREEN, "Screen")] {
        if k & bit != 0 {
            w.push(if w.is_empty() { word.to_string() } else { word.to_lowercase() });
        }
    }
    Some(format!("{} on", w.join(" + ")))
}

/// What is capturing now, for the sign the shell draws on every screen (set by the browser every beat).
static CAPTURE_NOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// The person clicked the sign: the browser stops every capture at its next beat.
static STOP_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The last non-empty capture and when it was seen: the sign stays 2 s after the page lets go, so a page that
/// restarts its camera (a retry) does not make the sign flicker.
static LAST_ON: std::sync::Mutex<(u8, Option<std::time::Instant>)> = std::sync::Mutex::new((0, None));
const SIGN_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

pub fn publish_capture(bits: u8) {
    let bits = bits & (CAMERA | MICROPHONE | SCREEN);
    CAPTURE_NOW.store(bits, std::sync::atomic::Ordering::Relaxed);
    if bits != 0 {
        if let Ok(mut l) = LAST_ON.lock() {
            *l = (bits, Some(std::time::Instant::now()));
        }
    }
}

/// What the sign shows: what is capturing now, or what was a moment ago.
/// What is capturing right now without the two seconds of hold (tests).
#[cfg(any(test, feature = "testing"))]
pub fn capture_raw() -> u8 {
    CAPTURE_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Let the two seconds of hold run out at once (tests).
#[cfg(any(test, feature = "testing"))]
pub fn expire_hold() {
    if let Ok(mut l) = LAST_ON.lock() {
        l.1 = Some(std::time::Instant::now() - SIGN_HOLD - std::time::Duration::from_millis(10));
    }
}

pub fn capture_now() -> u8 {
    let now = CAPTURE_NOW.load(std::sync::atomic::Ordering::Relaxed);
    if now != 0 {
        return now;
    }
    match LAST_ON.lock() {
        Ok(l) => match l.1 {
            Some(t) if t.elapsed() < SIGN_HOLD => l.0,
            _ => 0,
        },
        Err(_) => 0,
    }
}

/// The shell's click on the sign.
pub fn ask_stop() {
    STOP_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn take_stop() -> bool {
    STOP_ASKED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// The host of a secure origin: https, or http on the machine itself. `None` for anything else (a plain http site, a file, data:).
pub fn secure_host(origin: &str) -> Option<String> {
    let u = iyakki_web::Url::parse(origin).ok()?;
    let host = u.host.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let local = host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host.ends_with(".localhost");
    (u.https || local).then_some(host)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Site {
    allow: u8,
    block: u8,
}

/// What this person has said about sites, plus the "while this site is open" allowances (memory only).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaPerms {
    sites: BTreeMap<String, Site>,
    session: BTreeMap<String, u8>,
    /// The camera and the microphone a site was given with "Always allow this site" (`host -> (camera id, microphone id)`; empty: none).
    devices: BTreeMap<String, (String, String)>,
}

const CAPTURE: u8 = CAMERA | MICROPHONE;
const ALL: u8 = CAMERA | MICROPHONE | SCREEN;

impl MediaPerms {
    /// The decision for a request from `origin` (the page address) for `kinds`; `foreground` is whether the tab is the one shown;
    /// `granted` are the kinds the person already said "this time only" to for this same request.
    pub fn decide(&self, origin: &str, kinds: u8, foreground: bool, granted: u8) -> Decision {
        let Some(host) = secure_host(origin) else { return Decision::Deny("not a secure origin") };
        if !foreground {
            return Decision::Deny("tab in the background");
        }
        let site = self.sites.get(&host).copied().unwrap_or_default();
        let have = site.allow | self.session.get(&host).copied().unwrap_or(0);
        if kinds & DEVICE_LIST != 0 {
            return if have & CAPTURE != 0 { Decision::Allow } else { Decision::Deny("no device allowed for this site") };
        }
        let want = kinds & ALL;
        if want == 0 {
            return Decision::Deny("nothing asked for");
        }
        if site.block & want != 0 {
            return Decision::Deny("blocked by the person");
        }
        // the screen is never remembered: only this request's own "this time only" counts
        let ok = (have & CAPTURE) | granted;
        match [MICROPHONE, CAMERA, SCREEN].into_iter().find(|k| want & k != 0 && ok & k == 0) {
            None => Decision::Allow,
            Some(k) => Decision::Ask(k),
        }
    }

    /// Record the person's answer about ONE kind for `origin`; returns whether it is a yes. A screen share is never remembered as an
    /// allow (the answers "while open" and "always" count as "this time only" for it).
    pub fn apply(&mut self, origin: &str, kind: u8, a: Answer) -> bool {
        let Some(host) = secure_host(origin) else { return false };
        let kind = kind & ALL;
        let screen = kind == SCREEN;
        match a {
            Answer::Once => true,
            Answer::WhileOpen if !screen => {
                *self.session.entry(host).or_insert(0) |= kind;
                true
            }
            Answer::Always if !screen => {
                let s = self.sites.entry(host).or_default();
                s.allow |= kind;
                s.block &= !kind;
                true
            }
            Answer::WhileOpen | Answer::Always => true,
            Answer::Block => {
                let s = self.sites.entry(host).or_default();
                s.block |= kind;
                s.allow &= !kind;
                false
            }
            Answer::NotNow => false,
        }
    }

    /// The person moved to another site (or closed the tab): "while this site is open" ends for every other host.
    pub fn page_moved(&mut self, host: &str) {
        self.session.retain(|h, _| h == host);
    }

    pub fn end_session(&mut self) {
        self.session.clear();
    }

    /// Forget what was remembered about a site (Settings -> Browser): the next request asks again.
    pub fn revoke(&mut self, host: &str) {
        let h = host.to_ascii_lowercase();
        self.sites.remove(&h);
        self.session.remove(&h);
        self.devices.remove(&h);
    }

    /// The device of `kind` (CAMERA or MICROPHONE) this site was given with "Always allow", or "" when none.
    pub fn site_device(&self, host: &str, kind: u8) -> String {
        self.devices.get(&host.to_ascii_lowercase()).map(|d| if kind == CAMERA { d.0.clone() } else if kind == MICROPHONE { d.1.clone() } else { String::new() }).unwrap_or_default()
    }

    /// Remember that this site gets device `id` of `kind` (only for a site that is allowed always; an empty id forgets it).
    pub fn set_site_device(&mut self, host: &str, kind: u8, id: &str) {
        let h = host.to_ascii_lowercase();
        if self.sites.get(&h).map_or(true, |s| s.allow & kind == 0) || id.len() > 120 || id.chars().any(|c| c.is_control()) {
            return;
        }
        let e = self.devices.entry(h.clone()).or_default();
        if kind == CAMERA {
            e.0 = id.to_string();
        } else if kind == MICROPHONE {
            e.1 = id.to_string();
        }
        if e.0.is_empty() && e.1.is_empty() {
            self.devices.remove(&h);
        }
    }

    /// The devices this site was given with "Always allow", in words for the Settings list and the chat ("camera: USB Cam: x; microphone: plughw:1,0"), or "".
    pub fn device_note(&self, host: &str) -> String {
        let mut v = Vec::new();
        for (kind, word) in [(CAMERA, "camera"), (MICROPHONE, "microphone")] {
            let d = self.site_device(host, kind);
            if !d.is_empty() {
                v.push(format!("{word}: {d}"));
            }
        }
        v.join("; ")
    }

    /// The remembered sites for the Settings list: host and a sentence ("camera allowed", "microphone blocked").
    pub fn list(&self) -> Vec<(String, String)> {
        self.sites
            .iter()
            .filter(|(_, s)| s.allow | s.block != 0)
            .map(|(h, s)| {
                let mut parts = Vec::new();
                for (bits, word) in [(s.allow, "allowed"), (s.block, "blocked")] {
                    if bits & ALL != 0 {
                        parts.push(format!("{} {word}", kinds_words(bits & ALL)));
                    }
                }
                (h.clone(), parts.join(", "))
            })
            .collect()
    }

    pub fn to_json(&self) -> serde_json::Value {
        let sites: serde_json::Map<String, serde_json::Value> = self.sites.iter().filter(|(_, s)| s.allow | s.block != 0).map(|(h, s)| (h.clone(), serde_json::json!({ "allow": s.allow, "block": s.block }))).collect();
        let devices: serde_json::Map<String, serde_json::Value> = self.devices.iter().filter(|(h, d)| self.sites.contains_key(*h) && !(d.0.is_empty() && d.1.is_empty())).map(|(h, d)| (h.clone(), serde_json::json!({ "cam": d.0, "mic": d.1 }))).collect();
        serde_json::json!({ "sites": sites, "devices": devices })
    }

    pub fn from_json(text: &str) -> MediaPerms {
        let mut m = MediaPerms::default();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return m };
        for (h, s) in v["sites"].as_object().into_iter().flatten().take(500) {
            let ok = !h.is_empty() && h.len() < 254 && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '[' | ']' | ':'));
            if ok {
                let bits = |k: &str, mask: u8| (s[k].as_u64().unwrap_or(0) as u8) & mask;
                // an allow is only ever kept for the camera and the microphone; a screen share is never remembered as an allow
                m.sites.insert(h.to_ascii_lowercase(), Site { allow: bits("allow", CAPTURE) & !bits("block", ALL), block: bits("block", ALL) });
            }
        }
        for (h, d) in v["devices"].as_object().into_iter().flatten().take(500) {
            let h = h.to_ascii_lowercase();
            let ok = |x: &serde_json::Value| x.as_str().filter(|t| t.len() <= 120 && !t.chars().any(|c| c.is_control())).unwrap_or("").to_string();
            if m.sites.get(&h).is_some_and(|s| s.allow != 0) {
                m.devices.insert(h, (ok(&d["cam"]), ok(&d["mic"])));
            }
        }
        m
    }
}

fn path(cx: &dyn UserData) -> PathBuf {
    cx.data_root().join(format!("browser-media-{}.json", super::browser_config::who(cx)))
}

/// Where this person's device choices are kept (`iyakki_shared::browserdev::DevicePrefs`): the default camera and the hidden devices.
pub fn devprefs_path(cx: &dyn UserData) -> PathBuf {
    cx.data_root().join(format!("browser-devices-{}.json", super::browser_config::who(cx)))
}

/// This person's remembered choices (nothing remembered when the file is missing or damaged).
pub fn load(cx: &dyn UserData) -> MediaPerms {
    super::browser_config::read_checked("browser media choices", &path(cx)).map(|t| MediaPerms::from_json(&t)).unwrap_or_default()
}

pub fn save(cx: &dyn UserData, m: &MediaPerms) {
    super::browser_config::write_checked("browser media choices", &path(cx), &m.to_json().to_string());
}

/// The audit line: host, kind and what happened. Never a picture, a sound or a device name.
pub fn audit(cx: &dyn UserData, action: &str, origin: &str, kinds: u8, outcome: &str) {
    let host = secure_host(origin).or_else(|| iyakki_sec::url_host(origin)).unwrap_or_default();
    cx.record_audit(action, &format!("{host} {} {outcome}", kinds_words(kinds)));
}


