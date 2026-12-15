//! Making an image app from a sandbox root over the UI socket (KI-1097 `tool_wraps`, F-SDK-6720): the "Make an image app" button of Linux apps wraps the
//! tools of the core in the screen program to reuse their checks and their approval card. Before this file the program's answer was the quiet default
//! (`NoTools`): no refusal, no card, and `call` said "no tool called linuxapp_image", so the button was dead. The object is `CoreToolWraps`, one per
//! connection, made by the root call `core_toolwraps`. The design is `docs/development/NOTES-TOOL-WRAPS.md`, with the one-time card token decided in
//! the secure direction (`docs/development/ALPHA-8-DECISIONS.md`).
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused in words.
//! * Rights: administrators only (the core's accounts, never a word of the screen); the tool's own plan checks it again.
//! * Words only: the screen sends the archive (a full path the core reads inside the person's own home, by the tool's rule), the app name, the port, the
//!   licence and the command list. The core builds the tool itself from its own services, the account's policy and its own audit; the screen's services,
//!   policy, user and audit never cross.
//! * The card: `call` is accepted only with the one-time token that `preview` issued to THIS account for THESE words. The token is used once, expires
//!   after ten minutes and is never written anywhere. A screen that skips the card cannot make the image.
//! * Audit: `toolwraps.image.preview`, `toolwraps.image.run` and `toolwraps.image.refused` with the account, the app name and the outcome in words
//!   (the tool itself audits the image and the digest); never the archive path, the command or a token.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent_api::{ServicesHandle, ToolWrapFacet};
use iyakki_shared::agent::{ToolDef, Tools};
use iyakki_shared::linuxappimagetools::TOOL;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreToolWraps";
const MAX_PATH: usize = 4096;
const MAX_WORD: usize = 200;
const MAX_ITEMS: usize = 32;
const MAX_ITEM: usize = 500;
const TOKEN_LIFE: Duration = Duration::from_secs(600);
const MAX_PENDING: usize = 4;
const ADMIN_ONLY: &str = "only an administrator account may make an image from a sandbox";
const NO_CARD: &str = "the card was not shown for this request (or it was used or has expired): ask again to see the card first";

/// The core's end: the real facet as the root object `CoreToolWraps`.
pub(crate) fn serve_toolwraps_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_toolwraps" => ServedParts::need(&root.parts.tool_wraps, "tool wrappers").and_then(|facet| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(ToolWrapsObj { facet, svc, cards: Mutex::new(Cards::default()) }))))
        }),
        _ => return None,
    })
}

/// The words the screen sends for one image app.
#[derive(Clone, Debug, PartialEq)]
struct Words {
    archive: String,
    name: String,
    port: u64,
    licence: String,
    command: Vec<String>,
}

fn plain(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_WORD && !text.chars().any(|c| c.is_control())
}

impl Words {
    fn from_args(args: &Value) -> Result<Words, String> {
        let text = |k: &str| args[k].as_str().map(str::to_string).ok_or_else(|| format!("give {k}"));
        let archive = text("archive")?;
        if archive.is_empty() || archive.len() > MAX_PATH || archive.contains('\0') {
            return Err("give the archive path (at most 4096 characters, no NUL)".into());
        }
        let name = text("name")?;
        let licence = text("licence")?;
        if !plain(&name) || !plain(&licence) {
            return Err("the name and the licence are plain words (at most 200 characters, no control character)".into());
        }
        let port = args["port"].as_u64().ok_or("give the port the app listens on")?;
        let command: Vec<String> = args["command"].as_array().ok_or("give the command as a list")?.iter().map(|v| v.as_str().map(str::to_string).ok_or("every command item is text")).collect::<Result<_, _>>()?;
        if command.is_empty() || command.len() > MAX_ITEMS || command.iter().any(|c| c.len() > MAX_ITEM || c.contains('\0')) {
            return Err("the command is a list of at most 32 items of at most 500 characters, none with a NUL".into());
        }
        Ok(Words { archive, name, port, licence, command })
    }

    /// The arguments of the tool: the words and nothing else (the tool's tag stays its own default).
    fn tool_args(&self) -> Value {
        json!({"archive": self.archive, "name": self.name, "port": self.port, "licence": self.licence, "command": self.command})
    }

    /// The same words, as one string the token is bound to.
    fn key(&self) -> String {
        self.tool_args().to_string()
    }
}

/// The cards shown and not yet used: one token for one account and one set of words.
#[derive(Default)]
struct Cards(Vec<(String, String, String, Instant)>);

impl Cards {
    /// A fresh token for `me` and these words; the oldest card goes when there are too many, and an old card for the same words is replaced.
    fn issue(&mut self, me: &str, key: &str, token: String, now: Instant) -> String {
        self.0.retain(|(u, k, _, at)| now.duration_since(*at) < TOKEN_LIFE && !(u == me && k == key));
        while self.0.len() >= MAX_PENDING {
            self.0.remove(0);
        }
        self.0.push((me.to_string(), key.to_string(), token.clone(), now));
        token
    }

    /// Use the token: true once, only for the account and the words it was issued for, only while it lives. A wrong token costs nothing but changes nothing.
    fn take(&mut self, me: &str, key: &str, token: &str, now: Instant) -> bool {
        self.0.retain(|(_, _, _, at)| now.duration_since(*at) < TOKEN_LIFE);
        match self.0.iter().position(|(u, k, t, _)| u == me && k == key && t.len() == token.len() && !token.is_empty() && t == token) {
            Some(i) => {
                self.0.remove(i);
                true
            }
            None => false,
        }
    }
}

fn new_token() -> Result<String, String> {
    let mut b = [0u8; 16];
    iyakki_sec::random_fill(&mut b).map_err(|e| format!("no random numbers: {e:?}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

struct ToolWrapsObj {
    facet: Arc<dyn ToolWrapFacet>,
    svc: Arc<dyn ServicesHandle>,
    cards: Mutex<Cards>,
}

fn audit(reg: &Registry<'_>, call: &str, me: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("toolwraps.image.{call}"), &format!("{me} via the UI program: {what}"));
    }
}

impl ToolWrapsObj {
    /// The tool of the core for `me`: its own services, the account's policy read from the core's accounts, its own audit.
    fn tools(&self, reg: &Registry<'_>, me: &str) -> Result<Arc<dyn Tools>, String> {
        let policy = reg.policy_of(me)?;
        if !policy.manage_settings {
            return Err(ADMIN_ONLY.into());
        }
        let sink = reg.side().audit;
        let who = me.to_string();
        let audit_fn: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |what: &str, detail: &str| {
            if let Some(f) = &sink {
                f(what, &format!("{who} via the UI program: {detail}"));
            }
        });
        Ok(self.facet.linux_appimage_tools(Arc::new(iyakki_shared::agent::NoTools), self.svc.clone().as_any_arc(), policy, me.to_string(), audit_fn))
    }
}

impl Served for ToolWrapsObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "refusal" => {
                let me = acting(reg)?;
                let (args,): (Value,) = de(a)?;
                let words = match Words::from_args(&args) {
                    Ok(w) => w,
                    Err(why) => return ser(&Some(why)),
                };
                let tools = match self.tools(reg, &me) {
                    Ok(t) => t,
                    Err(why) => return ser(&Some(why)),
                };
                let why = tools.refusal(TOOL, &words.tool_args());
                if why.is_some() {
                    audit(reg, "refused", &me, &format!("{}: the tool refused", words.name));
                }
                ser(&why)
            }
            "preview" => {
                let me = acting(reg)?;
                let (args,): (Value,) = de(a)?;
                let words = Words::from_args(&args)?;
                let tools = self.tools(reg, &me)?;
                let Some(card) = tools.preview(TOOL, &words.tool_args()) else { return ser(&None::<(String, String)>) };
                let token = new_token()?;
                let token = self.cards.lock().unwrap_or_else(PoisonError::into_inner).issue(&me, &words.key(), token, Instant::now());
                audit(reg, "preview", &me, &format!("{}: the card was made", words.name));
                ser(&Some((card, token)))
            }
            "call" => {
                let me = acting(reg)?;
                let (args, token): (Value, String) = de(a)?;
                let words = Words::from_args(&args)?;
                let tools = self.tools(reg, &me)?;
                if !self.cards.lock().unwrap_or_else(PoisonError::into_inner).take(&me, &words.key(), &token, Instant::now()) {
                    audit(reg, "refused", &me, &format!("{}: no card was shown for this request", words.name));
                    return Err(NO_CARD.into());
                }
                let r = tools.call(TOOL, &words.tool_args());
                audit(reg, "run", &me, &format!("{}: {}", words.name, if r.is_ok() { "the image app was made" } else { "the image app could not be made" }));
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The tool wrappers as the program has them: asks the core for the image-app tool; the services, policy, user and audit the caller passes are dropped.
pub struct RemoteToolWraps {
    held: Arc<Held>,
}

/// The core's object, released when the last holder (the facet or a tool made from it) is gone.
struct Held {
    rpc: Rpc,
    obj: u64,
}

impl RemoteToolWraps {
    /// Ask the core for its tool-wrapper object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteToolWraps>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_toolwraps", json!([]))?;
        Ok(Arc::new(RemoteToolWraps { held: Arc::new(Held { rpc: rpc.clone(), obj }) }))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl ToolWrapFacet for RemoteToolWraps {
    fn linux_appimage_tools(&self, inner: Arc<dyn Tools>, _svc: Arc<dyn std::any::Any + Send + Sync>, _policy: iyakki_sec::policy::Policy, _user: String, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn Tools> {
        Arc::new(RemoteImageTools { inner, held: self.held.clone(), token: Mutex::new(None) })
    }
}

/// The image-app tool as the program has it: every decision is the core's; the token of the last card shown goes back with the call.
struct RemoteImageTools {
    inner: Arc<dyn Tools>,
    held: Arc<Held>,
    token: Mutex<Option<String>>,
}

impl Tools for RemoteImageTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
    fn defs(&self) -> Vec<ToolDef> {
        self.inner.defs()
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name != TOOL {
            return self.inner.call(name, args);
        }
        let token = self.token.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default();
        self.held.rpc.call::<Result<String, String>>(IFACE, self.held.obj, "call", json!([args, token]))?
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        if name == TOOL { format!("Make the image app “{}” from the sandbox archive {}", args["name"].as_str().unwrap_or("?"), args["archive"].as_str().unwrap_or("?")) } else { self.inner.describe(name, args) }
    }
    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if name != TOOL {
            return self.inner.preview(name, args);
        }
        match self.held.rpc.call::<Option<(String, String)>>(IFACE, self.held.obj, "preview", json!([args])) {
            Ok(Some((card, token))) => {
                *self.token.lock().unwrap_or_else(PoisonError::into_inner) = Some(token);
                Some(card)
            }
            _ => None,
        }
    }
    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if name != TOOL {
            return self.inner.refusal(name, args);
        }
        self.held.rpc.call::<Option<String>>(IFACE, self.held.obj, "refusal", json!([args])).unwrap_or_else(Some)
    }
    fn pre_approved(&self, name: &str) -> bool {
        name != TOOL && self.inner.pre_approved(name)
    }
    fn approved_always(&self, name: &str) -> bool {
        name != TOOL && self.inner.approved_always(name)
    }
    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        if name == TOOL { Some("an image of a sandbox root is made from files the assistant has not seen, so it asks every time".into()) } else { self.inner.grant_blocker(name, args) }
    }
}

/// What the program has when the core serves no tool wrappers: the tool refuses in words and never runs.
pub struct RefusingToolWraps(pub String);

impl ToolWrapFacet for RefusingToolWraps {
    fn linux_appimage_tools(&self, inner: Arc<dyn Tools>, _svc: Arc<dyn std::any::Any + Send + Sync>, _policy: iyakki_sec::policy::Policy, _user: String, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn Tools> {
        Arc::new(RefusingImageTools { inner, why: self.0.clone() })
    }
}

struct RefusingImageTools {
    inner: Arc<dyn Tools>,
    why: String,
}

impl Tools for RefusingImageTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
    fn defs(&self) -> Vec<ToolDef> {
        self.inner.defs()
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name == TOOL { Err(self.why.clone()) } else { self.inner.call(name, args) }
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        self.inner.describe(name, args)
    }
    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if name == TOOL { Some(self.why.clone()) } else { self.inner.refusal(name, args) }
    }
    fn pre_approved(&self, name: &str) -> bool {
        name != TOOL && self.inner.pre_approved(name)
    }
    fn approved_always(&self, name: &str) -> bool {
        name != TOOL && self.inner.approved_always(name)
    }
}

#[cfg(test)]
#[path = "served_toolwraps_tests.rs"]
mod tests;
