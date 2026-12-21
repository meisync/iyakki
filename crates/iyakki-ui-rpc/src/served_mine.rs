//! My IYAKKI over the UI socket (KI-24700). The method that starts the worker (`ServicesFacetB4::voice_assistant_spawn`) takes the person's policy, the machine's
//! host, the tool servers, the chat backend, an audit callback and the microphone: none of it can cross, so the UI program kept the trait's default and answered
//! "none" for every start, and in the split UI the Talk button of My IYAKKI said "The assistant could not be started" whatever model was set.
//!
//! Two calls replace it, and only the person's NAME crosses (held to the account signed in on the connection: `served_auth.rs`):
//!
//! * `voice_assistant_model(user)`: the core decides the model (the chat model of Settings, else the Chat's kept pick, else the first enabled model), checks the
//!   Voice right and the microphone, and answers the words that name the model, or the reason in words;
//! * `voice_assistant_start(user)`: the core builds the worker from its own state and serves it as an object; the program holds the handle and sends the person's
//!   own presses (Tap, Stop, Approve) to it. The microphone is opened by the worker in the core, only after a Tap.
//!
//! A core that was not given the hook (`Host::with_mine`) answers [`MINE_NOT_SERVED`] and the program starts the worker itself, as an older core's program did.

#![allow(non_snake_case)] // the generator names the hand-written entry points c_<Trait>_<method> and s_<Trait>_<method>
use std::sync::Arc;

use iyakki_agent_api::facets_b4::MINE_NOT_SERVED;
use iyakki_agent_api::MineWorker;
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Obj, Registry, RemoteMineWorker};

/// The words of the core that was not given the hook (the program reads them as [`MINE_NOT_SERVED`]; a refusal for another reason keeps its own words).
const NO_HOOK: &str = "this core has no My IYAKKI";

/// What the composition root gives the core for My IYAKKI: the two answers, each for a person's name.
#[derive(Clone)]
pub struct MineHook {
    pub model: Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
    pub start: Arc<dyn Fn(&str) -> Result<Box<dyn MineWorker>, String> + Send + Sync>,
}

/// An older core, or one without the hook, says so in a form the program reads the same way.
fn unserved(e: String) -> String {
    if e.contains(NO_HOOK) || e.contains("has no call") {
        MINE_NOT_SERVED.to_string()
    } else {
        e
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

pub(crate) fn c_ServicesFacetB4_voice_assistant_model(s: &crate::RemoteServicesFacetB4, user: &str) -> Result<String, String> {
    s.rpc.call::<Result<String, String>>("ServicesFacetB4", s.obj, "voice_assistant_model", json!([user])).map_err(unserved)?
}

pub(crate) fn c_ServicesFacetB4_voice_assistant_start(s: &crate::RemoteServicesFacetB4, user: &str) -> Result<Box<dyn MineWorker>, String> {
    let id = s.rpc.call::<Result<u64, String>>("ServicesFacetB4", s.obj, "voice_assistant_start", json!([user])).map_err(unserved)??;
    Ok(Box::new(RemoteMineWorker::new(s.rpc.clone(), id)))
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

fn hook(reg: &Registry<'_>) -> Result<MineHook, String> {
    reg.side().mine.ok_or_else(|| format!("{NOT_SERVED}: {NO_HOOK}"))
}

pub(crate) fn s_ServicesFacetB4_voice_assistant_model(_t: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (user,): (String,) = de(a)?;
    let h = hook(reg)?;
    ser(&(h.model)(&user))
}

pub(crate) fn s_ServicesFacetB4_voice_assistant_start(_t: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (user,): (String,) = de(a)?;
    let h = hook(reg)?;
    // the reason in words stays an answer of the call (not a transport error), so the program shows it as it is
    match (h.start)(&user) {
        Ok(w) => ser(&Ok::<u64, String>(reg.add(Obj::MineWorker(Arc::from(w))))),
        Err(e) => ser(&Err::<u64, String>(e)),
    }
}
