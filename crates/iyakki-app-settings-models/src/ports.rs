//! The ports of the `models` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Models, Model host, Model
//! options, Lemonade, Gemini, Documents (RAG), Order of found passages, Skills and Model router pages ask of the machine, and an in-memory fake of each. The
//! crate never touches the machine: the real implementation of each trait is the shell adapter's, over the machine's settings, the vault, the services handle
//! and the router panel.
//!
//! An API key or a token travels only as a [`Secret`]: stars in `Debug`, overwritten when dropped, never in an audit line, a sentence or a drawn frame. Work
//! that takes time (a provider test, a model download, a re-index, a scan of the network) is started with one call and read with the polled
//! [`JobPort::take_done`]; a download's progress is read with a polled call too ([`LemonadePort::pulls`]).

use std::sync::{Arc, Mutex};

/// A typed secret: stars in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn chars(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A job that runs on the machine: what is running now, and the result of the one that ended (once).
pub trait JobPort {
    /// What is running now, in words.
    fn busy(&self) -> Option<String>;
    /// The sentence of the job that ended (good or the reason it failed), once.
    fn take_done(&self) -> Option<Result<String, String>>;
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- the in-memory machinery every fake shares ----------------------------------------------------------------------------------------------

#[derive(Default)]
struct JobSlot {
    busy: Option<String>,
    done: Option<Result<String, String>>,
}

/// The person, the audit list and one job slot of a fake.
#[derive(Clone)]
pub struct MemCore {
    admin: bool,
    audit: AuditLog,
    job: Arc<Mutex<JobSlot>>,
}

impl MemCore {
    pub fn new(admin: bool) -> MemCore {
        MemCore { admin, audit: Default::default(), job: Default::default() }
    }
    /// Start a job; refused while another runs.
    pub fn start(&self, words: &str) -> Result<(), String> {
        let mut j = lock(&self.job);
        if let Some(w) = &j.busy {
            return Err(format!("Wait until \u{201C}{w}\u{201D} has finished."));
        }
        j.busy = Some(words.to_string());
        Ok(())
    }
    /// End the running job with this answer (a test does this when it wants the job to finish).
    pub fn finish(&self, r: Result<String, String>) {
        let mut j = lock(&self.job);
        j.busy = None;
        j.done = Some(r);
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

macro_rules! mem_common {
    ($t:ty) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.core.admin
            }
            fn audit(&self, a: &str, d: &str) {
                lock(&self.core.audit).push((a.into(), d.into()));
            }
        }
        impl JobPort for $t {
            fn busy(&self) -> Option<String> {
                lock(&self.core.job).busy.clone()
            }
            fn take_done(&self) -> Option<Result<String, String>> {
                lock(&self.core.job).done.take()
            }
        }
        impl $t {
            /// The audit lines the panel wrote.
            pub fn audited(&self) -> Vec<(String, String)> {
                self.core.audited()
            }
            /// End the running job with this answer.
            pub fn finish(&self, r: Result<String, String>) {
                self.core.finish(r)
            }
            /// Make the next change refuse with this reason (None: no refusal).
            pub fn refuse(&self, why: Option<&str>) {
                *lock(&self.refusal) = why.map(String::from);
            }
        }
    };
}

fn refused(r: &Mutex<Option<String>>) -> Result<(), String> {
    match lock(r).clone() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

// ---- Models -----------------------------------------------------------------------------------------------------------------------------

/// Whether a provider's key is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// The provider needs none.
    None,
    /// A key is stored and can be read.
    Stored,
    /// A key is named but locked or missing.
    Missing,
    /// An external vault holds it.
    Provider,
}

/// One model provider of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderRow {
    pub id: String,
    /// The kind in words (Ollama, OpenAI, Lemonade ...).
    pub kind: String,
    /// The address (empty for a person who is not an administrator).
    pub url: String,
    pub key: KeyState,
    pub enabled: bool,
    /// It is the provider of the chat model.
    pub chat_active: bool,
    /// Its models write PDF files themselves.
    pub writes_pdf: bool,
    /// What its models are, in a few words (never a bare "0 models").
    pub summary: String,
    pub lemonade: bool,
    pub gemini: bool,
    pub nvidia: bool,
    /// The person allowed this provider's key to travel over plain http on the home network (shown as a note wherever it is listed).
    pub plain_http: bool,
}

/// Lane K2: one line of the read-only group "Try without a key": a keyless service and where it stands for this person ("off", or "on, 150 of 200 requests left
/// this hour"). The page changes nothing here; the person agrees and withdraws in the chat tools and on the consent card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeylessRow {
    pub name: String,
    pub state: String,
}

/// The choices the Models page shows above the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    pub chat: Option<String>,
    pub embedding: Option<String>,
    pub tidy: Option<String>,
    /// The vision model in words (automatic or chosen).
    pub vision: String,
    pub price_cents: u64,
    /// Tool routing in words, for the machine and for this person.
    pub routing: String,
    /// The local models that fit this machine.
    pub this_machine: String,
}

/// What the person typed on the provider form.
#[derive(Clone, Debug)]
pub struct ProviderDraft {
    /// The provider being edited (None: a new one).
    pub editing: Option<String>,
    pub id: String,
    /// Index into [`ModelsPort::kinds`].
    pub kind: usize,
    pub base_url: String,
    pub model: String,
    /// Empty: keep the stored key (or none).
    pub key: Secret,
    /// The person pressed Allow on the plain-http consent card for this very form (D-SECR-6 addendum). Never set by the form itself.
    pub plain_http_ack: bool,
}

/// The audit action of an Allow on the consent card (the same word as `iyakki_shared::providers::PLAIN_HTTP_AUDIT_ACTION`; a test in the apps crate keeps them equal).
pub const PLAIN_HTTP_AUDIT_ACTION: &str = "settings.provider.plain_http_allowed";

/// The consent card of D-SECR-6 (addendum 2026-12-12): shown when a save is refused only because the key would travel over plain http on the
/// home network. Allow saves with the acknowledgement; Cancel saves nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlainHttpCard {
    pub title: String,
    pub body: String,
    /// The detail of the audit line written on Allow: the provider and its host, never the key.
    pub audit_detail: String,
}

/// Which of the model choices a chooser sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelRole {
    Chat,
    Embedding,
    Vision,
    Tidy,
    /// F-SDK-8901: the model that shortens the Chat's pending messages. The person's own setting (not the machine's): any person may set it for
    /// themselves; the model is one the core lists for them. To remove: this variant and the arms that name it.
    Shorten,
}

impl ModelRole {
    pub fn word(self) -> &'static str {
        match self {
            ModelRole::Chat => "Chat model",
            ModelRole::Embedding => "Embedding model",
            ModelRole::Vision => "Vision model",
            ModelRole::Tidy => "Tidy model",
            ModelRole::Shorten => "Shortening model",
        }
    }
}

/// One model a chooser offers: an opaque id to hand back to [`ModelsPort::choose`], and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub label: String,
}

/// The id of the "automatic" row of a chooser (handed to `choose` as an empty id).
pub const AUTO: &str = "(automatic)";

pub trait ModelsPort: AreaPort + JobPort {
    fn overview(&self) -> Overview;
    fn providers(&self) -> Vec<ProviderRow>;
    /// The provider kinds the form offers, with "Auto-detect" last.
    fn kinds(&self) -> Vec<String>;
    /// The default address of a kind (the form's first guess).
    fn default_url(&self, kind: usize) -> String;
    /// Add or change a provider (checked before anything is stored); the key goes to the vault.
    fn save_provider(&self, d: &ProviderDraft) -> Result<String, String>;
    /// The consent card when saving `d` would be refused only because its key would travel over plain http on the home network (and `d` carries no
    /// Allow yet). The rule is `ProviderCfg::plain_http_consent_needed` in the core; a port that has no such rule says `None`.
    fn plain_http_card(&self, _d: &ProviderDraft) -> Option<PlainHttpCard> {
        None
    }
    fn remove_provider(&self, id: &str) -> Result<String, String>;
    fn toggle_enabled(&self, id: &str) -> Result<String, String>;
    /// Mark the provider's models as writing PDF files themselves, or not.
    fn toggle_pdf_output(&self, id: &str) -> Result<String, String>;
    fn set_key(&self, id: &str, key: &Secret) -> Result<String, String>;
    /// The guided NVIDIA NIM setup: the key is checked, stored, the provider added and tested (a job).
    fn add_nvidia(&self, key: &Secret) -> Result<String, String>;
    /// The models a chooser offers for a role (of one provider, or of all when `provider` is empty).
    fn candidates(&self, role: ModelRole, provider: &str) -> Vec<Candidate>;
    /// 2026-12-16: the agents this person has (Claude Code, Copilot CLI and the like, signed in or still to sign in), with their models, as the chat chip lists them:
    /// one candidate each, the id is the core's own (`ext/<agent>/<model>`). Offered by the chooser of the chat model beside the models of a provider; picking one is
    /// `choose(role, "", id)`. Default: none (a port of an older core offers no agent).
    fn agent_candidates(&self, _role: ModelRole) -> Vec<Candidate> {
        Vec::new()
    }
    /// Set a role to a candidate (an empty id: the automatic choice, or the built-in embeddings).
    fn choose(&self, role: ModelRole, provider: &str, id: &str) -> Result<String, String>;
    /// F-SDK-8901: the model the person chose to shorten their pending Chat messages (`provider/model`); `None`: automatic (a small local model, else
    /// the model picked in the chat). Default: none, a port that cannot keep it says so when `choose(Shorten, ..)` is called.
    fn shorten_model(&self) -> Option<String> {
        None
    }
    fn set_price(&self, cents: u64) -> Result<String, String>;
    /// Switch tool routing off or on for the whole machine.
    fn toggle_routing_machine(&self) -> Result<String, String>;
    /// Switch tool routing off or on for this person.
    fn toggle_routing_mine(&self) -> Result<String, String>;
    /// Are LEARN lessons allowed to ask the picture model for pictures (machine-wide; off by default, KI-41300)?
    fn lesson_pictures_on(&self) -> bool;
    /// Switch that on or off (administrators only).
    fn toggle_lesson_pictures(&self) -> Result<String, String>;
    fn start_test(&self, id: &str) -> Result<(), String>;
    fn start_chat_test(&self) -> Result<(), String>;
    fn start_detect(&self) -> Result<(), String>;
    /// F-SDK-560, "Check my models" of an NVIDIA NIM provider: one tiny request to each chat model, one after the other (it spends the person's rate limit, so the
    /// panel asks first); a job whose sentence says how many models work with the key.
    fn start_check_models(&self, provider: &str) -> Result<(), String>;
    /// Lane K2: the keyless "try it" services and their state for this person (a read of the local consent file and the in-memory limit windows: no network).
    /// Default: none, so a port of an older core shows no group.
    fn keyless(&self) -> Vec<KeylessRow> {
        Vec::new()
    }
    /// Lane K3: the agents this person is signed in to (for example "Claude Code"), named the way the Agents page names them. Default: none,
    /// so a port of an older core says nothing about logins.
    fn signed_in(&self) -> Vec<String> {
        Vec::new()
    }
}

struct ModelsInner {
    providers: Vec<ProviderRow>,
    chat: Option<String>,
    embedding: Option<String>,
    tidy: Option<String>,
    /// F-SDK-8901: the person's shortening model.
    shorten: Option<String>,
    price: u64,
    routing_machine_off: bool,
    routing_mine_off: bool,
    lesson_pictures: bool,
    keys: Vec<(String, String)>,
    tests: Vec<String>,
    /// F-SDK-560: the providers "Check my models" was started for.
    checks: Vec<String>,
    models: Vec<(String, Vec<String>)>,
    keyless: Vec<KeylessRow>,
    /// Lane K3: the logins the fake reports (see `signed_in`).
    signed_in: Vec<String>,
    /// 2026-12-16: the agents the fake offers (see `agent_candidates`).
    agents: Vec<Candidate>,
}

/// The in-memory Models port: two providers (a local one without a key and one with a key), a few models each.
#[derive(Clone)]
pub struct MemModels {
    core: MemCore,
    inner: Arc<Mutex<ModelsInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

fn row(id: &str, kind: &str, key: KeyState) -> ProviderRow {
    ProviderRow { id: id.into(), kind: kind.into(), url: String::new(), key, enabled: true, chat_active: false, writes_pdf: false, summary: "2 chat models saved".into(), lemonade: kind == "Lemonade", gemini: id == "gemini", nvidia: kind == "NVIDIA NIM", plain_http: false }
}

impl MemModels {
    pub fn new(admin: bool) -> MemModels {
        let mut local = row("local-ollama", "Ollama", KeyState::None);
        local.url = if admin { "http://localhost:11434".into() } else { String::new() };
        let mut cloud = row("openai", "OpenAI", KeyState::Stored);
        cloud.url = if admin { "https://api.openai.com/v1".into() } else { String::new() };
        let inner = ModelsInner {
            providers: vec![local, cloud],
            chat: None,
            embedding: None,
            tidy: None,
            shorten: None,
            price: 0,
            routing_machine_off: false,
            routing_mine_off: false,
            lesson_pictures: false,
            keys: vec![],
            tests: vec![],
            checks: vec![],
            models: vec![("local-ollama".into(), vec!["llama3".into(), "qwen3".into()]), ("openai".into(), vec!["gpt-small".into(), "gpt-big".into()])],
            keyless: Vec::new(),
            signed_in: Vec::new(),
            agents: Vec::new(),
        };
        MemModels { core: MemCore::new(admin), inner: Arc::new(Mutex::new(inner)), refusal: Default::default() }
    }
    /// The keys the port was given: (provider, key). Only a test reads them.
    pub fn keys(&self) -> Vec<(String, String)> {
        lock(&self.inner).keys.clone()
    }
    /// Lane K2: what the read-only keyless group lists.
    pub fn set_keyless(&self, rows: Vec<KeylessRow>) {
        lock(&self.inner).keyless = rows;
    }
    /// 2026-12-16: the agents the port offers beside the models of a provider.
    pub fn set_agents(&self, agents: Vec<Candidate>) {
        lock(&self.inner).agents = agents;
    }
    /// Lane K3: no provider at all (the empty list of the page).
    pub fn clear_providers(&self) {
        lock(&self.inner).providers.clear();
    }
    /// Lane K3: the logins the port reports, as the Agents page names them (for example "Claude Code").
    pub fn set_signed_in(&self, names: Vec<String>) {
        lock(&self.inner).signed_in = names;
    }
    /// F-SDK-560: the providers "Check my models" was started for.
    pub fn checks(&self) -> Vec<String> {
        lock(&self.inner).checks.clone()
    }
    pub fn tests(&self) -> Vec<String> {
        lock(&self.inner).tests.clone()
    }
    pub fn chat(&self) -> Option<String> {
        lock(&self.inner).chat.clone()
    }
    pub fn tidy(&self) -> Option<String> {
        lock(&self.inner).tidy.clone()
    }
    pub fn shorten(&self) -> Option<String> {
        lock(&self.inner).shorten.clone()
    }
    pub fn price(&self) -> u64 {
        lock(&self.inner).price
    }
    pub fn provider_ids(&self) -> Vec<String> {
        lock(&self.inner).providers.iter().map(|p| p.id.clone()).collect()
    }
    pub fn routing_off(&self) -> (bool, bool) {
        let i = lock(&self.inner);
        (i.routing_machine_off, i.routing_mine_off)
    }
}

mem_common!(MemModels);

const KINDS: [&str; 5] = ["Ollama", "OpenAI", "Claude", "Lemonade", "Auto-detect"];

impl ModelsPort for MemModels {
    fn keyless(&self) -> Vec<KeylessRow> {
        lock(&self.inner).keyless.clone()
    }
    fn signed_in(&self) -> Vec<String> {
        lock(&self.inner).signed_in.clone()
    }
    fn overview(&self) -> Overview {
        let i = lock(&self.inner);
        Overview {
            chat: i.chat.as_ref().map(|c| i.agents.iter().find(|a| a.id == *c).map_or_else(|| c.clone(), |a| a.label.clone())),
            embedding: i.embedding.clone(),
            tidy: i.tidy.clone(),
            vision: "automatic".into(),
            price_cents: i.price,
            routing: match (i.routing_machine_off, i.routing_mine_off) {
                (true, _) => "off for everyone: every tool is offered".into(),
                (false, true) => "off for you: every tool is offered".into(),
                (false, false) => "on: only the tools the chat needs".into(),
            },
            this_machine: "Small models fit (8 GB)".into(),
        }
    }
    fn providers(&self) -> Vec<ProviderRow> {
        let i = lock(&self.inner);
        i.providers.iter().cloned().map(|mut p| {
            p.chat_active = i.chat.as_ref().is_some_and(|c| c.starts_with(&format!("{} ", p.id)) || c.starts_with(&format!("{}/", p.id)));
            p
        }).collect()
    }
    fn kinds(&self) -> Vec<String> {
        KINDS.iter().map(|s| s.to_string()).collect()
    }
    fn default_url(&self, kind: usize) -> String {
        ["http://localhost:11434", "https://api.openai.com/v1", "https://api.anthropic.com", "http://localhost:13305", ""].get(kind).copied().unwrap_or("").to_string()
    }
    fn save_provider(&self, d: &ProviderDraft) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if d.editing.is_none() && i.providers.iter().any(|p| p.id == d.id) {
            return Err(format!("A provider named `{}` already exists.", d.id));
        }
        if d.editing.is_none() && !d.id.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
            return Err("provider id: lowercase letters, digits, - and _; must start with a letter".into());
        }
        if !d.key.is_empty() {
            i.keys.push((d.id.clone(), d.key.expose().to_string()));
        }
        let kind = KINDS.get(d.kind).copied().unwrap_or("Ollama");
        match &d.editing {
            Some(e) => {
                if let Some(p) = i.providers.iter_mut().find(|p| p.id == *e) {
                    p.kind = kind.into();
                    p.url = d.base_url.clone();
                    if !d.key.is_empty() {
                        p.key = KeyState::Stored;
                    }
                }
            }
            None => {
                let mut r = row(&d.id, kind, if d.key.is_empty() { KeyState::None } else { KeyState::Stored });
                r.url = d.base_url.clone();
                i.providers.push(r);
            }
        }
        Ok(format!("{} ({kind}) saved.", d.id))
    }
    fn plain_http_card(&self, d: &ProviderDraft) -> Option<PlainHttpCard> {
        // the fake knows the one home address its tests use; the real rule is ProviderCfg::plain_http_consent_needed
        let home = d.base_url.starts_with("http://192.168.");
        (home && !d.key.is_empty() && !d.plain_http_ack).then(|| PlainHttpCard { title: "Send the key over plain http on your home network?".into(), body: "The key will travel unencrypted on your home network. Allow or Cancel.".into(), audit_detail: format!("{} (fake host)", d.id) })
    }
    fn remove_provider(&self, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).providers.retain(|p| p.id != id);
        Ok(format!("Removed {id}."))
    }
    fn toggle_enabled(&self, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let p = i.providers.iter_mut().find(|p| p.id == id).ok_or("No such provider.")?;
        p.enabled = !p.enabled;
        Ok(format!("{id} {}.", if p.enabled { "enabled" } else { "disabled" }))
    }
    fn toggle_pdf_output(&self, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let p = i.providers.iter_mut().find(|p| p.id == id).ok_or("No such provider.")?;
        p.writes_pdf = !p.writes_pdf;
        Ok(format!("{id} writes PDFs: {}.", p.writes_pdf))
    }
    fn set_key(&self, id: &str, key: &Secret) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.keys.push((id.to_string(), key.expose().to_string()));
        if let Some(p) = i.providers.iter_mut().find(|p| p.id == id) {
            p.key = KeyState::Stored;
        }
        Ok(format!("Key for {id} stored in the vault."))
    }
    fn add_nvidia(&self, key: &Secret) -> Result<String, String> {
        refused(&self.refusal)?;
        if !key.expose().starts_with("nvapi-") || key.chars() < 20 || key.expose().chars().any(char::is_whitespace) {
            return Err("An NVIDIA key starts with nvapi- and has no spaces. Copy the whole key again from build.nvidia.com.".into());
        }
        self.core.start("testing nvidia")?;
        let mut i = lock(&self.inner);
        i.keys.push(("nvidia".into(), key.expose().to_string()));
        let mut r = row("nvidia", "NVIDIA NIM", KeyState::Stored);
        r.summary = "no chat models yet (press Models)".into();
        i.providers.retain(|p| p.id != "nvidia");
        i.providers.push(r);
        Ok("NVIDIA NIM added. Testing the key and listing the models; then choose a chat model.".into())
    }
    fn candidates(&self, role: ModelRole, provider: &str) -> Vec<Candidate> {
        let i = lock(&self.inner);
        let mut out = Vec::new();
        if matches!(role, ModelRole::Vision | ModelRole::Tidy | ModelRole::Shorten) {
            out.push(Candidate { id: AUTO.into(), label: "(automatic)".into() });
        }
        if role == ModelRole::Embedding {
            out.push(Candidate { id: AUTO.into(), label: "(built-in hashing embeddings)".into() });
        }
        for (p, ms) in &i.models {
            if provider.is_empty() || provider == p {
                out.extend(ms.iter().map(|m| Candidate { id: format!("{p}/{m}"), label: format!("{p} / {m}") }));
            }
        }
        out
    }
    fn agent_candidates(&self, role: ModelRole) -> Vec<Candidate> {
        if role == ModelRole::Chat { lock(&self.inner).agents.clone() } else { Vec::new() }
    }
    fn choose(&self, role: ModelRole, _provider: &str, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let v = if id.is_empty() || id == AUTO { None } else { Some(id.to_string()) };
        match role {
            ModelRole::Chat => i.chat = v.clone(),
            ModelRole::Embedding => i.embedding = v.clone(),
            ModelRole::Tidy => i.tidy = v.clone(),
            ModelRole::Shorten => i.shorten = v.clone(),
            ModelRole::Vision => {}
        }
        let said = v.map(|v| i.agents.iter().find(|a| a.id == v).map_or(v.clone(), |a| a.label.clone()));
        Ok(format!("{}: {}.", role.word(), said.unwrap_or_else(|| "automatic".into())))
    }
    fn shorten_model(&self) -> Option<String> {
        lock(&self.inner).shorten.clone()
    }
    fn set_price(&self, cents: u64) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).price = cents;
        Ok(format!("Agent token price: {cents} cents per million tokens."))
    }
    fn toggle_routing_machine(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.routing_machine_off = !i.routing_machine_off;
        Ok(format!("Tool routing {}.", if i.routing_machine_off { "off for everyone" } else { "on" }))
    }
    fn toggle_routing_mine(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.routing_mine_off = !i.routing_mine_off;
        Ok(format!("Tool routing {} for you.", if i.routing_mine_off { "off" } else { "on" }))
    }
    fn lesson_pictures_on(&self) -> bool {
        lock(&self.inner).lesson_pictures
    }
    fn toggle_lesson_pictures(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.lesson_pictures = !i.lesson_pictures;
        Ok(format!("Pictures in LEARN lessons {}.", if i.lesson_pictures { "on" } else { "off" }))
    }
    fn start_test(&self, id: &str) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("testing {id}"))?;
        lock(&self.inner).tests.push(id.to_string());
        Ok(())
    }
    fn start_chat_test(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        if lock(&self.inner).chat.is_none() {
            return Err("Choose a chat model first.".into());
        }
        self.core.start("asking the model")
    }
    fn start_detect(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start("looking for Ollama and Lemonade on this machine")
    }
    fn start_check_models(&self, provider: &str) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start("checking which models your key can use")?;
        lock(&self.inner).checks.push(provider.to_string());
        Ok(())
    }
}

// ---- Lemonade ---------------------------------------------------------------------------------------------------------------------------

/// What can be done with one model of a Lemonade server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LemAction {
    UseChat,
    UseEmbed,
    UsePictures,
    UseStt,
    UseVoice,
    Pull,
    Load,
    Unload,
    /// F-SDK-560, an Omni collection: set chat, pictures, speech-to-text and the voice to its parts together.
    UseAllParts,
    /// F-SDK-560: download the parts of the collection the server lacks.
    InstallParts,
    /// F-SDK-560: put the choices back that Use all parts replaced.
    UndoParts,
}

impl LemAction {
    pub fn label(self) -> &'static str {
        match self {
            LemAction::UseChat => "Use as chat model",
            LemAction::UseEmbed => "Use for embeddings (RAG)",
            LemAction::UsePictures => "Use as TALES picture model",
            LemAction::UseStt => "Use as speech-to-text",
            LemAction::UseVoice => "Use as reading voice",
            LemAction::Pull => "Download",
            LemAction::Load => "Load into memory",
            LemAction::Unload => "Unload from memory",
            LemAction::UseAllParts => "Use all parts",
            LemAction::InstallParts => "Install missing parts",
            LemAction::UndoParts => "Undo the last Use all parts",
        }
    }
}

/// One model a Lemonade server has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LemModelRow {
    pub id: String,
    /// Chat, Vision, Embeddings, Image, Speech-to-text ...
    pub kind: String,
    /// loaded, available or not downloaded.
    pub status: String,
    pub size: String,
    pub downloaded: bool,
    pub loaded: bool,
    /// What the person can do with it.
    pub actions: Vec<LemAction>,
}

/// A download in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRow {
    pub model: String,
    /// 0 to 100 when the server says how far; None when it does not.
    pub percent: Option<u8>,
    pub note: String,
}

pub trait LemonadePort: AreaPort + JobPort {
    /// The Lemonade providers of the Models list (their ids).
    fn servers(&self) -> Vec<String>;
    /// Where a server runs, in words (this computer, the local network, the internet).
    fn place(&self, provider: &str) -> String;
    /// The models the server is known to have (the cached list).
    fn models(&self, provider: &str) -> Vec<LemModelRow>;
    /// The downloads going on now (polled).
    fn pulls(&self, provider: &str) -> Vec<PullRow>;
    /// "GPU" or "CPU": where the server runs its models.
    fn compute(&self) -> String;
    /// Read the model list from the server (a job).
    fn start_refresh(&self, provider: &str) -> Result<(), String>;
    /// Use a model for one thing (chat, embeddings, pictures, speech-to-text, a voice); the sentence it made true.
    fn use_model(&self, provider: &str, model: &str, what: LemAction, voice: Option<&str>) -> Result<String, String>;
    /// The voices a reading-voice model offers.
    fn voices(&self, model: &str) -> Vec<String>;
    /// Download a model into the server (progress in [`LemonadePort::pulls`]).
    fn start_pull(&self, provider: &str, model: &str) -> Result<String, String>;
    /// Load a model into memory or unload it (a job).
    fn start_load(&self, provider: &str, model: &str, load: bool) -> Result<(), String>;
    /// The host of a server on another machine that has not been agreed to for speech yet (None: this computer, or agreed).
    fn needs_remote_yes(&self, provider: &str) -> Option<String>;
    /// The person said yes to sending text or sound to that server.
    fn allow_remote(&self, provider: &str) -> Result<(), String>;
    /// Move the server's models to the GPU or the CPU (a job).
    fn start_compute_toggle(&self) -> Result<(), String>;
    /// F-SDK-560: the parts of an Omni collection, one line each ("chat Qwen3-VL: installed"), for the question before Use all parts or Install.
    fn parts(&self, provider: &str, collection: &str) -> Vec<String>;
    /// F-SDK-560: set chat, pictures, speech-to-text and the voice to the collection's parts together (all or nothing); the sentence it made true. The
    /// panel asked first and said where the collection runs.
    fn use_all_parts(&self, provider: &str, collection: &str) -> Result<String, String>;
    /// F-SDK-560: download the parts the server lacks (progress in [`LemonadePort::pulls`]); the sentence.
    fn install_missing_parts(&self, provider: &str, collection: &str) -> Result<String, String>;
    /// F-SDK-560: put the choices back that the last Use all parts replaced.
    fn undo_all_parts(&self) -> Result<String, String>;
    /// F-AI-23: what the page shows of the server's memory, read ONCE per beat (never while drawing): where it runs its models, one line per model
    /// in memory with where it lives, and how long an unused model stays. The default is for a port that only knows GPU or CPU.
    fn state(&self) -> LemState {
        LemState { compute: self.compute(), in_memory: Vec::new(), keep: "5 min".into() }
    }
    /// F-AI-23: change what the server holds in memory, as a job (the answer comes through the port's finished job); the port writes the audit line.
    fn start_memory(&self, what: MemAct) -> Result<(), String> {
        let _ = what;
        Err("This page cannot change what Lemonade holds in memory here; ask the assistant (lemonade_keep_loaded_set, lemonade_unload_now).".into())
    }
}

/// F-AI-23: the Lemonade server's memory as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LemState {
    /// "GPU" or "CPU".
    pub compute: String,
    /// "Qwen3-VL-4B (llm) is on GPU: NVIDIA ..., about 3.3 GB of 8.0 GB." per loaded model; empty: none.
    pub in_memory: Vec<String>,
    /// "2 min", "5 min", "15 min" or "always".
    pub keep: String,
}

/// F-AI-23: the two changes of the server's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemAct {
    /// Keep an unused model for this time (one of [`KEEP_LABELS`]).
    Keep(String),
    /// Unload every model now.
    UnloadAll,
}

/// F-AI-23: the four times of `Keep the model loaded`, in the order the row steps through them.
pub const KEEP_LABELS: [&str; 4] = ["2 min", "5 min", "15 min", "always"];

struct LemInner {
    models: Vec<LemModelRow>,
    pulls: Vec<PullRow>,
    gpu: bool,
    remote: bool,
    allowed: bool,
    used: Vec<(String, LemAction)>,
    /// F-SDK-560: what the Omni calls were ("use_all p/c", "install p/c", "undo").
    omni: Vec<String>,
    /// F-AI-23: the lines of the models in memory and the chosen time (an index into 2 min, 5 min, 15 min, always).
    in_memory: Vec<String>,
    keep: usize,
}


/// The in-memory Lemonade port: one server, a chat model, an embedding model, a speech model and one not downloaded.
#[derive(Clone)]
pub struct MemLemonade {
    core: MemCore,
    inner: Arc<Mutex<LemInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemLemonade {
    pub fn new(admin: bool) -> MemLemonade {
        let m = |id: &str, kind: &str, downloaded: bool, loaded: bool, actions: Vec<LemAction>| LemModelRow { id: id.into(), kind: kind.into(), status: if loaded { "loaded".into() } else if downloaded { "available".into() } else { "not downloaded".into() }, size: "2.6 GB".into(), downloaded, loaded, actions };
        let models = vec![
            m("Qwen3-8B", "Chat", true, true, vec![LemAction::UseChat, LemAction::Unload]),
            m("nomic-embed", "Embeddings", true, false, vec![LemAction::UseEmbed, LemAction::Load]),
            m("whisper-small", "Speech-to-text", true, false, vec![LemAction::UseStt, LemAction::Load]),
            m("kokoro", "Text-to-speech", true, false, vec![LemAction::UseVoice, LemAction::Load]),
            m("SD-Turbo", "Image", false, false, vec![LemAction::Pull]),
        ];
        MemLemonade { core: MemCore::new(admin), inner: Arc::new(Mutex::new(LemInner { models, pulls: vec![], gpu: true, remote: false, allowed: false, used: vec![], omni: vec![], in_memory: vec!["Qwen3-8B (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 4.9 GB of 8.0 GB.".into()], keep: 1 })), refusal: Default::default() }
    }
    /// F-SDK-560: the same server with one Omni collection (`omni-studio`, two parts, one of them missing) as the last model.
    pub fn with_collection(admin: bool) -> MemLemonade {
        let m = MemLemonade::new(admin);
        lock(&m.inner).models.push(LemModelRow { id: "omni-studio".into(), kind: "Collection".into(), status: "not downloaded".into(), size: "9.8 GB".into(), downloaded: false, loaded: false, actions: vec![LemAction::UseAllParts, LemAction::InstallParts, LemAction::UndoParts] });
        m
    }
    /// F-SDK-560: what the Omni calls were.
    pub fn omni_calls(&self) -> Vec<String> {
        lock(&self.inner).omni.clone()
    }
    /// F-AI-23: the lines of the models in memory, for a test.
    pub fn set_in_memory(&self, lines: &[&str]) {
        lock(&self.inner).in_memory = lines.iter().map(|l| l.to_string()).collect();
    }
    pub fn set_remote(&self, on: bool) {
        lock(&self.inner).remote = on;
    }
    pub fn set_progress(&self, model: &str, percent: Option<u8>) {
        let mut i = lock(&self.inner);
        i.pulls.retain(|p| p.model != model);
        if let Some(p) = percent {
            i.pulls.push(PullRow { model: model.into(), percent: Some(p), note: format!("{p}%") });
        }
    }
    pub fn used(&self) -> Vec<(String, LemAction)> {
        lock(&self.inner).used.clone()
    }
    pub fn remote_allowed(&self) -> bool {
        lock(&self.inner).allowed
    }
}

mem_common!(MemLemonade);

impl LemonadePort for MemLemonade {
    fn servers(&self) -> Vec<String> {
        vec!["lemonade".into()]
    }
    fn place(&self, _provider: &str) -> String {
        if lock(&self.inner).remote { "lemon-box (the local network)".into() } else { "localhost (this computer)".into() }
    }
    fn models(&self, _provider: &str) -> Vec<LemModelRow> {
        lock(&self.inner).models.clone()
    }
    fn pulls(&self, _provider: &str) -> Vec<PullRow> {
        lock(&self.inner).pulls.clone()
    }
    fn compute(&self) -> String {
        if lock(&self.inner).gpu { "GPU".into() } else { "CPU".into() }
    }
    fn start_refresh(&self, provider: &str) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("reading the Lemonade models of {provider}"))
    }
    fn use_model(&self, _provider: &str, model: &str, what: LemAction, voice: Option<&str>) -> Result<String, String> {
        refused(&self.refusal)?;
        if matches!(what, LemAction::UseVoice | LemAction::UseStt) && lock(&self.inner).remote && !lock(&self.inner).allowed {
            return Err("Send sound to that machine only after your yes.".into());
        }
        lock(&self.inner).used.push((model.to_string(), what));
        Ok(format!("{}: {model}{}.", what.label(), voice.map(|v| format!(" ({v})")).unwrap_or_default()))
    }
    fn voices(&self, _model: &str) -> Vec<String> {
        vec!["af_heart".into(), "am_adam".into()]
    }
    fn start_pull(&self, _provider: &str, model: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.pulls.push(PullRow { model: model.into(), percent: Some(0), note: "starting".into() });
        Ok(format!("Downloading {model}; the progress shows below."))
    }
    fn start_load(&self, _provider: &str, model: &str, load: bool) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("{} {model}", if load { "loading" } else { "unloading" }))
    }
    fn needs_remote_yes(&self, _provider: &str) -> Option<String> {
        let i = lock(&self.inner);
        (i.remote && !i.allowed).then(|| "lemon-box".to_string())
    }
    fn allow_remote(&self, _provider: &str) -> Result<(), String> {
        refused(&self.refusal)?;
        lock(&self.inner).allowed = true;
        Ok(())
    }
    fn parts(&self, _provider: &str, _collection: &str) -> Vec<String> {
        vec!["chat Qwen3-VL: installed".into(), "pictures SD-Turbo: missing (2.6 GB)".into()]
    }
    fn use_all_parts(&self, provider: &str, collection: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).omni.push(format!("use_all {provider}/{collection}"));
        Ok(format!("{collection}: chat, pictures, speech-to-text and the voice now use its parts."))
    }
    fn install_missing_parts(&self, provider: &str, collection: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).omni.push(format!("install {provider}/{collection}"));
        Ok(format!("Downloading SD-Turbo into {provider}; the progress shows below."))
    }
    fn undo_all_parts(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).omni.push("undo".into());
        Ok("The earlier choices are back.".into())
    }
    fn state(&self) -> LemState {
        let i = lock(&self.inner);
        LemState { compute: if i.gpu { "GPU".into() } else { "CPU".into() }, in_memory: i.in_memory.clone(), keep: KEEP_LABELS[i.keep].into() }
    }
    fn start_memory(&self, what: MemAct) -> Result<(), String> {
        refused(&self.refusal)?;
        match what {
            MemAct::Keep(label) => {
                let at = KEEP_LABELS.iter().position(|l| *l == label).ok_or_else(|| format!("{label} is not one of the four times."))?;
                self.core.start("changing how long a model stays loaded")?;
                AreaPort::audit(self, "settings.lemonade.keep_loaded", &label);
                lock(&self.inner).keep = at;
            }
            MemAct::UnloadAll => {
                self.core.start("unloading every model")?;
                AreaPort::audit(self, "settings.lemonade.unload_all", "lemonade");
                lock(&self.inner).in_memory.clear();
            }
        }
        Ok(())
    }
    fn start_compute_toggle(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        let g = lock(&self.inner).gpu;
        self.core.start(if g { "moving Lemonade to the CPU" } else { "moving Lemonade to the GPU" })?;
        lock(&self.inner).gpu = !g;
        Ok(())
    }
}

// ---- Gemini -----------------------------------------------------------------------------------------------------------------------------

/// Whether the person said yes to sending to Google.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Consent {
    Given(String),
    /// The yes was for the other tier: asked again.
    OtherTier(String),
    Missing,
}

/// What the Gemini card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeminiState {
    pub key_stored: bool,
    pub paid: bool,
    pub chat_model: String,
    pub stt_model: String,
    pub use_chat: bool,
    pub use_stt: bool,
    pub consent: Consent,
    /// What the free tier limits.
    pub limits: String,
    /// The text of the consent card.
    pub card: String,
}

/// What the person typed on the Gemini setup form.
#[derive(Clone, Debug)]
pub struct GeminiDraft {
    /// Empty: keep the stored key.
    pub key: Secret,
    pub paid: bool,
    pub chat_model: String,
    pub stt_model: String,
    pub use_chat: bool,
    pub use_stt: bool,
}

pub trait GeminiPort: AreaPort + JobPort {
    fn state(&self) -> GeminiState;
    fn save(&self, d: &GeminiDraft) -> Result<String, String>;
    /// The person's yes to sending audio and text to Google.
    fn give_consent(&self) -> Result<String, String>;
    fn revoke_consent(&self) -> Result<String, String>;
    /// One tiny request to Google (a job); refused without the person's yes.
    fn start_test(&self) -> Result<(), String>;
}

struct GemInner {
    st: GeminiState,
    key: Option<String>,
    sent: usize,
}

/// The in-memory Gemini port: no key, no yes.
#[derive(Clone)]
pub struct MemGemini {
    core: MemCore,
    inner: Arc<Mutex<GemInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemGemini {
    pub fn new(admin: bool) -> MemGemini {
        let st = GeminiState { key_stored: false, paid: false, chat_model: "gemini-flash".into(), stt_model: "gemini-flash-lite".into(), use_chat: false, use_stt: false, consent: Consent::Missing, limits: "The free tier has small limits.".into(), card: "Your audio and text go to Google while you use Gemini. Google may use what you send, according to its terms.".into() };
        MemGemini { core: MemCore::new(admin), inner: Arc::new(Mutex::new(GemInner { st, key: None, sent: 0 })), refusal: Default::default() }
    }
    pub fn key(&self) -> Option<String> {
        lock(&self.inner).key.clone()
    }
    pub fn tests_sent(&self) -> usize {
        lock(&self.inner).sent
    }
}

mem_common!(MemGemini);

impl GeminiPort for MemGemini {
    fn state(&self) -> GeminiState {
        lock(&self.inner).st.clone()
    }
    fn save(&self, d: &GeminiDraft) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if !d.key.is_empty() {
            i.key = Some(d.key.expose().to_string());
            i.st.key_stored = true;
        }
        i.st.paid = d.paid;
        i.st.chat_model = d.chat_model.clone();
        i.st.stt_model = d.stt_model.clone();
        i.st.use_chat = d.use_chat;
        i.st.use_stt = d.use_stt;
        Ok("Google Gemini is set up. Nothing is sent to Google until you say Yes.".into())
    }
    fn give_consent(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).st.consent = Consent::Given("2026-11-27".into());
        Ok("Your yes is kept.".into())
    }
    fn revoke_consent(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).st.consent = Consent::Missing;
        Ok("Your yes is taken back. Nothing is sent to Google.".into())
    }
    fn start_test(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        if !matches!(lock(&self.inner).st.consent, Consent::Given(_)) {
            return Err("Nothing is sent to Google until you say yes.".into());
        }
        self.core.start("asking Google Gemini")?;
        lock(&self.inner).sent += 1;
        Ok(())
    }
}

// ---- Model host -------------------------------------------------------------------------------------------------------------------------

/// A model host kept in Models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRow {
    pub id: String,
    /// "Mac" or "PC" with its address, in words.
    pub label: String,
    pub in_cluster: bool,
}

/// A server found on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRow {
    pub address: String,
    pub app: String,
}

/// What the person typed for a new host.
#[derive(Clone, Debug)]
pub struct HostDraft {
    pub mac: bool,
    /// Index into [`ModelHostPort::servers`].
    pub server: usize,
    pub nickname: String,
    pub address: String,
    pub key: Secret,
    /// The word typed for an address that is not on the local network.
    pub confirm: String,
}

/// What can be done with a kept host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAct {
    Test,
    Publish,
    Unpublish,
    ClusterTest,
    Remove,
}

impl HostAct {
    pub fn word(self) -> &'static str {
        match self {
            HostAct::Test => "test",
            HostAct::Publish => "publish",
            HostAct::Unpublish => "unpublish",
            HostAct::ClusterTest => "cluster-test",
            HostAct::Remove => "remove",
        }
    }
}

pub trait ModelHostPort: AreaPort + JobPort {
    fn hosts(&self) -> Vec<HostRow>;
    /// The server programs a host can run (Ollama, LM Studio ...).
    fn servers(&self) -> Vec<String>;
    /// The word to type for an address outside the local network.
    fn public_word(&self) -> String;
    /// Check the form without touching the network: the reason it is wrong.
    fn check(&self, d: &HostDraft, need_name: bool) -> Result<(), String>;
    /// Test the connection (and add the host to Models when `add`): a job.
    fn start_test(&self, d: &HostDraft, add: bool) -> Result<(), String>;
    /// Look for model servers on the local network (a job).
    fn start_scan(&self) -> Result<(), String>;
    /// What the last scan found.
    fn found(&self) -> Vec<FoundRow>;
    /// The report of the last test.
    fn report(&self) -> Option<String>;
    fn start_host_action(&self, id: &str, act: HostAct) -> Result<(), String>;
}

struct HostInner {
    hosts: Vec<HostRow>,
    found: Vec<FoundRow>,
    report: Option<String>,
    tested: Vec<(String, bool)>,
    keys: Vec<String>,
}

/// The in-memory Model host port: one kept host, nothing found.
#[derive(Clone)]
pub struct MemModelHost {
    core: MemCore,
    inner: Arc<Mutex<HostInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemModelHost {
    pub fn new(admin: bool) -> MemModelHost {
        let hosts = vec![HostRow { id: "mac-studio".into(), label: "Mac at 192.168.1.20".into(), in_cluster: false }];
        MemModelHost { core: MemCore::new(admin), inner: Arc::new(Mutex::new(HostInner { hosts, found: vec![], report: None, tested: vec![], keys: vec![] })), refusal: Default::default() }
    }
    pub fn set_found(&self, f: Vec<FoundRow>) {
        lock(&self.inner).found = f;
    }
    pub fn set_report(&self, r: &str) {
        lock(&self.inner).report = Some(r.to_string());
    }
    pub fn tested(&self) -> Vec<(String, bool)> {
        lock(&self.inner).tested.clone()
    }
    pub fn keys(&self) -> Vec<String> {
        lock(&self.inner).keys.clone()
    }
    pub fn host_ids(&self) -> Vec<String> {
        lock(&self.inner).hosts.iter().map(|h| h.id.clone()).collect()
    }
}

mem_common!(MemModelHost);

impl ModelHostPort for MemModelHost {
    fn hosts(&self) -> Vec<HostRow> {
        lock(&self.inner).hosts.clone()
    }
    fn servers(&self) -> Vec<String> {
        vec!["Ollama".into(), "LM Studio".into(), "llama.cpp".into(), "vLLM".into()]
    }
    fn public_word(&self) -> String {
        "PUBLIC".into()
    }
    fn check(&self, d: &HostDraft, need_name: bool) -> Result<(), String> {
        if need_name && d.nickname.trim().is_empty() {
            return Err("Give the host a nickname first.".into());
        }
        if d.address.trim().is_empty() {
            return Err("Type the computer's address first.".into());
        }
        let a = d.address.trim();
        let local = a.starts_with("192.168.") || a.starts_with("10.") || a.ends_with(".local");
        if !local && d.confirm != "PUBLIC" {
            return Err("That address is not on your local network: type PUBLIC to confirm.".into());
        }
        Ok(())
    }
    fn start_test(&self, d: &HostDraft, add: bool) -> Result<(), String> {
        refused(&self.refusal)?;
        self.check(d, add)?;
        self.core.start(if add { "testing, then adding the host to Models" } else { "testing the model host" })?;
        let mut i = lock(&self.inner);
        i.tested.push((d.address.clone(), add));
        if !d.key.is_empty() {
            i.keys.push(d.key.expose().to_string());
        }
        if add {
            i.hosts.push(HostRow { id: format!("{}-{}", if d.mac { "mac" } else { "pc" }, d.nickname), label: d.address.clone(), in_cluster: false });
        }
        Ok(())
    }
    fn start_scan(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start("scanning your local network for model servers")
    }
    fn found(&self) -> Vec<FoundRow> {
        lock(&self.inner).found.clone()
    }
    fn report(&self) -> Option<String> {
        lock(&self.inner).report.clone()
    }
    fn start_host_action(&self, id: &str, act: HostAct) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("{} {id}", act.word()))?;
        let mut i = lock(&self.inner);
        match act {
            HostAct::Remove => i.hosts.retain(|h| h.id != id),
            HostAct::Publish | HostAct::Unpublish => {
                if let Some(h) = i.hosts.iter_mut().find(|h| h.id == id) {
                    h.in_cluster = act == HostAct::Publish;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ---- Model options ----------------------------------------------------------------------------------------------------------------------

/// The request options of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptRow {
    pub field: String,
    pub value: String,
    /// Why the provider does not use it (empty when it does).
    pub note: String,
}

/// One provider and the model the options are for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptTarget {
    pub provider: String,
    /// The chat model of the provider (None: choose one first).
    pub model: Option<String>,
    pub rows: Vec<OptRow>,
    /// "temperature 0.2, max_tokens 800" or "provider defaults".
    pub summary: String,
    /// A warning for a model that does not take the options.
    pub warning: Option<String>,
}

pub trait ModelOptsPort: AreaPort + JobPort {
    fn targets(&self) -> Vec<OptTarget>;
    /// What a field means, for the form's note.
    fn help(&self, provider: &str, field: &str) -> String;
    /// Set one field (empty clears it).
    fn set_field(&self, provider: &str, field: &str, value: &str) -> Result<String, String>;
    fn clear(&self, provider: &str) -> Result<String, String>;
    /// Ask the provider for its model list (a job); read with [`ModelOptsPort::take_list`].
    fn start_list(&self, provider: &str, embed: bool) -> Result<(), String>;
    /// The list a finished job fetched: (provider, embedding?, models or the reason).
    fn take_list(&self) -> Option<(String, bool, Result<Vec<String>, String>)>;
    /// Make one of the listed models the provider's chat (or embedding) model.
    fn choose_listed(&self, provider: &str, embed: bool, model: &str) -> Result<String, String>;
}

struct OptInner {
    values: Vec<(String, String, String)>,
    list: Option<(String, bool, Result<Vec<String>, String>)>,
}

/// The in-memory model options port: one provider with a chat model.
#[derive(Clone)]
pub struct MemModelOpts {
    core: MemCore,
    inner: Arc<Mutex<OptInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

const FIELDS: [&str; 4] = ["max_tokens", "temperature", "top_p", "thinking_budget"];

impl MemModelOpts {
    pub fn new(admin: bool) -> MemModelOpts {
        MemModelOpts { core: MemCore::new(admin), inner: Arc::new(Mutex::new(OptInner { values: vec![], list: None })), refusal: Default::default() }
    }
    pub fn value(&self, provider: &str, field: &str) -> Option<String> {
        lock(&self.inner).values.iter().find(|(p, f, _)| p == provider && f == field).map(|(_, _, v)| v.clone())
    }
    pub fn set_list(&self, r: Result<Vec<String>, String>) {
        let mut i = lock(&self.inner);
        i.list = Some(("local-ollama".into(), false, r));
    }
}

mem_common!(MemModelOpts);

impl ModelOptsPort for MemModelOpts {
    fn targets(&self) -> Vec<OptTarget> {
        let i = lock(&self.inner);
        ["local-ollama", "openai"]
            .iter()
            .map(|p| {
                let rows = FIELDS.iter().map(|f| OptRow { field: (*f).into(), value: i.values.iter().find(|(pp, ff, _)| pp == p && ff == f).map_or("(default)".into(), |(_, _, v)| v.clone()), note: if *f == "thinking_budget" && *p == "openai" { "not used by OpenAI".into() } else { String::new() } }).collect();
                let set: Vec<String> = i.values.iter().filter(|(pp, _, _)| pp == p).map(|(_, f, v)| format!("{f} {v}")).collect();
                OptTarget { provider: (*p).into(), model: if *p == "openai" { None } else { Some("llama3".into()) }, rows, summary: if set.is_empty() { "provider defaults".into() } else { set.join(", ") }, warning: None }
            })
            .collect()
    }
    fn help(&self, _provider: &str, field: &str) -> String {
        match field {
            "temperature" => "0 to 2. Lower is steadier, higher is more varied. Empty: the provider's default.".into(),
            "top_p" => "0 to 1. Empty: the provider's default.".into(),
            _ => "A whole number. Empty: the provider's default.".into(),
        }
    }
    fn set_field(&self, provider: &str, field: &str, value: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        if matches!(field, "temperature" | "top_p") && !value.is_empty() && value.parse::<f64>().is_err() {
            return Err(format!("{field}: a number"));
        }
        let mut i = lock(&self.inner);
        i.values.retain(|(p, f, _)| !(p == provider && f == field));
        if !value.is_empty() {
            i.values.push((provider.into(), field.into(), value.into()));
        }
        Ok(format!("{provider}: {field} {}.", if value.is_empty() { "cleared" } else { value }))
    }
    fn clear(&self, provider: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).values.retain(|(p, _, _)| p != provider);
        Ok(format!("{provider}: request options cleared; the provider's own defaults apply."))
    }
    fn start_list(&self, provider: &str, _embed: bool) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("asking {provider} for its models"))
    }
    fn take_list(&self) -> Option<(String, bool, Result<Vec<String>, String>)> {
        lock(&self.inner).list.take()
    }
    fn choose_listed(&self, provider: &str, embed: bool, model: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        Ok(format!("{provider}: {} model {model}.", if embed { "embedding" } else { "chat" }))
    }
}

// ---- Documents (RAG) --------------------------------------------------------------------------------------------------------------------

/// What the knowledge base holds in one namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NsRow {
    pub name: String,
    pub docs: u64,
    pub chunks: u64,
    /// Chunks without vectors (a re-embedding fixes them).
    pub unembedded: u64,
}

/// An external search backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendRow {
    pub id: String,
    /// Qdrant, Chroma or HTTP.
    pub kind: String,
    pub url: String,
    pub collection: String,
    pub enabled: bool,
    pub has_credential: bool,
}

/// How documents are split and searched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RagState {
    pub chunk: u32,
    pub overlap: u32,
    pub top_k: u32,
    pub use_external: bool,
    pub embedder: String,
    pub reindexing: bool,
    pub namespaces: Vec<NsRow>,
    pub backends: Vec<BackendRow>,
}

/// What the person typed on the backend form.
#[derive(Clone, Debug)]
pub struct BackendDraft {
    pub editing: Option<String>,
    /// 0 Qdrant, 1 Chroma, 2 HTTP search endpoint.
    pub kind: usize,
    pub id: String,
    pub url: String,
    pub collection: String,
    /// Empty: keep the stored credential.
    pub key: Secret,
}

pub trait RagPort: AreaPort + JobPort {
    fn state(&self) -> RagState;
    /// Chunk size, overlap and results per question (the port keeps them inside their limits).
    fn set_retrieval(&self, chunk: u32, overlap: u32, top_k: u32) -> Result<String, String>;
    fn set_use_external(&self, on: bool) -> Result<String, String>;
    fn save_backend(&self, d: &BackendDraft) -> Result<String, String>;
    fn remove_backend(&self, id: &str) -> Result<String, String>;
    fn toggle_backend(&self, id: &str) -> Result<String, String>;
    fn start_test(&self, id: &str) -> Result<(), String>;
    fn start_reindex(&self) -> Result<(), String>;
    fn start_ingest(&self) -> Result<(), String>;
}

struct RagInner {
    st: RagState,
    keys: Vec<String>,
}

/// The in-memory RAG port: defaults, one namespace, no backend.
#[derive(Clone)]
pub struct MemRag {
    core: MemCore,
    inner: Arc<Mutex<RagInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemRag {
    pub fn new(admin: bool) -> MemRag {
        let st = RagState { chunk: 800, overlap: 100, top_k: 5, use_external: false, embedder: "hashing".into(), reindexing: false, namespaces: vec![NsRow { name: "shared".into(), docs: 3, chunks: 40, unembedded: 2 }], backends: vec![] };
        MemRag { core: MemCore::new(admin), inner: Arc::new(Mutex::new(RagInner { st, keys: vec![] })), refusal: Default::default() }
    }
    pub fn keys(&self) -> Vec<String> {
        lock(&self.inner).keys.clone()
    }
    pub fn now(&self) -> RagState {
        lock(&self.inner).st.clone()
    }
}

mem_common!(MemRag);

impl RagPort for MemRag {
    fn state(&self) -> RagState {
        lock(&self.inner).st.clone()
    }
    fn set_retrieval(&self, chunk: u32, overlap: u32, top_k: u32) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.st.chunk = chunk.clamp(100, 4000);
        i.st.overlap = overlap.min(i.st.chunk / 2 - 1);
        i.st.top_k = top_k.clamp(1, 50);
        Ok("Saved.".into())
    }
    fn set_use_external(&self, on: bool) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).st.use_external = on;
        Ok("Saved.".into())
    }
    fn save_backend(&self, d: &BackendDraft) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if d.editing.is_none() && i.st.backends.iter().any(|b| b.id == d.id) {
            return Err(format!("A backend named `{}` already exists.", d.id));
        }
        if !d.url.starts_with("http") {
            return Err("The address must start with http:// or https://".into());
        }
        if !d.key.is_empty() {
            i.keys.push(d.key.expose().to_string());
        }
        let row = BackendRow { id: d.id.clone(), kind: ["Qdrant", "Chroma", "HTTP"][d.kind.min(2)].into(), url: d.url.clone(), collection: d.collection.clone(), enabled: true, has_credential: !d.key.is_empty() };
        i.st.backends.retain(|b| Some(&b.id) != d.editing.as_ref() && b.id != d.id);
        i.st.backends.push(row);
        Ok(format!("Saved backend {}.", d.id))
    }
    fn remove_backend(&self, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).st.backends.retain(|b| b.id != id);
        Ok(format!("Removed `{id}`."))
    }
    fn toggle_backend(&self, id: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        if let Some(b) = lock(&self.inner).st.backends.iter_mut().find(|b| b.id == id) {
            b.enabled = !b.enabled;
        }
        Ok("Saved.".into())
    }
    fn start_test(&self, id: &str) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(&format!("testing backend {id}"))
    }
    fn start_reindex(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start("re-embedding documents")
    }
    fn start_ingest(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start("indexing documents")
    }
}

// ---- Order of found passages ------------------------------------------------------------------------------------------------------------

/// How found passages are ordered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderState {
    /// Graph RAG is on.
    pub graph: bool,
    /// Off, Lexical or Model.
    pub mode: String,
    /// The reranking model (when the mode is Model).
    pub model: String,
}

pub trait RagOrderPort: AreaPort {
    fn state(&self) -> OrderState;
    fn set_graph(&self, on: bool) -> Result<String, String>;
    /// Switch the in-house scorer on or off.
    fn set_lexical(&self, on: bool) -> Result<String, String>;
    /// Use a reranking model of the local Lemonade server (empty: none).
    fn set_model(&self, name: &str) -> Result<String, String>;
}

/// The in-memory order port.
#[derive(Clone)]
pub struct MemRagOrder {
    core: MemCore,
    inner: Arc<Mutex<OrderState>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemRagOrder {
    pub fn new(admin: bool) -> MemRagOrder {
        MemRagOrder { core: MemCore::new(admin), inner: Arc::new(Mutex::new(OrderState { graph: false, mode: "Off".into(), model: String::new() })), refusal: Default::default() }
    }
    pub fn now(&self) -> OrderState {
        lock(&self.inner).clone()
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn refuse(&self, why: Option<&str>) {
        *lock(&self.refusal) = why.map(String::from);
    }
}

impl AreaPort for MemRagOrder {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

impl RagOrderPort for MemRagOrder {
    fn state(&self) -> OrderState {
        lock(&self.inner).clone()
    }
    fn set_graph(&self, on: bool) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).graph = on;
        Ok(format!("Graph RAG {}.", if on { "on" } else { "off" }))
    }
    fn set_lexical(&self, on: bool) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.mode = if on { "Lexical".into() } else { "Off".into() };
        i.model.clear();
        Ok(format!("Found passages are ordered by: {}.", i.mode))
    }
    fn set_model(&self, name: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.mode = if name.is_empty() { "Off".into() } else { "Model".into() };
        i.model = name.to_string();
        Ok(format!("Found passages are ordered by: {}.", i.mode))
    }
}

// ---- Skills -----------------------------------------------------------------------------------------------------------------------------

/// One skill (the person's own or shared).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRow {
    pub name: String,
    pub shared: bool,
    pub description: String,
    pub triggers: Vec<String>,
    pub body: String,
}

pub trait SkillsPort: AreaPort {
    /// The person's policy allows skills at all.
    fn allowed(&self) -> bool;
    /// The person may add and delete the shared skills.
    fn may_share(&self) -> bool;
    fn list(&self) -> Vec<SkillRow>;
    /// Add a skill from Markdown (name, description and triggers at the top); the skill as it was kept.
    fn add(&self, markdown: &str, shared: bool) -> Result<SkillRow, String>;
    /// The text of a file the person may read (to import it).
    fn read_file(&self, path: &str) -> Result<String, String>;
    fn remove(&self, name: &str, shared: bool) -> Result<String, String>;
    /// The text on the clipboard, if any.
    fn clipboard(&self) -> Option<String>;
}

struct SkillInner {
    skills: Vec<SkillRow>,
    files: Vec<(String, String)>,
    clip: Option<String>,
}

/// The in-memory Skills port: no skill yet.
#[derive(Clone)]
pub struct MemSkills {
    core: MemCore,
    inner: Arc<Mutex<SkillInner>>,
    share: bool,
    allowed: Arc<Mutex<bool>>,
}

impl MemSkills {
    pub fn new(admin: bool) -> MemSkills {
        MemSkills { core: MemCore::new(admin), inner: Arc::new(Mutex::new(SkillInner { skills: vec![], files: vec![], clip: None })), share: admin, allowed: Arc::new(Mutex::new(true)) }
    }
    pub fn put_file(&self, path: &str, text: &str) {
        lock(&self.inner).files.push((path.into(), text.into()));
    }
    /// The person's policy does not allow skills.
    pub fn forbid(&self) {
        *lock(&self.allowed) = false;
    }
    pub fn set_clipboard(&self, t: &str) {
        lock(&self.inner).clip = Some(t.into());
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn names(&self) -> Vec<(String, bool)> {
        lock(&self.inner).skills.iter().map(|s| (s.name.clone(), s.shared)).collect()
    }
}

impl AreaPort for MemSkills {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

fn parse_skill(md: &str, shared: bool) -> Result<SkillRow, String> {
    let (head, body) = md.strip_prefix("---\n").and_then(|r| r.split_once("\n---\n")).ok_or("a skill starts with --- and name, description, triggers")?;
    let field = |k: &str| head.lines().find_map(|l| l.strip_prefix(&format!("{k}:"))).map(|v| v.trim().to_string()).unwrap_or_default();
    let name = field("name");
    if name.is_empty() {
        return Err("a skill needs a name".into());
    }
    Ok(SkillRow { name, shared, description: field("description"), triggers: field("triggers").split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(), body: body.trim().to_string() })
}

impl SkillsPort for MemSkills {
    fn allowed(&self) -> bool {
        *lock(&self.allowed)
    }
    fn may_share(&self) -> bool {
        self.share
    }
    fn list(&self) -> Vec<SkillRow> {
        lock(&self.inner).skills.clone()
    }
    fn add(&self, markdown: &str, shared: bool) -> Result<SkillRow, String> {
        if shared && !self.share {
            return Err("You may not edit the shared skills.".into());
        }
        let sk = parse_skill(markdown, shared)?;
        let mut i = lock(&self.inner);
        i.skills.retain(|s| !(s.name == sk.name && s.shared == sk.shared));
        i.skills.push(sk.clone());
        Ok(sk)
    }
    fn read_file(&self, path: &str) -> Result<String, String> {
        lock(&self.inner).files.iter().find(|(p, _)| p == path.trim()).map(|(_, t)| t.clone()).ok_or_else(|| format!("{path}: you may not read this"))
    }
    fn remove(&self, name: &str, shared: bool) -> Result<String, String> {
        if shared && !self.share {
            return Err("Only operators and administrators can delete shared skills.".into());
        }
        lock(&self.inner).skills.retain(|s| !(s.name == name && s.shared == shared));
        Ok(format!("Deleted skill `{name}`."))
    }
    fn clipboard(&self) -> Option<String> {
        lock(&self.inner).clip.clone()
    }
}

// ---- Model router -----------------------------------------------------------------------------------------------------------------------

/// One model the router knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouterModel {
    pub id: String,
    pub role: String,
    pub cost: String,
    pub zone: String,
    pub abilities: String,
    pub enabled: bool,
    /// Farther away than the farthest place allowed.
    pub too_far: bool,
}

/// The router's rules and the run in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouterState {
    pub enabled: bool,
    pub strategy: String,
    pub farthest: String,
    pub budget: [u64; 4],
    pub planner: String,
    pub models: Vec<RouterModel>,
    /// Your own strategy scripts: (name, bytes).
    pub scripts: Vec<(String, usize)>,
    /// A run is going on, in words (None: no run).
    pub progress: Option<String>,
    pub last_run: String,
}

/// A change of the router, as the router's own panel takes it. Each is a hard ask on the page: the person confirms the sentence first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouterChange {
    Enabled(bool),
    Farthest(String),
    Role(String, String),
    Cost(String, String),
    Zone(String, String),
    ModelEnabled(String, bool),
    ModelReset(String),
    Budget([u64; 4]),
    Strategy(String),
    RemoveScript(String),
    AddScript(String, String),
}

pub trait RouterPort: AreaPort {
    fn state(&self) -> RouterState;
    /// Apply a change (the person has confirmed it).
    fn apply(&self, c: &RouterChange) -> Result<String, String>;
    /// Read a strategy script of the person's, for review before it is added.
    fn read_script(&self, name: &str, path: &str) -> Result<String, String>;
    fn cancel_run(&self) -> Result<String, String>;
}

struct RouterInner {
    st: RouterState,
    applied: Vec<RouterChange>,
    files: Vec<(String, String)>,
}

/// The in-memory router port: off, two models, one script.
#[derive(Clone)]
pub struct MemRouter {
    core: MemCore,
    inner: Arc<Mutex<RouterInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemRouter {
    pub fn new(admin: bool) -> MemRouter {
        let m = |id: &str, role: &str, cost: &str, zone: &str, too_far: bool| RouterModel { id: id.into(), role: role.into(), cost: cost.into(), zone: zone.into(), abilities: "tools".into(), enabled: true, too_far };
        let st = RouterState { enabled: false, strategy: "default".into(), farthest: "network".into(), budget: [200_000, 60, 3, 2], planner: "chosen by the strategy".into(), models: vec![m("local-ollama/llama3", "executor", "free", "computer", false), m("openai/gpt-big", "planner", "high", "internet", true)], scripts: vec![("cheapest".into(), 420)], progress: None, last_run: "No run yet. Ask the assistant to start one.".into() };
        MemRouter { core: MemCore::new(admin), inner: Arc::new(Mutex::new(RouterInner { st, applied: vec![], files: vec![] })), refusal: Default::default() }
    }
    /// Test helper (UX words): a router with no models yet, to see the empty-state words.
    pub fn clear_models(&self) {
        self.inner.lock().unwrap().st.models.clear();
    }
    pub fn applied(&self) -> Vec<RouterChange> {
        lock(&self.inner).applied.clone()
    }
    pub fn put_file(&self, path: &str, text: &str) {
        lock(&self.inner).files.push((path.into(), text.into()));
    }
    pub fn set_progress(&self, p: Option<&str>) {
        lock(&self.inner).st.progress = p.map(String::from);
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn refuse(&self, why: Option<&str>) {
        *lock(&self.refusal) = why.map(String::from);
    }
}

impl AreaPort for MemRouter {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

impl RouterPort for MemRouter {
    fn state(&self) -> RouterState {
        lock(&self.inner).st.clone()
    }
    fn apply(&self, c: &RouterChange) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        match c {
            RouterChange::Enabled(on) => i.st.enabled = *on,
            RouterChange::Farthest(z) => i.st.farthest = z.clone(),
            RouterChange::Strategy(s) => i.st.strategy = s.clone(),
            RouterChange::Budget(b) => i.st.budget = *b,
            RouterChange::RemoveScript(n) => i.st.scripts.retain(|(s, _)| s != n),
            RouterChange::AddScript(n, src) => i.st.scripts.push((n.clone(), src.len())),
            RouterChange::ModelEnabled(id, on) => {
                if let Some(m) = i.st.models.iter_mut().find(|m| m.id == *id) {
                    m.enabled = *on;
                }
            }
            RouterChange::Role(id, r) => {
                if let Some(m) = i.st.models.iter_mut().find(|m| m.id == *id) {
                    m.role = r.clone();
                }
            }
            RouterChange::Cost(id, r) => {
                if let Some(m) = i.st.models.iter_mut().find(|m| m.id == *id) {
                    m.cost = r.clone();
                }
            }
            RouterChange::Zone(id, r) => {
                if let Some(m) = i.st.models.iter_mut().find(|m| m.id == *id) {
                    m.zone = r.clone();
                }
            }
            RouterChange::ModelReset(_) => {}
        }
        i.applied.push(c.clone());
        Ok("Done.".into())
    }
    fn read_script(&self, name: &str, path: &str) -> Result<String, String> {
        if name.is_empty() || name == "default" {
            return Err("A name is lowercase letters, digits, - and _, starting with a letter, at most 32, and not `default`.".into());
        }
        lock(&self.inner).files.iter().find(|(p, _)| p == path.trim()).map(|(_, t)| t.clone()).ok_or_else(|| "That file is not there.".to_string())
    }
    fn cancel_run(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).st.progress = None;
        Ok("The run is cancelled after the model call that is running.".into())
    }
}
