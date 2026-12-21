//! The real ports of the `models` Settings area (Models, Model host, Model options, Lemonade, Gemini, Documents, Order of found passages, Skills, Model
//! router): the area crate's traits over the machine's settings, the vault, the services handle and the router panel, through the same old port objects and
//! functions the classic pages use (`Env::models` and `Env::rag` are the old page ports; skills and the router go through the services handle). The panel writes
//! the audit line of what the person did; the adapter writes none of its own.
//!
//! A key travels as a [`Secret`](p::Secret): the adapter passes it to the one call that needs it (`expose()` is read there and nowhere else) and never formats
//! it. Jobs (a provider test, a download, a re-index, a scan) start with one call on a [`Worker`](super::jobs::Worker) and are polled.
//!
//! Not moved, and said so in a sentence that names the classic Settings: the knowledge-base namespaces of other people (an administrator sees the shared one
//! and their own). (F-SDK-560 moved the Auto-detect type of the provider form, "Check my models" of NVIDIA and the Omni collections of Lemonade.)

use std::net::IpAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_app_settings_models::ports::{self as p, Candidate, ModelRole, Secret, AUTO};
use iyakki_app_settings_models::Ports;
use iyakki_shared::lemonade::{self, ModelType};
use iyakki_shared::modelhost::{self as mh, Hosts, Kube, Limits, NewHost, Preset, ScanOpts, ServerApp};
use iyakki_shared::providers::{valid_provider_id, Kind, ProviderCfg};
use iyakki_shared::rag_ext::ExternalRag;
use iyakki_shared::settings::{ExtEntry, ModelChoice};
use iyakki_shared::vault::VaultError;

use super::jobs::Worker;
use super::{Env, CLASSIC};

/// The nine real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> Ports {
    Ports {
        models: Box::new(RealModels::new(env)),
        modelhost: Box::new(RealModelHost::new(env)),
        modelopts: Box::new(RealModelOpts::new(env)),
        lemonade: Box::new(RealLemonade::new(env)),
        gemini: Box::new(RealGemini::new(env)),
        rag: Box::new(RealRag::new(env)),
        ragorder: Box::new(RealRagOrder::new(env)),
        skills: Box::new(RealSkills::new(env)),
        router: Box::new(RealRouter::new(env)),
    }
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

/// One job slot of a page: the sentence of the job, polled.
struct Job(Worker<Result<String, String>>);

impl Job {
    fn new() -> Job {
        Job(Worker::default())
    }
    fn busy(&self) -> Option<String> {
        self.0.busy()
    }
    fn take(&self) -> Option<Result<String, String>> {
        self.0.take().map(|r| r.and_then(|x| x))
    }
    fn start(&self, words: &str, f: impl FnOnce() -> Result<String, String> + Send + 'static) -> Result<(), String> {
        self.0.start(words, f)
    }
}

macro_rules! job_port {
    ($t:ty) => {
        impl p::JobPort for $t {
            fn busy(&self) -> Option<String> {
                self.job.busy()
            }
            fn take_done(&self) -> Option<Result<String, String>> {
                self.job.take()
            }
        }
    };
}

/// The words of the vault's refusal, and nothing of the value.
fn vault_words(e: VaultError) -> String {
    match e {
        VaultError::Locked => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
        other => other.to_string(),
    }
}

/// Keep a secret in the system vault.
fn store_system(env: &Env, name: &str, value: &Secret) -> Result<(), String> {
    env.need_admin()?;
    env.vault.system_set(name, value.expose()).map_err(vault_words)
}

fn choice_words(c: &Option<ModelChoice>) -> Option<String> {
    c.as_ref().map(|c| format!("{}/{}", c.provider, c.model))
}

// ---- Models ---------------------------------------------------------------------------------------------------------------------------------

/// F-SDK-8901: the Chat app's data key of the shortening model (`chat_sdk::COMPRESS_MODEL_KEY`; this page and the real chat desk read the same key).
const SHORTEN_KEY: &str = "compress_model";

pub(crate) struct RealModels {
    env: Env,
    job: Job,
}

impl RealModels {
    /// The agent this person chose as their chat model (the Chat's key `model` holding an `ext/...` row the core still lists).
    fn chosen_agent(&self) -> Option<super::super::agent_choices::AgentChoice> {
        let kept = self.env.core.app_data().get(&self.env.user, super::super::sdk_apps::CHAT_APP, super::super::chat_sdk::MODEL_KEY)?;
        super::super::agent_choices::offered(self.env.core.assistant(), &self.env.user).into_iter().find(|a| a.id == kept)
    }
}

area_port!(RealModels);
job_port!(RealModels);

/// The form's last kind: the address is asked (GET requests only) what the server is, then saved as that (F-SDK-560).
const AUTO_TYPE: &str = "Auto-detect (Ollama, Lemonade or OpenAI-compatible)";

impl RealModels {
    /// The provider the form describes, the one it replaces and the name of its vault entry (nothing is stored or checked yet).
    fn draft_cfg(&self, d: &p::ProviderDraft, kind: Kind) -> Result<(ProviderCfg, Option<ProviderCfg>, String), String> {
        let id = d.id.trim().to_string();
        let st = self.env.settings_get();
        let existing = st.providers.iter().find(|pv| Some(&pv.id) == d.editing.as_ref()).cloned();
        if d.editing.is_none() {
            if !valid_provider_id(&id) {
                return Err("provider id: lowercase letters, digits, - and _; must start with a letter".into());
            }
            if st.providers.iter().any(|pv| pv.id == id) {
                return Err(format!("A provider named `{id}` already exists."));
            }
        }
        let mut cfg = existing.clone().unwrap_or_else(|| ProviderCfg::new(&id, kind));
        cfg.kind = kind;
        cfg.base_url = (!d.base_url.trim().is_empty()).then(|| d.base_url.trim().to_string());
        cfg.default_model = (!d.model.trim().is_empty()).then(|| d.model.trim().to_string());
        let key_name = format!("{}-key", cfg.id);
        if !d.key.is_empty() {
            cfg.key_ref = Some(format!("vault:{key_name}"));
        } else if existing.is_none() && !kind.needs_key() {
            cfg.key_ref = None;
        }
        Ok((cfg, existing, key_name))
    }

    /// F-SDK-560: the provider form with the type Auto-detect, the same steps as the classic page (`save_provider_auto`): the id and the address are checked
    /// at once, then one job asks the server what it is, stores the key in the vault (only after the type was found) and saves the provider. The sentence of
    /// the job comes back through `take_done`. Nothing is saved when the server cannot say what it is.
    fn save_auto(&self, d: &p::ProviderDraft) -> Result<String, String> {
        self.env.need_admin()?;
        let id = d.editing.clone().unwrap_or_else(|| d.id.trim().to_string());
        if !valid_provider_id(&id) {
            return Err("provider id: lowercase letters, digits, - and _; must start with a letter".into());
        }
        let existing = self.env.settings_get().providers.into_iter().find(|pv| Some(&pv.id) == d.editing.as_ref());
        if d.editing.is_none() && self.env.settings_get().providers.iter().any(|pv| pv.id == id) {
            return Err(format!("A provider named `{id}` already exists."));
        }
        let url = d.base_url.trim().to_string();
        if lemonade::origin(&url).is_none() {
            return Err("Type the server's address (for example http://192.168.1.20:13305) so its type can be detected.".into());
        }
        let (key, model) = (d.key.expose().to_string(), d.model.trim().to_string());
        let ops = self.env.models.detect_ops();
        let svc = self.env.models.lemonade();
        self.job.start("detecting the server type", move || {
            let headers: Vec<(String, String)> = if key.is_empty() { vec![] } else { vec![("Authorization".into(), format!("Bearer {key}"))] };
            let server = lemonade::detect(&url, ops.quick_upstream().as_ref(), &headers)?;
            let prev = existing.clone();
            let mut cfg = existing.unwrap_or_else(|| ProviderCfg::new(&id, server.kind()));
            cfg.kind = server.kind();
            cfg.base_url = Some(server.base().to_string());
            if !model.is_empty() {
                cfg.default_model = Some(model);
            }
            if !key.is_empty() {
                cfg.key_ref = Some(format!("vault:{id}-key"));
            }
            cfg.save_check(prev.as_ref(), false)?; // the auto-detect path never grants the plain-http acknowledgement: the form shows the card first
            if !key.is_empty() {
                ops.secret_system_set(&format!("{id}-key"), &key).map_err(|e| e.to_string())?;
            }
            ops.provider_upsert(cfg)?;
            let extra = if server.kind() == Kind::Lemonade {
                match svc.refresh_lemonade(&id) {
                    Ok(list) => format!(" {} models read.", list.len()),
                    Err(e) => format!(" Its model list could not be read yet: {e}"),
                }
            } else {
                String::new()
            };
            Ok(format!("{}; saved as {id}.{extra}", server.found()))
        })?;
        Ok("Asking the server what it is...".into())
    }

    pub(crate) fn new(env: &Env) -> RealModels {
        RealModels { env: env.clone(), job: Job::new() }
    }

    fn models_summary(&self, pv: &ProviderCfg) -> String {
        if pv.kind == Kind::Lemonade {
            let list = self.env.models.lemonade().lemonade_cached(&pv.id);
            if list.is_empty() {
                return "models not read yet: Test the provider or open Lemonade models".into();
            }
            let installed = list.iter().filter(|m| m.downloaded || m.loaded).count();
            return format!("{installed} installed, {} available", list.len() - installed);
        }
        match pv.models.len() {
            0 => "no chat models yet (Test the provider)".into(),
            1 => "1 chat model saved".into(),
            n => format!("{n} chat models saved"),
        }
    }

    fn tidy_candidates(&self) -> Vec<Candidate> {
        let st = self.env.settings_get();
        let mut out = Vec::new();
        for pv in st.providers.iter().filter(|pv| pv.enabled) {
            let mut models: Vec<String> = pv.models.clone();
            models.extend(pv.default_model.clone());
            models.extend(self.env.models.agent().modelopts_cached_models(&pv.id).unwrap_or_default());
            models.sort();
            models.dedup();
            out.extend(models.into_iter().map(|m| Candidate { id: format!("{}/{m}", pv.id), label: format!("{} / {m}  ({})", pv.id, pv.kind.label()) }));
        }
        out
    }
}

/// Lane K2: the service rows of the group "Try without a key" in the assistant's choices, as the read-only lines of the page: `off` while the person has not
/// agreed, else `on` and what the core said about the limit. The rows of single models (two slashes in the id) are not services and are left out.
/// Lane K3: the Claude Code and Copilot logins (`Auth::SignedIn`) named for the Models page, read from the agents' own status. No token or account
/// is read here. Shared by the SDK Models panel's port and the classic Settings Models page.
pub(crate) fn signed_in_names(st: &dyn iyakki_agent_api::ExtStatusApi) -> Vec<String> {
    [(iyakki_extagentx::CLAUDE_CODE, "Claude Code"), (iyakki_extagentx::COPILOT, "Copilot")]
        .into_iter()
        .filter(|(id, _)| matches!(st.get(id), Some(s) if matches!(s.auth, iyakki_extagentx::Auth::SignedIn(_))))
        .map(|(_, name)| name.to_string())
        .collect()
}

pub(crate) fn keyless_rows(choices: Vec<iyakki_core_api::assistant::Choice>) -> Vec<p::KeylessRow> {
    use iyakki_ui_sdk::assistant::{COST_ON, KEYLESS_GROUP, KEYLESS_PREFIX};
    choices
        .into_iter()
        .filter(|c| c.provider == KEYLESS_GROUP && c.id.strip_prefix(KEYLESS_PREFIX).is_some_and(|rest| !rest.contains('/')))
        .map(|c| {
            let state = match c.cost.strip_prefix(COST_ON) {
                Some(rest) if rest.trim_start_matches([',', ' ']).is_empty() => "on".to_string(),
                Some(rest) => format!("on, {}", rest.trim_start_matches([',', ' '])),
                None => "off".to_string(),
            };
            p::KeylessRow { name: c.name, state }
        })
        .collect()
}

impl p::ModelsPort for RealModels {
    /// Lane K2: the keyless group, read from the assistant's own model list (the rows of the service carry the state in their cost words): no new core facet,
    /// no network, nothing written.
    fn keyless(&self) -> Vec<p::KeylessRow> {
        keyless_rows(self.env.core.assistant().models(&self.env.user))
    }

    /// Lane K3: the Claude Code and Copilot logins the person has, from the agents' own status (`Auth::SignedIn`). No token or account is read here.
    fn signed_in(&self) -> Vec<String> {
        signed_in_names(&*self.env.svc.ext_status())
    }

    fn overview(&self) -> p::Overview {
        let st = self.env.settings_get();
        let ai = self.env.models.agent().ai_profile().this_machine();
        let mine_off = self.env.models.agent().toolrouting_person_off(&self.env.dir, &self.env.user);
        let vision = match (self.env.models.lemonade().vision_model(None), st.vision.is_some()) {
            (Ok(pv), true) => pv.line(),
            (Ok(pv), false) => format!("automatic: {}", pv.line()),
            (Err(e), _) => format!("automatic: {}", e.message()),
        };
        p::Overview {
            // the agent the person chose (the Chat's own key, the one its chip keeps) is the chat model they see; else the machine's
            chat: self.chosen_agent().map(|a| a.label).or_else(|| choice_words(&st.chat)),
            embedding: choice_words(&st.embedding),
            tidy: choice_words(&st.tidy),
            vision,
            price_cents: u64::from(st.token_price_cents_per_mtok),
            routing: match (st.no_tool_routing, mine_off) {
                (true, _) => "off for everyone: every tool is offered".into(),
                (false, true) => "off for you: every tool is offered".into(),
                (false, false) => "on: only the tools the chat needs".into(),
            },
            this_machine: format!("{} ({})", ai.fits_line(), ai.tier_words()),
        }
    }

    fn providers(&self) -> Vec<p::ProviderRow> {
        let st = self.env.settings_get();
        st.providers
            .iter()
            .map(|pv| {
                let key = match &pv.key_ref {
                    None => p::KeyState::None,
                    Some(r) if r.starts_with("ext:") => p::KeyState::Provider,
                    Some(r) if self.env.models.secret_has_ref(r) => p::KeyState::Stored,
                    Some(_) => p::KeyState::Missing,
                };
                let url = if self.env.admin { pv.base_url.clone().unwrap_or_else(|| pv.kind.default_base().unwrap_or("").to_string()) } else { String::new() };
                p::ProviderRow {
                    id: pv.id.clone(),
                    kind: pv.kind.label().to_string(),
                    url,
                    key,
                    enabled: pv.enabled,
                    chat_active: st.chat.as_ref().is_some_and(|c| c.provider == pv.id),
                    writes_pdf: pv.native_pdf_output,
                    summary: self.models_summary(pv),
                    lemonade: pv.kind == Kind::Lemonade,
                    gemini: pv.id == iyakki_shared::gemini::PROVIDER_ID,
                    nvidia: pv.kind == Kind::Nvidia,
                    plain_http: pv.plain_http_ack,
                }
            })
            .collect()
    }

    fn kinds(&self) -> Vec<String> {
        // F-SDK-560: "Auto-detect" is last, as the port's contract says (the old page put it last too). To remove: drop the push and `save_auto`.
        let mut v: Vec<String> = Kind::ALL.iter().map(|k| k.label().to_string()).collect();
        v.push(AUTO_TYPE.to_string());
        v
    }

    fn default_url(&self, kind: usize) -> String {
        Kind::ALL.get(kind).and_then(|k| k.default_base()).unwrap_or("").to_string()
    }

    fn save_provider(&self, d: &p::ProviderDraft) -> Result<String, String> {
        self.env.need_admin()?;
        let Some(&kind) = Kind::ALL.get(d.kind) else { return self.save_auto(d) };
        let (mut cfg, existing, key_name) = self.draft_cfg(d, kind)?;
        // the one rule (D-SECR-6 and its addendum): consent counts only when the person pressed Allow for this very form
        cfg.save_check(existing.as_ref(), d.plain_http_ack)?; // before touching the vault: a rejected form stores nothing
        if !d.key.is_empty() {
            store_system(&self.env, &key_name, &d.key)?;
        }
        if d.plain_http_ack && cfg.plain_http_ack {
            self.env.settings_update(&mut |s| s.put_provider_consented(cfg.clone()))?;
        } else {
            self.env.settings_update(&mut |s| s.put_provider(cfg.clone()))?;
        }
        Ok(format!("{} ({}) saved.", cfg.id, cfg.kind.label()))
    }

    fn plain_http_card(&self, d: &p::ProviderDraft) -> Option<p::PlainHttpCard> {
        let kind = *Kind::ALL.get(d.kind)?;
        let (mut cfg, existing, _) = self.draft_cfg(d, kind).ok()?;
        if d.plain_http_ack || existing.as_ref().is_some_and(|e| e.plain_http_ack) && cfg.save_check(existing.as_ref(), false).is_ok() {
            return None;
        }
        cfg.plain_http_ack = false;
        cfg.plain_http_consent_needed().then(|| {
            let (title, body) = cfg.plain_http_card();
            p::PlainHttpCard { title, body, audit_detail: cfg.plain_http_audit_detail() }
        })
    }

    fn remove_provider(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        match self.env.settings.lock().map(|mut g| g.remove_provider(id)) {
            Ok(Ok(())) => Ok(format!("Removed provider `{id}`.")),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("The settings are busy; try again.".into()),
        }
    }

    fn toggle_enabled(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let now = self.env.settings_get().providers.iter().find(|x| x.id == id).map(|x| x.enabled).ok_or("No such provider.")?;
        self.env.settings_update(&mut |s| {
            if let Some(x) = s.providers.iter_mut().find(|x| x.id == id) {
                x.enabled = !now;
            }
        })?;
        Ok(format!("{id} {}.", if now { "disabled" } else { "enabled" }))
    }

    fn toggle_pdf_output(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let to = !self.env.settings_get().providers.iter().find(|x| x.id == id).map(|x| x.native_pdf_output).ok_or("No such provider.")?;
        self.env.settings_update(&mut |s| {
            if let Some(x) = s.providers.iter_mut().find(|x| x.id == id) {
                x.native_pdf_output = to;
            }
        })?;
        Ok(if to { format!("{id} is marked as writing PDF files itself: the assistant's pdf_create is not offered with it.") } else { format!("{id} is offered the assistant's pdf_create again.") })
    }

    fn set_key(&self, id: &str, key: &Secret) -> Result<String, String> {
        self.env.need_admin()?;
        let name = format!("{id}-key");
        store_system(&self.env, &name, key)?;
        let r = format!("vault:{name}");
        self.env.settings_update(&mut |s| {
            if let Some(x) = s.providers.iter_mut().find(|x| x.id == id) {
                x.key_ref = Some(r.clone());
            }
        })?;
        Ok(format!("Key for {id} stored in the system vault."))
    }

    fn add_nvidia(&self, key: &Secret) -> Result<String, String> {
        self.env.need_admin()?;
        use iyakki_shared::providers::NVIDIA_KEY_PREFIX;
        let k = key.expose();
        if !k.starts_with(NVIDIA_KEY_PREFIX) || k.len() < 20 || k.chars().any(char::is_whitespace) {
            return Err(format!("An NVIDIA key starts with {NVIDIA_KEY_PREFIX} and has no spaces. Copy the whole key again from build.nvidia.com."));
        }
        let mut cfg = self.env.settings_get().providers.into_iter().find(|pv| pv.id == "nvidia").unwrap_or_else(|| ProviderCfg::new("nvidia", Kind::Nvidia));
        cfg.kind = Kind::Nvidia;
        cfg.enabled = true;
        cfg.key_ref = Some("vault:nvidia-key".into());
        let prev = self.env.settings_get().providers.into_iter().find(|pv| pv.id == "nvidia");
        cfg.save_check(prev.as_ref(), false)?;
        store_system(&self.env, "nvidia-key", key)?;
        self.env.settings_update(&mut |s| s.put_provider(cfg.clone()))?;
        self.start_test("nvidia")?;
        Ok("NVIDIA NIM added. Testing the key and listing the models; then choose a chat model.".into())
    }

    fn agent_candidates(&self, role: ModelRole) -> Vec<Candidate> {
        if role != ModelRole::Chat {
            return Vec::new();
        }
        super::super::agent_choices::offered(self.env.core.assistant(), &self.env.user).into_iter().map(|a| Candidate { id: a.id, label: a.label }).collect()
    }

    fn candidates(&self, role: ModelRole, provider: &str) -> Vec<Candidate> {
        let st = self.env.settings_get();
        let Some(pv) = st.providers.iter().find(|x| x.id == provider) else {
            return match role {
                // F-SDK-8901: the models the core lists for this person (the ids the Chat's shortening reads back); automatic first
                ModelRole::Shorten => {
                    let mut v = vec![Candidate { id: AUTO.into(), label: "(automatic: a small local model, else the model picked in the chat)".into() }];
                    v.extend(self.env.core.assistant().models(&self.env.user).into_iter().map(|c| Candidate { label: if c.label.is_empty() { c.id.clone() } else { c.label.clone() }, id: c.id }));
                    v
                }
                ModelRole::Tidy => {
                    let mut v = vec![Candidate { id: AUTO.into(), label: "(the chat model: nothing separate for tidying)".into() }];
                    v.extend(self.tidy_candidates());
                    v
                }
                ModelRole::Vision => {
                    let mut v = vec![Candidate { id: AUTO.into(), label: "(automatic: the chat model if it can see pictures, else one picked)".into() }];
                    v.extend(self.env.models.lemonade().vision_candidates().iter().map(|c| Candidate { id: format!("{}/{}", c.provider, c.model), label: c.label() }));
                    v
                }
                _ => vec![],
            };
        };
        match role {
            ModelRole::Chat => pv.models.iter().map(|m| Candidate { id: m.clone(), label: m.clone() }).collect(),
            ModelRole::Embedding => {
                let mut v = vec![Candidate { id: AUTO.into(), label: "(built-in hashing embeddings)".into() }];
                if pv.kind == Kind::Lemonade {
                    v.extend(pv.model_kinds.iter().filter(|(_, k)| k.as_str() == "embeddings").map(|(m, _)| Candidate { id: m.clone(), label: m.clone() }));
                } else {
                    v.extend(pv.models.iter().map(|m| Candidate { id: m.clone(), label: m.clone() }));
                }
                v
            }
            _ => vec![],
        }
    }

    fn shorten_model(&self) -> Option<String> {
        self.env.core.app_data().get(&self.env.user, super::super::sdk_apps::CHAT_APP, SHORTEN_KEY)
    }

    fn choose(&self, role: ModelRole, provider: &str, id: &str) -> Result<String, String> {
        // F-SDK-8901: the shortening model is the person's own setting in the Chat app's data (the key the real chat desk reads); every other choice here is
        // the machine's and stays an administrator's. Only a model the core lists for this person is kept (stricter than keeping any text).
        if role == ModelRole::Shorten {
            if self.env.guest {
                return Err("A guest cannot keep a setting.".into());
            }
            let app = super::super::sdk_apps::CHAT_APP;
            if id.is_empty() || id == AUTO {
                self.env.core.app_data().remove(&self.env.user, app, SHORTEN_KEY)?;
                return Ok("Shortening model: automatic (a small local model, else the model picked in the chat).".into());
            }
            if !self.env.core.assistant().models(&self.env.user).iter().any(|c| c.id == id) {
                return Err(format!("{id} is not one of the models listed for you."));
            }
            self.env.core.app_data().set(&self.env.user, app, SHORTEN_KEY, id)?;
            return Ok(format!("Shortening model: {id}. The Chat's Compress switch sends your waiting messages there."));
        }
        // 2026-12-16: an agent as the chat model is the person's own pick, kept where the Chat's chip keeps its pick (so the Chat opens on it); only a row the
        // core lists for them is kept
        if role == ModelRole::Chat && id.starts_with(super::super::agent_choices::EXT) {
            if self.env.guest {
                return Err("A guest cannot keep a setting.".into());
            }
            let Some(a) = super::super::agent_choices::offered(self.env.core.assistant(), &self.env.user).into_iter().find(|a| a.id == id) else {
                return Err(format!("{id} is not one of the agents listed for you."));
            };
            self.env.core.app_data().set(&self.env.user, super::super::sdk_apps::CHAT_APP, super::super::chat_sdk::MODEL_KEY, id)?;
            return Ok(format!("chat model: {}.", a.label));
        }
        self.env.need_admin()?;
        if role == ModelRole::Chat {
            // a provider's model is the chat model again: an agent pick of the person's own gives way to it
            if self.chosen_agent().is_some() {
                self.env.core.app_data().remove(&self.env.user, super::super::sdk_apps::CHAT_APP, super::super::chat_sdk::MODEL_KEY)?;
            }
        }
        let split = |s: &str| s.split_once('/').map(|(a, b)| ModelChoice { provider: a.into(), model: b.into() });
        match role {
            ModelRole::Chat => {
                let (prov, model) = (provider.to_string(), id.to_string());
                self.env.settings_update(&mut |s| {
                    s.chat = Some(ModelChoice { provider: prov.clone(), model: model.clone() });
                    if let Some(pr) = s.providers.iter_mut().find(|x| x.id == prov) {
                        pr.default_model = Some(model.clone());
                    }
                })?;
                Ok(format!("chat model: {provider} / {id}."))
            }
            ModelRole::Embedding => {
                let choice = if id.is_empty() { None } else { Some(ModelChoice { provider: provider.to_string(), model: id.to_string() }) };
                match self.env.settings.lock().map(|mut g| g.set_embedding(choice)) {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => return Err(e.to_string()),
                    Err(_) => return Err("The settings are busy; try again.".into()),
                }
                let extra = if !id.is_empty() && self.env.models.lemonade().reindex_stale_in_background() { " Existing documents are being re-embedded in the background." } else { "" };
                Ok(if id.is_empty() { "embedding model: the built-in hashing embeddings.".to_string() } else { format!("embedding model: {provider} / {id}.{extra}") })
            }
            ModelRole::Vision => {
                let choice = if id.is_empty() { None } else { split(id) };
                self.env.settings_update(&mut |s| s.vision = choice.clone())?;
                self.env.svc.clear_vision_cache();
                Ok(match &choice {
                    Some(c) => format!("Vision model: {} / {}. Pictures shown to a model go there.", c.provider, c.model),
                    None => "Vision model: automatic (the chat model if it can see pictures, else one picked from the providers).".to_string(),
                })
            }
            ModelRole::Shorten => unreachable!("handled above"),
            ModelRole::Tidy => {
                let choice = if id.is_empty() { None } else { split(id) };
                self.env.settings_update(&mut |s| s.tidy = choice.clone())?;
                Ok(match &choice {
                    Some(c) => format!("Tidy model: {} / {}. Dictated wording and the Assistant pane go there (text on another machine still asks first).", c.provider, c.model),
                    None => "Tidy model: the chat model.".to_string(),
                })
            }
        }
    }

    fn set_price(&self, cents: u64) -> Result<String, String> {
        self.env.need_admin()?;
        let v = u32::try_from(cents).map_err(|_| "enter a whole number of cents (0 or more)".to_string())?;
        self.env.settings_update(&mut |s| s.token_price_cents_per_mtok = v)?;
        Ok(format!("Agent token price: {v} cents per million tokens."))
    }

    fn toggle_routing_machine(&self) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| s.no_tool_routing = !s.no_tool_routing)?;
        let off = self.env.settings_get().no_tool_routing;
        Ok(format!("Tool routing {}.", if off { "off: the model is offered every tool (more tokens per request)" } else { "on: the model is offered the tools the chat needs" }))
    }

    fn lesson_pictures_on(&self) -> bool {
        self.env.settings_get().learn_lesson_pictures
    }

    fn toggle_lesson_pictures(&self) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| s.learn_lesson_pictures = !s.learn_lesson_pictures)?;
        Ok(format!("Pictures in LEARN lessons {}.", if self.env.settings_get().learn_lesson_pictures { "on: lessons may ask the picture model (a failed call writes the lesson without pictures)" } else { "off: the picture model is not called" }))
    }

    fn toggle_routing_mine(&self) -> Result<String, String> {
        let agent = self.env.models.agent();
        let off = !agent.toolrouting_person_off(&self.env.dir, &self.env.user);
        agent.toolrouting_set_person_off(&self.env.dir, &self.env.user, off)?;
        let machine_off = self.env.settings_get().no_tool_routing;
        Ok(agent.toolrouting_summary(&self.env.dir, &self.env.user, machine_off))
    }

    fn start_test(&self, id: &str) -> Result<(), String> {
        let m = &self.env.models;
        let ai = m.ai();
        let plain = m.plain_error();
        ai.provider_check(id)?;
        let (id, settings) = (id.to_string(), self.env.settings.clone());
        self.job.start(&format!("testing {id}"), move || match ai.provider_test(&id) {
            Ok(r) => {
                let n = r.models.len();
                let models = r.models.clone();
                // the list is kept (a Lemonade server's typed list too: the facet refreshed it)
                let kept = settings.lock().map(|mut g| {
                    g.update(|s| {
                        if let Some(pv) = s.providers.iter_mut().find(|x| x.id == id) {
                            pv.models = models;
                        }
                    })
                });
                match kept {
                    Ok(Ok(())) => Ok(format!("{id}: connected in {} ms, {n} model(s) available", r.latency_ms)),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err("The settings are busy; try again.".into()),
                }
            }
            Err(e) => Err(format!("{id}: {}", plain(&id, &e))),
        })
    }

    fn start_chat_test(&self) -> Result<(), String> {
        let Some(choice) = self.env.settings_get().chat.clone() else { return Err("Choose a chat model first.".into()) };
        let ai = self.env.models.ai();
        let plain = self.env.models.plain_error();
        self.job.start("asking the model", move || {
            match ai.provider_chat(&choice.provider, &choice.model, &[iyakki_shared::chat::Message::user("Reply with the single word: OK")]) {
                Ok(t) => Ok(format!("{} / {} replied: {}", choice.provider, choice.model, t.chars().take(80).collect::<String>())),
                Err(e) => Err(format!("{}: {}", choice.provider, plain(&choice.provider, &e))),
            }
        })
    }

    /// F-SDK-560: "Check my models", the old page's call (`AgentTester::check_models`, NVIDIA keys only; it spends the rate limit and the panel asked first).
    fn start_check_models(&self, provider: &str) -> Result<(), String> {
        self.env.need_admin()?;
        let tester = self.env.agents.agent_tester();
        let id = provider.to_string();
        self.job.start("checking which models your key can use", move || tester.check_models(&id))
    }

    fn start_detect(&self) -> Result<(), String> {
        let svc = self.env.models.lemonade();
        self.job.start("looking for Ollama and Lemonade on this machine", move || {
            let found = svc.detect_local_servers();
            if found.is_empty() {
                Err("No Ollama or Lemonade server answered on this machine (ports 11434, 13305 and 8000). Start one, or add a server on another machine with Add.".into())
            } else {
                Ok(found.join(" \u{b7} "))
            }
        })
    }
}

// ---- Lemonade -------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealLemonade {
    env: Env,
    job: Job,
}

area_port!(RealLemonade);
job_port!(RealLemonade);

impl RealLemonade {
    pub(crate) fn new(env: &Env) -> RealLemonade {
        RealLemonade { env: env.clone(), job: Job::new() }
    }

    fn base(&self, provider: &str) -> Option<String> {
        self.env.settings_get().providers.into_iter().find(|pv| pv.id == provider).and_then(|pv| pv.base().ok())
    }
}

impl p::LemonadePort for RealLemonade {
    fn servers(&self) -> Vec<String> {
        self.env.settings_get().providers.iter().filter(|pv| pv.kind == Kind::Lemonade).map(|pv| pv.id.clone()).collect()
    }

    fn place(&self, provider: &str) -> String {
        let base = self.base(provider);
        let host = base.as_deref().and_then(iyakki_sec::url_host).unwrap_or_default();
        let place = base.map(|b| self.env.models.agent().helpers_b4().locality_label(&b)).unwrap_or("");
        format!("{host}, {place}")
    }

    fn models(&self, provider: &str) -> Vec<p::LemModelRow> {
        self.env
            .models
            .lemonade()
            .lemonade_cached(provider)
            .iter()
            .map(|m| {
                let mut actions = Vec::new();
                if lemonade::is_collection(m) {
                    // F-SDK-560: an Omni collection is used whole, completed first when a part is missing, and the last use is undone
                    let svc = self.env.models.lemonade();
                    actions.push(p::LemAction::UseAllParts);
                    if svc.collection_review(provider, &m.id).is_ok_and(|r| r.needs_install) {
                        actions.push(p::LemAction::InstallParts);
                    }
                    if svc.parts_undo_available().is_some_and(|(pv, c)| pv == provider && c == m.id) {
                        actions.push(p::LemAction::UndoParts);
                    }
                } else if !m.downloaded {
                    actions.push(p::LemAction::Pull);
                } else {
                    match m.kind {
                        ModelType::Chat | ModelType::Vision => actions.push(p::LemAction::UseChat),
                        ModelType::Embeddings => actions.push(p::LemAction::UseEmbed),
                        ModelType::Image => actions.push(p::LemAction::UsePictures),
                        ModelType::SpeechToText => actions.push(p::LemAction::UseStt),
                        ModelType::TextToSpeech => actions.push(p::LemAction::UseVoice),
                        ModelType::Reranking | ModelType::Other => {}
                    }
                    actions.push(if m.loaded { p::LemAction::Unload } else { p::LemAction::Load });
                }
                p::LemModelRow { id: m.id.clone(), kind: m.kind.label().to_string(), status: m.status().to_string(), size: m.size_text(), downloaded: m.downloaded, loaded: m.loaded, actions }
            })
            .collect()
    }

    fn pulls(&self, provider: &str) -> Vec<p::PullRow> {
        self.env.models.lemonade().pull_status().into_iter().filter(|x| x.provider == provider).map(|x| {
            let (percent, note) = match (&x.error, x.done) {
                (Some(e), _) => (None, format!("failed: {e}")),
                (None, true) => (Some(100u8), "downloaded".to_string()),
                (None, false) if x.total > 0 => (Some((x.completed * 100 / x.total).min(100) as u8), x.status.clone()),
                (None, false) => (None, x.status.clone()),
            };
            p::PullRow { model: x.model.clone(), percent, note }
        }).collect()
    }

    fn compute(&self) -> String {
        if self.env.models.lemonade().lemonade_compute_backend(&self.env.user).current() == iyakki_shared::gpu_steps::Compute::Gpu { "GPU".into() } else { "CPU".into() }
    }

    fn start_refresh(&self, provider: &str) -> Result<(), String> {
        let (svc, id) = (self.env.models.lemonade(), provider.to_string());
        self.job.start("reading the Lemonade models", move || svc.refresh_lemonade(&id).map(|l| format!("{id}: {} models read.", l.len())).map_err(|e| format!("{id}: {e}")))
    }

    fn use_model(&self, provider: &str, model: &str, what: p::LemAction, voice: Option<&str>) -> Result<String, String> {
        self.env.need_admin()?;
        let svc = self.env.models.lemonade();
        match what {
            p::LemAction::UseChat => {
                let (prov, m) = (provider.to_string(), model.to_string());
                self.env.settings_update(&mut |s| {
                    s.chat = Some(ModelChoice { provider: prov.clone(), model: m.clone() });
                    if let Some(pr) = s.providers.iter_mut().find(|x| x.id == prov) {
                        pr.default_model = Some(m.clone());
                    }
                })?;
                Ok(format!("chat model: {provider} \u{b7} {model}."))
            }
            p::LemAction::UseEmbed => {
                let m = ModelChoice { provider: provider.to_string(), model: model.to_string() };
                self.env.settings_update(&mut |s| s.embedding = Some(m.clone()))?;
                let extra = if svc.reindex_stale_in_background() { " Existing documents are being re-embedded in the background." } else { "" };
                Ok(format!("embedding model: {provider} \u{b7} {model}.{extra}"))
            }
            p::LemAction::UsePictures => match self.env.models.story_store() {
                None => Err("The story store is not served over the UI socket yet.".into()),
                Some(store) => {
                    let mut prefs = store.load_prefs();
                    prefs.picture_model = Some(ModelChoice { provider: provider.to_string(), model: model.to_string() });
                    store.save_prefs(&prefs).map(|_| format!("TALES pictures are drawn with {model} on {provider} (your choice; Lemonade loads it on the first picture, which can take a while)."))
                }
            },
            p::LemAction::UseStt => svc.use_lemonade_stt(provider, model),
            p::LemAction::UseVoice => svc.use_lemonade_voice(provider, model, voice).map(|m| format!("{m} TALES and chat replies are read with it.")),
            _ => Err(CLASSIC.to_string()),
        }
    }

    fn voices(&self, model: &str) -> Vec<String> {
        lemonade::voices_for(model).into_iter().map(str::to_string).collect()
    }

    fn start_pull(&self, provider: &str, model: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.models.lemonade().pull_model_for(&self.env.user, provider, model)?;
        Ok(format!("Downloading {model} into {provider}; the progress shows below."))
    }

    /// F-SDK-560: the parts of an Omni collection, one line each, with their state.
    fn parts(&self, provider: &str, collection: &str) -> Vec<String> {
        match self.env.models.lemonade().collection_review(provider, collection) {
            Ok(r) if r.plan.parts.is_empty() => vec![format!("listed once it is downloaded ({})", r.collection.size_text())],
            Ok(r) => r.plan.parts.iter().map(|pv| format!("{} \u{b7} {}", pv.title(), pv.state())).collect(),
            // F-SDK-7498: a review the core did not answer is not a collection with no part
            Err(e) => vec![format!("the core did not answer, so the parts cannot be listed now ({e}); open this page again to try again")],
        }
    }

    /// F-SDK-560: Use all parts, the old call; a collection with a missing part or with no part for one of the four things is refused with the old words, and
    /// the question's yes also allows speech to go to a server on another machine (the card said where it runs).
    fn use_all_parts(&self, provider: &str, collection: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let svc = self.env.models.lemonade();
        let r = svc.collection_review(provider, collection).map_err(|_| format!("{collection} is no longer listed on {provider}."))?;
        if r.needs_install {
            return Err(format!("{collection} is not complete on {provider}. Missing: {}. Install the missing parts first.", r.missing_lines().join("; ")));
        }
        let lacking = r.plan.lacking();
        if !lacking.is_empty() {
            return Err(format!("{collection} has no part for {}, so it cannot be used for all four. Nothing was changed.", lacking.join(", ")));
        }
        let base = self.base(provider).ok_or("That server has no address.")?;
        if !svc.speech_server_allowed(&base) {
            self.env.audit("settings.voice.remote_ok", &self.env.models.agent().helpers_b4().speech_server_of(&base));
            svc.allow_speech_server(&base)?;
        }
        let store = self.env.models.story_store().ok_or("The story store is not served over the UI socket yet.")?;
        svc.use_all_parts(provider, collection, &store)
    }

    fn install_missing_parts(&self, provider: &str, collection: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let ids = self.env.models.lemonade().install_missing_parts(provider, collection)?;
        Ok(format!("Downloading {} into {provider}; the progress shows below. Choose Use all parts again when it is done.", ids.join(", ")))
    }

    fn undo_all_parts(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let store = self.env.models.story_store().ok_or("The story store is not served over the UI socket yet.")?;
        self.env.models.lemonade().undo_all_parts(&store)
    }

    fn start_load(&self, provider: &str, model: &str, load: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let (svc, prov, m) = (self.env.models.lemonade(), provider.to_string(), model.to_string());
        let words = if load { format!("loading {model} (a large model takes a while)") } else { format!("unloading {model}") };
        self.job.start(&words, move || svc.lemonade_load(&prov, &m, load))
    }

    fn needs_remote_yes(&self, provider: &str) -> Option<String> {
        let base = self.base(provider)?;
        (!self.env.models.lemonade().speech_server_allowed(&base)).then(|| iyakki_sec::url_host(&base).unwrap_or_default())
    }

    fn allow_remote(&self, provider: &str) -> Result<(), String> {
        self.env.need_admin()?;
        let base = self.base(provider).ok_or("That server has no address.")?;
        self.env.models.lemonade().allow_speech_server(&base)
    }

    fn start_compute_toggle(&self) -> Result<(), String> {
        self.env.need_admin()?;
        use iyakki_shared::gpu_steps::Compute;
        let be = self.env.models.lemonade().lemonade_compute_backend(&self.env.user);
        let next = if be.current() == Compute::Gpu { Compute::Cpu } else { Compute::Gpu };
        self.job.start(if next == Compute::Gpu { "moving Lemonade to the GPU" } else { "moving Lemonade to the CPU" }, move || be.set(next))
    }

    // F-AI-23: where the server runs, what it holds in memory and how long an unused model stays: the core's calls behind the compute object,
    // read once per beat by the page (the lines themselves are kept by the core and read on a thread of its own)
    fn state(&self) -> p::LemState {
        let be = self.env.models.lemonade().lemonade_compute_backend(&self.env.user);
        p::LemState { compute: if be.current() == iyakki_shared::gpu_steps::Compute::Gpu { "GPU".into() } else { "CPU".into() }, in_memory: be.memory_lines(), keep: be.keep_loaded() }
    }

    fn start_memory(&self, what: p::MemAct) -> Result<(), String> {
        self.env.need_admin()?;
        let be = self.env.models.lemonade().lemonade_compute_backend(&self.env.user);
        match what {
            p::MemAct::Keep(label) => {
                let word = label.clone();
                self.job.start("changing how long a model stays loaded", move || be.set_keep_loaded(&word))?;
                self.env.audit("settings.lemonade.keep_loaded", &label);
            }
            p::MemAct::UnloadAll => {
                self.job.start("unloading every model", move || be.unload_now())?;
                self.env.audit("settings.lemonade.unload_all", "lemonade");
            }
        }
        Ok(())
    }
}

// ---- Gemini ---------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealGemini {
    env: Env,
    job: Job,
}

area_port!(RealGemini);
job_port!(RealGemini);

impl RealGemini {
    pub(crate) fn new(env: &Env) -> RealGemini {
        RealGemini { env: env.clone(), job: Job::new() }
    }
}

impl p::GeminiPort for RealGemini {
    fn state(&self) -> p::GeminiState {
        use iyakki_shared::gemini::{self, ConsentState, Tier};
        let c = gemini::load(&self.env.dir);
        let st = self.env.settings_get();
        let (use_chat, use_stt) = (st.chat.as_ref().is_some_and(|m| m.provider == gemini::PROVIDER_ID), matches!(st.voice.stt, Some(iyakki_shared::voice::SpeechEngine::Gemini { .. })));
        p::GeminiState {
            key_stored: self.env.models.secret_has_ref(gemini::KEY_REF),
            paid: c.tier == Tier::Paid,
            chat_model: c.chat_model.clone(),
            stt_model: c.stt_model.clone(),
            use_chat,
            use_stt,
            consent: match gemini::consent_state(&self.env.dir, &self.env.user) {
                ConsentState::Given { date } => p::Consent::Given(date),
                ConsentState::OtherTier { date, .. } => p::Consent::OtherTier(date),
                ConsentState::Missing => p::Consent::Missing,
            },
            limits: gemini::FREE_LIMITS.to_string(),
            card: gemini::consent_card(c.tier),
        }
    }

    fn save(&self, d: &p::GeminiDraft) -> Result<String, String> {
        use iyakki_shared::gemini::{self, Tier};
        self.env.need_admin()?;
        if !d.key.is_empty() {
            store_system(&self.env, gemini::KEY_NAME, &d.key)?;
        }
        let ch = gemini::Change {
            tier: Some(if d.paid { Tier::Paid } else { Tier::Free }),
            enabled: Some(true),
            chat_model: Some(d.chat_model.clone()).filter(|m| !m.is_empty()).or_else(|| Some(gemini::DEFAULT_CHAT_MODEL.to_string())),
            stt_model: Some(d.stt_model.clone()).filter(|m| !m.is_empty()).or_else(|| Some(gemini::DEFAULT_STT_MODEL.to_string())),
            use_chat: Some(d.use_chat),
            use_stt: Some(d.use_stt),
        };
        let sref = self.env.models.settings_ref();
        gemini::apply(&self.env.dir, &sref, &ch)?;
        Ok("Google Gemini is set up. Nothing is sent to Google until you say Yes on the consent card.".into())
    }

    fn give_consent(&self) -> Result<String, String> {
        iyakki_shared::gemini::grant(&self.env.dir, &self.env.user)?;
        Ok("Your yes is kept. A test follows.".into())
    }

    fn revoke_consent(&self) -> Result<String, String> {
        iyakki_shared::gemini::revoke(&self.env.dir, &self.env.user)?;
        Ok("Your yes is taken back. Nothing is sent to Google until you say yes again.".into())
    }

    fn start_test(&self) -> Result<(), String> {
        use iyakki_shared::gemini;
        gemini::allowed(&self.env.dir, &self.env.user)?;
        let pinger = self.env.models.gemini_pinger();
        let c = gemini::load(&self.env.dir);
        self.job.start("asking Google Gemini", move || pinger.ping(&c.stt_model, gemini::KEY_REF, c.tier).map(|t| format!("Google Gemini ({}) answered: {t}", c.stt_model)))
    }
}

// ---- Model host -----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealModelHost {
    env: Env,
    job: Job,
    found: Arc<Mutex<Vec<mh::Found>>>,
    report: Arc<Mutex<Option<String>>>,
    /// The host a test was made for and what it answered, so "Test and add" does not test twice (address, key and the report).
    known: Arc<Mutex<Option<(String, mh::TestReport)>>>,
}

area_port!(RealModelHost);
job_port!(RealModelHost);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl RealModelHost {
    pub(crate) fn new(env: &Env) -> RealModelHost {
        RealModelHost { env: env.clone(), job: Job::new(), found: Default::default(), report: Default::default(), known: Default::default() }
    }

    fn new_host(&self, d: &p::HostDraft) -> NewHost {
        let app = ServerApp::ALL[d.server.min(ServerApp::ALL.len() - 1)];
        NewHost { nickname: d.nickname.clone(), preset: if d.mac { Preset::Mac } else { Preset::Pc }, address: d.address.clone(), default_port: app.default_port(), key: d.key.expose().to_string(), confirm: d.confirm.clone(), model: None }
    }
}

impl p::ModelHostPort for RealModelHost {
    fn hosts(&self) -> Vec<p::HostRow> {
        Hosts::new(&self.env.dir).list().into_iter().map(|h| p::HostRow { id: h.id.clone(), label: format!("{} {}", h.label(), h.target().authority()), in_cluster: h.in_cluster }).collect()
    }

    fn servers(&self) -> Vec<String> {
        ServerApp::ALL.iter().map(|a| a.title().to_string()).collect()
    }

    fn public_word(&self) -> String {
        mh::PUBLIC_WORD.to_string()
    }

    fn check(&self, d: &p::HostDraft, need_name: bool) -> Result<(), String> {
        let n = self.new_host(d);
        if need_name || !d.nickname.is_empty() {
            mh::provider_id(n.preset, &n.nickname)?;
        }
        n.target().map(|_| ())
    }

    fn start_test(&self, d: &p::HostDraft, add: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let n = self.new_host(d);
        let t = n.target()?;
        if add {
            mh::provider_id(n.preset, &n.nickname)?;
        }
        let fp = format!("{}|{}", t.authority(), n.key);
        let known = lock(&self.known).clone().filter(|(f, _)| *f == fp).map(|r| r.1);
        let (lim_models, lim_chat) = (Limits::models(), Limits::chat());
        let ops = self.env.models.modelhost_ops();
        let (report_slot, known_slot) = (self.report.clone(), self.known.clone());
        self.job.start(if add { "testing, then adding the host to Models" } else { "testing the model host" }, move || {
            let key = (!n.key.is_empty()).then_some(n.key.as_str());
            let report = match known {
                Some(r) => r,
                None => mh::test(&t, key, None, n.confirm_public(), &lim_models, &lim_chat).map_err(|e| e.message())?,
            };
            *lock(&report_slot) = Some(report.summary());
            *lock(&known_slot) = Some((fp, report.clone()));
            if !add {
                return Ok(report.summary());
            }
            let h = ops.add(&n, &report)?;
            Ok(format!("Added to Models as {} (default model {}). {} It is {}; choose it as the chat model on its row.", h.id, report.default_model.as_deref().unwrap_or("none yet"), report.summary(), h.label()))
        })
    }

    fn start_scan(&self) -> Result<(), String> {
        self.env.need_admin()?;
        let slot = self.found.clone();
        self.job.start("scanning your local network for model servers", move || {
            let lan = mh::lan_interfaces();
            let Some((ip, prefix, _)) = lan.first() else { return Err("This machine has no connection to a local network (private address) to scan.".into()) };
            let targets: Vec<IpAddr> = mh::scan_targets(*ip, *prefix).into_iter().map(IpAddr::V4).collect();
            let found = mh::scan(&targets, &ScanOpts::default(), &AtomicBool::new(false));
            let n = found.len();
            *lock(&slot) = found;
            Ok(format!("{n} server(s) found on your network."))
        })
    }

    fn found(&self) -> Vec<p::FoundRow> {
        lock(&self.found).iter().map(|f| p::FoundRow { address: format!("{}:{}", f.ip, f.port), app: f.line() }).collect()
    }

    fn report(&self) -> Option<String> {
        lock(&self.report).clone()
    }

    fn start_host_action(&self, id: &str, act: p::HostAct) -> Result<(), String> {
        self.env.need_admin()?;
        let hosts = Hosts::new(&self.env.dir);
        let h = hosts.get(id).ok_or_else(|| format!("No model host named {id}."))?;
        let ops = self.env.models.modelhost_ops();
        let data = self.env.dir.clone();
        let kube: Arc<dyn Kube + Send + Sync> = self.env.models.modelhost_kube();
        let words = format!("{} {id}", act.word());
        self.job.start(&words, move || match act {
            p::HostAct::Test => ops.test(&h.id).map(|r| r.summary()),
            p::HostAct::Publish | p::HostAct::Unpublish => {
                let publish = act == p::HostAct::Publish;
                let r = if publish { mh::publish(&*kube, &data, &h).map(|_| format!("Published: pods in the cluster call {} (namespace {}). {}", h.cluster_url(), mh::NAMESPACE, mh::NETWORK_POLICY_NOTE)) } else { mh::unpublish(&*kube, &h.id).map(|_| format!("Removed {} from the cluster.", h.id)) };
                if r.is_ok() {
                    let _ = Hosts::new(&data).upsert(mh::Host { in_cluster: publish, ..h });
                }
                r
            }
            p::HostAct::ClusterTest => mh::test_from_cluster(&*kube, &data, &h, Duration::from_secs(150), Duration::from_secs(2), &|d| std::thread::sleep(d)).and_then(|c| if c.dns && c.http { Ok(c.message(&h)) } else { Err(c.message(&h)) }),
            p::HostAct::Remove => {
                let mut note = String::new();
                if h.in_cluster {
                    note = match mh::unpublish(&*kube, &h.id) {
                        Ok(()) => " Its cluster Service was removed too.".into(),
                        Err(e) => format!(" Its cluster Service could not be removed ({e})."),
                    };
                }
                ops.remove(&h.id).map(|_| format!("Removed {} from Models.{note} Its key (if any) stays in the vault until you delete it there.", h.id))
            }
        })
    }
}

// ---- Model options --------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealModelOpts {
    env: Env,
    job: Job,
    list: Arc<Mutex<Option<(String, bool, Result<Vec<String>, String>)>>>,
}

area_port!(RealModelOpts);
job_port!(RealModelOpts);

impl RealModelOpts {
    pub(crate) fn new(env: &Env) -> RealModelOpts {
        RealModelOpts { env: env.clone(), job: Job::new(), list: Default::default() }
    }

    fn model_of(&self, pv: &ProviderCfg) -> Option<String> {
        let st = self.env.settings_get();
        st.chat.as_ref().filter(|c| c.provider == pv.id).map(|c| c.model.clone()).or_else(|| pv.default_model.clone())
    }
}

impl p::ModelOptsPort for RealModelOpts {
    fn targets(&self) -> Vec<p::OptTarget> {
        use iyakki_shared::modelopts as mo;
        self.env
            .settings_get()
            .providers
            .iter()
            .filter(|pv| pv.kind != Kind::Lemonade)
            .map(|pv| {
                let model = self.model_of(pv);
                let (rows, summary) = match &model {
                    Some(m) => {
                        let o = mo::get(&self.env.dir, &pv.id, m);
                        let rows = mo::FIELDS.iter().map(|f| p::OptRow { field: (*f).to_string(), value: o.show(f), note: mo::used_by(pv.kind, f).err().map(|w| w.to_string()).unwrap_or_default() }).collect();
                        (rows, o.summary())
                    }
                    None => (vec![], "no chat model chosen".to_string()),
                };
                let warning = model.as_ref().and_then(|m| mo::not_offered(&pv.id, m));
                p::OptTarget { provider: pv.id.clone(), model, rows, summary, warning }
            })
            .collect()
    }

    fn help(&self, provider: &str, field: &str) -> String {
        use iyakki_shared::modelopts as mo;
        let kind = self.env.settings_get().providers.iter().find(|x| x.id == provider).map(|x| x.kind);
        match field {
            "max_tokens" => format!("Most tokens in one reply, 1 to {}. Empty: the provider's default.", mo::MAX_TOKENS_MAX),
            "temperature" => "0 to 2. Lower is steadier, higher is more varied. Empty: the provider's default.".to_string(),
            "top_p" => "0 to 1. Empty: the provider's default.".to_string(),
            _ => match kind.map(|k| mo::used_by(k, field)) {
                Some(Err(w)) => format!("{w}: it is saved but not sent to {}.", kind.map_or("", |k| k.label())),
                _ => "Tokens the model may think with; 0 turns thinking off. Empty: the provider's default.".to_string(),
            },
        }
    }

    fn set_field(&self, provider: &str, field: &str, value: &str) -> Result<String, String> {
        use iyakki_shared::modelopts as mo;
        self.env.need_admin()?;
        let pv = self.env.settings_get().providers.into_iter().find(|x| x.id == provider).ok_or("No such provider.")?;
        let model = self.model_of(&pv).ok_or("Choose a chat model for this provider first.")?;
        let mut o = mo::get(&self.env.dir, provider, &model);
        o.set_field(field, value)?;
        mo::set(&self.env.dir, provider, &model, &o)?;
        Ok(format!("{provider} \u{b7} {model}: {field} {}.", o.show(field)))
    }

    fn clear(&self, provider: &str) -> Result<String, String> {
        use iyakki_shared::modelopts as mo;
        self.env.need_admin()?;
        let pv = self.env.settings_get().providers.into_iter().find(|x| x.id == provider).ok_or("No such provider.")?;
        let model = self.model_of(&pv).ok_or("Choose a chat model for this provider first.")?;
        mo::set(&self.env.dir, provider, &model, &mo::ModelOptions::default())?;
        Ok(format!("{provider} \u{b7} {model}: request options cleared; the provider's own defaults apply."))
    }

    fn start_list(&self, provider: &str, embed: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let (fetcher, id, slot) = (self.env.models.model_fetcher(), provider.to_string(), self.list.clone());
        self.job.start(&format!("asking {provider} for its models"), move || {
            let r = fetcher.fetch(&id);
            *lock(&slot) = Some((id, embed, r));
            Ok(String::new())
        })
    }

    fn take_list(&self) -> Option<(String, bool, Result<Vec<String>, String>)> {
        lock(&self.list).take()
    }

    fn choose_listed(&self, provider: &str, embed: bool, model: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if embed {
            let choice = if model.starts_with("(built-in") { None } else { Some(ModelChoice { provider: provider.to_string(), model: model.to_string() }) };
            match self.env.settings.lock().map(|mut g| g.set_embedding(choice)) {
                Ok(Ok(())) => Ok(format!("embedding model: {provider} \u{b7} {model}.")),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("The settings are busy; try again.".into()),
            }
        } else {
            let (prov, m) = (provider.to_string(), model.to_string());
            self.env.settings_update(&mut |s| {
                s.chat = Some(ModelChoice { provider: prov.clone(), model: m.clone() });
                if let Some(pr) = s.providers.iter_mut().find(|x| x.id == prov) {
                    pr.default_model = Some(m.clone());
                }
            })?;
            Ok(format!("chat model: {provider} \u{b7} {model}."))
        }
    }
}

// ---- Documents (RAG) ------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRag {
    env: Env,
    job: Job,
}

area_port!(RealRag);
job_port!(RealRag);

impl RealRag {
    pub(crate) fn new(env: &Env) -> RealRag {
        RealRag { env: env.clone(), job: Job::new() }
    }

    fn own_namespaces(&self) -> Vec<String> {
        if self.env.admin {
            let mut v = self.env.svc.kb().namespaces();
            if !v.iter().any(|x| x == "shared") {
                v.push("shared".into());
            }
            v
        } else {
            vec![format!("user/{}", self.env.user)]
        }
    }
}

impl p::RagPort for RealRag {
    fn state(&self) -> p::RagState {
        let st = self.env.settings_get();
        let kb = self.env.svc.kb();
        let nss = if self.env.admin { kb.namespaces() } else { vec![format!("user/{}", self.env.user), "shared".to_string()] };
        p::RagState {
            chunk: st.rag.chunk_max as u32,
            overlap: st.rag.overlap as u32,
            top_k: st.rag.top_k as u32,
            use_external: st.rag.use_external,
            embedder: kb.embedder_id(),
            reindexing: self.env.svc.is_reindexing(),
            namespaces: nss.into_iter().filter_map(|n| kb.stats(&n).map(|s| p::NsRow { name: n, docs: s.docs as u64, chunks: s.chunks as u64, unembedded: s.unembedded as u64 })).collect(),
            backends: st
                .external_rag
                .iter()
                .map(|e| {
                    let (kind, url, collection, cred) = match &e.backend {
                        ExternalRag::Qdrant { url, collection, key_ref, .. } => ("Qdrant", url.clone(), collection.clone(), key_ref.is_some()),
                        ExternalRag::Chroma { url, collection, token_ref, .. } => ("Chroma", url.clone(), collection.clone(), token_ref.is_some()),
                        ExternalRag::Http { url, key_ref, .. } => ("HTTP", url.clone(), String::new(), key_ref.is_some()),
                    };
                    p::BackendRow { id: e.backend.id().to_string(), kind: kind.into(), url, collection, enabled: e.enabled, has_credential: cred }
                })
                .collect(),
        }
    }

    fn set_retrieval(&self, chunk: u32, overlap: u32, top_k: u32) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| {
            s.rag.chunk_max = chunk.clamp(100, 4000) as _;
            s.rag.overlap = (overlap as usize).min((s.rag.chunk_max as usize / 2).saturating_sub(1)) as _;
            s.rag.top_k = top_k.clamp(1, 50) as _;
        })?;
        Ok("Saved.".into())
    }

    fn set_use_external(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| s.rag.use_external = on)?;
        Ok("Saved.".into())
    }

    fn save_backend(&self, d: &p::BackendDraft) -> Result<String, String> {
        self.env.need_admin()?;
        let st = self.env.settings_get();
        let prev = st.external_rag.iter().find(|e| Some(e.backend.id()) == d.editing.as_deref()).cloned();
        if d.editing.is_none() && st.external_rag.iter().any(|e| e.backend.id() == d.id) {
            return Err(format!("A backend named `{}` already exists.", d.id));
        }
        let key_name = format!("{}-key", d.id);
        let prev_ref = prev.as_ref().and_then(|pv| match &pv.backend {
            ExternalRag::Qdrant { key_ref, .. } | ExternalRag::Http { key_ref, .. } => key_ref.clone(),
            ExternalRag::Chroma { token_ref, .. } => token_ref.clone(),
        });
        let cred = if !d.key.is_empty() { Some(format!("vault:{key_name}")) } else { prev_ref };
        let (id, url, coll) = (d.id.clone(), d.url.clone(), d.collection.clone());
        let backend = match d.kind {
            0 => ExternalRag::Qdrant { id, url, collection: coll, key_ref: cred },
            1 => ExternalRag::Chroma { id, url, tenant: "default_tenant".into(), database: "default_database".into(), collection: coll, token_ref: cred },
            _ => ExternalRag::Http { id, url, key_ref: cred },
        };
        backend.validate()?;
        if !d.key.is_empty() {
            store_system(&self.env, &key_name, &d.key)?;
        }
        let entry = ExtEntry { enabled: prev.map_or(true, |pv| pv.enabled), backend };
        self.env.settings_update(&mut |s| s.put_external(entry.clone()))?;
        Ok(format!("Saved backend {}.", d.id))
    }

    fn remove_backend(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        match self.env.settings.lock().map(|mut g| g.remove_external(id)) {
            Ok(Ok(())) => Ok(format!("Removed `{id}`.")),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("The settings are busy; try again.".into()),
        }
    }

    fn toggle_backend(&self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let mut e = self.env.settings_get().external_rag.into_iter().find(|e| e.backend.id() == id).ok_or("No such backend.")?;
        e.enabled = !e.enabled;
        self.env.settings_update(&mut |s| s.put_external(e.clone()))?;
        Ok("Saved.".into())
    }

    fn start_test(&self, id: &str) -> Result<(), String> {
        let e = self.env.settings_get().external_rag.into_iter().find(|e| e.backend.id() == id).ok_or("No such backend.")?;
        let tester = self.env.rag.rag_backend_tester();
        let backend = e.backend;
        self.job.start(&format!("testing backend {id}"), move || tester.test(backend.clone()).map(|m| format!("{}: {m}", backend.id())).map_err(|e| format!("{}: {e}", backend.id())))
    }

    fn start_reindex(&self) -> Result<(), String> {
        let (kb, nss) = (self.env.svc.kb(), self.own_namespaces());
        self.job.start("re-embedding documents", move || {
            let mut done = 0;
            for ns in &nss {
                if kb.stats(ns).is_some() {
                    kb.reindex(ns).map_err(|e| format!("{ns}: {e:?}"))?;
                    done += 1;
                }
            }
            Ok(format!("Re-embedded {done} namespace(s) with {}.", kb.embedder_id()))
        })
    }

    fn start_ingest(&self) -> Result<(), String> {
        let kb = self.env.svc.kb();
        let base = self.env.rag.rag_docs_dir();
        let (ns, dir) = if self.env.admin { ("shared".to_string(), base.join("shared")) } else { (format!("user/{}", self.env.user), base.join(&self.env.user)) };
        self.job.start("indexing documents", move || {
            let (added, seen) = kb.ingest_dir(&ns, &dir);
            Ok(format!("{ns}: {added} new document(s) indexed ({seen} files scanned in {}).", dir.display()))
        })
    }
}

// ---- Order of found passages ----------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRagOrder {
    env: Env,
}

area_port!(RealRagOrder);

impl RealRagOrder {
    pub(crate) fn new(env: &Env) -> RealRagOrder {
        RealRagOrder { env: env.clone() }
    }
}

impl p::RagOrderPort for RealRagOrder {
    fn state(&self) -> p::OrderState {
        use iyakki_shared::ragrerank::Mode;
        let mode = Mode::load(&self.env.dir);
        p::OrderState { graph: iyakki_shared::ragraph::is_on(&self.env.dir), mode: match &mode { Mode::Off => "Off", Mode::Lexical => "Lexical", Mode::Model { .. } => "Model" }.into(), model: match mode { Mode::Model { model } => model, _ => String::new() } }
    }

    fn set_graph(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        iyakki_shared::ragraph::set_on(&self.env.dir, on)?;
        Ok(format!("Graph RAG {}.", if on { "on: searches add passages found through links" } else { "off" }))
    }

    fn set_lexical(&self, on: bool) -> Result<String, String> {
        use iyakki_shared::ragrerank::Mode;
        self.env.need_admin()?;
        let m = if on { Mode::Lexical } else { Mode::Off };
        m.save(&self.env.dir)?;
        Ok(format!("Found passages are ordered by: {}.", m.text()))
    }

    fn set_model(&self, name: &str) -> Result<String, String> {
        use iyakki_shared::ragrerank::Mode;
        self.env.need_admin()?;
        let m = if name.is_empty() { Mode::Off } else { Mode::parse("model", name)? };
        m.save(&self.env.dir)?;
        Ok(format!("Found passages are ordered by: {}.", m.text()))
    }
}

// ---- Skills ---------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealSkills {
    env: Env,
}

area_port!(RealSkills);

impl RealSkills {
    pub(crate) fn new(env: &Env) -> RealSkills {
        RealSkills { env: env.clone() }
    }
}

impl p::SkillsPort for RealSkills {
    fn allowed(&self) -> bool {
        self.env.policy.skills
    }

    fn may_share(&self) -> bool {
        self.env.policy.manage_skills
    }

    fn list(&self) -> Vec<p::SkillRow> {
        use iyakki_shared::skills::Scope;
        self.env.svc.skills().list(&self.env.user).into_iter().map(|s| p::SkillRow { shared: s.scope == Scope::Shared, name: s.name, description: s.description, triggers: s.triggers, body: s.body }).collect()
    }

    fn add(&self, markdown: &str, shared: bool) -> Result<p::SkillRow, String> {
        use iyakki_shared::skills::Scope;
        let scope = if shared { Scope::Shared } else { Scope::User(self.env.user.clone()) };
        let pol = &self.env.policy;
        let sk = self.env.svc.skills().add(scope, markdown, pol.manage_skills, pol.skills).map_err(|e| e.to_string())?;
        Ok(p::SkillRow { shared, name: sk.name, description: sk.description, triggers: sk.triggers, body: sk.body })
    }

    fn read_file(&self, path: &str) -> Result<String, String> {
        let real = crate::file_scope().resolve(std::path::Path::new("/"), path.trim())?;
        self.env.core.file_scope().check_read(&self.env.policy, &self.env.user, &real)?;
        let len = std::fs::metadata(&real).map_err(|e| format!("{}: {e}", real.display()))?.len();
        if len > 2 * iyakki_shared::skills::MAX_BODY_BYTES as u64 {
            return Err(format!("{} is too large for a skill", real.display()));
        }
        std::fs::read_to_string(&real).map_err(|e| format!("{}: {e}", real.display()))
    }

    fn remove(&self, name: &str, shared: bool) -> Result<String, String> {
        use iyakki_shared::skills::Scope;
        let scope = if shared { Scope::Shared } else { Scope::User(self.env.user.clone()) };
        let pol = &self.env.policy;
        self.env.svc.skills().remove(&scope, name, pol.manage_skills, pol.skills).map(|_| format!("Deleted skill `{name}`.")).map_err(|e| e.to_string())
    }

    fn clipboard(&self) -> Option<String> {
        crate::ui::clipboard::latest()
    }
}

// ---- Model router ---------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealRouter {
    env: Env,
}

area_port!(RealRouter);

impl RealRouter {
    pub(crate) fn new(env: &Env) -> RealRouter {
        RealRouter { env: env.clone() }
    }
}

impl RealRouter {
    fn panel(&self) -> Arc<dyn iyakki_agent_api::RouterPanel> {
        let (audit, user) = (self.env.audit_log.clone(), self.env.user.clone());
        self.env.svc.router_panel(&self.env.user, Arc::new(move |a, d| audit.record(&user, a, d)), self.env.os.router())
    }
}

impl p::RouterPort for RealRouter {
    fn state(&self) -> p::RouterState {
        let be = self.panel();
        let c = be.config();
        p::RouterState {
            enabled: c.enabled,
            strategy: c.strategy.clone(),
            farthest: c.max_zone.label().to_string(),
            budget: [c.budget.max_tokens, u64::from(c.budget.max_calls), u64::from(c.budget.max_attempts), u64::from(c.budget.max_escalations)],
            planner: c.planner.clone().unwrap_or_else(|| "chosen by the strategy".into()),
            models: be
                .profiles()
                .iter()
                .map(|m| {
                    let abilities: Vec<&str> = [(m.caps.tools, "tools"), (m.caps.vision, "vision"), (m.caps.audio, "audio")].into_iter().filter(|(on, _)| *on).map(|(_, w)| w).collect();
                    p::RouterModel { id: m.id.clone(), role: m.role.label().to_string(), cost: m.cost.label().to_string(), zone: m.zone.label().to_string(), abilities: if abilities.is_empty() { "text only".into() } else { abilities.join("+") }, enabled: m.enabled, too_far: m.zone > c.max_zone }
                })
                .collect(),
            scripts: be.strategies(),
            progress: be.progress(),
            last_run: be.last_run().unwrap_or_else(|| "No run yet. Ask the assistant to start one.".into()),
        }
    }

    fn apply(&self, c: &p::RouterChange) -> Result<String, String> {
        use serde_json::json;
        self.env.need_admin()?;
        let t = self.panel();
        match c {
            p::RouterChange::Enabled(on) => t.set(&json!({"enabled": on})),
            p::RouterChange::Farthest(z) => t.set(&json!({"max_zone": z})),
            p::RouterChange::Role(id, r) => t.set(&json!({"model": {"id": id, "role": r}})),
            p::RouterChange::Cost(id, r) => t.set(&json!({"model": {"id": id, "cost": r}})),
            p::RouterChange::Zone(id, r) => t.set(&json!({"model": {"id": id, "zone": r}})),
            p::RouterChange::ModelEnabled(id, on) => t.set(&json!({"model": {"id": id, "enabled": on}})),
            p::RouterChange::ModelReset(id) => t.set(&json!({"model": {"id": id, "reset": true}})),
            p::RouterChange::Budget(b) => t.set(&json!({"max_tokens": b[0], "max_calls": b[1], "max_attempts": b[2], "max_escalations": b[3]})),
            p::RouterChange::Strategy(n) => t.strategy_set(&json!({"name": n})),
            p::RouterChange::RemoveScript(n) => t.strategy_remove(&json!({"name": n})),
            p::RouterChange::AddScript(n, s) => t.strategy_add(&json!({"name": n, "source": s})),
        }
    }

    fn read_script(&self, name: &str, path: &str) -> Result<String, String> {
        if !self.env.models.agent().router_js_valid_name(name) {
            return Err("A name is lowercase letters, digits, - and _, starting with a letter, at most 32, and not `default`.".into());
        }
        let home = self.env.core.file_scope().home_root_for_writes(&self.env.user, &self.env.dir);
        let rel = std::path::Path::new(path.trim());
        let full = if rel.is_absolute() { rel.to_path_buf() } else { home.join(rel) };
        if full.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !full.starts_with(&home) {
            return Err("The file must be inside your own folder.".into());
        }
        let max = iyakki_shared::router_js::MAX_SOURCE_BYTES;
        let meta = std::fs::metadata(&full).map_err(|_| "That file is not there.".to_string())?;
        if !meta.is_file() || meta.len() as usize > max {
            return Err(format!("It must be a file of at most {max} bytes."));
        }
        std::fs::read_to_string(&full).map_err(|_| "That file is not text.".to_string())
    }

    fn cancel_run(&self) -> Result<String, String> {
        self.panel().cancel()
    }
}
