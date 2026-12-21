//! 2026-12-16 (owner, Lenovo): one shared way to offer the agents the person has (Claude Code, Copilot CLI and the like, with their models) in every chooser
//! that is not the chat chip. The core's own list for the chat chip (`Assistant::models`, rows `ext/<agent>/<model>`) is the one source, so Settings, Models
//! (the Chat model row) and TALES (the writer) offer exactly the rows the chip offers, in the same words (`Claude Code · Sonnet`). Nothing here reads a
//! file, a status or a setting: it only reads what the core already lists. HOW TO REMOVE: delete this file, its `mod` line and the two callers
//! (`settings_adapters/models.rs`, `tales_sdk.rs`).

use iyakki_core_api::assistant::{Assistant, Choice};

/// The prefix of the id of a choice that runs an external agent (`iyakki_agent::embedassist::EXT_PREFIX`; a test in the core keeps the two equal).
pub(crate) const EXT: &str = "ext/";

/// One agent and one of its models, as a chooser lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgentChoice {
    /// The core's id: `ext/<agent>/<model>` (`default` is the agent's own choice of model).
    pub id: String,
    pub agent: String,
    /// The model's id as the agent knows it; empty: the agent's own choice.
    pub model: String,
    /// `Claude Code · Sonnet`, and ` (sign in first)` after it when the agent is not ready.
    pub label: String,
    pub ready: bool,
}

/// The agent rows of a list of choices of the core. A row that names no model (the `Not installed` row) is not a model and is left out.
pub(crate) fn of(list: &[Choice]) -> Vec<AgentChoice> {
    list.iter()
        .filter_map(|c| {
            let rest = c.id.strip_prefix(EXT)?;
            let (agent, model) = rest.split_once('/')?;
            if agent.is_empty() || model.is_empty() {
                return None;
            }
            let base = if c.provider.is_empty() || c.name.is_empty() { c.label.clone() } else { format!("{} \u{b7} {}", c.provider, c.name) };
            let label = if c.sign_in { format!("{base} (sign in first)") } else { base };
            Some(AgentChoice { id: c.id.clone(), agent: agent.to_string(), model: if model == "default" { String::new() } else { model.to_string() }, label, ready: !c.sign_in })
        })
        .collect()
}

/// The agents the core lists for this person.
pub(crate) fn offered(assistant: &dyn Assistant, user: &str) -> Vec<AgentChoice> {
    of(&assistant.models(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Choice> {
        vec![
            Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
            Choice::model("lemonade-local/qwen", "lemonade-local", "qwen", 0, "", false),
            Choice::model("ext/claude-code/sonnet", "Claude Code", "Sonnet", 0, "documented list", false),
            Choice::model("ext/claude-code/default", "Claude Code", "Default model", 0, "from the CLI's own list", false),
            Choice::model("ext/copilot/gpt-5", "GitHub Copilot", "GPT-5", 0, "", true),
            Choice { id: "ext/claude-code/".into(), provider: "Claude Code".into(), label: "Claude Code \u{b7} Not installed".into(), name: "Not installed".into(), sign_in: true, ..Default::default() },
        ]
    }

    #[test]
    fn only_the_rows_that_run_an_agent_with_a_model_are_offered_in_the_words_of_the_chat_chip() {
        let a = of(&list());
        let ids: Vec<&str> = a.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["ext/claude-code/sonnet", "ext/claude-code/default", "ext/copilot/gpt-5"], "the models of providers and the Not installed row are not agents");
        assert_eq!(a[0].label, "Claude Code \u{b7} Sonnet", "the small print of the source stays out of the label");
        assert_eq!((a[0].agent.as_str(), a[0].model.as_str(), a[0].ready), ("claude-code", "sonnet", true));
        assert_eq!(a[1].model, "", "`default` is the agent's own choice of model");
        assert_eq!((a[2].label.as_str(), a[2].ready), ("GitHub Copilot \u{b7} GPT-5 (sign in first)", false));
    }

    #[test]
    fn a_list_with_no_agent_offers_none() {
        assert!(of(&list()[..2]).is_empty());
        assert!(of(&[]).is_empty());
    }
}
