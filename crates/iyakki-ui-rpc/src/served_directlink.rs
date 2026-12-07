//! The direct link (USB-C, Thunderbolt) over the UI socket (KI-1097 `direct_link_b8`): the Developer page's "Connect over USB-C" of the UI program.
//! Before this file the page took the whole machine from the facade (`real_env`: raw ARP and UDP sockets, the Thunderbolt key store, the pairing call)
//! and the UI program's facade answered the quiet default, so the page ran against a made-up machine. Now the core owns the machine and serves the
//! ENGINE'S OUTPUTS as one object, `CoreDirectLink`, made by the root call `core_direct_link`; the screen sends words only.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused. The engine is made per account, over the
//!   core's own data folder and that account's developer-mode client home (`devmode/client/<account>`); the screen names no folder, and an account
//!   name that is not plain is refused.
//! * The screen never holds an `Env`: no socket, no interface write, no Thunderbolt key (`tb_key`, `tb_store_key`, `tb_write_authorized`), no pairing
//!   call crosses the socket. The call list is the page's buttons: `start` (a job named in words), `state` (the outputs), `diagnostic`, `config`,
//!   `save_config`.
//! * Jobs: `check` and `watch` (30 seconds by default, the engine keeps 5 to 120) need a signed-in person. `authorize`, `pair` and `speed` and
//!   `save_config` need an administrator, read from the core's accounts. A job runs on a worker of the core and the screen polls `state`: one job at a
//!   time per connection (the socket's reads give up after a few seconds, a speed run or a watch takes longer).
//! * What authorize, pair and speed act on is the engine's OWN last check, never a report the screen sends. The pairing code is checked (short, no
//!   control characters) and handed to the engine; it is never kept, never answered and never in the audit.
//! * The outputs are plain data (`ReportWire`, `SpeedWire`, the words of a note); a wire report is decoded again by the screen from the table of the
//!   seven known steps.
//! * Audit: `directlink.authorize`, `directlink.pair`, `directlink.speed`, `directlink.config` with the account and the outcome in words (never a
//!   device name, an address, a code or a key).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent_api::DirectLinkB8;
use iyakki_shared::directlink::checks::{Report, Speed};
use iyakki_shared::directlink::engine::{empty_report, LinkEngine, ReportWire, SpeedWire};
use iyakki_shared::directlink::Config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreDirectLink";
/// The seconds the replug test watches when the screen names none.
const WATCH_DEFAULT: u64 = 30;
/// How long the program's end waits for one job to finish (a speed run or the longest watch, with room).
const WAIT_MAX: Duration = Duration::from_secs(240);
const POLL: Duration = Duration::from_millis(120);
/// How long the program keeps the settings it read (the page asks for them every frame).
const CONFIG_KEEP: Duration = Duration::from_secs(2);
/// What a person who is not an administrator is told (the page's own rule: "Only administrators authorize a device").
const NOT_ADMIN: &str = "Only an administrator can authorize a device, pair, measure the speed or change the direct link settings.";
const NO_ENGINE: &str = "This computer has no direct link support.";

/// The core's end: the real facet as the root object `CoreDirectLink`, made by the root call `core_direct_link`.
pub(crate) fn serve_direct_link_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_direct_link" => ServedParts::need(&root.parts.direct_link, "direct link").and_then(|facet| {
            let data = root.svc.dir().to_path_buf();
            ser(&reg.add(Obj::Served(Arc::new(LinkObj { facet, data, mine: Mutex::new(HashMap::new()) }))))
        }),
        _ => return None,
    })
}

fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("directlink.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

/// The account name as a folder name: plain letters, digits, `-`, `_` and `.`, not starting with a dot.
pub fn plain_account(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// What the page reads, as plain data.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StateWire {
    /// What the worker is doing right now, in words.
    pub running: Option<String>,
    /// The answer of the last button: (it worked, text).
    pub note: Option<(bool, String)>,
    pub report: Option<ReportWire>,
    pub speed: Option<SpeedWire>,
    /// How many jobs have finished on this object (the program's end waits for this to move).
    pub done: u64,
}

/// One account's engine and what its jobs have produced so far.
struct Mine {
    engine: Arc<dyn LinkEngine>,
    st: Arc<Mutex<StateWire>>,
}

struct LinkObj {
    facet: Arc<dyn DirectLinkB8>,
    data: PathBuf,
    mine: Mutex<HashMap<String, Arc<Mine>>>,
}

impl LinkObj {
    fn mine(&self, me: &str) -> Result<Arc<Mine>, String> {
        if !plain_account(me) {
            return Err("that account name cannot have a direct link folder".into());
        }
        let mut m = self.mine.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(have) = m.get(me) {
            return Ok(have.clone());
        }
        let home = self.data.join("devmode").join("client").join(me);
        let engine = self.facet.engine(&self.data, &home).ok_or_else(|| NO_ENGINE.to_string())?;
        let made = Arc::new(Mine { engine, st: Arc::new(Mutex::new(StateWire::default())) });
        m.insert(me.to_string(), made.clone());
        Ok(made)
    }

    fn start(&self, reg: &Registry<'_>, me: &str, job: &str, arg: &str) -> Result<(), String> {
        let secs = if job == "watch" { arg.trim().parse::<u64>().unwrap_or(WATCH_DEFAULT) } else { 0 };
        let word: &'static str = match job {
            "check" => "Looking at the cable...",
            "watch" => "Watching the port: plug the cable out and in...",
            "authorize" => {
                self.guard(reg, me, "authorize")?;
                "Authorizing the device..."
            }
            "pair" => {
                self.guard(reg, me, "pair")?;
                "Pairing..."
            }
            "speed" => {
                self.guard(reg, me, "speed")?;
                "Measuring the speed..."
            }
            _ => return Err("that is not a direct link job".into()),
        };
        let mine = self.mine(me)?;
        let code = if job == "pair" { Some(iyakki_shared::directlink::engine::check_code(arg)?) } else { None };
        {
            let mut st = mine.st.lock().unwrap_or_else(PoisonError::into_inner);
            if st.running.is_some() {
                return Err("Another check is still running.".into());
            }
            st.running = Some(word.to_string());
        }
        if matches!(job, "authorize" | "pair" | "speed") {
            audit(reg, job, me, "asked by an administrator");
        }
        let (engine, st, job) = (mine.engine.clone(), mine.st.clone(), job.to_string());
        let spawned = std::thread::Builder::new().name("iyakki-usbcheck".into()).spawn(move || {
            let note = match job.as_str() {
                "authorize" => Some(engine.authorize()),
                "pair" => Some(engine.pair(code.as_deref().unwrap_or_default())),
                "watch" => {
                    let (found, text) = engine.watch(secs);
                    Some(if found { Ok(text) } else { Err(text) })
                }
                "speed" => Some(engine.speed().map(|s| {
                    st.lock().unwrap_or_else(PoisonError::into_inner).speed = Some(SpeedWire::from_speed(&s));
                    format!("{:.2} Gbit/s", s.sample.gbit_per_s())
                })),
                _ => None,
            };
            let report = (job == "check").then(|| ReportWire::from_report(&engine.check()));
            let mut g = st.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(n) = note {
                g.note = Some(match n {
                    Ok(t) => (true, t),
                    Err(t) => (false, t),
                });
            }
            if report.is_some() {
                g.report = report;
            }
            g.running = None;
            g.done += 1;
        });
        if spawned.is_err() {
            mine.st.lock().unwrap_or_else(PoisonError::into_inner).running = None;
            return Err("The check could not be started.".into());
        }
        Ok(())
    }

    /// The administrator rule of the page; a refusal is audited by name.
    fn guard(&self, reg: &Registry<'_>, me: &str, what: &str) -> Result<(), String> {
        if reg.admin_of(me)? {
            return Ok(());
        }
        audit(reg, what, me, "refused: not an administrator");
        Err(NOT_ADMIN.into())
    }
}

impl Served for LinkObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "start" => {
                let (job, arg): (String, String) = de(a)?;
                let me = acting(reg)?;
                self.start(reg, &me, &job, &arg)?;
                ser(&true)
            }
            "state" => {
                let me = acting(reg)?;
                let mine = self.mine(&me)?;
                let st = mine.st.lock().unwrap_or_else(PoisonError::into_inner).clone();
                ser(&st)
            }
            "diagnostic" => {
                let me = acting(reg)?;
                ser(&self.mine(&me)?.engine.diagnostic())
            }
            "config" => {
                let me = acting(reg)?;
                ser(&self.mine(&me)?.engine.config())
            }
            "save_config" => {
                let (c,): (Config,) = de(a)?;
                let me = acting(reg)?;
                self.guard(reg, &me, "config")?;
                let r = self.mine(&me)?.engine.save_config(&c);
                audit(reg, "config", &me, &format!("fixed pair {}, allow more {}: {}", c.fixed_pair, c.allow_more, if r.is_ok() { "saved" } else { "failed" }));
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

struct Inner {
    rpc: Rpc,
    obj: u64,
    cfg: Mutex<Option<(Instant, Config)>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The direct link as the UI program has it: every call is the core's.
pub struct RemoteDirectLink {
    inner: Arc<Inner>,
}

impl RemoteDirectLink {
    /// Ask the core for its direct link object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteDirectLink>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_direct_link", json!([]))?;
        Ok(Arc::new(RemoteDirectLink { inner: Arc::new(Inner { rpc: rpc.clone(), obj, cfg: Mutex::new(None) }) }))
    }
}

impl DirectLinkB8 for RemoteDirectLink {
    /// The folders the page names are not used: the core takes its own.
    fn engine(&self, _data: &std::path::Path, _home: &std::path::Path) -> Option<Arc<dyn LinkEngine>> {
        Some(Arc::new(RemoteLinkEngine { inner: self.inner.clone() }))
    }
}

struct RemoteLinkEngine {
    inner: Arc<Inner>,
}

impl RemoteLinkEngine {
    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.inner.rpc.call::<T>(IFACE, self.inner.obj, method, args)
    }

    /// Start a job and wait until the core says it has finished (short calls, so the socket's read timeout is never reached).
    fn run(&self, job: &str, arg: &str) -> Result<StateWire, String> {
        let before = self.call::<StateWire>("state", json!([]))?;
        self.call::<bool>("start", json!([job, arg]))?;
        let end = Instant::now() + WAIT_MAX;
        loop {
            std::thread::sleep(POLL);
            let st = self.call::<StateWire>("state", json!([]))?;
            if st.done > before.done && st.running.is_none() {
                return Ok(st);
            }
            if Instant::now() > end {
                return Err("The core did not finish the job in time.".into());
            }
        }
    }

    fn note(st: StateWire) -> Result<String, String> {
        match st.note {
            Some((true, t)) => Ok(t),
            Some((false, t)) => Err(t),
            None => Err("The core gave no answer.".into()),
        }
    }
}

impl LinkEngine for RemoteLinkEngine {
    fn check(&self) -> Report {
        match self.run("check", "") {
            Ok(st) => match st.report {
                Some(r) => r.into_report().unwrap_or_else(|why| empty_report(&why)),
                None => empty_report("The core gave no check list."),
            },
            Err(why) => empty_report(&why),
        }
    }
    fn authorize(&self) -> Result<String, String> {
        self.run("authorize", "").and_then(Self::note)
    }
    fn pair(&self, code: &str) -> Result<String, String> {
        self.run("pair", code).and_then(Self::note)
    }
    fn speed(&self) -> Result<Speed, String> {
        let st = self.run("speed", "")?;
        let speed = st.speed;
        Self::note(st)?;
        speed.map(SpeedWire::into_speed).ok_or_else(|| "The core gave no speed.".to_string())
    }
    fn watch(&self, secs: u64) -> (bool, String) {
        match self.run("watch", &secs.to_string()) {
            Ok(st) => match st.note {
                Some(n) => n,
                None => (false, "The core gave no answer.".into()),
            },
            Err(why) => (false, why),
        }
    }
    fn diagnostic(&self) -> Option<String> {
        self.call::<Option<String>>("diagnostic", json!([])).ok().flatten()
    }
    fn config(&self) -> Config {
        let mut keep = self.inner.cfg.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, c)) = *keep {
            if at.elapsed() < CONFIG_KEEP {
                return c;
            }
        }
        let c = self.call::<Config>("config", json!([])).unwrap_or_default();
        *keep = Some((Instant::now(), c));
        c
    }
    fn save_config(&self, c: &Config) -> Result<(), String> {
        *self.inner.cfg.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.call::<Result<(), String>>("save_config", json!([c])).unwrap_or_else(Err)
    }
}

/// What the program has when the core serves no direct link: every answer says why, in words (never the quiet default or a made-up cable).
pub struct RefusingDirectLink(pub String);

impl DirectLinkB8 for RefusingDirectLink {
    fn engine(&self, _data: &std::path::Path, _home: &std::path::Path) -> Option<Arc<dyn LinkEngine>> {
        Some(Arc::new(RefusingEngine(self.0.clone())))
    }
}

struct RefusingEngine(String);

impl LinkEngine for RefusingEngine {
    fn check(&self) -> Report {
        empty_report(&self.0)
    }
    fn authorize(&self) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn pair(&self, _code: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn speed(&self) -> Result<Speed, String> {
        Err(self.0.clone())
    }
    fn watch(&self, _secs: u64) -> (bool, String) {
        (false, self.0.clone())
    }
    fn diagnostic(&self) -> Option<String> {
        None
    }
    fn config(&self) -> Config {
        Config::default()
    }
    fn save_config(&self, _c: &Config) -> Result<(), String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
#[path = "served_directlink_tests.rs"]
mod tests;
