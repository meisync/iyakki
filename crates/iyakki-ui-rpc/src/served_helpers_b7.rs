//! The reading-aloud helpers of `HelpersB7` over the UI socket (KI-1097 `helpers_b7`): whether the story, lesson or chat answer can be read aloud and why not
//! (`tts_status`, `tts_status_text`) and the one-click speech set-ups (`quick_engines`). The object is `CoreHelpersB7`, one per connection.
//!
//! NOT served, and named in the golden list with the reason: `system_recorders` and `system_players` (live audio devices: a microphone and a speaker) and
//! `command_sink` (it takes a program, the play command, from the screen). In the program they answer the trait defaults until the core owns audio for a
//! connection (docs/development/CORE-OWNED-AUDIO.md).
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused in words.
//! * `tts_status` takes NO folder, path, settings or engine from the screen. The core looks for the programs on its own PATH, reads the voice settings from its
//!   own saved settings, finds its own engine of this computer (`host_tts().auto_engine`) and reads whether the account may use voice from the account's
//!   policy (`reg.policy_of(me)`). The screen sends only what is the screen's own fact: which kind of screen it is (`console`, `browser` or `window`), whether
//!   that screen can speak (`unknown`, `checking`, `yes` or `no`, and the screen's own reason in words, at most 500 bytes) and whether it found an engine of
//!   the computer to use when nothing is set (`auto`, a yes or no; the core never takes the engine itself).
//! * `quick_engines` takes the providers of the core's own settings, the core's PATH and the core's own voices folder. The screen sends nothing.
//! * `tts_status_text` is pure: it writes the sentence of a status the screen names in words (a kind and a text of at most 2 KiB); it reads no file.
//! * Words on the wire: a status is two words `[kind, text]` (`ready`, `no_engine`, `not_allowed`, `no_player`, `browser_unavailable`, `browser_checking`,
//!   `host_unavailable`; any other kind from the wire is `no_engine`); a one-click engine is `[label, engine]` with the engine in its own serde form.
//! * Audit: none; every call here only reads, and none returns a secret (an engine carries a vault reference, never a key).
//! * The pages ask on every drawn frame, so the program keeps the status for one second and the list for two.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{HelpersB7, ServicesHandle};
use iyakki_shared::hostvoice::{Front, HostVoice, Support};
use iyakki_shared::providers::ProviderCfg;
use iyakki_shared::story::TtsStatus;
use iyakki_shared::storyvoice::QuickEngine;
use iyakki_shared::voice::SpeechEngine;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHelpersB7";
const KEEP_STATUS: Duration = Duration::from_secs(1);
const KEEP_LIST: Duration = Duration::from_secs(2);
const MAX_WHY: usize = 500;
const MAX_TEXT: usize = 2048;
const TOO_LONG: &str = "That text is longer than this core accepts.";

/// The core's end: the real helpers as the root object `CoreHelpersB7`.
pub(crate) fn serve_helpers_b7_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_helpers_b7" => ServedParts::need(&root.parts.helpers_b7, "helpers of reading aloud").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(HelpersObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

// ------------------------------------------------------------------------------------------------------------ the words

/// A kind of screen as a word; any other word is the console (no browser voice).
pub fn front_of(w: &str) -> Front {
    match w {
        "browser" => Front::Browser,
        "window" => Front::Window,
        _ => Front::Console,
    }
}

pub fn front_word(f: Front) -> &'static str {
    match f {
        Front::Console => "console",
        Front::Browser => "browser",
        Front::Window => "window",
    }
}

/// What the screen can do as a word and its reason; any other word is unknown.
pub fn support_of(w: &str, why: &str) -> Support {
    match w {
        "checking" => Support::Checking,
        "yes" => Support::Yes,
        "no" => Support::No(why.to_string()),
        _ => Support::Unknown,
    }
}

pub fn support_words(s: &Support) -> (&'static str, String) {
    match s {
        Support::Unknown => ("unknown", String::new()),
        Support::Checking => ("checking", String::new()),
        Support::Yes => ("yes", String::new()),
        Support::No(why) => ("no", why.clone()),
    }
}

/// A status as two words.
pub fn status_words(s: &TtsStatus) -> (&'static str, String) {
    match s {
        TtsStatus::Ready { engine } => ("ready", engine.clone()),
        TtsStatus::NoEngine => ("no_engine", String::new()),
        TtsStatus::NotAllowed => ("not_allowed", String::new()),
        TtsStatus::NoPlayer(p) => ("no_player", p.clone()),
        TtsStatus::BrowserUnavailable(w) => ("browser_unavailable", w.clone()),
        TtsStatus::BrowserChecking => ("browser_checking", String::new()),
        TtsStatus::HostUnavailable(w) => ("host_unavailable", w.clone()),
    }
}

/// Two words as a status; a kind this program does not know is "no engine", the quiet default of the trait.
pub fn status_of(kind: &str, text: &str) -> TtsStatus {
    match kind {
        "ready" => TtsStatus::Ready { engine: text.to_string() },
        "not_allowed" => TtsStatus::NotAllowed,
        "no_player" => TtsStatus::NoPlayer(text.to_string()),
        "browser_unavailable" => TtsStatus::BrowserUnavailable(text.to_string()),
        "browser_checking" => TtsStatus::BrowserChecking,
        "host_unavailable" => TtsStatus::HostUnavailable(text.to_string()),
        _ => TtsStatus::NoEngine,
    }
}

/// The part of a reason the core accepts (cut at a character boundary).
fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut n = max;
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

// ------------------------------------------------------------------------------------------------------------ the core's end

struct HelpersObj {
    facet: Arc<dyn HelpersB7>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for HelpersObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "tts_status" => {
                let (front, support, why, auto): (String, String, String, bool) = de(a)?;
                let me = acting(reg)?;
                // the account's own right, never a copy from the screen
                let allowed = reg.policy_of(&me)?.voice;
                let host = HostVoice::in_state(front_of(&front), support_of(&support, cut(&why, MAX_WHY)));
                let v = self.svc.voice_settings();
                let host_tts = self.svc.host_tts();
                host_tts.ensure();
                let found = if v.tts.is_none() && auto { host_tts.auto_engine(None) } else { None };
                // the core's own PATH: the screen cannot make the core look in a place it names
                let path = std::env::var("PATH").unwrap_or_default();
                let (kind, text) = status_words(&self.facet.tts_status(&v, allowed, &path, &host, found.as_ref()));
                ser(&(kind, text))
            }
            "tts_status_text" => {
                let (kind, text): (String, String) = de(a)?;
                acting(reg)?;
                if text.len() > MAX_TEXT {
                    return Err(TOO_LONG.into());
                }
                ser(&self.facet.tts_status_text(&status_of(&kind, &text)))
            }
            "quick_engines" => {
                acting(reg)?;
                let providers: Vec<ProviderCfg> = self.svc.settings().lock().unwrap_or_else(|e| e.into_inner()).get().providers.clone();
                let dirs = [self.svc.dir().join("voices")];
                let path = std::env::var("PATH").unwrap_or_default();
                let list: Vec<(String, SpeechEngine)> = self.facet.quick_engines(&providers, &path, &dirs).into_iter().map(|q| (q.label, q.engine)).collect();
                ser(&list)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

type Kept<K, V> = Mutex<Option<(Instant, K, V)>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The helpers as the program has them: asked from the core. The three audio methods stay the trait defaults.
pub struct RemoteHelpersB7 {
    rpc: Rpc,
    obj: u64,
    status: Kept<(String, String, String, bool), TtsStatus>,
    text: Kept<(String, String), String>,
    engines: Kept<(), Vec<(String, SpeechEngine)>>,
}

impl RemoteHelpersB7 {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHelpersB7>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b7", json!([]))?;
        Ok(Arc::new(RemoteHelpersB7 { rpc: rpc.clone(), obj, status: Mutex::new(None), text: Mutex::new(None), engines: Mutex::new(None) }))
    }
}

impl Drop for RemoteHelpersB7 {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl HelpersB7 for RemoteHelpersB7 {
    /// The settings, the right to use voice, the path and the engine to fall back on are the core's own: only the screen's own state goes. An answer that does
    /// not come is "no engine", the trait default.
    fn tts_status(&self, _v: &iyakki_shared::voice::VoiceSettings, _voice_allowed: bool, _path: &str, host: &HostVoice, auto: Option<&SpeechEngine>) -> TtsStatus {
        let (support, why) = support_words(&host.support());
        let key = (front_word(host.front()).to_string(), support.to_string(), why, auto.is_some());
        let mut kept = lock(&self.status);
        if let Some((at, k, v)) = &*kept {
            if *k == key && at.elapsed() < KEEP_STATUS {
                return v.clone();
            }
        }
        let st = match self.rpc.call::<(String, String)>(IFACE, self.obj, "tts_status", json!([key.0, key.1, key.2, key.3])) {
            Ok((kind, text)) => status_of(&kind, &text),
            Err(_) => TtsStatus::NoEngine,
        };
        *kept = Some((Instant::now(), key, st.clone()));
        st
    }

    fn tts_status_text(&self, s: &TtsStatus) -> String {
        let (kind, text) = status_words(s);
        let key = (kind.to_string(), text);
        let mut kept = lock(&self.text);
        if let Some((at, k, v)) = &*kept {
            if *k == key && at.elapsed() < KEEP_STATUS {
                return v.clone();
            }
        }
        let out = self.rpc.call::<String>(IFACE, self.obj, "tts_status_text", json!([key.0, key.1])).unwrap_or_default();
        *kept = Some((Instant::now(), key, out.clone()));
        out
    }

    /// The providers, the path and the folders are dropped: the core uses its own.
    fn quick_engines(&self, _providers: &[ProviderCfg], _path: &str, _voice_dirs: &[std::path::PathBuf]) -> Vec<QuickEngine> {
        let mut kept = lock(&self.engines);
        let list = match &*kept {
            Some((at, _, v)) if at.elapsed() < KEEP_LIST => v.clone(),
            _ => {
                let v = self.rpc.call::<Vec<(String, SpeechEngine)>>(IFACE, self.obj, "quick_engines", json!([])).unwrap_or_default();
                *kept = Some((Instant::now(), (), v.clone()));
                v
            }
        };
        list.into_iter().map(|(label, engine)| QuickEngine { label, engine }).collect()
    }
}

/// What the program has when the core gives no such object: every answer is the trait default.
pub struct RefusingHelpersB7(pub String);

impl HelpersB7 for RefusingHelpersB7 {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_goes_over_as_two_words_and_comes_back_the_same() {
        for s in [
            TtsStatus::Ready { engine: "espeak-ng".into() },
            TtsStatus::NoEngine,
            TtsStatus::NotAllowed,
            TtsStatus::NoPlayer("aplay".into()),
            TtsStatus::BrowserUnavailable("no speech".into()),
            TtsStatus::BrowserChecking,
            TtsStatus::HostUnavailable("gone".into()),
        ] {
            let (k, t) = status_words(&s);
            assert_eq!(status_of(k, &t), s);
        }
        assert_eq!(status_of("something new", "x"), TtsStatus::NoEngine);
    }

    #[test]
    fn the_screens_state_goes_over_as_words_and_an_unknown_word_is_the_least_trusting_one() {
        for f in [Front::Console, Front::Browser, Front::Window] {
            assert_eq!(front_of(front_word(f)), f);
        }
        assert_eq!(front_of("tv"), Front::Console);
        for s in [Support::Unknown, Support::Checking, Support::Yes, Support::No("no voices".into())] {
            let (w, why) = support_words(&s);
            assert_eq!(support_of(w, &why), s);
        }
        assert_eq!(support_of("maybe", "x"), Support::Unknown);
    }

    #[test]
    fn a_reason_is_cut_at_a_character_boundary() {
        let s = "é".repeat(400);
        let c = cut(&s, MAX_WHY);
        assert!(c.len() <= MAX_WHY && s.starts_with(c));
        assert_eq!(cut("short", MAX_WHY), "short");
    }

    #[test]
    fn a_refusing_core_keeps_the_trait_defaults() {
        let r = RefusingHelpersB7("not served".into());
        let v = iyakki_shared::voice::VoiceSettings::default();
        assert_eq!(r.tts_status(&v, true, "", &HostVoice::new(), None), TtsStatus::NoEngine);
        assert!(r.tts_status_text(&TtsStatus::NoEngine).is_empty());
        assert!(r.quick_engines(&[], "", &[]).is_empty());
        assert!(r.system_recorders().is_none() && r.system_players().is_none());
    }
}
