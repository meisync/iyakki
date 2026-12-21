//! The setup wizards of installed apps over the UI socket (KI-37401): `ServicesFacetB3::wizard_backend`.
//!
//! Before, the program kept the trait default (`NoWizardBackend`): nothing installed, nothing waiting, and `w` on Settings, System update said
//! 'that app has no such wizard'. Now the core hands out its own backend of the person signed in on the connection as the object
//! `CoreWizardBackend`; the program's backend ([`RemoteWizardBackend`]) asks it for the installed and waiting wizards, for the checks and
//! the migration steps, and keeps the one run of the person (the form state, the answers, the secrets) in the program, as the engine did before.
//!
//! The rules, kept in this one file:
//! * Who: the object is made for the account signed in on the connection; the name the program sends is checked against it (`RULES` of
//!   `served_auth.rs`). Nobody signed in is refused.
//! * What: the core answers only for apps the person has installed AND that carry a wizard (`installed`); an app or a wizard named otherwise is
//!   refused in words, so the program cannot make the core run a check or a migration for a name of its own making.
//! * Checks and migrations run in the core, with the core's own environment (`Backend::env_for`): the path rules, the capability book and the
//!   snapshot and rollback of a migration are unchanged. A secret typed in the form never crosses (the migration step gets the answers the
//!   engine passes, which the engine has already stripped of secrets).
//! * Audit: the program names one of five lines (`wizard.start`, `answer`, `run`, `finish`, `cancel`) and a short detail; the core writes
//!   them with the person's name through its own audit line. Any other name is refused.
//! * Words are bounded: an app, a wizard and a check are short words; a parameter is at most 2048 bytes.

#![allow(non_snake_case)] // the generator names the hand-written entry points c_<Trait>_<method> and s_<Trait>_<method>
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_core_api::wizard::WizardSpec;
use iyakki_shared::wizardrun::{Env, Run};
use iyakki_shared::wizardtools::Backend;
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc};

const IFACE: &str = "CoreWizardBackend";
const MAX_WORD: usize = 96;
const MAX_PARAM: usize = 2048;
const MAX_DETAIL: usize = 512;
const KEEP: Duration = Duration::from_secs(1);
const AUDITS: [&str; 5] = ["wizard.start", "wizard.answer", "wizard.run", "wizard.finish", "wizard.cancel"];
const NO_SUCH: &str = "That app has no such wizard.";

fn word_ok(w: &str) -> bool {
    !w.is_empty() && w.len() <= MAX_WORD && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@+".contains(c))
}

type RunSlot = Arc<Mutex<Option<(String, Run)>>>;

// ---------------------------------------------------------------------------------------------------------------- the program's end

pub(crate) fn c_ServicesFacetB3_wizard_backend(s: &crate::RemoteServicesFacetB3, user: &str, _audit: iyakki_agent_api::facets_b3::AuditLine) -> Arc<dyn Backend> {
    let obj = s.rpc.call::<u64>("ServicesFacetB3", s.obj, "wizard_backend", json!([user])).unwrap_or(u64::MAX);
    Arc::new(RemoteWizardBackend::new(s.rpc.clone(), obj, user))
}

fn slots() -> &'static Mutex<HashMap<String, RunSlot>> {
    static SLOTS: std::sync::OnceLock<Mutex<HashMap<String, RunSlot>>> = std::sync::OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

type Installed = Vec<(String, String, WizardSpec)>;
type Waiting = Vec<(String, String, String, String)>;

/// The program's wizard backend: the lists and the checks come from the core, the run is the program's own (one per person).
pub struct RemoteWizardBackend {
    rpc: Rpc,
    obj: u64,
    user: String,
    seen: Mutex<(Option<(Instant, Installed)>, Option<(Instant, Waiting)>)>,
}

impl RemoteWizardBackend {
    pub fn new(rpc: Rpc, obj: u64, user: &str) -> Self {
        RemoteWizardBackend { rpc, obj, user: user.to_string(), seen: Mutex::new((None, None)) }
    }
    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<Result<T, String>>(IFACE, self.obj, method, args)?
    }
}

impl Backend for RemoteWizardBackend {
    fn installed(&self) -> Installed {
        let mut g = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, v)) = &g.0 {
            if at.elapsed() < KEEP {
                return v.clone();
            }
        }
        let v = self.call::<Installed>("installed", json!([])).unwrap_or_default();
        g.0 = Some((Instant::now(), v.clone()));
        v
    }
    fn pending(&self) -> Waiting {
        let mut g = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, v)) = &g.1 {
            if at.elapsed() < KEEP {
                return v.clone();
            }
        }
        let v = self.call::<Waiting>("pending", json!([])).unwrap_or_default();
        g.1 = Some((Instant::now(), v.clone()));
        v
    }
    fn clear_pending(&self, app: &str, wizard: &str) {
        let _ = self.call::<bool>("clear_pending", json!([app, wizard]));
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).1 = None;
    }
    fn env(&self) -> Arc<dyn Env> {
        let app = self.run().lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(a, _)| a.clone()).unwrap_or_default();
        Arc::new(RemoteEnv { rpc: self.rpc.clone(), obj: self.obj, app })
    }
    fn run(&self) -> RunSlot {
        slots().lock().unwrap_or_else(PoisonError::into_inner).entry(self.user.clone()).or_default().clone()
    }
    fn audit(&self, what: &str, detail: &str) {
        let _ = self.call::<bool>("audit", json!([what, detail]));
    }
}

struct RemoteEnv {
    rpc: Rpc,
    obj: u64,
    app: String,
}

impl Env for RemoteEnv {
    fn check(&self, check: &str, param: &str) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, "check", json!([self.app, check, param]))?
    }
    fn migrate(&self, reference: &str, from: Option<&str>, to: Option<&str>, answers: &BTreeMap<String, Value>) -> Result<String, String> {
        let (from, to): (Vec<&str>, Vec<&str>) = (from.into_iter().collect(), to.into_iter().collect());
        self.rpc.call::<Result<String, String>>(IFACE, self.obj, "migrate", json!([self.app, reference, from, to, answers]))?
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

pub(crate) fn s_ServicesFacetB3_wizard_backend(t: &Arc<dyn iyakki_agent_api::ServicesFacetB3>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (user,): (String,) = de(a)?;
    let me = acting(reg)?;
    if user != me {
        return Err("A wizard backend is made for the account signed in on this connection.".into());
    }
    let tagged = reg.side().audit;
    let who = me.clone();
    let line: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |what: &str, detail: &str| {
        if let Some(f) = &tagged {
            f(what, &format!("{who} via the UI program: {detail}"));
        }
    });
    let be = t.wizard_backend(&me, line);
    ser(&reg.add(Obj::Served(Arc::new(WizardObj { be }))))
}

struct WizardObj {
    be: Arc<dyn Backend>,
}

impl WizardObj {
    /// The app must be one the person has installed with a wizard; nothing else is run for the program's word.
    fn known(&self, app: &str) -> Result<(), String> {
        if word_ok(app) && self.be.installed().iter().any(|(a, _, _)| a == app) {
            Ok(())
        } else {
            Err(NO_SUCH.into())
        }
    }
}

impl Served for WizardObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "installed" => ser(&Ok::<_, String>(self.be.installed())),
            "pending" => ser(&Ok::<_, String>(self.be.pending())),
            "clear_pending" => {
                let (app, wizard): (String, String) = de(a)?;
                // only a wizard that is waiting for this person can be cleared
                let waiting = word_ok(&app) && word_ok(&wizard) && self.be.pending().iter().any(|(x, w, _, _)| *x == app && *w == wizard);
                if !waiting {
                    return ser(&Err::<bool, String>(NO_SUCH.into()));
                }
                self.be.clear_pending(&app, &wizard);
                ser(&Ok::<_, String>(true))
            }
            "check" => {
                let (app, check, param): (String, String, String) = de(a)?;
                if !word_ok(&check) || param.len() > MAX_PARAM {
                    return ser(&Err::<(), String>("That check is not one this core runs.".into()));
                }
                ser(&self.known(&app).and_then(|_| self.be.env_for(&app).check(&check, &param)))
            }
            "migrate" => {
                let (app, reference, from, to, answers): (String, String, Vec<String>, Vec<String>, BTreeMap<String, Value>) = de(a)?;
                if reference.is_empty() || reference.len() > MAX_WORD || reference.contains("..") || reference.contains('/') || reference.contains('\\') || reference.contains('\0') || from.len() > 1 || to.len() > 1 {
                    return ser(&Err::<String, String>("That migration is not named in a way this core accepts.".into()));
                }
                ser(&self.known(&app).and_then(|_| self.be.env_for(&app).migrate(&reference, from.first().map(String::as_str), to.first().map(String::as_str), &answers)))
            }
            "audit" => {
                let (what, detail): (String, String) = de(a)?;
                if !AUDITS.contains(&what.as_str()) || detail.len() > MAX_DETAIL {
                    return ser(&Err::<bool, String>("That is not a line a wizard writes.".into()));
                }
                self.be.audit(&what, &detail);
                ser(&Ok::<_, String>(true))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}
