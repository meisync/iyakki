//! Keyless "try it" model services (lane K, alpha.14; docs/development/KEYLESS-MODELS.md has the sources read on 2026-12-03).
//!
//! Two free OpenAI-compatible services a new person can try without any key: the Kilo AI Gateway (free models only, ids ending `:free`,
//! 200 requests an hour per IP address) and OVHcloud AI Endpoints (anonymous tier, 2 requests a minute per IP address and model).
//!
//! * Off by default. Nothing is sent to a service, not even its model list, until the person has agreed to THAT service
//!   ([`Keyless::enable`] with `agreed = true`, after the card from [`Keyless::consent_card`] was shown). The yes is kept per person and
//!   can be withdrawn ([`Keyless::disable`]); every request re-reads it, so a chat backend made before the withdrawal stops too.
//! * Every request goes through one guard (`Guard`, an `Upstream` wrapper): consent, the client-side limit (a sliding window, so the
//!   limit is not hit on purpose), the cool-down after a 429, the audit line (`keyless.use <service> <model>`, never any content) and the
//!   words for every refusal. There is no retry and no fallback to another service.
//! * The transport is the one every provider uses (`iyakki_proxy::Upstream`); the chat is a `ProviderClient` of kind `Compat` over the
//!   guard, so tools, thinking text and the answer shape are handled exactly as for any other OpenAI-compatible server.
//! * Nothing here picks a keyless service by itself: background jobs and agents use it only when the person chose it
//!   ([`Keyless::choose`]) and the consent still stands.
//!
//! To remove the feature: delete this module, its tests, `keylesstools` and the lines that name them in `lib.rs` and `facets_b4.rs`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_proxy::{Upstream, UpstreamResponse};
use serde::{Deserialize, Serialize};

use crate::chat::ChatBackend;
use crate::providers::{valid_model_name, Kind, ProviderChat, ProviderClient, ProviderCfg};
use crate::vault::Secrets;

/// One keyless service, as read from the provider's own pages (see the doc for the pages and the date).
#[derive(Debug)]
pub struct Service {
    /// Short id used in tools, settings and audit lines.
    pub id: &'static str,
    /// The name shown to the person.
    pub name: &'static str,
    /// The OpenAI-compatible base URL (the models list is `<base>/models`, the chat `<base>/chat/completions`).
    pub base: &'static str,
    /// Requests allowed in `window_secs` (the service's own anonymous limit).
    pub max: usize,
    /// The window of that limit, in seconds.
    pub window_secs: u64,
    /// The limit counts for each model (OVHcloud) or for the whole service (Kilo).
    pub per_model: bool,
    /// Only models whose id ends with this are offered (Kilo's free models).
    pub free_suffix: Option<&'static str>,
    /// The limit in words, as the card and the refusals say it.
    pub limit_words: &'static str,
    /// What the service may do with what is sent, in words.
    pub data_words: &'static str,
}

/// The services, in the order Settings shows them.
pub static SERVICES: &[Service] = &[
    Service {
        id: "kilo",
        name: "Kilo AI Gateway",
        base: "https://ai-gateway.kilo.ai/api/v1",
        max: 200,
        window_secs: 3600,
        per_model: false,
        free_suffix: Some(":free"),
        limit_words: "200 requests an hour for everyone behind the same IP address",
        data_words: "Kilo may log what you send, and some free models may use it to train (the model list says which)",
    },
    Service {
        id: "ovh",
        name: "OVHcloud AI Endpoints",
        base: "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1",
        max: 2,
        window_secs: 60,
        per_model: true,
        free_suffix: None,
        limit_words: "2 requests a minute for each model, for everyone behind the same IP address",
        data_words: "OVHcloud says data is not stored or shared during or after model use, but it may still count and log the calls",
    },
];

/// The service with this id.
pub fn service(id: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|s| s.id == id)
}

/// Model ids that are not chat models (speech, voices, embeddings, pictures, guards, single-task models): not offered for the chat.
const NOT_CHAT: &[&str] = &["whisper", "tts", "embed", "bge", "stable-diffusion", "guard", "translate", "summaris", "summariz", "solaria"];

/// Is this model id one the chat can use on this service?
fn offered(s: &Service, id: &str) -> bool {
    match s.free_suffix {
        Some(suffix) => id.ends_with(suffix),
        None => {
            let l = id.to_lowercase();
            !NOT_CHAT.iter().any(|w| l.contains(w))
        }
    }
}

/// What the person has said, kept per person in `keyless.json` in the data directory.
#[derive(Default, Serialize, Deserialize, Clone)]
struct State {
    persons: BTreeMap<String, Person>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct Person {
    /// Ids of the services the person agreed to.
    on: Vec<String>,
    /// The service and model the person chose to use, if any.
    chosen: Option<(String, String)>,
}

/// One line of the status the tools and Settings show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceStatus {
    pub id: String,
    pub name: String,
    pub on: bool,
    /// The model the person chose on this service.
    pub chosen_model: Option<String>,
}

/// Takes the person and one audit line (`keyless.use <service> <model>`); never any content.
type Audit = Arc<dyn Fn(&str, &str) + Send + Sync>;
type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

struct Inner {
    file: PathBuf,
    upstream: Arc<dyn Upstream>,
    audit: Mutex<Audit>,
    now: Clock,
    state: Mutex<State>,
    /// Request times (ms) by window key (service, or service and model).
    windows: Mutex<HashMap<String, Vec<u64>>>,
    /// Until when (ms) a service said "too many" and nothing is sent to it.
    cooldown: Mutex<HashMap<String, u64>>,
    /// The model ids each person's last list of a service held, by `person/service` (lane K2): the chooser reads these without any network.
    listed: Mutex<HashMap<String, Vec<String>>>,
}

impl Inner {
    fn say(&self, person: &str, line: &str) {
        let f = self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone();
        f(person, line);
    }
}

/// The keyless services of this computer. Cheap to clone (one shared state).
#[derive(Clone)]
pub struct Keyless(Arc<Inner>);

impl Keyless {
    /// `dir` holds `keyless.json`; `upstream` is the transport every provider uses; `audit` takes one line (no content); `now` is in ms.
    pub fn new(dir: &Path, upstream: Arc<dyn Upstream>, audit: Audit, now: Clock) -> Keyless {
        let file = dir.join("keyless.json");
        let state = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Keyless(Arc::new(Inner { file, upstream, audit: Mutex::new(audit), now, state: Mutex::new(state), windows: Mutex::default(), cooldown: Mutex::default(), listed: Mutex::default() }))
    }

    /// Where the audit lines go from now on (the app's audit log, per person). The last caller wins; every chain passes the same log.
    pub fn set_audit(&self, audit: Audit) {
        *self.0.audit.lock().unwrap_or_else(|e| e.into_inner()) = audit;
    }

    /// The one instance of this data folder (the limits are per IP address, so every chain of tools must share one set of windows).
    pub fn shared(dir: &Path, upstream: Arc<dyn Upstream>) -> Keyless {
        static ALL: std::sync::OnceLock<Mutex<HashMap<PathBuf, Keyless>>> = std::sync::OnceLock::new();
        let mut all = ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        all.entry(dir.to_path_buf())
            .or_insert_with(|| Keyless::new(dir, upstream, Arc::new(|_, _| {}), Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))))
            .clone()
    }

    /// The card the person must see and say yes to, in words, before anything is sent to this service.
    pub fn consent_card(&self, service_id: &str) -> Result<String, String> {
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        Ok(format!(
            "Try {name} without a key?\n\
             What you type and the whole conversation will leave this computer and go to {name} ({base}). It uses no account.\n\
             The limit is shared by everyone behind the same IP address: {limit}.\n\
             {data}. Do not send secrets or personal data.\n\
             When the limit is reached the assistant will tell you so and when you can try again; it will not switch to another service.\n\
             You can withdraw this at any time (Settings, Models, Try without a key, or by chat); nothing is sent after that.",
            name = s.name,
            base = s.base,
            limit = limit_card(s),
            data = s.data_words,
        ))
    }

    /// Turn a service on for this person. `agreed` must be the person's yes to the card; without it nothing is stored and nothing is sent.
    pub fn enable(&self, person: &str, service_id: &str, agreed: bool) -> Result<(), String> {
        check_person(person)?;
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        if !agreed {
            return Err(not_agreed(s));
        }
        self.edit(|st| {
            let p = st.persons.entry(person.to_string()).or_default();
            if !p.on.iter().any(|x| x == s.id) {
                p.on.push(s.id.to_string());
            }
        })?;
        self.0.say(person, &format!("keyless.enable {}", s.id));
        Ok(())
    }

    /// Withdraw the consent: nothing more is sent, the person's choice of this service is cleared.
    pub fn disable(&self, person: &str, service_id: &str) -> Result<(), String> {
        check_person(person)?;
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        self.edit(|st| {
            if let Some(p) = st.persons.get_mut(person) {
                p.on.retain(|x| x != s.id);
                if p.chosen.as_ref().is_some_and(|(sv, _)| sv == s.id) {
                    p.chosen = None;
                }
            }
        })?;
        self.0.listed.lock().unwrap_or_else(|e| e.into_inner()).remove(&format!("{person}/{}", s.id));
        self.0.say(person, &format!("keyless.disable {}", s.id));
        Ok(())
    }

    /// Has this person agreed to this service?
    pub fn is_on(&self, person: &str, service_id: &str) -> bool {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner()).persons.get(person).is_some_and(|p| p.on.iter().any(|x| x == service_id))
    }

    /// Every service with whether it is on for this person and the model they chose on it.
    pub fn status(&self, person: &str) -> Vec<ServiceStatus> {
        let chosen = self.chosen(person);
        SERVICES
            .iter()
            .map(|s| ServiceStatus { id: s.id.into(), name: s.name.into(), on: self.is_on(person, s.id), chosen_model: chosen.as_ref().filter(|(sv, _)| sv == s.id).map(|(_, m)| m.clone()) })
            .collect()
    }

    /// The service and model this person chose to use, if they did and the consent still stands.
    pub fn chosen(&self, person: &str) -> Option<(String, String)> {
        let st = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        let p = st.persons.get(person)?;
        p.chosen.clone().filter(|(s, _)| p.on.iter().any(|x| x == s))
    }

    /// Choose the model to use on a service the person agreed to. Free-only services refuse a model that is not free.
    pub fn choose(&self, person: &str, service_id: &str, model: &str) -> Result<(), String> {
        check_person(person)?;
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        self.check_use(person, s, model)?;
        self.edit(|st| st.persons.entry(person.to_string()).or_default().chosen = Some((s.id.to_string(), model.to_string())))?;
        self.0.say(person, &format!("keyless.choose {} {}", s.id, model));
        Ok(())
    }

    /// The chat models of a service, from its own models list (asked only after the person's yes).
    pub fn models(&self, person: &str, service_id: &str) -> Result<Vec<String>, String> {
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        let mut ids = self.client(person, s).list_models()?;
        ids.retain(|m| offered(s, m));
        self.0.listed.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("{person}/{}", s.id), ids.clone());
        Ok(ids)
    }

    /// `Ok` when the person agreed to the service; else the sentence that says nothing was sent (lane K2: the chat of a session that picked the service row
    /// says this after a withdrawal, before any model is looked for).
    pub fn require_on(&self, person: &str, service_id: &str) -> Result<(), String> {
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        if self.is_on(person, s.id) { Ok(()) } else { Err(not_agreed(s)) }
    }

    /// The models the last [`Keyless::models`] of this person and service returned (lane K2); empty before one. Never touches the network.
    pub fn listed(&self, person: &str, service_id: &str) -> Vec<String> {
        if !self.is_on(person, service_id) {
            return Vec::new();
        }
        self.0.listed.lock().unwrap_or_else(|e| e.into_inner()).get(&format!("{person}/{service_id}")).cloned().unwrap_or_default()
    }

    /// The state of the limit in words (lane K2): "150 of 200 requests left this hour", or for a limit counted for each model "2 requests a minute for each
    /// model" (what is left depends on the model).
    pub fn left_words(&self, service_id: &str) -> String {
        let Some(s) = service(service_id) else { return String::new() };
        let unit = if s.window_secs >= 3600 { "hour" } else { "minute" };
        match self.left(service_id) {
            Some(n) => format!("{n} of {} requests left this {unit}", s.max),
            None => format!("{} requests a {unit} for each model", s.max),
        }
    }

    /// Requests left in the service's own window right now (lane K2, Settings > Models): `None` for a limit counted for each model.
    pub fn left(&self, service_id: &str) -> Option<usize> {
        let s = service(service_id)?;
        if s.per_model {
            return None;
        }
        let now = (self.0.now)();
        let span = s.window_secs * 1000;
        let used = self.0.windows.lock().unwrap_or_else(|e| e.into_inner()).get(s.id).map_or(0, |v| v.iter().filter(|t| now.saturating_sub(**t) < span).count());
        Some(s.max.saturating_sub(used))
    }

    /// A chat backend for this person, service and model. It re-reads the consent at every request.
    pub fn backend(&self, person: &str, service_id: &str, model: &str) -> Result<Arc<dyn ChatBackend>, String> {
        let s = service(service_id).ok_or_else(|| unknown(service_id))?;
        self.check_use(person, s, model)?;
        Ok(Arc::new(ProviderChat { client: self.client(person, s), model: model.to_string(), streamer: None }))
    }

    fn check_use(&self, person: &str, s: &Service, model: &str) -> Result<(), String> {
        if !self.is_on(person, s.id) {
            return Err(not_agreed(s));
        }
        if !valid_model_name(model) {
            return Err("that is not a model name".into());
        }
        if !offered(s, model) {
            return Err(format!("{} offers only its free models here (their ids end with `{}`)", s.name, s.free_suffix.unwrap_or("")));
        }
        Ok(())
    }

    fn client(&self, person: &str, s: &'static Service) -> ProviderClient {
        let guard: Arc<dyn Upstream> = Arc::new(Guard { inner: self.0.clone(), person: person.to_string(), s });
        let mut cfg = ProviderCfg::new(s.id, Kind::Compat);
        cfg.base_url = Some(s.base.to_string());
        ProviderClient::new(cfg, Secrets::new(None, guard.clone()), guard)
    }

    fn edit(&self, f: impl FnOnce(&mut State)) -> Result<(), String> {
        let mut st = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = st.clone();
        f(&mut next);
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        let tmp = self.0.file.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &self.0.file)).map_err(|e| format!("could not save your choice: {e}"))?;
        *st = next;
        Ok(())
    }
}

fn unknown(id: &str) -> String {
    format!("there is no keyless service `{id}`; keyless_list shows them ({})", SERVICES.iter().map(|s| s.id).collect::<Vec<_>>().join(", "))
}

fn not_agreed(s: &Service) -> String {
    format!("You have not agreed to send anything to {} yet (Settings, Models, Try without a key). Nothing was sent.", s.name)
}

fn check_person(p: &str) -> Result<(), String> {
    if p.is_empty() || p.len() > 64 || p.chars().any(char::is_control) { Err("no signed-in person".into()) } else { Ok(()) }
}

/// The limit as the card words it ("200 requests an hour", "2 requests a minute for each model").
fn limit_card(s: &Service) -> &'static str {
    s.limit_words
}

/// Seconds as the person reads them.
fn secs_words(ms: u64) -> String {
    let s = ms.div_ceil(1000).max(1);
    if s >= 120 { format!("{} minutes", s.div_ceil(60)) } else { format!("{s} seconds") }
}

/// The one door every request to a keyless service goes through.
struct Guard {
    inner: Arc<Inner>,
    person: String,
    s: &'static Service,
}

impl Guard {
    /// The model named in a chat body (for the window and the audit line); none for the list.
    fn model_of(body: &[u8]) -> Option<String> {
        serde_json::from_slice::<serde_json::Value>(body).ok()?.get("model")?.as_str().map(str::to_string)
    }
}

impl Upstream for Guard {
    fn request(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<UpstreamResponse, String> {
        let (s, i) = (self.s, &self.inner);
        // 1. consent, read now (a withdrawal stops a backend made earlier)
        let on = i.state.lock().unwrap_or_else(|e| e.into_inner()).persons.get(&self.person).is_some_and(|p| p.on.iter().any(|x| x == s.id));
        if !on {
            return Err(not_agreed(s));
        }
        // only this service's own address, never a redirect target or another host
        if !url.starts_with(s.base) {
            return Err(format!("{} was asked for an address that is not its own; nothing was sent", s.name));
        }
        let model = if method == "POST" { Self::model_of(body) } else { None };
        if let Some(m) = &model {
            if !offered(s, m) {
                return Err(format!("{} offers only its free models here (their ids end with `{}`)", s.name, s.free_suffix.unwrap_or("")));
            }
        }
        let now = (i.now)();
        // 2. the cool-down after a 429
        if let Some(until) = i.cooldown.lock().unwrap_or_else(|e| e.into_inner()).get(s.id).copied().filter(|u| *u > now) {
            return Err(format!("{} said it was sent too many requests a moment ago. Nothing was sent now; you can try again in {}.", s.name, secs_words(until - now)));
        }
        // 3. the limit, counted here first so it is never hit on purpose
        let key = match (&model, s.per_model) {
            (Some(m), true) => format!("{}/{}", s.id, m),
            _ => s.id.to_string(),
        };
        {
            let mut w = i.windows.lock().unwrap_or_else(|e| e.into_inner());
            let times = w.entry(key).or_default();
            let span = s.window_secs * 1000;
            times.retain(|t| now.saturating_sub(*t) < span);
            if times.len() >= s.max {
                let wait = times[0] + span - now;
                return Err(format!("The free limit of {} is used up ({}). Nothing was sent; you can try again in {}.", s.name, s.limit_words, secs_words(wait)));
            }
            times.push(now);
        }
        // 4. the audit line: the service and the model only
        i.say(&self.person, &match &model {
            Some(m) => format!("keyless.use {} {}", s.id, m),
            None => format!("keyless.models {}", s.id),
        });
        // 5. the request, with no key and no other header than the content type
        let plain: Vec<(String, String)> = headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("content-type")).cloned().collect();
        let (r, h) = i.upstream.request_full(method, url, &plain, body).map_err(|e| format!("{} could not be reached ({}); nothing was sent to another service.", s.name, short(&e)))?;
        if r.status == 429 {
            let asked = h.iter().find(|(k, _)| k.eq_ignore_ascii_case("retry-after")).and_then(|(_, v)| v.trim().parse::<u64>().ok());
            let wait_ms = asked.map_or(60_000, |s| s.clamp(1, 3600) * 1000);
            i.cooldown.lock().unwrap_or_else(|e| e.into_inner()).insert(s.id.to_string(), now + wait_ms);
            return Err(format!("{} says too many requests were sent ({}). The assistant did not switch to another service; you can try again in {}.", s.name, s.limit_words, secs_words(wait_ms)));
        }
        Ok(r)
    }
}

/// An error text cut to one short plain line.
fn short(e: &str) -> String {
    e.chars().filter(|c| !c.is_control()).take(120).collect()
}
