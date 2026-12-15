//! The service domains of the SDK tiles that are answered over the SDK's own port traits (F-SDK-2601, F-SDK-2483, F-SDK-2485, F-SDK-2487, F-SDK-2700, F-SDK-2702,
//! F-SDK-262, F-SDK-226, F-SDK-232, F-SDK-329, F-SDK-2364, F-SDK-2107, F-SDK-4800): `rag`, `system`, `inbox`, `learn`, `hostfiles`, `remote`, `scan`, `firewall`, `calendar`, `radio`, `runlog`, `devtools`, `dash` and `k8s`. The tile's `Core*` port (in the app crate, `core_port.rs`, the wire is written there)
//! encodes a call; the `tile*.rs` file of the domain decodes it and runs it on the SDK port trait of the app (`iyakki_ui_sdk::learn::LearnPort` and its
//! kind), so the host side is the same trait the shell's port implements, and a made-up port (`MemLearn` ...) can stand in for the machine in a test.
//!
//! A machine that has no real port for a domain (the default of [`super::deps::Extras::tile_domain`]) refuses each call in words.
//! One [`TileDomain`] belongs to one person's open tile: it is made at the first call and kept until the tile is closed (the system page's rates and the
//! research page's finished jobs need that).

use serde_json::{json, Value};
use std::sync::Arc;

/// The domains this module family answers.
pub const DOMAINS: [&str; 20] = ["flows", "tales", "lab", "dictation", "voice", "app", "rag", "system", "inbox", "learn", "hostfiles", "remote", "scan", "firewall", "calendar", "radio", "runlog", "devtools", "dash", "k8s"];

/// The calls of a domain that send the person's text to a model or a voice (F-SDK-9400): each is asked of the person on a card in their page first, the same card as a
/// message to a model, and only their yes runs it. The words say what will happen and never carry the text. `None`: the call does not ask.
pub fn card_for(domain: &str, method: &str) -> Option<&'static str> {
    match (domain, method) {
        // F-SDK-8301 (owner 2026-12-03): the microphone in a browser tile asks at every start; the card says who asks, what listens and for how long
        ("dictation", "start") => Some("A page in this tile asks to listen with the microphone of this computer, for up to 5 minutes, and to turn what you say into text for that page. A red sign shows the whole time, you can stop it at any time, and the sound is not kept."),
        ("tales", "write_start") => Some("Write a story: your idea is sent to the writing model."),
        ("tales", "revise") => Some("Change the story: your request and the story are sent to the writing model."),
        ("tales", "read_start") => Some("Read the story aloud: its text is sent to the reading voice."),
        ("tales", "pictures_make" | "picture_redraw") => Some("Draw the pictures of the story: its scenes are sent to the picture model."),
        _ => None,
    }
}

/// One domain of one person's tile. `audit(action, subject)` writes an audit line of the person.
pub trait TileDomain: Send + Sync {
    /// Answer one call: the text is the JSON object the tile's port decodes (`{"error": "..."}` is a refusal in words); `Err` is a call that is not understood.
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String>;
}

/// The domain a machine cannot serve.
pub struct NoDomain(pub &'static str);

impl TileDomain for NoDomain {
    fn call(&self, _method: &str, _json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        Ok(json!({ "error": format!("this machine does not serve the {} page", self.0) }).to_string())
    }
}

/// What the service hands a machine so it can make one domain: the model of the machine and the book of the agent runs.
#[derive(Clone)]
pub struct DomainCtx {
    pub chat: Arc<dyn crate::chat::ChatBackend>,
    pub runs: Arc<crate::runs::RunStore>,
    /// One audit line of the signed-in person (the person is already named).
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    /// F-SDK-8300: the editor requests of the service that makes the domain (its tile host's own table).
    pub opens: super::tileapp::PendingOpens,
}

/// What a machine gives to make the domains of one person's tile.
pub type DomainMaker = Arc<dyn Fn(&str) -> Option<Arc<dyn TileDomain>> + Send + Sync>;

// ---- the small readers the domain files share ----

pub(crate) fn args(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|_| "the arguments are not JSON".to_string())
}

pub(crate) fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// `{}` for a done change, `{"error": ...}` for a refused one.
pub(crate) fn done(r: Result<(), String>) -> String {
    match r {
        Ok(()) => json!({}).to_string(),
        Err(e) => json!({ "error": e }).to_string(),
    }
}

/// `{"<key>": n}` for a count, `{"error": ...}` for a refusal.
pub(crate) fn counted(r: Result<usize, String>, key: &str) -> String {
    match r {
        Ok(n) => json!({ key: n }).to_string(),
        Err(e) => json!({ "error": e }).to_string(),
    }
}

/// The audit line a tile may write through its own `audit` method: a short action and subject, never a control character.
pub(crate) fn clean(t: &str) -> String {
    t.chars().filter(|c| !c.is_control()).take(120).collect()
}

pub(crate) fn lock<P: ?Sized>(p: &std::sync::Mutex<P>) -> std::sync::MutexGuard<'_, P> {
    p.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) mod scripted {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{mpsc, Mutex};

    /// A port that is not `Send` (the SDK's made-up ports share state through `Rc`) kept on a thread of its own and asked through a channel, so a test can put
    /// `MemLearn` and its kind behind the real tile host.
    pub struct OnThread<P> {
        tx: Mutex<mpsc::Sender<Box<dyn FnOnce(&mut P) + Send>>>,
    }

    impl<P: 'static> OnThread<P> {
        pub fn new(make: impl FnOnce() -> P + Send + 'static) -> OnThread<P> {
            let (tx, rx) = mpsc::channel::<Box<dyn FnOnce(&mut P) + Send>>();
            std::thread::spawn(move || {
                let mut p = make();
                while let Ok(job) = rx.recv() {
                    job(&mut p);
                }
            });
            OnThread { tx: Mutex::new(tx) }
        }

        pub fn run<R: Send + 'static>(&self, f: impl FnOnce(&mut P) -> R + Send + 'static) -> R {
            let (rtx, rrx) = mpsc::channel();
            self.tx
                .lock()
                .unwrap()
                .send(Box::new(move |p| {
                    let _ = rtx.send(f(p));
                }))
                .expect("the port thread runs");
            rrx.recv().expect("the port thread answers")
        }
    }

    /// A made-up SDK port (`MemLearn` ...) as a tile domain: the port lives on its own thread and `f` runs one call on it (`tilelearn::call_on` and its kind).
    pub struct MemDomain<P: 'static> {
        port: OnThread<P>,
        f: fn(&mut P, &dyn Fn(&str, &str), &str, &str) -> Result<String, String>,
    }

    impl<P: 'static> MemDomain<P> {
        pub fn new(make: impl FnOnce() -> P + Send + 'static, f: fn(&mut P, &dyn Fn(&str, &str), &str, &str) -> Result<String, String>) -> Arc<MemDomain<P>> {
            Arc::new(MemDomain { port: OnThread::new(make), f })
        }
    }

    impl<P: 'static> TileDomain for MemDomain<P> {
        fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
            let (m, j, f) = (method.to_string(), json.to_string(), self.f);
            let (out, lines) = self.port.run(move |p| {
                let lines = std::cell::RefCell::new(Vec::<(String, String)>::new());
                let out = f(p, &|a, s| lines.borrow_mut().push((a.to_string(), s.to_string())), &m, &j);
                (out, lines.into_inner())
            });
            for (a, s) in lines {
                audit(&a, &s);
            }
            out
        }
    }

    /// The domains a test machine serves: any made-up domain put in by name.
    #[derive(Default)]
    pub struct ScriptedDomains {
        pub by_name: Mutex<HashMap<String, Arc<dyn TileDomain>>>,
        /// (domain, method) of every call that arrived, in order
        pub seen: Arc<Mutex<Vec<(String, String)>>>,
    }

    struct Watch(String, Arc<dyn TileDomain>, Arc<Mutex<Vec<(String, String)>>>);

    impl TileDomain for Watch {
        fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
            self.2.lock().unwrap().push((self.0.clone(), method.to_string()));
            self.1.call(method, json, audit)
        }
    }

    impl ScriptedDomains {
        pub fn serve(&self, name: &str, d: Arc<dyn TileDomain>) {
            self.by_name.lock().unwrap().insert(name.to_string(), d);
        }
        pub fn make(&self, name: &str) -> Option<Arc<dyn TileDomain>> {
            let d = self.by_name.lock().unwrap().get(name).cloned()?;
            Some(Arc::new(Watch(name.to_string(), d, self.seen.clone())))
        }
    }
}
