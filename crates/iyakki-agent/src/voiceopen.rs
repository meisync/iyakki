//! "Open the browser." in a My IYAKKI voice run (Lenovo 2026-12-19): a small local model (4B) often calls no tool, and the Browser did not open. An
//! unambiguous "open <app>" sentence is turned into the `app_open` call by the core itself. The call goes through the same agent loop as a model's call:
//! the card the person answers, the audit line, the screen program that opens the app. Nothing here touches the device. Anything that is not exactly
//! "open/launch/start/show <app name>" (a site, a search, two apps, a file) is left to the model.

use std::sync::Arc;

use crate::chat::{ChatBackend, Message, ModelTurn, Role, ToolCall, ToolSpec};

/// The id of the app a sentence asks to open, when the sentence is only that.
pub fn spoken_open(said: &str, apps: &[(String, String)]) -> Option<String> {
    let mut s = said.trim().trim_end_matches(['.', '!', '?', ' ']).to_lowercase();
    s = s.replace(',', " ");
    let mut words: Vec<&str> = s.split_whitespace().collect();
    for lead in [&["please"][..], &["can", "you"], &["could", "you"], &["will", "you"], &["ok"], &["okay"], &["hey"]] {
        if words.starts_with(lead) {
            words.drain(..lead.len());
        }
    }
    if !matches!(words.first(), Some(&("open" | "launch" | "start" | "show"))) {
        return None;
    }
    words.remove(0);
    if words.first() == Some(&"me") {
        words.remove(0);
    }
    if matches!(words.first(), Some(&("the" | "my"))) {
        words.remove(0);
    }
    if matches!(words.last(), Some(&("app" | "application" | "please"))) {
        words.pop();
    }
    if words.last() == Some(&"please") {
        words.pop();
    }
    let name = words.join(" ");
    let name = if name == "web browser" || name == "internet browser" { "browser".to_string() } else { name };
    if name.is_empty() {
        return None;
    }
    apps.iter().find(|(id, title)| *id == name || title.to_lowercase() == name).map(|(id, _)| id.clone())
}

/// A backend that makes the `app_open` call for an unambiguous "open <app>" and says what the tool answered; every other turn is the model's.
pub struct OpenShortcut {
    inner: Arc<dyn ChatBackend>,
    apps: Vec<(String, String)>,
}

impl OpenShortcut {
    pub fn new(inner: Arc<dyn ChatBackend>, apps: Vec<(String, String)>) -> OpenShortcut {
        OpenShortcut { inner, apps }
    }

    fn shortcut(&self, history: &[Message], tools: &[ToolSpec]) -> Option<ModelTurn> {
        if !tools.iter().any(|t| t.name == "app_open") {
            return None;
        }
        let last = history.last()?;
        match last.role {
            Role::User => {
                let id = spoken_open(&last.content, &self.apps)?;
                Some(ModelTurn { text: String::new(), calls: vec![ToolCall { id: "voice-open-1".into(), name: "app_open".into(), args: serde_json::json!({"app": id}) }] })
            }
            Role::Tool if last.tool_call_id.as_deref() == Some("voice-open-1") => {
                let text = match last.content.strip_prefix("Error:") {
                    Some(e) => format!("I could not open it: {}.", e.trim().trim_end_matches('.')),
                    None => last.content.trim().to_string(),
                };
                Some(ModelTurn { text, calls: vec![] })
            }
            _ => None,
        }
    }
}

impl ChatBackend for OpenShortcut {
    fn provider_name(&self) -> String {
        self.inner.provider_name()
    }
    fn complete(&self, history: &[Message]) -> Result<String, String> {
        self.inner.complete(history)
    }
    fn complete_tools(&self, history: &[Message], tools: &[ToolSpec]) -> Result<ModelTurn, String> {
        match self.shortcut(history, tools) {
            Some(t) => Ok(t),
            None => self.inner.complete_tools(history, tools),
        }
    }
    fn complete_tools_stream(&self, history: &[Message], tools: &[ToolSpec], on_text: &mut dyn FnMut(&str) -> bool) -> Result<ModelTurn, String> {
        match self.shortcut(history, tools) {
            Some(t) => Ok(t),
            None => self.inner.complete_tools_stream(history, tools, on_text),
        }
    }
}

#[cfg(test)]
#[path = "voiceopen_tests.rs"]
mod tests;
