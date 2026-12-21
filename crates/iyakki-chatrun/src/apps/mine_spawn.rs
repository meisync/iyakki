//! My IYAKKI started IN THE CORE (KI-24700). In the split UI the program has no agent, and the one method that starts the worker (`voice_assistant_spawn`) takes
//! the host, the tool servers, the chat backend and the microphone as arguments that cannot cross the socket, so the program's own copy answered nothing and
//! the Talk button said "The assistant could not be started" whatever the model was. The core now builds all of it from its own state for the signed-in person:
//! the account's policy, the machine's host and MCP servers, the microphones of this computer, and the chat model picked by [`iyakki_shared::minemodel`]
//! (the chat model of Settings, else the Chat's kept pick, else the first enabled model). It answers the worker (served as an object) and the status line
//! that names the model, or the reason in words.

use std::sync::Arc;

use iyakki_agent_api::MineWorker;
use iyakki_shared::voicedesk::Recorders;

use super::RunCx;

/// The words that name the model My IYAKKI of `cx`'s person answers with, or the reason it cannot run (the Voice right, the model, the microphone).
pub fn mine_model(cx: &RunCx) -> Result<String, String> {
    check(cx, cx.agent.helpers_b7().system_recorders()).map(|(_, pick)| pick.line())
}

/// The chat tools that a spoken request does NOT have, each with its reason (the owner's rule: whatever chat can do, My IYAKKI can do). Empty: the voice session
/// has the same registry, groups and approvals as the chat; it differs only in how the request is fitted to the model's window (`iyakki_agent::voicefit`).
pub const NOT_IN_VOICE: [(&str, &str); 0] = [];

/// What the voice session puts on the account's base tools: the chat's account chain and, outermost, the job and pending-work tools and the tool list
/// (KI-48266: they were missing, so `wait_for`, `pending_list` and the list of the assistant's tools were chat-only in My IYAKKI).
pub fn mine_wrap(cx: &RunCx) -> iyakki_agent_api::facets_b4::ToolWrapB4 {
    let cx2 = cx.clone();
    Arc::new(move |t| {
        let chain = super::tool_chain::account_chain(&cx2, t, &super::tool_chain::ChainScope { project: None, ext: None });
        super::tool_chain::session_state_tools(&cx2, chain, None, None, None)
    })
}

/// Start the assistant of `cx`'s person with the machine's own microphones: the worker and the words that name its model.
pub fn mine_spawn(cx: &RunCx) -> Result<(Box<dyn MineWorker>, String), String> {
    mine_spawn_with(cx, cx.agent.helpers_b7().system_recorders())
}

/// The same with the recorders given (`None`: this build has no way to record).
pub fn mine_spawn_with(cx: &RunCx, recorders: Option<Arc<dyn Recorders>>) -> Result<(Box<dyn MineWorker>, String), String> {
    let user = cx.session.user.clone();
    let (rec, pick) = check(cx, recorders)?;
    let chat = if pick.named {
        cx.b4().metered_chat(cx.chat_backend_for(iyakki_shared::settings::ModelChoice { provider: pick.provider.clone(), model: pick.model.clone() }), &user)
    } else {
        cx.chat.clone()
    };
    let audit = cx.audit.clone();
    let audit_line: Arc<dyn Fn(&str, &str, &str) + Send + Sync> = Arc::new(move |u, a, d| audit.record(u, a, d));
    // the same tool list as the chat: the account chain with the tools the open apps offer (radio, news ...); the asks still ask
    let wrap = mine_wrap(cx);
    let worker = cx.b4().voice_assistant_spawn(&user, cx.session.policy.clone(), cx.host.clone(), cx.mcp_servers.clone(), chat, audit_line, rec, Some(wrap)).ok_or_else(|| "The core could not start the assistant: its speech or agent part is not available on this build.".to_string())?;
    // the model's id only (never a key or a prompt)
    cx.audit.record(&user, "voice.assistant", &format!("spawn {}", pick.id()));
    Ok((worker, pick.line()))
}

/// The refusals in words, in the order the person would fix them: the right, the model, the microphone.
fn check(cx: &RunCx, recorders: Option<Arc<dyn Recorders>>) -> Result<(Arc<dyn Recorders>, iyakki_shared::minemodel::Pick), String> {
    let user = &cx.session.user;
    if !cx.session.policy.voice {
        cx.audit.record(user, "voice.refused", "assistant");
        return Err("Voice is not enabled for your account.".into());
    }
    // the chat model: the same rule for every caller (Settings, else the Chat's kept pick, else the first enabled model)
    let chip = cx.core.app_data().get(user, super::chat_tools::CHAT_APP_ID, "model");
    let facts = iyakki_shared::minefacts::facts(cx.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(), chip);
    let pick = iyakki_shared::minemodel::pick(&facts)?;
    // the microphone: this computer's own, unless a connected device carries the sound (the cloud stream)
    let Some(rec) = recorders else { return Err("This computer cannot record sound (no audio support is installed).".into()) };
    if rec.mics().is_empty() && !cx.voice_settings().my_cloud_stream {
        return Err("No microphone was found on this computer. Plug one in, or choose one in Settings -> Voice.".into());
    }
    Ok((rec, pick))
}
