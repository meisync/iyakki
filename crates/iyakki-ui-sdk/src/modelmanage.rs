//! F-SDK-7490n: the port behind the Manage models dialog of the model chooser (`ModelPicker::set_manage_port`). The dialog draws what the port says and
//! sends what the person taps back to it; it keeps no agent state machine of its own: the app's adapter (Settings, Agents and Settings, Models own the real
//! one) works out the state word and which actions the state allows, and the dialog shows exactly those. [`MemManage`] is the in-memory fake the tests use.
//!
//! Nothing here touches Linux or a device: the adapter goes through the core, which asks and logs. A secret never crosses this port: a key is named by its
//! vault entry (`vault_keys` returns names only).

/// What one button of an agent row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManageAction {
    Install,
    SignIn,
    SignOut,
    Test,
    /// KI-25000: stop the install that is running.
    Cancel,
    /// KI-25000: start the install again after it failed or stopped.
    Retry,
    /// KI-25001: look at the program again (installed, signed in) now.
    Check,
}

impl ManageAction {
    /// The short word of the call log of the fake (`install copilot`).
    pub fn key(self) -> &'static str {
        match self {
            ManageAction::Install => "install",
            ManageAction::SignIn => "signin",
            ManageAction::SignOut => "signout",
            ManageAction::Test => "test",
            ManageAction::Cancel => "cancel",
            ManageAction::Retry => "retry",
            ManageAction::Check => "check",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            ManageAction::Install => "Install",
            ManageAction::SignIn => "Sign in",
            ManageAction::SignOut => "Sign out",
            ManageAction::Test => "Test",
            ManageAction::Cancel => "Cancel the install of",
            ManageAction::Retry => "Retry install of",
            ManageAction::Check => "Check again",
        }
    }
}

/// One agent as the Agents tab shows it: the state word (one of the settings tile's seven), the actions that state allows and its models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageAgent {
    pub id: String,
    pub name: String,
    pub state: String,
    pub actions: Vec<ManageAction>,
    pub models: Vec<String>,
    pub default_model: Option<String>,
    /// KI-25000: the install that runs, failed or stopped, with its progress (none: no job).
    pub job: Option<ManageJob>,
    /// KI-25001: one line under the state in words (why a sign-in is needed, what the program says, that it keeps looking).
    pub detail: String,
}

/// KI-25000: one install as the Agents tab draws it: a bar (`percent`, none: no size known), the live step line, the time it has run, the last output
/// lines (already scrubbed by the adapter) and, when it ended badly, why in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageJob {
    pub percent: Option<u8>,
    pub line: String,
    pub elapsed_secs: u64,
    pub tail: Vec<String>,
    pub failed: Option<String>,
}

/// "75 s" as "1 min 15 s", "12 s" as "12 s".
pub fn elapsed_words(s: u64) -> String {
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

/// Where a model of the Models tab comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Key,
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageModel {
    pub id: String,
    pub label: String,
    pub kind: ModelKind,
}

/// The Settings ports the dialog stands on. Every call answers in words; an error is a sentence the dialog shows as it is.
pub trait ManagePort {
    fn agents(&mut self) -> Vec<ManageAgent>;
    fn agent_action(&mut self, agent: &str, what: ManageAction) -> Result<String, String>;
    fn set_default_model(&mut self, agent: &str, model: &str) -> Result<(), String>;
    fn models(&mut self) -> Vec<ManageModel>;
    /// The names of the keys in the vault (never a value).
    fn vault_keys(&mut self) -> Vec<String>;
    fn add_key_model(&mut self, vault_name: &str, model_id: &str) -> Result<(), String>;
    fn add_local_model(&mut self, name: &str) -> Result<(), String>;
    /// Move a model one place up (`up`) or down in the order.
    fn move_model(&mut self, id: &str, up: bool) -> Result<(), String>;
    fn remove_model(&mut self, id: &str) -> Result<(), String>;
    /// Whether the models can be put in another order here (false: the Move buttons are not drawn).
    fn can_order(&self) -> bool {
        true
    }
    /// Whether a model can be added with a key from the vault here (false: the button is not drawn).
    fn can_add_key(&self) -> bool {
        true
    }
}

/// F-SDK-7490o: the Agents tab from one port and the Models tab from another (the two Settings areas have their own ports).
pub struct Joined {
    agents: Box<dyn ManagePort>,
    models: Box<dyn ManagePort>,
}

impl Joined {
    pub fn new(agents: Box<dyn ManagePort>, models: Box<dyn ManagePort>) -> Joined {
        Joined { agents, models }
    }
}

impl ManagePort for Joined {
    fn agents(&mut self) -> Vec<ManageAgent> {
        self.agents.agents()
    }
    fn agent_action(&mut self, agent: &str, what: ManageAction) -> Result<String, String> {
        self.agents.agent_action(agent, what)
    }
    fn set_default_model(&mut self, agent: &str, model: &str) -> Result<(), String> {
        self.agents.set_default_model(agent, model)
    }
    fn models(&mut self) -> Vec<ManageModel> {
        self.models.models()
    }
    fn vault_keys(&mut self) -> Vec<String> {
        self.models.vault_keys()
    }
    fn add_key_model(&mut self, vault_name: &str, model_id: &str) -> Result<(), String> {
        self.models.add_key_model(vault_name, model_id)
    }
    fn add_local_model(&mut self, name: &str) -> Result<(), String> {
        self.models.add_local_model(name)
    }
    fn move_model(&mut self, id: &str, up: bool) -> Result<(), String> {
        self.models.move_model(id, up)
    }
    fn remove_model(&mut self, id: &str) -> Result<(), String> {
        self.models.remove_model(id)
    }
    fn can_order(&self) -> bool {
        self.models.can_order()
    }
    fn can_add_key(&self) -> bool {
        self.models.can_add_key()
    }
}

/// The longest id or name a person can type into the add forms.
pub const MAX_TYPED: usize = 80;

/// A typed model id or name: 1 to [`MAX_TYPED`] plain characters (letters, digits, `. - _ : /`), no spaces.
pub fn check_typed(s: &str) -> Result<(), String> {
    if s.is_empty() || s.chars().count() > MAX_TYPED {
        return Err(format!("Type 1 to {MAX_TYPED} characters."));
    }
    if !s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/')) {
        return Err("Use letters, digits and . - _ : / only.".into());
    }
    Ok(())
}

/// The in-memory fake: a few agents whose state follows the actions, a vault with names and a model list.
pub struct MemManage {
    pub agents: Vec<ManageAgent>,
    pub models: Vec<ManageModel>,
    pub keys: Vec<String>,
    /// Every call, in order, for the tests ("install claude", "test claude", "add key work gpt-x" ...).
    pub calls: Vec<String>,
    /// When set, the next call answers this error.
    pub fail_next: Option<String>,
}

impl MemManage {
    pub fn sample() -> MemManage {
        let agent = |id: &str, name: &str, state: &str, models: &[&str]| ManageAgent {
            id: id.into(),
            name: name.into(),
            state: state.into(),
            actions: MemManage::allowed(state),
            models: models.iter().map(|s| s.to_string()).collect(),
            default_model: models.first().map(|s| s.to_string()),
            job: None,
            detail: String::new(),
        };
        MemManage {
            agents: vec![agent("claude", "Claude Code", "Sign in needed", &["Sonnet", "Opus"]), agent("copilot", "GitHub Copilot", "Not installed", &["GPT"]), agent("gemini", "Gemini CLI", "Ready", &["Pro", "Flash"])],
            models: vec![
                ManageModel { id: "k1".into(), label: "work-key gpt-x".into(), kind: ModelKind::Key },
                ManageModel { id: "l1".into(), label: "llama-small".into(), kind: ModelKind::Local },
                ManageModel { id: "l2".into(), label: "qwen-mid".into(), kind: ModelKind::Local },
            ],
            keys: vec!["work-key".into(), "home-key".into()],
            calls: Vec::new(),
            fail_next: None,
        }
    }

    /// The actions a state word allows (the rule the settings tile's state model gives, one line each).
    pub fn allowed(state: &str) -> Vec<ManageAction> {
        match state {
            "Not installed" => vec![ManageAction::Install],
            "Sign in needed" => vec![ManageAction::SignIn],
            "Ready" => vec![ManageAction::Test, ManageAction::SignOut],
            "Installing" => vec![ManageAction::Cancel],
            "Problem" => vec![ManageAction::Retry],
            _ => Vec::new(),
        }
    }

    fn fail(&mut self) -> Result<(), String> {
        self.fail_next.take().map_or(Ok(()), Err)
    }
}

impl ManagePort for MemManage {
    fn agents(&mut self) -> Vec<ManageAgent> {
        self.agents.clone()
    }

    fn agent_action(&mut self, agent: &str, what: ManageAction) -> Result<String, String> {
        self.calls.push(format!("{} {agent}", what.key()));
        self.fail()?;
        let a = self.agents.iter_mut().find(|a| a.id == agent).ok_or("That agent is not known.")?;
        let words = match what {
            ManageAction::Install => ("Sign in needed", "Installed. Sign in next."),
            ManageAction::SignIn => ("Ready", "Signed in."),
            ManageAction::SignOut => ("Sign in needed", "Signed out."),
            ManageAction::Test => (if a.state == "Ready" { "Ready" } else { "Problem" }, "The test answered."),
            ManageAction::Cancel => ("Not installed", "The install was cancelled."),
            ManageAction::Retry => ("Installing", "Installing again."),
            ManageAction::Check => (if a.state == "Ready" { "Ready" } else { "Sign in needed" }, "Checked again."),
        };
        a.job = None;
        a.state = words.0.into();
        a.actions = MemManage::allowed(words.0);
        Ok(words.1.into())
    }

    fn set_default_model(&mut self, agent: &str, model: &str) -> Result<(), String> {
        self.calls.push(format!("default {agent} {model}"));
        self.fail()?;
        let a = self.agents.iter_mut().find(|a| a.id == agent).ok_or("That agent is not known.")?;
        if !a.models.iter().any(|m| m == model) {
            return Err("That agent has no such model.".into());
        }
        a.default_model = Some(model.into());
        Ok(())
    }

    fn models(&mut self) -> Vec<ManageModel> {
        self.models.clone()
    }

    fn vault_keys(&mut self) -> Vec<String> {
        self.keys.clone()
    }

    fn add_key_model(&mut self, vault_name: &str, model_id: &str) -> Result<(), String> {
        self.calls.push(format!("add key {vault_name} {model_id}"));
        self.fail()?;
        if !self.keys.iter().any(|k| k == vault_name) {
            return Err("That key is not in the vault.".into());
        }
        check_typed(model_id)?;
        self.models.push(ManageModel { id: format!("k-{model_id}"), label: format!("{vault_name} {model_id}"), kind: ModelKind::Key });
        Ok(())
    }

    fn add_local_model(&mut self, name: &str) -> Result<(), String> {
        self.calls.push(format!("add local {name}"));
        self.fail()?;
        check_typed(name)?;
        self.models.push(ManageModel { id: format!("l-{name}"), label: name.into(), kind: ModelKind::Local });
        Ok(())
    }

    fn move_model(&mut self, id: &str, up: bool) -> Result<(), String> {
        self.calls.push(format!("move {id} {}", if up { "up" } else { "down" }));
        self.fail()?;
        let i = self.models.iter().position(|m| m.id == id).ok_or("That model is not in the list.")?;
        let j = if up { i.checked_sub(1) } else { (i + 1 < self.models.len()).then_some(i + 1) };
        if let Some(j) = j {
            self.models.swap(i, j);
        }
        Ok(())
    }

    fn remove_model(&mut self, id: &str) -> Result<(), String> {
        self.calls.push(format!("remove {id}"));
        self.fail()?;
        let before = self.models.len();
        self.models.retain(|m| m.id != id);
        if self.models.len() == before {
            return Err("That model is not in the list.".into());
        }
        Ok(())
    }
}
