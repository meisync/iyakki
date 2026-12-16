//! Developer mode as the UI program uses it over the core's socket (F-SPLIT-03, D-SPLIT-10-DEVMODE): the shell's hand-off of what a paired computer
//! queued (`iyakki dev input`, `iyakki dev run`), the DEV sign in the top bar, the shell-access question and its answers, the update notes. The state
//! machine (pairing, keys, scopes, the listener) stays in the core; the program asks it through [`RemoteDevMode`], a `DevModeFacet` over the connection.
//!
//! What crosses and what does not:
//! * the data folder is the core's own (the one the program names is never read);
//! * the person's policy that an approval needs is the account's own, read in the core from the name (`served_auth::RULES`, `Claim::Policy`), and
//!   the call must name the account that signed in over the connection (`served_login`);
//! * a queued input is turned into plain data (`{"k":"key","v":"Enter"}`), never a descriptor or an object;
//! * `compat_lines` is the report without peers, whoever asks; the report with the list of peers is the versioned call of `served_compat`, which
//!   the core answers for the administrator signed in on the connection only (F-SDK-722).
//!
//! The program polls on every shell tick, so the two flags it reports (a password field has focus, an approval card is open) are sent only when they
//! change, and the two answers it reads many times a second (`is_on`, `top_sign`) are kept for [`KEEP`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent_api::DevModeFacet;
use iyakki_sec::policy::Policy;
use iyakki_shared::devmode::grants::ShellRequest;
use iyakki_shared::devmode::input::InputEv;
use serde_json::{json, Value};

use crate::served::Served;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

/// How long `is_on` and `top_sign` are kept before the program asks again.
pub const KEEP: Duration = Duration::from_millis(500);

const IFACE: &str = "DevModeFacet";

/// One queued input as data.
fn input_to_wire(e: &InputEv) -> Value {
    match e {
        InputEv::Tap(x, y) => json!({"k": "tap", "a": [x, y]}),
        InputEv::Swipe(a, b, c, d, ms) => json!({"k": "swipe", "a": [a, b, c, d, ms]}),
        InputEv::Key(n) => json!({"k": "key", "v": n}),
        InputEv::Text(t) => json!({"k": "text", "v": t}),
        // F-DEV-27..31 (additive: a program that does not know a kind drops it, see `input_from_wire`)
        InputEv::Wheel(x, y, dy, dx) => json!({"k": "wheel", "a": [x, y, dy, dx]}),
        InputEv::Pinch(x, y, from, to, ms) => json!({"k": "pinch", "a": [x, y, from, to, ms]}),
        InputEv::Drag(a, b, c, d, hold, ms, finger) => json!({"k": "drag", "a": [a, b, c, d, hold, ms], "finger": finger}),
        InputEv::Pointer(step, x, y) => json!({"k": "pointer", "v": step.id(), "a": [x, y]}),
        InputEv::RightClick(x, y) => json!({"k": "rightclick", "a": [x, y]}),
        InputEv::Stepped(a, b, c, d, steps, ms) => json!({"k": "stepped", "a": [a, b, c, d, steps, ms]}),
        InputEv::TextSize(l) => json!({"k": "textsize", "a": [l]}),
        InputEv::Surface(w, h, secs) => json!({"k": "surface", "a": [w, h, secs]}),
        InputEv::Shot(scale, r) => json!({"k": "shot", "a": [scale, r[0], r[1], r[2], r[3]]}),
    }
}

/// The input a wire form stands for (`None` for anything that is not one: it is dropped, never guessed).
fn input_from_wire(v: &Value) -> Option<InputEv> {
    let num = |i: usize| v.get("a")?.get(i)?.as_i64().and_then(|n| i32::try_from(n).ok());
    let unum = |i: usize| v.get("a")?.get(i)?.as_u64().and_then(|n| u32::try_from(n).ok());
    match v.get("k")?.as_str()? {
        "tap" => Some(InputEv::Tap(num(0)?, num(1)?)),
        "swipe" => Some(InputEv::Swipe(num(0)?, num(1)?, num(2)?, num(3)?, u32::try_from(v.get("a")?.get(4)?.as_u64()?).ok()?)),
        "key" => Some(InputEv::Key(v.get("v")?.as_str()?.to_string())),
        "text" => Some(InputEv::Text(v.get("v")?.as_str()?.to_string())),
        "wheel" => Some(InputEv::Wheel(num(0)?, num(1)?, num(2)?, num(3)?)),
        "pinch" => Some(InputEv::Pinch(num(0)?, num(1)?, unum(2)?, unum(3)?, unum(4)?)),
        "drag" => Some(InputEv::Drag(num(0)?, num(1)?, num(2)?, num(3)?, unum(4)?, unum(5)?, v.get("finger")?.as_bool()?)),
        "pointer" => Some(InputEv::Pointer(iyakki_shared::devmode::input::PointerStep::parse(v.get("v")?.as_str()?)?, num(0)?, num(1)?)),
        "rightclick" => Some(InputEv::RightClick(num(0)?, num(1)?)),
        "stepped" => Some(InputEv::Stepped(num(0)?, num(1)?, num(2)?, num(3)?, unum(4)?, unum(5)?)),
        "textsize" => Some(InputEv::TextSize(u8::try_from(unum(0)?).ok().filter(|l| (*l as usize) < iyakki_shared::devmode::input::TEXT_SIZES.len())?)),
        "surface" => Some(InputEv::Surface(unum(0)?, unum(1)?, unum(2)?)),
        "shot" => Some(InputEv::Shot(u8::try_from(unum(0)?).ok()?, [num(1)?, num(2)?, num(3)?, num(4)?])),
        _ => None,
    }
}

/// The longest name of a paired computer that crosses as a sender.
const SENDER_MAX: usize = 128;

/// A queued input with the paired computer that sent it (`"from"`; additive: an old program ignores it, an old core sends none).
fn input_to_wire_from(e: &InputEv, from: &str) -> Value {
    let mut w = input_to_wire(e);
    if let Some(o) = w.as_object_mut() {
        o.insert("from".into(), json!(from));
    }
    w
}

/// The computer that sent a queued input, read from its wire form ("" when absent, not text, too long or holding a control character:
/// nothing then answers a card for it). It is only a name; the level is read from the core's own list by that name.
fn sender_of_wire(v: &Value) -> String {
    match v.get("from").and_then(Value::as_str) {
        Some(n) if n.len() <= SENDER_MAX && !n.chars().any(char::is_control) => n.to_string(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's developer-mode facet of one data folder as the object `DevModeFacet`.
pub fn serve_devmode(facet: Arc<dyn DevModeFacet>, data: PathBuf) -> Obj {
    Obj::Served(Arc::new(DevModeObj { facet, data }))
}

struct DevModeObj {
    facet: Arc<dyn DevModeFacet>,
    data: PathBuf,
}

impl Served for DevModeObj {
    fn iface(&self) -> &'static str {
        "DevModeFacet"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.facet;
        let d = self.data.as_path();
        match method {
            "is_on" => ser(&f.is_on(d)),
            "top_sign" => ser(&f.top_sign(d)),
            // (user, policy, hours): the policy is the account's own (vouched), the account the one signed in on the connection
            "extend" => de::<(String, Policy, u32)>(a).and_then(|(user, policy, h)| f.extend(d, &policy, &user, h).and_then(|v| ser(&v))),
            "cert_fingerprint" => ser(&f.cert_fingerprint(d)),
            // (user, policy, urls): the signed pairing offer; the core makes it, only for an administrator
            "mobile_offer" => de::<(String, Policy, Vec<String>)>(a).and_then(|(user, policy, urls)| f.mobile_offer(d, &policy, &user, &urls).and_then(|v| ser(&v))),
            "reload_stamp" => de::<(String,)>(a).and_then(|(app,)| ser(&f.reload_stamp(d, &app))),
            "app_log" => de::<(String, String)>(a).and_then(|(app, line)| {
                f.app_log(d, &app, &line);
                ser(&true)
            }),
            "shell_pending" => ser(&f.shell_pending(d)),
            "shell_approve" => de::<(String, Policy, String, u32)>(a).and_then(|(user, policy, computer, minutes)| f.shell_approve(d, &policy, &user, &computer, minutes).and_then(|v| ser(&v))),
            "shell_auto_on" => de::<(String, Policy, String, u32)>(a).and_then(|(user, policy, computer, hours)| f.shell_auto_on(d, &policy, &user, &computer, hours).and_then(|v| ser(&v))),
            "shell_deny" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| f.shell_deny(d, &policy, &user, &computer).and_then(|v| ser(&v))),
            "take_open" => ser(&f.take_open(d)),
            "set_secret_focus" => de::<(bool,)>(a).and_then(|(on,)| {
                f.set_secret_focus(d, on);
                ser(&true)
            }),
            "set_approval_card" => de::<(bool,)>(a).and_then(|(on,)| {
                f.set_approval_card(d, on);
                ser(&true)
            }),
            "take_input" => ser(&f.take_input(d).iter().map(input_to_wire).collect::<Vec<_>>()),
            // the same queue with the paired computer that sent each event (taken once: one of the two calls empties it)
            "take_input_from" => ser(&f.take_input_from(d).iter().map(|(e, from)| input_to_wire_from(e, from)).collect::<Vec<_>>()),
            "update_interrupted" => ser(&f.update_interrupted(d)),
            "update_interrupted_text" => ser(&f.update_interrupted_text(d)),
            "update_fell_back" => ser(&f.update_fell_back(d)),
            "boot_confirmed" => ser(&f.boot_confirmed(d)),
            // the core cannot tell who asks: never the list of peers
            "compat_lines" => ser(&f.compat_lines(d, false)),
            // the report with the peers: the administrator signed in on the connection, or a refusal (served_compat)
            "compat_lines_admin_v1" => crate::served_compat::serve(reg, &self.facet, d),
            "scrub" => de::<(String,)>(a).and_then(|(line,)| ser(&f.scrub(&line))),
            other => Err(format!("DevModeFacet has no call {other}")),
        }
    }
}

pub(crate) fn serve_devmode_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "dev_mode_facet" => crate::served::ServedParts::need(&root.parts.devmode, "developer mode").and_then(|f| ser(&reg.add(serve_devmode(f, root.svc.dir().to_path_buf())))),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `DevModeFacet` over the connection. A core that does not answer is a core with developer mode off: the quiet values of the trait.
pub struct RemoteDevMode {
    rpc: Rpc,
    obj: u64,
    on: Mutex<Option<(Instant, bool)>>,
    sign: Mutex<Option<(Instant, Option<String>)>>,
    secret: AtomicBool,
    card: AtomicBool,
    /// Whether the core serves `mobile_offer`, asked once per connection (KI-18401).
    offer_served: OnceLock<bool>,
}

impl Drop for RemoteDevMode {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The UI's end of a served `DevModeFacet` (`obj` from `ServicesHandle::dev_mode_facet`).
pub fn remote_devmode(rpc: &Rpc, obj: u64) -> Arc<RemoteDevMode> {
    Arc::new(RemoteDevMode { rpc: rpc.clone(), obj, on: Mutex::new(None), sign: Mutex::new(None), secret: AtomicBool::new(false), card: AtomicBool::new(false), offer_served: OnceLock::new() })
}

impl RemoteDevMode {
    /// Ask the core for its developer-mode object; `None` when it does not serve one (an older core, or one without developer mode).
    pub fn connect(rpc: &Rpc) -> Option<Arc<RemoteDevMode>> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "dev_mode_facet", json!([])).ok()?;
        Some(remote_devmode(rpc, obj))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }

    fn kept<T: Clone>(slot: &Mutex<Option<(Instant, T)>>, fetch: impl FnOnce() -> T) -> T {
        let now = Instant::now();
        let mut g = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, v)) = g.as_ref() {
            if now.saturating_duration_since(*at) < KEEP {
                return v.clone();
            }
        }
        let v = fetch();
        *g = Some((now, v.clone()));
        v
    }
}

impl DevModeFacet for RemoteDevMode {
    fn is_on(&self, _data: &Path) -> bool {
        Self::kept(&self.on, || self.ask::<bool>("is_on", json!([])).unwrap_or(false))
    }
    fn top_sign(&self, _data: &Path) -> Option<String> {
        Self::kept(&self.sign, || self.ask::<Option<String>>("top_sign", json!([])).unwrap_or(None))
    }
    fn extend(&self, _data: &Path, policy: &Policy, user: &str, hours: u32) -> Result<i64, String> {
        self.ask("extend", json!([user, policy, hours]))
    }
    fn cert_fingerprint(&self, _data: &Path) -> Option<String> {
        self.ask::<Option<String>>("cert_fingerprint", json!([])).unwrap_or(None)
    }
    fn serves_mobile_offer(&self, _data: &Path) -> bool {
        // A call that cannot be understood (its last argument is not a list) is refused by a core that has `mobile_offer` before anything is made, and
        // answered "has no call" by an older core: the one word tells them apart and no offer is ever spent on the question.
        *self.offer_served.get_or_init(|| !matches!(self.ask::<Value>("mobile_offer", json!(["", null, 0])), Err(e) if e.contains("has no call")))
    }
    fn mobile_offer(&self, _data: &Path, policy: &Policy, user: &str, urls: &[String]) -> Result<(String, String, String, u32), String> {
        self.ask("mobile_offer", json!([user, policy, urls]))
    }
    fn reload_stamp(&self, _data: &Path, app: &str) -> u64 {
        self.ask::<u64>("reload_stamp", json!([app])).unwrap_or(0)
    }
    fn app_log(&self, _data: &Path, app: &str, line: &str) {
        let _ = self.ask::<bool>("app_log", json!([app, line]));
    }
    fn shell_pending(&self, _data: &Path) -> Vec<ShellRequest> {
        self.ask::<Vec<ShellRequest>>("shell_pending", json!([])).unwrap_or_default()
    }
    fn shell_approve(&self, _data: &Path, policy: &Policy, user: &str, computer: &str, minutes: u32) -> Result<(String, String), String> {
        self.ask("shell_approve", json!([user, policy, computer, minutes]))
    }
    fn shell_auto_on(&self, _data: &Path, policy: &Policy, user: &str, computer: &str, hours: u32) -> Result<(), String> {
        self.ask::<bool>("shell_auto_on", json!([user, policy, computer, hours])).map(|_| ())
    }
    fn shell_deny(&self, _data: &Path, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.ask::<bool>("shell_deny", json!([user, policy, computer])).map(|_| ())
    }
    fn take_open(&self, _data: &Path) -> Vec<String> {
        self.ask::<Vec<String>>("take_open", json!([])).unwrap_or_default()
    }
    fn set_secret_focus(&self, _data: &Path, on: bool) {
        if self.secret.swap(on, Ordering::SeqCst) != on {
            let _ = self.ask::<bool>("set_secret_focus", json!([on]));
        }
    }
    fn set_approval_card(&self, _data: &Path, on: bool) {
        if self.card.swap(on, Ordering::SeqCst) != on {
            let _ = self.ask::<bool>("set_approval_card", json!([on]));
        }
    }
    fn take_input(&self, _data: &Path) -> Vec<InputEv> {
        self.ask::<Vec<Value>>("take_input", json!([])).unwrap_or_default().iter().filter_map(input_from_wire).collect()
    }
    fn take_input_from(&self, data: &Path) -> Vec<(InputEv, String)> {
        match self.ask::<Vec<Value>>("take_input_from", json!([])) {
            Ok(v) => v.iter().filter_map(|w| input_from_wire(w).map(|e| (e, sender_of_wire(w)))).collect(),
            // an older core has no such call (or the call failed): the plain queue, its events carry no name and answer no card, as before
            Err(_) => self.take_input(data).into_iter().map(|e| (e, String::new())).collect(),
        }
    }
    fn update_interrupted(&self, _data: &Path) -> bool {
        self.ask::<bool>("update_interrupted", json!([])).unwrap_or(false)
    }
    fn update_interrupted_text(&self, _data: &Path) -> Option<String> {
        self.ask::<Option<String>>("update_interrupted_text", json!([])).unwrap_or(None)
    }
    fn update_fell_back(&self, _data: &Path) -> bool {
        self.ask::<bool>("update_fell_back", json!([])).unwrap_or(false)
    }
    fn boot_confirmed(&self, _data: &Path) -> Option<String> {
        self.ask::<Option<String>>("boot_confirmed", json!([])).unwrap_or(None)
    }
    fn compat_lines(&self, _data: &Path, admin: bool) -> Vec<String> {
        crate::served_compat::ask_with_peers(&self.rpc, self.obj, IFACE, admin)
    }
    fn scrub(&self, line: &str) -> String {
        self.ask::<String>("scrub", json!([line])).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "served_devmode_tests.rs"]
mod tests;
