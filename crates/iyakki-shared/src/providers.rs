//! Types moved out of `iyakki_agent::providers` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



/// Every NVIDIA key starts with this.
pub const NVIDIA_KEY_PREFIX: &str = "nvapi-";

pub use iyakki_provider_kind::{ImageParams, ImageTrace, Kind, GROK_BASE, GROK_STEPS, LEMONADE_DEFAULT_BASE, NVIDIA_BASE, NVIDIA_STEPS};

/// What the person reads when a model only thought and wrote no answer (its thinking is never shown as the answer).
pub const THINKING_ONLY_MESSAGE: &str = "The model only thought and wrote no answer. Try again, lower or turn off the thinking budget in Settings -> Models, or pick another model.";


use serde::{Deserialize, Serialize};


#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCfg {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub base_url: Option<String>,
    /// Secret reference for the API key (e.g. `vault:openai-key`); none for keyless servers.
    #[serde(default)]
    pub key_ref: Option<String>,
    /// Models seen the last time the list was fetched.
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// What each model is, for servers that say so (Lemonade): model id -> `chat`, `vision`, `embeddings`, `reranking`,
    /// `image`, `stt`, `tts`. Saved the last time the typed list was read; `models` keeps only the chat models.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub model_kinds: std::collections::BTreeMap<String, String>,
    /// The models of this provider write PDF files by themselves, so the assistant does not offer `pdf_create` (docs/PDF.md).
    /// Additive; off unless set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_pdf_output: bool,
    /// D-SECR-6 addendum (owner 2026-12-12): the person allowed this provider's API key to travel over plain `http://` to a server on the home network.
    /// Only ever honoured for a home or private address; cleared when the base URL changes. Older configs load as false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain_http_ack: bool,
}

fn yes() -> bool {
    true
}

pub fn valid_provider_id(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_lowercase()) && s.len() <= 32 && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-' || x == '_')
}

/// Model ids appear in URLs (Gemini) and request bodies; keep them to a safe alphabet.
pub use iyakki_voice_model::valid_model_name;

/// Is this host name this very computer (loopback)? Parsed, never a prefix match: `127.0.0.1.evil.com` and `localhost.evil.com` are not.
fn host_is_this_computer(h: &str) -> bool {
    let h = h.trim_end_matches('.');
    if h == "localhost" || h.ends_with(".localhost") {
        return true;
    }
    h.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The note shown wherever a provider with the acknowledgement is listed.
pub const PLAIN_HTTP_NOTE: &str = "plain http on the home network";
/// The audit action of an Allow on the consent card (the detail is the provider id, never the key).
pub const PLAIN_HTTP_AUDIT_ACTION: &str = "settings.provider.plain_http_allowed";

/// Is this host a home or private network address (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7) or a `.local` name? Parsed, never a prefix match.
pub fn host_is_home_network(h: &str) -> bool {
    let h = h.trim_end_matches('.').to_ascii_lowercase();
    match h.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => ip.segments()[0] & 0xfe00 == 0xfc00,
        Err(_) => h.len() > ".local".len() && h.ends_with(".local"),
    }
}

/// The base URL as compared for "did the server change": lower case, no trailing slash.
fn base_key(c: &ProviderCfg) -> Option<String> {
    c.base().ok().map(|b| b.to_ascii_lowercase())
}

impl ProviderCfg {
    pub fn new(id: &str, kind: Kind) -> ProviderCfg {
        ProviderCfg { id: id.into(), kind, base_url: kind.default_base().map(str::to_string), key_ref: None, models: vec![], default_model: None, enabled: true, model_kinds: Default::default(), native_pdf_output: false, plain_http_ack: false }
    }

    pub fn base(&self) -> Result<String, String> {
        let b = self.base_url.clone().or_else(|| self.kind.default_base().map(str::to_string)).ok_or("this provider needs a base URL")?;
        iyakki_sec::url_host(&b).ok_or("base URL must be http(s)://host[:port]/…")?;
        Ok(b.trim_end_matches('/').to_string())
    }

    /// Would this provider be accepted if the person allowed plain http on the home network? True only when that is the one thing wrong
    /// (a key, `http://`, a home or private host, no acknowledgement yet). The Settings > Models form, a chat tool and the CLI show the consent card then.
    pub fn plain_http_consent_needed(&self) -> bool {
        if self.plain_http_ack || self.validate().is_ok() {
            return false;
        }
        let mut t = self.clone();
        t.plain_http_ack = true;
        t.validate().is_ok()
    }

    /// The consent card: `(title, body)`, in plain words, with the buttons Allow and Cancel (Cancel saves nothing).
    pub fn plain_http_card(&self) -> (String, String) {
        let host = self.base().ok().and_then(|b| iyakki_sec::url_host(&b)).unwrap_or_default();
        (
            "Send the key over plain http on your home network?".into(),
            format!("The provider `{}` at {host} uses plain http://, not https://. Its API key will travel unencrypted on your home network, so anyone on that network could read it. Allow only if you trust every device on this network and this is your own server. Allow saves the provider with this permission; Cancel saves nothing.", self.id),
        )
    }

    /// The detail of the audit line written on Allow: the provider id and its host, never the key or its vault name.
    pub fn plain_http_audit_detail(&self) -> String {
        let host = self.base().ok().and_then(|b| iyakki_sec::url_host(&b)).unwrap_or_default();
        format!("{} ({host})", self.id)
    }

    /// THE ONE rule every place that adds or changes a provider goes through (Settings > Models, the classic tile, the chat tools, the CLI, a patch).
    /// `previous` is the saved provider this one replaces; `consent` is true only when the person pressed Allow on [`Self::plain_http_card`] for this very form.
    /// A changed base URL clears the acknowledgement (the consent was for the old server); consent sets it only when the home-network case applies.
    /// The checks are then those of [`Self::validate`].
    pub fn save_check(&mut self, previous: Option<&ProviderCfg>, consent: bool) -> Result<(), String> {
        if previous.is_none_or(|p| base_key(p) != base_key(self)) {
            self.plain_http_ack = false;
        }
        if consent && self.plain_http_consent_needed() {
            self.plain_http_ack = true;
        }
        let r = self.validate();
        if r.is_ok() && !(self.key_ref.is_some() && self.base().is_ok_and(|b| b.starts_with("http://"))) {
            self.plain_http_ack = false; // nothing to acknowledge: https, no key or a server on this computer
        }
        r
    }

    /// R-6 (D-SECR-6, D-FABLE-06): the key goes in a header of every request, so plain http to another computer would send it in the clear. `Some(sentence)`
    /// when this provider has a key, a plain http address and a server that is not this computer (an acknowledged home-network server, the person's Allow,
    /// is the one exception). Used when a provider is saved ([`Self::validate`]) and again before every request, so a provider saved before the rule sends nothing.
    pub fn plain_http_key_refusal(&self) -> Option<&'static str> {
        let base = self.base().ok()?;
        let host = iyakki_sec::url_host(&base);
        let home_ok = self.plain_http_ack && host.as_deref().is_some_and(host_is_home_network);
        (self.key_ref.is_some() && base.starts_with("http://") && !host.as_deref().is_some_and(host_is_this_computer) && !home_ok).then_some("a provider with an API key must use https:// unless the server runs on this computer (localhost): the key would travel in the clear. Use an https address, or remove the key for a plain http server")
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_provider_id(&self.id) {
            return Err("provider id: lowercase letters, digits, - and _; must start with a letter".into());
        }
        self.base()?;
        // R-6 (D-SECR-6): the key goes in a header of every request, so plain http to another computer would send it in the clear
        if let Some(why) = self.plain_http_key_refusal() {
            return Err(why.into());
        }
        if let Some(m) = &self.default_model {
            if !valid_model_name(m) {
                return Err("invalid model name".into());
            }
        }
        if self.kind.needs_key() && self.key_ref.is_none() {
            return Err(format!("{} needs an API key reference (e.g. vault:{}-key)", self.kind.label(), self.id));
        }
        if let Some(r) = &self.key_ref {
            if !["vault:", "env:", "file:", "ext:"].iter().any(|p| r.starts_with(p)) {
                return Err("key reference must start with vault:, env:, file: or ext:".into());
            }
        }
        Ok(())
    }
}

// ---- moved from iyakki-agent (F-SPLIT-03) ----


/// Whether a model can be shown pictures, judged by its name (providers do not say so in a way every server repeats). A flow's agent
/// step refuses to send a screenshot to a model this says no to.
pub fn model_sees_pictures(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    if vision_models().lock().is_ok_and(|v| v.contains(&m)) {
        return true;
    }
    ["gpt-4o", "gpt-4.1", "gpt-5", "o4-mini", "claude-3", "claude-sonnet", "claude-opus", "claude-haiku", "sonnet", "opus", "haiku", "gemini", "llava", "vision", "-vl", "vl:", "qwen2.5vl", "qwen3-vl", "minicpm-v", "pixtral", "gemma3", "gemma-3", "llama4", "mistral-small3", "granite3.2-vision", "moondream", "bakllava"].iter().any(|k| m.contains(k))
}

pub fn vision_models() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static V: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    V.get_or_init(Default::default)
}

/// Models a server said can see pictures (Lemonade's `vision` label): [`model_sees_pictures`] says yes to them whatever
/// their name.
pub fn note_vision_models(names: &[String]) {
    if let Ok(mut v) = vision_models().lock() {
        v.extend(names.iter().map(|n| n.to_ascii_lowercase()));
    }
}

/// The answer of a provider connection test: how long it took and the models it lists.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TestReport {
    pub latency_ms: u64,
    pub models: Vec<String>,
}

#[cfg(test)]
#[path = "providers_tests.rs"]
mod tests;
