//! The model My IYAKKI answers with (KI-24700): the same one the person's Chat uses. The core decides (it holds the settings, the providers and the Chat's
//! kept pick); this file is the rule alone, pure data in and words out, so the core and a test read the same one.
//!
//! Order: the chat model of Settings -> Models (when its provider is still on), else the model picked on the Chat's chip (a provider model the core still
//! lists; a keyless or agent row cannot answer a voice turn), else the first model of the first enabled provider. Nothing usable: the sentence says so.

/// What the core knows, as plain data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The chat model of Settings: `(provider id, model)`.
    pub settings_chat: Option<(String, String)>,
    /// The enabled providers, each with the models it lists: `(provider id, models)`.
    pub providers: Vec<(String, Vec<String>)>,
    /// The id the Chat's chip kept for the person (`provider/model`, `keyless/...`, `ext/...`).
    pub chip: Option<String>,
}

/// The model chosen and where the choice came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub provider: String,
    pub model: String,
    /// `false` when it is the Settings chat model (the core's usual chat backend answers); `true` for a named provider model.
    pub named: bool,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Settings,
    ChatChip,
    FirstEnabled,
}

impl Pick {
    /// `provider/model`, as the Chat's chip shows it.
    pub fn id(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }

    /// The status line: the model and where the choice came from.
    pub fn line(&self) -> String {
        let how = match self.source {
            Source::Settings => "the chat model of Settings -> Models",
            Source::ChatChip => "the model picked in Chat",
            Source::FirstEnabled => "the first model that is switched on in Settings -> Models",
        };
        format!("{} ({how})", self.id())
    }
}

/// The sentence when no chat model can answer.
pub const NO_MODEL: &str = "No chat model is set up for My IYAKKI. Add a provider and pick a chat model in Settings -> Models, or pick one in Chat.";

pub fn pick(f: &Facts) -> Result<Pick, String> {
    let on = |p: &str| f.providers.iter().any(|(id, _)| id == p);
    if let Some((provider, model)) = f.settings_chat.as_ref().filter(|(p, m)| on(p) && !m.is_empty()) {
        return Ok(Pick { provider: provider.clone(), model: model.clone(), named: false, source: Source::Settings });
    }
    // the chip keeps `provider/model`; a keyless or agent row is not a backend a voice turn can use
    let listed = |provider: &str, model: &str| f.providers.iter().any(|(id, ms)| id == provider && ms.iter().any(|m| m == model));
    if let Some((provider, model)) = f.chip.as_deref().and_then(|c| c.split_once('/')).filter(|(p, m)| !matches!(*p, "keyless" | "ext") && listed(p, m)) {
        return Ok(Pick { provider: provider.into(), model: model.into(), named: true, source: Source::ChatChip });
    }
    f.providers.iter().find_map(|(id, ms)| ms.first().map(|m| Pick { provider: id.clone(), model: m.clone(), named: true, source: Source::FirstEnabled })).ok_or_else(|| NO_MODEL.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prov(id: &str, models: &[&str]) -> (String, Vec<String>) {
        (id.to_string(), models.iter().map(|m| m.to_string()).collect())
    }

    #[test]
    fn the_settings_chat_model_comes_first() {
        let f = Facts { settings_chat: Some(("lemonade-local".into(), "Qwen2.5-VL-3B-Instruct-GGUF".into())), providers: vec![prov("lemonade-local", &["Qwen2.5-VL-3B-Instruct-GGUF"]), prov("ollama", &["llama3"])], chip: Some("ollama/llama3".into()) };
        let p = pick(&f).unwrap();
        assert_eq!((p.source, p.id().as_str(), p.named), (Source::Settings, "lemonade-local/Qwen2.5-VL-3B-Instruct-GGUF", false));
        assert!(p.line().contains("Settings -> Models") && p.line().contains("Qwen2.5-VL-3B"));
    }

    #[test]
    fn a_settings_model_whose_provider_is_off_gives_way_to_the_chip() {
        let f = Facts { settings_chat: Some(("gone".into(), "m".into())), providers: vec![prov("ollama", &["llama3", "phi"])], chip: Some("ollama/phi".into()) };
        let p = pick(&f).unwrap();
        assert_eq!((p.source, p.id().as_str(), p.named), (Source::ChatChip, "ollama/phi", true));
        assert!(p.line().contains("picked in Chat"));
    }

    #[test]
    fn the_chip_is_used_when_settings_has_no_chat_model() {
        let f = Facts { settings_chat: None, providers: vec![prov("lemonade-local", &["a"]), prov("ollama", &["llama3"])], chip: Some("ollama/llama3".into()) };
        assert_eq!(pick(&f).unwrap().id(), "ollama/llama3");
    }

    #[test]
    fn a_chip_that_cannot_answer_a_voice_turn_or_is_not_listed_is_skipped() {
        for chip in ["ext/copilot/gpt", "keyless/some/x", "ollama/unlisted", "nonsense", ""] {
            let f = Facts { settings_chat: None, providers: vec![prov("ollama", &["llama3"])], chip: Some(chip.into()) };
            let p = pick(&f).unwrap();
            assert_eq!((p.source, p.id().as_str()), (Source::FirstEnabled, "ollama/llama3"), "chip {chip:?}");
        }
    }

    #[test]
    fn with_nothing_chosen_the_first_enabled_model_is_used_and_a_provider_without_models_is_passed_over() {
        let f = Facts { settings_chat: None, providers: vec![prov("empty", &[]), prov("ollama", &["llama3", "phi"])], chip: None };
        let p = pick(&f).unwrap();
        assert_eq!((p.source, p.id().as_str(), p.named), (Source::FirstEnabled, "ollama/llama3", true));
    }

    #[test]
    fn nothing_usable_says_why_in_words() {
        assert_eq!(pick(&Facts::default()).unwrap_err(), NO_MODEL);
        let f = Facts { settings_chat: None, providers: vec![prov("empty", &[])], chip: Some("ollama/x".into()) };
        assert_eq!(pick(&f).unwrap_err(), NO_MODEL);
    }
}
