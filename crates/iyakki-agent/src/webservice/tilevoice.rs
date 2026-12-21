//! The `voice` domain of the browser tile host (F-SDK-3504 part two): what the CHAT tile's Read aloud chip asks (`available`, `allowed`, `sound_output`, `voices`,
//! `consent`, `read_start`, `read_stop`; the wire is written in `iyakki-app-chat`'s `core_port.rs`), answered over the SDK's `VoicePort`. The host judges everything:
//! the person's voice right, the sound output, the reading voices, the card for a voice that sends text to another machine (a page never agrees for the person: it is
//! agreed in VOICE at the computer), and the audit line, which names the call and the number of characters and never the text. The tile asks nothing else of the
//! voice: no engine, no sound file, no setting. The sound plays on the computer (the speaker of this machine, like the radio tile); the page's own sound path is parked.
//! A machine gives the domain a port with [`VoiceDomain::over`]; without one the probe says no and no chip is drawn.
//! To remove: delete this file, its `mod` line, the name in `DOMAINS`, the arm in `real.rs` and `voice` in the chat tile's capabilities.

use super::tiledomain::{args, text, TileDomain};
use iyakki_ui_sdk::voice::{VoicePort, MAX_TEXT, READ_SPEED_MAX as SPEED_MAX, READ_SPEED_MIN as SPEED_MIN};
use serde_json::{json, Value};
use std::sync::Mutex;

/// The sentence a machine without a voice gives.
pub const NO_VOICE: &str = "This computer has no voice to read with.";

/// One person's voice domain, over a port when the machine has one.
pub struct VoiceDomain(Mutex<Option<Box<dyn VoicePort + Send>>>);

impl VoiceDomain {
    #[cfg(test)]
    /// No voice: the probe says no and every start is refused in words.
    pub fn unavailable() -> VoiceDomain {
        VoiceDomain(Mutex::new(None))
    }

    /// A domain over a real port.
    pub fn over(port: Box<dyn VoicePort + Send>) -> VoiceDomain {
        VoiceDomain(Mutex::new(Some(port)))
    }
}

fn ok() -> String {
    json!({ "ok": true }).to_string()
}

fn no(why: &str) -> String {
    json!({ "ok": false, "error": why }).to_string()
}

impl TileDomain for VoiceDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        let a: Value = args(json)?;
        let mut guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(p) = guard.as_mut() else {
            return Ok(match method {
                "available" | "allowed" | "sound_output" | "read_start" => no(NO_VOICE),
                "voices" => json!({ "voices": [] }).to_string(),
                "consent" => json!({ "consent": null }).to_string(),
                "read_stop" => json!({}).to_string(),
                _ => return Err("unknown method".into()),
            });
        };
        Ok(match method {
            "available" => ok(),
            "allowed" => {
                if p.allowed() {
                    ok()
                } else {
                    no("Your account may not use the voice.")
                }
            }
            "sound_output" => match p.sound_output() {
                Ok(()) => ok(),
                Err(e) => no(&e),
            },
            "voices" => json!({ "voices": p.voices().iter().map(|v| json!({ "id": v.id, "label": v.label, "source": v.source, "takes_speed": v.takes_speed })).collect::<Vec<_>>() }).to_string(),
            "consent" => match p.consent(text(&a, "voice")) {
                Some(c) => json!({ "consent": { "server": c.server, "text": c.text } }).to_string(),
                None => json!({ "consent": null }).to_string(),
            },
            "read_start" => {
                let (words, voice) = (text(&a, "text"), text(&a, "voice"));
                if words.trim().is_empty() {
                    return Ok(no("There is nothing to read."));
                }
                if words.chars().count() > MAX_TEXT {
                    return Ok(no("That text is too long to read aloud."));
                }
                if !p.allowed() {
                    audit("voice.refused", "right");
                    return Ok(no("Your account may not use the voice."));
                }
                // the host asks the card question itself: a page that skipped it is still refused, and only the person at the computer agrees
                if let Some(c) = p.consent(voice) {
                    audit("voice.refused", "consent");
                    return Ok(no(&format!("This voice sends the text to {}: agree to that in VOICE at the computer first.", c.server)));
                }
                let speed = a.get("speed").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                let from = a.get("from").and_then(Value::as_u64).unwrap_or(0) as usize;
                match p.read_start(words, voice, speed.clamp(SPEED_MIN, SPEED_MAX), from) {
                    Ok(n) => {
                        // the call and the size, never the words
                        audit("voice.read", &format!("tile {} characters", words.chars().count()));
                        json!({ "ok": true, "pieces": n }).to_string()
                    }
                    Err(e) => {
                        audit("voice.refused", "port");
                        no(&e)
                    }
                }
            }
            "read_stop" => {
                p.read_stop();
                json!({}).to_string()
            }
            _ => return Err("unknown method".into()),
        })
    }
}

/// The real port of a person's voice on this computer: the same services the shell's `voice_sdk.rs` uses (the voice desk with the reading voices and the consent card,
/// the host engines that speak, the story reader that plays the pieces, the core's sound output check, the person's voice right and the audit log), over the agent's
/// own facets. The sound plays on this computer. A reading stops when the tile's domain is let go.
pub struct ServicesVoice {
    svc: std::sync::Arc<crate::services::Services>,
    core: std::sync::Arc<crate::corehandle::AgentCore>,
    policy: iyakki_sec::policy::Policy,
    audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>,
    reader: std::sync::Arc<dyn iyakki_agent_api::StoryReader>,
}

impl ServicesVoice {
    pub fn new(svc: std::sync::Arc<crate::services::Services>, core: std::sync::Arc<crate::corehandle::AgentCore>, policy: iyakki_sec::policy::Policy, audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesVoice {
        use iyakki_agent_api::AgentFacetsB1;
        let reader = crate::AgentApiImpl.story().new_reader();
        ServicesVoice { svc, core, policy, audit, reader }
    }

    fn desk(&self) -> std::sync::Arc<dyn iyakki_agent_api::VoiceDeskFacet> {
        iyakki_agent_api::ServicesHandle::voicedesk_facet(&*self.svc)
    }

    fn voice(&self, id: &str) -> Option<iyakki_shared::voicedesk::ReadVoice> {
        self.desk().read_voices().into_iter().find(|v| v.id == id)
    }

    /// The speech engine and the speaker for `voice` at `speed`, chosen as the usual screen chooses them. A sentence when this computer has no way to make or play the sound.
    fn plan(&self, voice: &iyakki_shared::voicedesk::ReadVoice, speed: f32) -> Result<(std::sync::Arc<dyn iyakki_shared::story::Synth>, std::sync::Arc<dyn iyakki_shared::story::Sink>), String> {
        use iyakki_agent_api::{AgentFacetsB1, AgentOther};
        let opts = iyakki_shared::voice::SpeakOpts { voice: voice.voice.clone(), speed, lang: None };
        let direct = match &voice.engine {
            iyakki_shared::voice::SpeechEngine::Host { engine, program, voice: v } if iyakki_shared::hostengines::Kind::from_id(engine).is_some_and(iyakki_shared::hostengines::Kind::can_speak) => crate::AgentApiImpl.host_engines().direct(engine, program.as_deref(), v.as_deref()),
            _ => None,
        };
        if let Some(d) = direct {
            return Ok((d.synth(), d.sink(None, None, speed)));
        }
        let settings = iyakki_agent_api::ServicesHandle::voice_settings(&*self.svc);
        let path = std::env::var("PATH").unwrap_or_default();
        let play_cmd = crate::AgentApiImpl.hostengines_player_command(&settings.play_cmd, &path).unwrap_or(settings.play_cmd.clone());
        let sink = self.desk().command_sink(play_cmd).ok_or("There is no way to play sound on this computer.")?;
        let synth = self.desk().choice_synth(voice.engine.clone(), opts).ok_or("This computer cannot make the sound of that voice.")?;
        Ok((synth, sink))
    }
}

impl Drop for ServicesVoice {
    fn drop(&mut self) {
        // the tile is closed: what it reads stops
        self.reader.stop();
    }
}

impl VoicePort for ServicesVoice {
    fn allowed(&mut self) -> bool {
        if self.policy.voice {
            return true;
        }
        (self.audit)("voice.denied", "read");
        false
    }

    fn voices(&mut self) -> Vec<iyakki_ui_sdk::voice::VoiceChoice> {
        self.desk().read_voices().into_iter().map(|v| iyakki_ui_sdk::voice::VoiceChoice { takes_speed: v.takes_speed(), id: v.id, label: v.label, source: v.source }).collect()
    }

    fn sound_output(&mut self) -> Result<(), String> {
        use iyakki_core_api::Core;
        self.core.cues().out().ready()
    }

    fn consent(&mut self, voice: &str) -> Option<iyakki_ui_sdk::voice::Consent> {
        let v = self.voice(voice)?;
        self.desk().consent_text(&v.engine, false).map(|(dest, text)| iyakki_ui_sdk::voice::Consent { server: dest.server, text })
    }

    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Err("Agree to that in VOICE at the computer first.".into())
    }

    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
        let v = self.voice(voice).ok_or("No reading voice is set up yet.")?;
        let pieces = self.desk().pieces(text);
        if pieces.is_empty() {
            return Err("There is nothing to say in this text (only addresses or marks).".into());
        }
        let n = pieces.len();
        let (synth, sink) = self.plan(&v, speed)?;
        self.reader.set_speed(speed);
        self.reader.start(pieces, from.min(n - 1), false, &iyakki_shared::voicedesk::voice_key(&v, speed), synth, sink);
        Ok(n)
    }

    /// Where the reading stands, from the story reader (the chat chip does not ask; the TALES tile's player does, F-SDK-9400).
    fn read_state(&mut self) -> iyakki_ui_sdk::voice::ReadState {
        use iyakki_shared::story::Status;
        use iyakki_ui_sdk::voice::Reading;
        let s = self.reader.snapshot();
        let word = s.word.filter(|(a, b)| matches!(s.status, Status::Playing | Status::Paused) && a < b && *a >= s.range.0 && *b <= s.range.1);
        let status = match s.status {
            Status::Idle => Reading::Idle,
            Status::Buffering => Reading::Buffering,
            Status::Playing => Reading::Playing,
            Status::Paused => Reading::Paused,
            Status::Done => Reading::Done,
            Status::Failed(e) => Reading::Failed(e),
        };
        iyakki_ui_sdk::voice::ReadState { status, chunk: s.chunk, chunks: s.chunks, fraction: s.fraction, range: s.range, word }
    }

    fn read_pause(&mut self) {
        self.reader.pause();
    }

    fn read_resume(&mut self) {
        self.reader.resume();
    }

    fn read_stop(&mut self) {
        self.reader.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::voice::{Consent, ReadState, VoiceChoice};
    use std::sync::Arc;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    /// What the made-up port saw: the starts (voice and text) and the stops.
    #[derive(Default)]
    struct Seen {
        started: Vec<(String, String, f32)>,
        stops: usize,
    }

    struct Fake {
        seen: Arc<Mutex<Seen>>,
        denied: bool,
        consent: Option<Consent>,
        no_sound: Option<String>,
        refuse: Option<String>,
    }

    impl VoicePort for Fake {
        fn allowed(&mut self) -> bool {
            !self.denied
        }
        fn voices(&mut self) -> Vec<VoiceChoice> {
            vec![VoiceChoice { id: "v1".into(), label: "Amy".into(), source: "this computer".into(), takes_speed: true }]
        }
        fn sound_output(&mut self) -> Result<(), String> {
            self.no_sound.clone().map_or(Ok(()), Err)
        }
        fn consent(&mut self, _voice: &str) -> Option<Consent> {
            self.consent.clone()
        }
        fn allow_server(&mut self, _server: &str) -> Result<(), String> {
            Err("not by a page".into())
        }
        fn read_start(&mut self, text: &str, voice: &str, speed: f32, _from: usize) -> Result<usize, String> {
            if let Some(e) = &self.refuse {
                return Err(e.clone());
            }
            self.seen.lock().unwrap().started.push((voice.into(), text.into(), speed));
            Ok(2)
        }
        fn read_state(&mut self) -> ReadState {
            ReadState::idle()
        }
        fn read_pause(&mut self) {}
        fn read_resume(&mut self) {}
        fn read_stop(&mut self) {
            self.seen.lock().unwrap().stops += 1;
        }
    }

    fn fake(seen: &Arc<Mutex<Seen>>) -> Fake {
        Fake { seen: seen.clone(), denied: false, consent: None, no_sound: None, refuse: None }
    }

    /// F-SDK-3504 part two (test first): with no voice the probe says no in words, nothing starts, the lists are empty and an unknown call is an error.
    #[test]
    fn a_machine_with_no_voice_says_no_in_words_and_reads_nothing() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let d = VoiceDomain::unavailable();
        let v = j(d.call("available", "{}", &audit));
        assert_eq!((v["ok"].as_bool(), v["error"].as_str()), (Some(false), Some(NO_VOICE)));
        assert_eq!(j(d.call("read_start", r#"{"text":"Hello.","voice":"v1"}"#, &audit))["ok"], false);
        assert_eq!(j(d.call("voices", "{}", &audit))["voices"].as_array().unwrap().len(), 0);
        assert!(j(d.call("consent", "{}", &audit))["consent"].is_null());
        assert_eq!(j(d.call("read_stop", "{}", &audit)), json!({}));
        assert!(d.call("nope", "{}", &audit).is_err() && d.call("read_start", "not json", &audit).is_err());
    }

    /// F-SDK-3504 part two (test first): over a port the voice reads what it is given with the voice it is told, the speed is held between the limits, the audit
    /// line names the call and the size and never the words, and a stop reaches the port.
    #[test]
    fn over_a_port_it_lists_voices_reads_the_text_audits_by_size_and_stops() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let d = VoiceDomain::over(Box::new(fake(&seen)));
        assert_eq!(j(d.call("available", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("allowed", "{}", &audit))["ok"], true);
        assert_eq!(j(d.call("sound_output", "{}", &audit))["ok"], true);
        let vs = j(d.call("voices", "{}", &audit));
        assert_eq!((vs["voices"][0]["id"].as_str(), vs["voices"][0]["label"].as_str(), vs["voices"][0]["takes_speed"].as_bool()), (Some("v1"), Some("Amy"), Some(true)));
        let r = j(d.call("read_start", r#"{"text":"The secret answer.","voice":"v1","speed":9.0,"from":0}"#, &audit));
        assert_eq!((r["ok"].as_bool(), r["pieces"].as_u64()), (Some(true), Some(2)));
        assert_eq!(seen.lock().unwrap().started, vec![("v1".to_string(), "The secret answer.".to_string(), SPEED_MAX)], "the speed is held at the limit");
        j(d.call("read_stop", "{}", &audit));
        assert_eq!(seen.lock().unwrap().stops, 1);
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("voice.read tile 18 characters") && !said.contains("secret"), "{said}");
    }

    /// F-SDK-3504 part two (test first): the host refuses in sentences and starts nothing: no right, no sound output, a voice that sends the text to another machine (the
    /// page cannot agree for the person), an empty text, a text over the limit and a refusal of the port.
    #[test]
    fn a_refusal_of_the_right_the_sound_the_consent_or_the_port_is_a_sentence_and_nothing_is_read() {
        let lines = Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let start = r#"{"text":"Hello there.","voice":"v1"}"#;
        let mut f = fake(&seen);
        f.denied = true;
        let d = VoiceDomain::over(Box::new(f));
        assert_eq!(j(d.call("allowed", "{}", &audit))["ok"], false);
        let v = j(d.call("read_start", start, &audit));
        assert_eq!((v["ok"].as_bool(), v["error"].as_str()), (Some(false), Some("Your account may not use the voice.")));
        let mut f = fake(&seen);
        f.no_sound = Some("No sound output.".into());
        let d = VoiceDomain::over(Box::new(f));
        let v = j(d.call("sound_output", "{}", &audit));
        assert_eq!((v["ok"].as_bool(), v["error"].as_str()), (Some(false), Some("No sound output.")));
        let mut f = fake(&seen);
        f.consent = Some(Consent { server: "tts.example".into(), text: "Text goes to tts.example.".into() });
        let d = VoiceDomain::over(Box::new(f));
        assert_eq!(j(d.call("consent", r#"{"voice":"v1"}"#, &audit))["consent"]["server"], "tts.example");
        let v = j(d.call("read_start", start, &audit));
        assert!(v["error"].as_str().unwrap().contains("tts.example") && v["error"].as_str().unwrap().contains("VOICE"), "{v}");
        assert!(d.call("allow_server", r#"{"server":"tts.example"}"#, &audit).is_err(), "a page has no way to agree for the person");
        let mut f = fake(&seen);
        f.refuse = Some("The engine stopped.".into());
        let d = VoiceDomain::over(Box::new(f));
        assert_eq!(j(d.call("read_start", start, &audit))["error"], "The engine stopped.");
        assert_eq!(j(d.call("read_start", r#"{"text":"  ","voice":"v1"}"#, &audit))["ok"], false);
        let long = "a".repeat(MAX_TEXT + 1);
        assert_eq!(j(d.call("read_start", &json!({"text": long, "voice": "v1"}).to_string(), &audit))["ok"], false);
        assert!(seen.lock().unwrap().started.is_empty(), "nothing was read");
        assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("voice.refused")));
    }
}
