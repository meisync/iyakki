//! F-SDK-7490n: the Agents half of the Manage models dialog of the model chooser, over the Agents port of Settings. The state word and the buttons a state allows
//! are the tile's own ([`crate::tiles::state_of`], [`crate::tiles::AgentState`]); nothing here keeps a state of its own. The Models half is not this adapter's
//! (the Models port has providers, not an ordered list: see F-SDK-7490o); it says so in words.

use crate::ports::AgentsPort;
use crate::tiles::{state_of, AgentState};
use iyakki_ui_sdk::modelmanage::{ManageAction, ManageAgent, ManageModel, ManagePort};

const MODELS_ELSEWHERE: &str = "Models are added, ordered and removed in Settings, Models.";

pub struct AgentsManage {
    port: Box<dyn AgentsPort>,
}

impl AgentsManage {
    pub fn new(port: Box<dyn AgentsPort>) -> AgentsManage {
        AgentsManage { port }
    }
}

fn actions_of(s: &AgentState) -> Vec<ManageAction> {
    let mut v = Vec::new();
    if s.shows_install() {
        v.push(ManageAction::Install);
    }
    if s.shows_sign_in() {
        v.push(ManageAction::SignIn);
    }
    if matches!(s, AgentState::Ready) {
        v.push(ManageAction::Test);
    }
    if s.shows_sign_out() {
        v.push(ManageAction::SignOut);
    }
    v
}

impl ManagePort for AgentsManage {
    fn agents(&mut self) -> Vec<ManageAgent> {
        let storage = self.port.login_storage();
        self.port
            .agents()
            .into_iter()
            .filter(|r| r.shown)
            .map(|r| {
                let stored = storage.iter().find(|(id, _)| *id == r.id).map(|(_, w)| w.as_str());
                let state = state_of(&r, self.port.install_job(&r.id).as_ref(), self.port.login_job(&r.id).as_ref(), stored, false);
                ManageAgent {
                    id: r.id.clone(),
                    name: r.label.clone(),
                    state: state.word().to_string(),
                    actions: actions_of(&state),
                    models: r.models.iter().map(|m| m.id.clone()).collect(),
                    default_model: (!r.model.is_empty()).then(|| r.model.clone()),
                }
            })
            .collect()
    }

    fn agent_action(&mut self, agent: &str, what: ManageAction) -> Result<String, String> {
        match what {
            ManageAction::Install => self.port.install(agent),
            ManageAction::SignIn => self.port.login(agent, false),
            ManageAction::SignOut => self.port.login(agent, true),
            ManageAction::Test => self.port.test_start(agent).map(|()| "The test started; its answer shows in Settings, Agents.".to_string()),
        }
    }

    fn set_default_model(&mut self, agent: &str, model: &str) -> Result<(), String> {
        let known = self.port.agents().into_iter().find(|r| r.id == agent).is_some_and(|r| r.models.iter().any(|m| m.id == model));
        if !known {
            return Err("That agent has no such model.".into());
        }
        self.port.set_model(agent, model, false).map(|_| ())
    }

    fn models(&mut self) -> Vec<ManageModel> {
        Vec::new()
    }

    fn vault_keys(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn add_key_model(&mut self, _vault_name: &str, _model_id: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn add_local_model(&mut self, _name: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn move_model(&mut self, _id: &str, _up: bool) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }

    fn remove_model(&mut self, _id: &str) -> Result<(), String> {
        Err(MODELS_ELSEWHERE.into())
    }
}
