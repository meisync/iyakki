//! F-SDK-7490o: the Models half of the model chooser's Manage models dialog over the Settings Models port. A model of the dialog is a provider of the Models page:
//! one with a key kept in the vault is a `Key` model, one without is a `Local` one. The page has no order of providers and takes a key by typing it into the page
//! (the vault is written there, never here), so this adapter cannot order and cannot add a model with a key by vault name: it says so, and the dialog hides those
//! buttons (`can_order`, `can_add_key`). A provider id is checked by the port's own rule.

use crate::ports::{KeyState, ModelsPort, ProviderDraft, Secret};
use iyakki_ui_sdk::modelmanage::{ManageAction, ManageAgent, ManageModel, ManagePort, ModelKind};

const ELSEWHERE: &str = "Order and keys are set in Settings, Models.";

pub struct ModelsManage {
    port: Box<dyn ModelsPort>,
}

impl ModelsManage {
    pub fn new(port: Box<dyn ModelsPort>) -> ModelsManage {
        ModelsManage { port }
    }
}

impl ManagePort for ModelsManage {
    fn agents(&mut self) -> Vec<ManageAgent> {
        Vec::new()
    }

    fn agent_action(&mut self, _agent: &str, _what: ManageAction) -> Result<String, String> {
        Err("Agents are managed on the Agents tab.".into())
    }

    fn set_default_model(&mut self, _agent: &str, _model: &str) -> Result<(), String> {
        Err("Agents are managed on the Agents tab.".into())
    }

    fn models(&mut self) -> Vec<ManageModel> {
        self.port
            .providers()
            .into_iter()
            .map(|p| ManageModel { label: format!("{} \u{b7} {}", p.id, p.kind), kind: if p.key == KeyState::None { ModelKind::Local } else { ModelKind::Key }, id: p.id })
            .collect()
    }

    fn vault_keys(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn add_key_model(&mut self, _vault_name: &str, _model_id: &str) -> Result<(), String> {
        Err(ELSEWHERE.into())
    }

    fn add_local_model(&mut self, name: &str) -> Result<(), String> {
        let d = ProviderDraft { editing: None, id: name.to_string(), kind: 0, base_url: self.port.default_url(0), model: String::new(), key: Secret::new(""), plain_http_ack: false };
        self.port.save_provider(&d).map(|_| ())
    }

    fn move_model(&mut self, _id: &str, _up: bool) -> Result<(), String> {
        Err(ELSEWHERE.into())
    }

    fn remove_model(&mut self, id: &str) -> Result<(), String> {
        self.port.remove_provider(id).map(|_| ())
    }

    fn can_order(&self) -> bool {
        false
    }

    fn can_add_key(&self) -> bool {
        false
    }
}
