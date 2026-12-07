//! The voice settings' speech engines of this computer over the UI socket (KI-1097 `host_engines`): the voice test of Settings -> Voice.
//! Before this file the program's facade answered the quiet default and the test said the feature was unavailable. The object is
//! `CoreHostEngines`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The screen sends words only: the engine id (empty: the saved engine), a voice name, a language tag and a speed. No program path, no
//!   player command and no text: the sentence that is spoken is the core's.
//! * The program and the player come from the saved voice setting (Settings -> Voice). When none is saved the core finds the engine's own
//!   program by name (`which`). A program or `play_cmd` a program sends is dropped before the call.
//! * A voice that looks like a path is accepted only when it is the saved voice.
//! * Signed in only. The audit line holds the account and the engine id: never the voice or the language.
//! * `direct` (a live speaking object that outlives the call) is NOT served: it stays quiet in the program.
//! * Nothing is answered as a bare `Option`: a missing value is a list of zero or one.

use std::sync::Arc;

use iyakki_agent_api::{DirectVoice, HostEnginesFacet, ServicesHandle};
use iyakki_shared::hostengines::Kind;
use iyakki_shared::voice::{SpeechEngine, VoiceSettings};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHostEngines";
const MAX_VOICE: usize = 100;
const MAX_LANG: usize = 16;

/// The core's end: the real facet as the root object `CoreHostEngines`.
pub(crate) fn serve_host_engines_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_host_engines" => ServedParts::need(&root.parts.host_engines, "speech engines").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(HostEnginesObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

/// What the core runs with, after the words of the screen were checked.
#[derive(Debug, PartialEq)]
pub struct Words {
    pub engine: String,
    pub program: Option<String>,
    pub voice: Option<String>,
    pub lang: String,
    pub speed: f32,
    pub play_cmd: String,
}

/// The pure check: the screen's words and the saved voice setting give what the core runs. An empty `engine` is the saved one.
pub fn words(saved: &VoiceSettings, engine: &str, voice: Option<&str>, lang: &str, speed: f32) -> Result<Words, String> {
    let saved_host = match &saved.tts {
        Some(SpeechEngine::Host { engine, program, voice }) => Some((engine.as_str(), program.clone(), voice.clone())),
        _ => None,
    };
    let engine = if engine.is_empty() { saved_host.as_ref().map(|s| s.0).ok_or("no speech engine of this computer is saved in Settings -> Voice")? } else { engine };
    Kind::from_id(engine).ok_or_else(|| "unknown speech engine".to_string())?;
    let same = saved_host.as_ref().filter(|s| s.0 == engine);
    let program = same.and_then(|s| s.1.clone()).filter(|p| !p.is_empty());
    let saved_voice = same.and_then(|s| s.2.clone()).filter(|v| !v.is_empty());
    let voice = match voice.filter(|v| !v.is_empty()) {
        Some(v) => {
            let pathlike = v.contains('/') || v.contains('\\');
            if v.chars().count() > MAX_VOICE || (pathlike && saved_voice.as_deref() != Some(v)) {
                return Err("the voice name is not valid".into());
            }
            iyakki_shared::hostengines::validate_voice(v)?;
            Some(v.to_string())
        }
        None => saved_voice,
    };
    if lang.is_empty() || lang.len() > MAX_LANG || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("the language is not valid (such as en or ta)".into());
    }
    let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
    Ok(Words { engine: engine.to_string(), program, voice, lang: lang.to_string(), speed, play_cmd: saved.play_cmd.clone() })
}

struct HostEnginesObj {
    facet: Arc<dyn HostEnginesFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for HostEnginesObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "test_speak" => {
                let (engine, voice, lang, speed): (String, Vec<String>, String, f32) = de(a)?;
                let me = acting(reg)?;
                let saved = self.svc.voice_settings();
                let w = words(&saved, &engine, voice.first().map(String::as_str), &lang, speed)?;
                let said = self.facet.test_speak(&w.engine, w.program.as_deref(), w.voice.as_deref(), &w.lang, w.speed, &w.play_cmd);
                if let Some(f) = reg.side().audit {
                    f("hostengine.test", &format!("{me} via the UI program, engine {}", w.engine));
                }
                ser(&said?)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The engines facet as the program has it: the voice test goes to the core with words only; `direct` stays quiet.
pub struct RemoteHostEngines {
    rpc: Rpc,
    obj: u64,
}

impl RemoteHostEngines {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHostEngines>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_host_engines", json!([]))?;
        Ok(Arc::new(RemoteHostEngines { rpc: rpc.clone(), obj }))
    }
}

impl HostEnginesFacet for RemoteHostEngines {
    fn direct(&self, _engine: &str, _program: Option<&str>, _voice: Option<&str>) -> Option<Arc<dyn DirectVoice>> {
        None
    }

    fn test_speak(&self, engine: &str, _program: Option<&str>, voice: Option<&str>, lang: &str, speed: f32, _play_cmd: &str) -> Result<String, String> {
        let voice: Vec<&str> = voice.into_iter().collect();
        self.rpc.call::<String>(IFACE, self.obj, "test_speak", json!([engine, voice, lang, speed]))
    }
}

/// What the program has when the core gives no engines object: the voice test fails with the core's reason.
pub struct RefusingHostEngines(pub String);

impl HostEnginesFacet for RefusingHostEngines {
    fn test_speak(&self, _engine: &str, _program: Option<&str>, _voice: Option<&str>, _lang: &str, _speed: f32, _play_cmd: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
}
