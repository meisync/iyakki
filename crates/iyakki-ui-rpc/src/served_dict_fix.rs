//! The dictation wording fix of the voice pages over the UI socket (KI-1097 `dict_fix`). The object is `CoreDictFix`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Which model: the core's. The model of the current chat that the screen may send is dropped; the saved tidy or chat model of Settings is used,
//!   and the consent check stays in the core.
//! * The screen sends words only: the dictated text, the text so far, at most two chat messages and a few terms, each capped.
//! * Signed in only. Nobody signed in gets "no model" and the words kept as heard; the switch is refused.
//! * `set_enabled` needs an account whose policy may manage settings.
//! * The audit holds the account and the reason word, never the text. The person's yes to another machine goes through the existing allow path.
//! * Nothing is answered as a bare `Option`: a missing value is a list of zero or one.

use std::any::Any;
use std::sync::Arc;

use iyakki_agent_api::{DictFixFacet, ServicesHandle};
use iyakki_shared::dictfix::{Context, Fixed, Reason, Target};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreDictFix";
pub const MAX_RAW: usize = 4000;
pub const MAX_EARLIER: usize = 2000;
pub const MAX_CHAT: usize = 2;
pub const MAX_CHAT_CHARS: usize = 500;
pub const MAX_TERMS: usize = 50;
pub const MAX_TERM_CHARS: usize = 64;

/// The core's end: the real facet as the root object `CoreDictFix`.
pub(crate) fn serve_dict_fix_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_dict_fix" => ServedParts::need(&root.parts.dict_fix, "wording fix").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(DictFixObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

/// The pure check: the screen's words become the context the core uses. The model is never taken from the screen.
pub fn clean(raw: &str, earlier: &str, chat: &[String], terms: &[String]) -> Result<Context, String> {
    if raw.chars().count() > MAX_RAW {
        return Err("the text is too long to correct".into());
    }
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    // only the tail of the text so far matters
    let skip = earlier.chars().count().saturating_sub(MAX_EARLIER);
    Ok(Context {
        earlier: earlier.chars().skip(skip).collect(),
        chat: chat.iter().take(MAX_CHAT).map(|m| cut(m, MAX_CHAT_CHARS)).collect(),
        terms: terms.iter().take(MAX_TERMS).map(|t| cut(t, MAX_TERM_CHARS)).collect(),
        model: None,
    })
}

/// A correction as it crosses the socket.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WireFixed {
    pub text: String,
    pub raw: String,
    pub changed: bool,
    /// A list of zero or one.
    pub kept_because: Vec<String>,
    /// A list of zero or one: (server, question).
    pub needs_consent: Vec<(String, String)>,
    pub reason: String,
}

fn reason_of(label: &str) -> Reason {
    [Reason::Changed, Reason::Unchanged, Reason::Timeout, Reason::Guard, Reason::Error, Reason::NoModel, Reason::Consent].into_iter().find(|r| r.label() == label).unwrap_or(Reason::Error)
}

pub fn wire(f: &Fixed) -> WireFixed {
    WireFixed { text: f.text.clone(), raw: f.raw.clone(), changed: f.changed, kept_because: f.kept_because.iter().cloned().collect(), needs_consent: f.needs_consent.iter().cloned().collect(), reason: f.reason.label().to_string() }
}

pub fn unwire(w: WireFixed) -> Fixed {
    Fixed { text: w.text, raw: w.raw, changed: w.changed, kept_because: w.kept_because.into_iter().next(), needs_consent: w.needs_consent.into_iter().next(), reason: reason_of(&w.reason) }
}

struct DictFixObj {
    facet: Arc<dyn DictFixFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for DictFixObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let h: &dyn Any = &self.svc;
        match method {
            "target" => match acting(reg) {
                Ok(_) => ser(&self.facet.target(h)),
                Err(_) => ser(&Target::NoModel),
            },
            "fix_wording" => {
                let (raw, earlier, chat, terms): (String, String, Vec<String>, Vec<String>) = de(a)?;
                let Ok(me) = acting(reg) else {
                    return ser(&wire(&Fixed::kept(&raw, Reason::NoModel, "kept your words as heard: nobody is signed in")));
                };
                let ctx = clean(&raw, &earlier, &chat, &terms)?;
                let fixed = self.facet.fix_wording(h, &raw, &ctx);
                if let Some(f) = reg.side().audit {
                    f("voice.fixwording", &format!("{me} via the UI program, {}", fixed.reason.label()));
                }
                ser(&wire(&fixed))
            }
            "set_enabled" => {
                let on = set_enabled_arg(a)?;
                let me = acting(reg)?;
                if !reg.policy_of(&me)?.manage_settings {
                    return Err("your account may not change settings".into());
                }
                self.facet.set_enabled(h, on)?;
                if let Some(f) = reg.side().audit {
                    f("voice.fixwording.set", &format!("{me} via the UI program, {}", if on { "on" } else { "off" }));
                }
                ser(&())
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The one argument of `set_enabled`: the program sends a list of one boolean (`[true]`). It was read as a bare boolean, so the switch `Correct my wording` on the Settings Voice page
/// answered "the arguments are wrong: invalid type: sequence, expected a boolean" (KI-5580).
pub fn set_enabled_arg(a: Value) -> Result<bool, String> {
    let (on,): (bool,) = de(a)?;
    Ok(on)
}

/// The wording fix as the program has it: the model, the switch and the correction come from the core.
pub struct RemoteDictFix {
    rpc: Rpc,
    obj: u64,
}

impl RemoteDictFix {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteDictFix>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_dict_fix", json!([]))?;
        Ok(Arc::new(RemoteDictFix { rpc: rpc.clone(), obj }))
    }
}

impl DictFixFacet for RemoteDictFix {
    fn target(&self, _svc: &dyn Any) -> Target {
        self.rpc.call::<Target>(IFACE, self.obj, "target", json!([])).unwrap_or(Target::NoModel)
    }

    fn fix_wording(&self, _svc: &dyn Any, raw: &str, ctx: &Context) -> Fixed {
        // the model of the chat stays here: the core uses its own
        match self.rpc.call::<WireFixed>(IFACE, self.obj, "fix_wording", json!([raw, ctx.earlier, ctx.chat, ctx.terms])) {
            Ok(w) => unwire(w),
            Err(why) => Fixed::kept(raw, Reason::Error, format!("kept your words as heard: {why}")),
        }
    }

    fn set_enabled(&self, _svc: &dyn Any, on: bool) -> Result<(), String> {
        self.rpc.call::<()>(IFACE, self.obj, "set_enabled", json!([on]))
    }
}

/// What the program has when the core gives no wording object: no model, words kept, the switch refused with the core's reason.
pub struct RefusingDictFix(pub String);

impl DictFixFacet for RefusingDictFix {
    fn set_enabled(&self, _svc: &dyn Any, _on: bool) -> Result<(), String> {
        Err(self.0.clone())
    }
}
