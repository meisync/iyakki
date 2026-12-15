//! The tools, the words and the harness of the person's assistant window as one function (F-SDK-2440): what the SDK Chat app's session gets from the core.
//!
//! The CHAT tile builds the chain in its own `start` (the account's base tools, then [`super::tool_chain::account_chain`], then
//! [`super::tool_chain::session_state_tools`]); the run starter the core serves builds the same chain for a UI program. The SDK Chat app talks to the
//! core's embedded assistant, which until now offered an app only the tools the app declared ("no files, no web, no machine"), so the Chat window
//! could not read a page or the news. [`chat_parts`] builds the same chain once more for that session, over the same pieces, so the three never
//! drift apart: a test in the apps compares the names the tile offers with the names this offers.

use std::sync::Arc;

use iyakki_shared::agent::Tools;
use iyakki_shared::toolblock::COMPACT_PROMPT as AGENT_SYSTEM_PROMPT;

use super::RunCx;

/// What the assistant window's session is given: the tool chain, the system words and the run harness.
pub struct ChatParts {
    pub tools: Arc<dyn Tools>,
    pub system: String,
    pub assist: iyakki_shared::assistrun::Assist,
}

/// The app whose own tools reach the assistant through its session and so are left out of the chain (the Chat app).
pub const CHAT_APP_ID: &str = "chat";

/// The chain the person's assistant window offers for the message `text` of the conversation `conversation` (its work folder; empty: none). The
/// account's policy decides every tool, exactly as for the CHAT tile: nothing is added for an account that has no right to it.
pub fn chat_parts(cx: &RunCx, conversation: &str, text: &str) -> ChatParts {
    assistant_parts(cx, CHAT_APP_ID, conversation, text)
}

/// THE one function that builds what the assistant of any app is given (F-CHAT-98, KI-8024): the account's tools through the shared chain, plus the tools
/// of the other open apps (the app `app` itself brings its own through its session, so they are not offered twice), plus `tools_list`. The Chat tile, the
/// AI IDE chat and every SDK app's assistant get the same list; the account's policy decides each tool.
pub fn assistant_parts(cx: &RunCx, app: &str, conversation: &str, text: &str) -> ChatParts {
    // every conversation has a work folder of its own; the account may read and (if it may write at all) write there
    let mut policy = cx.session.policy.clone();
    let workdir = (!conversation.is_empty()).then(|| cx.session_workdir(&cx.session.user, conversation).ok()).flatten();
    if let Some(d) = &workdir {
        let p = d.display().to_string();
        if !policy.fs_write.is_empty() {
            policy.fs_write.push(p.clone());
        }
        if !policy.fs_read.is_empty() || !policy.fs_write.is_empty() {
            policy.fs_read.push(p);
        }
    }
    let mut system = match &workdir {
        Some(d) => format!("{AGENT_SYSTEM_PROMPT}\nYour working folder for this chat is {}. Relative paths and new files go there; each chat has its own folder.", d.display()),
        None => AGENT_SYSTEM_PROMPT.to_string(),
    };
    system.push_str(&iyakki_shared::bundle_members::preset_note(cx.data_dir(), &cx.session.user));
    if cx.session.policy.cli == iyakki_sec::policy::CliLevel::Full {
        system.push_str(iyakki_shared::jobtools::PROMPT_RULE);
    }
    system.push_str(iyakki_shared::pendingtools::PROMPT_RULE);
    if let Some(line) = cx.agent.helpers_b4().data_tab_context(&cx.session.user) {
        system.push_str("\n\n");
        system.push_str(&line);
    }
    let base: Arc<dyn Tools> = cx.services.user_tools(&cx.session.user, policy, cx.host.clone(), cx.mcp_servers.clone(), Some(text), workdir.as_deref());
    let chain = super::tool_chain::account_chain_except(cx, base, &super::tool_chain::ChainScope::default(), Some(app));
    let tools = super::tool_chain::session_state_tools(cx, chain, workdir, None, None);
    let assist = super::core_run::assist_for(cx, super::core_run::AssistScope::default());
    ChatParts { tools, system, assist }
}
