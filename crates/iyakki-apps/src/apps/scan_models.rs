//! Adding a found model server to Settings -> Models (NET SCAN): the rules moved to `iyakki-scan-models` (F-SDK-2800) so the browser tile host in the agent adds a
//! server the same way; this module keeps the old path and the shell's real port ([`CxModels`]), the only place here that reads the session, the vault and the settings.

pub use iyakki_scan_models::*;

use iyakki_shared::providers::ProviderCfg;
use iyakki_shared::settings::ModelChoice;

use super::AppCx;

/// The real port, over the shell's context.
pub struct CxModels<'a>(pub &'a AppCx);

impl ModelsPort for CxModels<'_> {
    fn manage_settings(&self) -> bool {
        self.0.session.policy.manage_settings
    }
    fn audit(&self, action: &str, subject: &str) {
        self.0.audit.record(&self.0.session.user, action, subject);
    }
    fn vault_set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.vault().system_set(name, value).map_err(|e| match e {
            iyakki_shared::vault::VaultError::Locked => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
            other => other.to_string(),
        })
    }
    fn upsert_provider(&self, cfg: ProviderCfg) -> Result<(), String> {
        self.0.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).upsert_provider(cfg).map_err(|e| e.to_string())
    }
    fn adopt_chat_if_none(&self, provider: &str, model: &str) -> Result<bool, String> {
        let mut st = self.0.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.get().chat.is_some() {
            return Ok(false);
        }
        st.set_chat(Some(ModelChoice { provider: provider.to_string(), model: model.to_string() })).map_err(|e| e.to_string())?;
        Ok(true)
    }
    fn refresh_lemonade(&self, id: &str) -> LemonadeList {
        let list = self.0.services.refresh_lemonade(id).unwrap_or_default();
        LemonadeList { chats: list.iter().filter(|m| m.downloaded && m.kind.chats()).map(|m| m.id.clone()).collect(), total: list.len() }
    }
}
