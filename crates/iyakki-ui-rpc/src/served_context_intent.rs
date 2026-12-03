//! The AI IDE's project-context instructions over the UI socket (KI-1097 `context_intent`): "remember that we use pnpm", "forget the pnpm note".
//! Before this file the program's facade answered the quiet default: `apply` said the feature was unavailable and `undo` always failed. The object
//! is `CoreContextIntent`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * `detect` is NOT served: it is pure (`iyakki_shared::contextintent::detect`) and stays in the program.
//! * Who and when: the account signed in on the connection and the core's clock. The `person` and `now` the screen sends are ignored.
//! * Folder: the root must be inside what the account may WRITE (the core's file rules), as for the workspace locks.
//! * Undo: the core keeps what is needed to take a change back; the screen gets an opaque token. A token is tied to the account and the root,
//!   works once, and is gone with the connection. A token of another account or root is refused and stays valid for its owner.
//! * Credentials: the agent refuses text that looks like one (`refused: true`). The audit line holds the account and the event only: never the
//!   text, the folder or a token. No answer of the core repeats the text of the message.
//! * Nothing is answered as a bare `Option`: a missing value is a list of zero or one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{ContextDone, ContextIntentFacet, ContextUndo};
use iyakki_shared::contextintent::Detected;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::served_workspace_locks::root_ok;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreContextIntent";
/// The undo handles one connection keeps; the oldest goes first.
const MAX_TOKENS: usize = 256;
/// Longest text of a message the program may send (the same limit `detect` has).
const MAX_TEXT: usize = 4000;

/// The core's end: the real facet as the root object `CoreContextIntent`.
pub(crate) fn serve_context_intent_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_context_intent" => ServedParts::need(&root.parts.context_intent, "project context").and_then(|facet| {
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(ContextIntentObj { facet, scope, tokens: Mutex::new(Tokens::default()) }))))
        }),
        _ => return None,
    })
}

/// What `apply` and `apply_choice` answer. Lists of zero or one stand for a missing value.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct WireDone {
    pub reply: String,
    pub undo: Vec<String>,
    pub touched: Vec<String>,
    pub choices: Vec<String>,
    pub refused: bool,
}

struct Entry {
    seq: u64,
    account: String,
    root: PathBuf,
    undo: ContextUndo,
}

/// The undo handles of one connection.
#[derive(Default)]
pub struct Tokens {
    seq: u64,
    by_token: HashMap<String, Entry>,
}

impl Tokens {
    /// A new handle for a change `account` made in `root`. The word cannot be guessed from the earlier ones.
    pub fn issue(&mut self, account: &str, root: &Path, undo: ContextUndo) -> String {
        use std::hash::{BuildHasher, Hasher};
        self.seq += 1;
        if self.by_token.len() >= MAX_TOKENS {
            if let Some(oldest) = self.by_token.iter().min_by_key(|(_, e)| e.seq).map(|(k, _)| k.clone()) {
                self.by_token.remove(&oldest);
            }
        }
        // RandomState is seeded from the system's randomness; two of them give 128 bits
        let mut word = String::new();
        for _ in 0..2 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(self.seq);
            word.push_str(&format!("{:016x}", h.finish()));
        }
        self.by_token.insert(word.clone(), Entry { seq: self.seq, account: account.to_string(), root: root.to_path_buf(), undo });
        word
    }

    /// Hand the change back and forget the handle. A handle of another account or root, or an unknown one, is refused and kept.
    pub fn take(&mut self, token: &str, account: &str, root: &Path) -> Result<ContextUndo, String> {
        match self.by_token.get(token) {
            Some(e) if e.account == account && e.root == root => Ok(self.by_token.remove(token).map(|e| e.undo).expect("just found")),
            _ => Err("this change cannot be taken back here".into()),
        }
    }

    pub fn len(&self) -> usize {
        self.by_token.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_token.is_empty()
    }
}

/// The clock is the core's: the time the screen sends is dropped.
fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The pure check of what the screen sends as the understood message.
pub fn detected_ok(d: &Detected) -> Result<(), String> {
    use iyakki_shared::contextintent::Intent;
    let long = |s: &str| s.chars().count() > MAX_TEXT;
    let bad = long(&d.rest)
        || match &d.intent {
            Intent::Add { text } => long(text),
            Intent::Forget { query } => long(query),
            Intent::Update { query, text } => long(query) || long(text),
            Intent::Pin { query, .. } => query.as_deref().is_some_and(long),
            Intent::List => false,
        };
    if bad {
        return Err("the message is too long".into());
    }
    Ok(())
}

struct ContextIntentObj {
    facet: Arc<dyn ContextIntentFacet>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    tokens: Mutex<Tokens>,
}

impl ContextIntentObj {
    /// The account of the connection and the folder, checked against what the account may write.
    fn checked(&self, reg: &Registry<'_>, root: &str) -> Result<(String, PathBuf), String> {
        let me = acting(reg)?;
        let p = Path::new(root);
        root_ok(p)?;
        let scope = ServedParts::need(&self.scope, "file rules")?;
        let policy = reg.policy_of(&me)?;
        scope.check_write(&policy, &me, p)?;
        Ok((me, p.to_path_buf()))
    }

    fn audit(reg: &Registry<'_>, event: &str, who: &str) {
        if let Some(f) = reg.side().audit {
            f(event, &format!("{who} via the UI program"));
        }
    }

    fn wire(&self, me: &str, root: &Path, done: ContextDone) -> WireDone {
        let undo = match done.undo {
            Some(u) => vec![self.tokens.lock().unwrap_or_else(|e| e.into_inner()).issue(me, root, u)],
            None => Vec::new(),
        };
        WireDone { reply: done.reply, undo, touched: done.touched.into_iter().collect(), choices: done.choices, refused: done.refused }
    }
}

impl Served for ContextIntentObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "apply" => {
                let (root, d, last): (String, Detected, Vec<String>) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                detected_ok(&d)?;
                let done = self.facet.apply(&p, &me, &d, last.first().map(String::as_str), unix_now());
                Self::audit(reg, "contextintent.apply", &me);
                ser(&self.wire(&me, &p, done))
            }
            "apply_choice" => {
                let (root, d, ids, pick): (String, Detected, Vec<String>, usize) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                detected_ok(&d)?;
                let done = self.facet.apply_choice(&p, &me, &d, &ids, pick, unix_now());
                Self::audit(reg, "contextintent.choice", &me);
                ser(&self.wire(&me, &p, done))
            }
            "undo" => {
                let (root, token): (String, String) = de(a)?;
                let (me, p) = self.checked(reg, &root)?;
                let held = self.tokens.lock().unwrap_or_else(|e| e.into_inner()).take(&token, &me, &p)?;
                let said = self.facet.undo(&p, &held);
                Self::audit(reg, "contextintent.undo", &me);
                ser(&said?)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// What the program holds of a change it can take back: the core's word for it.
struct Handle(String);

/// The context facet as the program has it: reads a message itself, asks the core for everything that touches a file.
pub struct RemoteContextIntent {
    rpc: Rpc,
    obj: u64,
}

impl RemoteContextIntent {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteContextIntent>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_context_intent", json!([]))?;
        Ok(Arc::new(RemoteContextIntent { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }

    fn done(r: Result<WireDone, String>) -> ContextDone {
        match r {
            Ok(w) => ContextDone {
                reply: w.reply,
                undo: w.undo.into_iter().next().map(|t| ContextUndo(Arc::new(Handle(t)))),
                touched: w.touched.into_iter().next(),
                choices: w.choices,
                refused: w.refused,
            },
            // the core did not answer: never a success, never a change the person could believe was made
            Err(why) => ContextDone { reply: why, ..Default::default() },
        }
    }
}

impl ContextIntentFacet for RemoteContextIntent {
    fn detect(&self, text: &str) -> Option<Detected> {
        iyakki_shared::contextintent::detect(text)
    }

    fn apply(&self, root: &Path, _person: &str, d: &Detected, last: Option<&str>, _now: i64) -> ContextDone {
        let last: Vec<&str> = last.into_iter().collect();
        Self::done(self.ask("apply", json!([root.to_string_lossy(), d, last])))
    }

    fn apply_choice(&self, root: &Path, _person: &str, d: &Detected, ids: &[String], pick: usize, _now: i64) -> ContextDone {
        Self::done(self.ask("apply_choice", json!([root.to_string_lossy(), d, ids, pick])))
    }

    fn undo(&self, root: &Path, u: &ContextUndo) -> Result<String, String> {
        let Some(h) = u.0.downcast_ref::<Handle>() else { return Err("This change cannot be taken back here.".into()) };
        self.ask::<String>("undo", json!([root.to_string_lossy(), h.0]))
    }
}

/// What the program has when the core gives no project-context object: it still reads messages, and every change is refused with the core's reason.
pub struct RefusingContextIntent(pub String);

impl ContextIntentFacet for RefusingContextIntent {
    fn detect(&self, text: &str) -> Option<Detected> {
        iyakki_shared::contextintent::detect(text)
    }

    fn apply(&self, _root: &Path, _person: &str, _d: &Detected, _last: Option<&str>, _now: i64) -> ContextDone {
        ContextDone { reply: self.0.clone(), ..Default::default() }
    }

    fn apply_choice(&self, _root: &Path, _person: &str, _d: &Detected, _ids: &[String], _pick: usize, _now: i64) -> ContextDone {
        ContextDone { reply: self.0.clone(), ..Default::default() }
    }

    fn undo(&self, _root: &Path, _u: &ContextUndo) -> Result<String, String> {
        Err(self.0.clone())
    }
}
