//! Chat tools for the sound cards and the speech engines of this computer (F-SDK-420, 422, 561, 563): `sound_card_status` (free) lists the cards that have a
//! volume control with their level, mute and how their volume is controlled; `sound_card_volume_set` (asks, administrators) sets one card's own mixer;
//! `sound_volume_control_set` (asks, administrators) chooses automatic, hardware or software volume for a card; `voice_engine_status` (free) lists the speech
//! engines found on this computer and which one reads aloud; `voice_engine_set` (asks, administrators) chooses the reading engine and its voice;
//! `voice_test_sentence` (asks) says the test sentence of a language so the person can hear it. Each ends in the same call the Settings page makes (the hardware
//! handle, the sound settings, the voice settings, the host speech handle), so a change by chat and a change on the page cannot differ.

use iyakki_core_api::hardware::Hardware;
use iyakki_core_api::soundtypes::VolumeMode;
use iyakki_shared::hostengines as he;
use iyakki_shared::hostvoice::{self, HostVoice};
use iyakki_shared::voice::SpeechEngine;
use serde_json::{json, Value};

use super::chat_port::ChatPort;
use super::chat_settings::{no_args, Entry, Env};

pub const TOOLS: [&str; 6] = ["sound_card_status", "sound_card_volume_set", "sound_volume_control_set", "voice_engine_status", "voice_engine_set", "voice_test_sentence"];

pub const PROMPT_RULE: &str = "\nSOUND CARDS AND SPEECH ENGINES (Settings -> Sound, Settings -> Voice): sound_card_status lists the sound cards that have a volume control (level, mute, how the volume is controlled) and changes nothing (free). sound_card_volume_set sets one card's own volume or mute by its number (administrators; asks first). sound_volume_control_set chooses automatic, hardware or software volume control for a card by its id, for example PCH (administrators; asks first). voice_engine_status lists the speech engines found on this computer, which one reads aloud and its voice (free). voice_engine_set chooses the reading engine by its id (automatic, browser, or one voice_engine_status lists) and optionally its voice (administrators; asks first). voice_test_sentence says the test sentence of a language through the engine that reads aloud (asks first, because it makes sound).";

const LANGS: [&str; 5] = ["English", "Tamil", "Hindi", "Telugu", "Malayalam"];

fn mode_of(word: &str) -> Result<VolumeMode, String> {
    match word.trim().to_ascii_lowercase().as_str() {
        "automatic" | "auto" => Ok(VolumeMode::Automatic),
        "hardware" => Ok(VolumeMode::Hardware),
        "software" => Ok(VolumeMode::Software),
        _ => Err("say `mode`: automatic, hardware or software".into()),
    }
}

fn lang_of(a: &Value) -> Result<&'static str, String> {
    match a.get("language").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty()) {
        None => Ok(LANGS[0]),
        Some(l) => LANGS.iter().copied().find(|x| x.eq_ignore_ascii_case(l)).ok_or_else(|| format!("language must be one of {}", LANGS.join(", "))),
    }
}

fn no_hardware() -> String {
    "This system has no sound card handle.".to_string()
}

fn cards_text(hw: &dyn Hardware, env: &Env) -> String {
    let prefs = env.settings.lock().map(|s| s.get().sound.clone()).unwrap_or_default();
    let cards = hw.cards();
    if cards.is_empty() {
        return "No sound card was found.".to_string();
    }
    let mut out = Vec::new();
    for (c, v) in cards {
        let title = if c.long_name.is_empty() { c.name.clone() } else { c.long_name.clone() };
        let mode = prefs.volume_mode_for(&c.name).label();
        out.push(match v {
            Some(v) => format!("card {} [{}] {title}: {} {}%{}, volume control {mode}", c.index, c.name, v.control, v.percent, if v.muted { " (muted)" } else { "" }),
            None => format!("card {} [{}] {title}: no volume control, volume control {mode}", c.index, c.name),
        });
    }
    out.join("\n")
}

fn engines_text(tts: &dyn iyakki_agent_api::HostTtsApi, current: &Option<SpeechEngine>) -> String {
    if !tts.is_enabled() {
        return "Looking for speech engines is switched off in this build.".to_string();
    }
    let Some(r) = tts.report() else { return "Still looking for speech engines on this computer; ask again in a moment.".to_string() };
    let mut out = vec![format!("Reading engine setting: {}.", current.as_ref().map_or("automatic".to_string(), |e| e.label()))];
    for e in &r.engines {
        out.push(match &e.problem {
            None => format!("- {} [{}]: {} voices, works", e.kind.label(), e.kind.id(), e.voices.len()),
            Some(why) => format!("- {} [{}]: {why}", e.kind.label(), e.kind.id()),
        });
    }
    for (k, why) in &r.missing {
        out.push(format!("- {} [{}]: {why}", k.label(), k.id()));
    }
    out.join("\n")
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (hw, e) = (cx.hardware(), env.clone());
        v.push(Entry::read("Sound", "sound_card_status", "List the sound cards that have a volume control with their number, id, level, mute and how their volume is controlled. Read only.", no_args(), move |_| match &hw {
            Some(h) => Ok(cards_text(&**h, &e)),
            None => Err(no_hardware()),
        }));
    }
    {
        let (hw, e) = (cx.hardware(), env.clone());
        let schema = json!({"type": "object", "properties": {"card": {"type": "integer", "description": "The card's number from sound_card_status."}, "percent": {"type": "integer", "description": "0 to 100."}, "muted": {"type": "boolean"}}, "required": ["card"]});
        let check = |a: &Value| -> Result<(u32, Option<u32>, Option<bool>), String> {
            let card = a.get("card").and_then(Value::as_u64).ok_or("say `card`: the card's number from sound_card_status")? as u32;
            let pct = match a.get("percent") {
                None => None,
                Some(p) => Some(p.as_u64().filter(|n| *n <= 100).ok_or("percent is a whole number from 0 to 100")? as u32),
            };
            let muted = a.get("muted").and_then(Value::as_bool);
            if pct.is_none() && muted.is_none() {
                return Err("say `percent`, `muted` or both".into());
            }
            Ok((card, pct, muted))
        };
        v.push(
            Entry::change("Sound", "sound_card_volume_set", "Set the volume or the mute of one sound card's own mixer. The person approves a card first.", schema, move |a| format!("Change the volume of sound card {}", a.get("card").and_then(Value::as_u64).unwrap_or(0)), move |a| {
                let (card, pct, muted) = check(a)?;
                let Some(h) = &hw else { return Err(no_hardware()) };
                if let Some(p) = pct {
                    h.set_volume(card, p)?;
                }
                if let Some(m) = muted {
                    let now = h.volume(card).ok_or("that sound card has no volume control")?;
                    if now.muted != m {
                        h.change_volume(card, None)?;
                    }
                }
                e.audit("settings.sound.card_volume", &format!("chat: card{card}"));
                Ok(cards_text(&**h, &e))
            })
            .admin()
            .with_refusal(move |a| check(a).err()),
        );
    }
    {
        let e = env.clone();
        let schema = json!({"type": "object", "properties": {"card_id": {"type": "string", "description": "The card's id from sound_card_status, such as PCH."}, "mode": {"type": "string", "description": "automatic, hardware or software."}}, "required": ["card_id", "mode"]});
        let check = |a: &Value| -> Result<(String, VolumeMode), String> {
            let id = a.get("card_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or("say `card_id`: the card's id from sound_card_status")?.to_string();
            Ok((id, mode_of(a.get("mode").and_then(Value::as_str).unwrap_or(""))?))
        };
        v.push(
            Entry::change("Sound", "sound_volume_control_set", "Choose how the volume of a sound card is controlled: automatic, hardware or software. The person approves a card first.", schema, |a| format!("Set the volume control of {} to {}", a.get("card_id").and_then(Value::as_str).unwrap_or("a card"), a.get("mode").and_then(Value::as_str).unwrap_or("?")), move |a| {
                let (id, mode) = check(a)?;
                e.settings.lock().map_err(|_| "settings are busy".to_string())?.update(|s| s.sound.set_volume_mode(&id, mode)).map_err(|x| x.to_string())?;
                e.audit("settings.sound.volume_control", &format!("chat: {id} {}", mode.label()));
                Ok(format!("Volume control of {id}: {}.", mode.label()))
            })
            .admin()
            .with_refusal(move |a| check(a).err()),
        );
    }
    {
        let (tts, e) = (cx.host_tts(), env.clone());
        v.push(Entry::read("Voice", "voice_engine_status", "List the speech engines found on this computer, which one reads aloud and its voice. Read only.", no_args(), move |_| {
            let cur = e.settings.lock().map_err(|_| "settings are busy".to_string())?.get().voice.tts.clone();
            Ok(engines_text(&*tts, &cur))
        }));
    }
    {
        let (tts, e) = (cx.host_tts(), env.clone());
        let schema = json!({"type": "object", "properties": {"engine": {"type": "string", "description": "automatic, browser, or an engine id from voice_engine_status such as piper."}, "voice": {"type": "string", "description": "A voice id or name of that engine; empty is automatic."}}, "required": ["engine"]});
        v.push(
            Entry::change("Voice", "voice_engine_set", "Choose the engine that reads aloud (and optionally its voice). The person approves a card first.", schema, |a| format!("Read aloud with {}", a.get("engine").and_then(Value::as_str).unwrap_or("?")), move |a| {
                let word = a.get("engine").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or("say `engine`: automatic, browser or an engine id from voice_engine_status")?.to_ascii_lowercase();
                let voice = a.get("voice").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
                let setting: Option<SpeechEngine> = match word.as_str() {
                    "automatic" => None,
                    "browser" => Some(SpeechEngine::Browser),
                    id => {
                        let kind = he::Kind::from_id(id).ok_or_else(|| format!("{id} is not a speech engine id; voice_engine_status lists them"))?;
                        let report = tts.report().ok_or("still looking for speech engines on this computer; ask again in a moment")?;
                        let eng = report.get(kind).filter(|e| e.usable()).ok_or_else(|| report.why_not(kind).unwrap_or_else(|| format!("{id} was not found on this computer")))?;
                        let mut s = he::engine_setting(eng);
                        if let (Some(w), SpeechEngine::Host { voice: slot, .. }) = (voice, &mut s) {
                            let hit = eng.voices.iter().find(|x| x.id == w || x.name.eq_ignore_ascii_case(w)).ok_or_else(|| format!("{id} has no voice {w}"))?;
                            *slot = Some(hit.id.clone());
                        }
                        Some(s)
                    }
                };
                if let Some(s) = &setting {
                    s.validate()?;
                }
                e.settings.lock().map_err(|_| "settings are busy".to_string())?.update(|st| st.voice.tts = setting.clone()).map_err(|x| x.to_string())?;
                e.audit("settings.voice.tts", &format!("chat: {}", setting.as_ref().map_or("automatic".to_string(), |s| s.label())));
                Ok(format!("Text to speech: {}.", setting.as_ref().map_or("automatic".to_string(), |s| s.label())))
            })
            .admin(),
        );
    }
    {
        let (tts, agent, voice, user_ok) = (cx.host_tts(), cx.agent(), cx.voice_settings(), cx.policy().voice);
        let schema = json!({"type": "object", "properties": {"language": {"type": "string", "description": "English, Tamil, Hindi, Telugu or Malayalam; English when empty."}}});
        let e = env.clone();
        v.push(Entry::change("Voice", "voice_test_sentence", "Say the test sentence of a language with the engine that reads aloud, so the person can hear it. The person approves a card first.", schema, |a| format!("Say the test sentence in {}", a.get("language").and_then(Value::as_str).unwrap_or("English")), move |a| {
            if !user_ok && !e.admin {
                return Err("Voice is not enabled for your account.".into());
            }
            let lang = lang_of(a)?;
            let tag = hostvoice::lang_tag(lang);
            let auto = if voice.tts.is_none() { tts.auto_engine(Some(tag)) } else { None };
            let Some(engine) = iyakki_shared::storyvoice::effective_engine_auto(&voice, &HostVoice::current(), auto.as_ref()) else { return Err("No speech engine is ready. voice_engine_status lists what was found.".into()) };
            let SpeechEngine::Host { engine: id, program, voice: v } = &engine else { return Err("The test sentence by chat is for the engines of this computer; the Voice page plays the others.".into()) };
            e.audit("voice.test", &format!("chat: speak {lang}"));
            agent.host_engines().test_speak(id, program.as_deref(), v.as_deref(), tag, voice.speed_pct as f32 / 100.0, &voice.play_cmd)
        })
        .with_refusal(move |a| lang_of(a).err()));
    }
    v
}
