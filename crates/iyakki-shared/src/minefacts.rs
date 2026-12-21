//! What the settings say for the model of My IYAKKI (KI-24700): the facts [`crate::minemodel::pick`] reads, taken from the machine's settings and the Chat's kept pick.

use crate::minemodel::Facts;
use crate::settings::Settings;

/// The facts of `st`: the chat model, the enabled providers with their listed models, and the Chat chip's kept pick (`None`: never picked).
pub fn facts(st: &Settings, chip: Option<String>) -> Facts {
    Facts {
        settings_chat: st.chat.as_ref().map(|c| (c.provider.clone(), c.model.clone())),
        providers: st.providers.iter().filter(|p| p.enabled).map(|p| (p.id.clone(), p.models.clone())).collect(),
        chip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{Kind, ProviderCfg};
    use crate::settings::ModelChoice;

    #[test]
    fn the_facts_hold_the_chat_model_the_enabled_providers_and_the_chip() {
        let mut st = Settings::default();
        st.chat = Some(ModelChoice { provider: "lemonade-local".into(), model: "Qwen".into() });
        let on = ProviderCfg::new("lemonade-local", Kind::Lemonade);
        let mut off = ProviderCfg::new("ollama", Kind::Ollama);
        off.models = vec!["llama3".into()];
        off.enabled = false;
        st.providers = vec![on, off];
        let f = facts(&st, Some("lemonade-local/Qwen".into()));
        assert_eq!(f.settings_chat, Some(("lemonade-local".into(), "Qwen".into())));
        assert_eq!(f.providers, vec![("lemonade-local".to_string(), Vec::<String>::new())], "a provider that is off is not offered");
        assert_eq!(f.chip.as_deref(), Some("lemonade-local/Qwen"));
        // the owner's case: only the provider and the model of Settings are known, and that is enough
        assert_eq!(crate::minemodel::pick(&f).unwrap().id(), "lemonade-local/Qwen");
    }
}
