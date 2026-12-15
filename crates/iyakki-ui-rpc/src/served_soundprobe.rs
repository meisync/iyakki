//! The sound probe over the UI socket (KI-1097): the Sound and Devices pages of the UI program read and send the Bluetooth sound route through it.
//! Before this file `sound_probe()` was the agent facade's quiet default: the Bluetooth row showed nothing and "send the sound to the headphones"
//! did nothing. The object is `CoreSoundProbe`, one per connection, served by the core.
//!
//! Served here (the five calls the pages use that cross as plain data; since lane CA2, 2026-12-02, seven more: `voice_peak`, `t2_mic`, `audio_outputs_at`,
//! `audio_card_starting`, `sounddoctor_scan_via`, `sounddoctor_is_engine_via` and `bluetooth_audio_install`, each with the folders, route and closure the screen
//! held dropped, see the calls below): `audio_mixing`, `bluetooth_sound_view`, `bluetooth_sound_start`,
//! `bluetooth_sound_stop` and `web_mix_status_text` (the words of the "Browser sound" row: three words in, one sentence of the core out). Every other `SoundProbeFacet` method is NOT served yet: it answers the trait default in the program (listed with its
//! reason in `iyakki-ui-rpc/tests/agent_facets_quiet.rs`, KI-1097).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Administrators: starting or stopping the Bluetooth sound route changes the sound of the WHOLE computer, so it is for an administrator only.
//!   This is the core's own choice (the page shows no rule of its own for it); the decision is recorded in KI-1097 for the owner to confirm.
//! * What the screen names: an address of a paired device, as a word (at most 256 characters). The data folder is the core's own.
//! * Audit: `soundprobe.bluetooth-start` and `soundprobe.bluetooth-stop`, with the account and the outcome only (never the address).

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::{BtSoundView, ServicesHandle, SoundProbeFacet};
use iyakki_core_api::btaudio::{AudioView, BtAudio, BtAudioAction, SendView};
use iyakki_shared::audioout::Output;
use iyakki_shared::voicedesk::T2Mic;
use iyakki_shared::webmix::TapState;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::{acting, administrator};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreSoundProbe";
/// The longest address a screen may send (a Bluetooth address is 17 characters; a name of a device is never sent here).
const MAX_ADDRESS: usize = 256;

/// The core's end: the real facet as the root object `CoreSoundProbe`.
pub(crate) fn serve_sound_probe_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_sound_probe" => ServedParts::need(&root.parts.sound_probe, "sound probe").and_then(|facet| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(SoundProbeObj { facet, svc }))))
        }),
        _ => return None,
    })
}

struct SoundProbeObj {
    facet: Arc<dyn SoundProbeFacet>,
    svc: Arc<dyn ServicesHandle>,
}

fn audit(reg: &Registry<'_>, call: &str, me: &str, outcome: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("soundprobe.{call}"), &format!("{me} via the UI program: {outcome}"));
    }
}

impl Served for SoundProbeObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "audio_mixing" => {
                acting(reg)?;
                ser(&self.facet.audio_mixing())
            }
            "web_mix_status_text" => {
                acting(reg)?;
                let (web_mix, mixer_on, tap): (bool, bool, String) = de(a)?;
                let tap = match tap.as_str() {
                    "" => None,
                    "idle" => Some(TapState::Idle),
                    "carrying" => Some(TapState::Carrying),
                    "refused" => Some(TapState::Refused),
                    _ => return Err("that tap state is not known (idle, carrying, refused or none)".into()),
                };
                ser(&self.facet.web_mix_status_text(web_mix, mixer_on, tap))
            }
            "bluetooth_sound_view" => {
                acting(reg)?;
                ser(&self.facet.bluetooth_sound_view())
            }
            "bluetooth_sound_start" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let (address,): (String,) = de(a)?;
                if address.chars().count() > MAX_ADDRESS {
                    return Err("that address is too long".into());
                }
                let r = self.facet.bluetooth_sound_start(self.svc.dir(), &address);
                audit(reg, "bluetooth-start", &me, if r.is_ok() { "the sound goes to the paired speaker" } else { "the sound was not sent to the speaker" });
                ser(&r)
            }
            "bluetooth_sound_stop" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let r = self.facet.bluetooth_sound_stop(self.svc.dir());
                audit(reg, "bluetooth-stop", &me, if r.is_ok() { "the speakers play again" } else { "the sound route was not stopped" });
                ser(&r)
            }
            // ---- lane CA2 (2026-12-02, D-1202-9, F-SDK-6731): seven more calls, the screen names no folder, program or closure in any of them
            "voice_peak" => {
                // a pure look at samples the screen holds; bounded so a call cannot make the core scan without end
                acting(reg)?;
                let (pcm,): (Vec<i16>,) = de(a)?;
                if pcm.len() > MAX_SAMPLES {
                    return Err("that recording is longer than this core measures in one call".into());
                }
                ser(&self.facet.voice_peak(&pcm))
            }
            "t2_mic" => {
                // the core reads its own /proc; the folder the program holds is dropped
                acting(reg)?;
                ser(&t2_word(self.facet.t2_mic(Path::new(PROC))))
            }
            "audio_outputs_at" => {
                acting(reg)?;
                ser(&self.facet.audio_outputs_at(Path::new(PROC)))
            }
            "audio_card_starting" => {
                acting(reg)?;
                ser(&self.facet.audio_card_starting(Path::new(PROC), Path::new(SYS)).into_iter().collect::<Vec<u32>>())
            }
            "sounddoctor_scan_via" => {
                // who holds the sound cards is machine-wide (a program's name): an administrator's word (the stricter choice, the plan is silent).
                // The route is the core's own; the pids are looked up, never signalled.
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let (helper, own_pid, playing): (u32, u32, bool) = de(a)?;
                let route = self.facet.system_audio_route();
                ser(&obs_words(&self.facet.sounddoctor_scan_via(&*route, helper, own_pid, playing)))
            }
            "sounddoctor_is_engine_via" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let (helper, pid): (u32, u32) = de(a)?;
                let route = self.facet.system_audio_route();
                ser(&self.facet.sounddoctor_is_engine_via(&*route, helper, pid))
            }
            "bluetooth_audio_route" => {
                // The Bluetooth audio listeners (what a phone connects to) live here, in the core: the program asks for views, plans and changes in
                // words. Reads and the card text are for any signed-in person; a change and the sign-out clearing are an administrator's word.
                let me = acting(reg)?;
                let (op, arg): (String, Value) = de(a)?;
                let route = self.facet.bluetooth_audio_route().ok_or_else(|| "this core has no Bluetooth audio".to_string())?;
                let action = |arg: Value| -> Result<BtAudioAction, String> {
                    let w: WireAction = serde_json::from_value(arg).map_err(|_| "that Bluetooth audio change is not known".to_string())?;
                    w.into_action()
                };
                match op.as_str() {
                    "receive_view" => ser(&route.receive_view()),
                    "send_view" => ser(&route.send_view()),
                    "sinks" => ser(&route.sinks()),
                    "sound_line" => ser(&route.sound_line()),
                    "remembered" => ser(&route.remembered()),
                    "plan" => ser(&route.plan(&action(arg)?)),
                    "apply" => {
                        administrator(reg, &me)?;
                        let act = action(arg)?;
                        let r = route.apply(&act);
                        audit(reg, "bluetooth-audio", &me, &format!("{}: {}", act.tool(), if r.is_ok() { "done" } else { "not done" }));
                        ser(&r)
                    }
                    "clear_remote" => {
                        administrator(reg, &me)?;
                        route.clear_remote();
                        ser(&true)
                    }
                    _ => Err("that Bluetooth audio question is not known".into()),
                }
            }
            "bluetooth_audio_install" => {
                // The old call took a closure that names the play command (a program). The screen sends nothing now: the core teaches the Bluetooth
                // speaker output the play command of the voice settings of the machine, read when it is needed. It changes how the whole computer's
                // sound is played, so it is an administrator's word.
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let svc = self.svc.clone();
                self.facet.bluetooth_audio_install(Box::new(move || svc.voice_settings().play_cmd));
                audit(reg, "bluetooth-install", &me, "the Bluetooth speaker plays on the voice settings' command");
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The most samples one `voice_peak` call measures (a few minutes of speech at 16 kHz).
const MAX_SAMPLES: usize = 1_000_000;
/// The core's own folders for the card reads (never a folder from the screen).
const PROC: &str = "/proc";
const SYS: &str = "/sys";

fn t2_word(m: iyakki_shared::voicedesk::T2Mic) -> &'static str {
    use iyakki_shared::voicedesk::T2Mic;
    match m {
        T2Mic::Absent => "absent",
        T2Mic::Off => "off",
        T2Mic::On => "on",
    }
}

/// The word back to the state; a word nobody knows is "absent", the quiet one.
fn t2_of(w: &str) -> iyakki_shared::voicedesk::T2Mic {
    use iyakki_shared::voicedesk::T2Mic;
    match w {
        "off" => T2Mic::Off,
        "on" => T2Mic::On,
        _ => T2Mic::Absent,
    }
}

/// What the sound doctor saw, as plain values: (the page plays, the engine word, the other holder as none or one (pid, name, running)).
type WireObs = (bool, String, Vec<(u32, String, bool)>);

fn obs_words(o: &iyakki_shared::sounddoctor::Obs) -> WireObs {
    use iyakki_shared::sounddoctor::Engine;
    let engine = match o.engine {
        Engine::Running => "running",
        Engine::Idle => "idle",
        Engine::Closed => "closed",
    };
    (o.playing, engine.into(), o.holder.iter().map(|h| (h.pid, h.name.chars().filter(|c| !c.is_control()).take(64).collect(), h.running)).collect())
}

fn obs_of(w: WireObs) -> iyakki_shared::sounddoctor::Obs {
    use iyakki_shared::sounddoctor::{Engine, Holder, Obs};
    let engine = match w.1.as_str() {
        "running" => Engine::Running,
        "idle" => Engine::Idle,
        _ => Engine::Closed,
    };
    Obs { playing: w.0, engine, holder: w.2.into_iter().next().map(|(pid, name, running)| Holder { pid, name, running }) }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The core's sentence as a `&'static str` (the trait returns one): each distinct sentence is kept once. The core has six such sentences; the cap only
/// guards a core that sends a new one every call (past it the sentence is shown from a single shared slot).
fn interned(text: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut guard = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let set = guard.get_or_insert_with(HashSet::new);
    if let Some(found) = set.get(text.as_str()) {
        return found;
    }
    if set.len() >= 32 {
        return "the core's sentence for the Browser sound row could not be kept";
    }
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    set.insert(leaked);
    leaked
}

/// The sound probe as the program has it: asks the core for the five calls it serves; every other method keeps the trait's default.
pub struct RemoteSoundProbe {
    rpc: Rpc,
    obj: u64,
}

/// A Bluetooth audio change on the wire: words and flags only (a device is a name or a paired address, bounded by the core).
#[derive(serde::Serialize, serde::Deserialize)]
enum WireAction {
    Connect { device: String },
    ConnectAt { address: String },
    Disconnect,
    Pairing { on: bool },
    SendStart { device: String, whole_computer: bool, mute_speakers: bool },
    SendStop,
    SendTone,
}

impl WireAction {
    fn into_action(self) -> Result<BtAudioAction, String> {
        let long = |s: &str| s.chars().count() > MAX_ADDRESS;
        Ok(match self {
            WireAction::Connect { device } if !long(&device) => BtAudioAction::Connect { device },
            WireAction::ConnectAt { address } if !long(&address) => BtAudioAction::ConnectAt { address },
            WireAction::Disconnect => BtAudioAction::Disconnect,
            WireAction::Pairing { on } => BtAudioAction::Pairing { on },
            WireAction::SendStart { device, whole_computer, mute_speakers } if !long(&device) => BtAudioAction::SendStart { device, whole_computer, mute_speakers },
            WireAction::SendStop => BtAudioAction::SendStop,
            WireAction::SendTone => BtAudioAction::SendTone,
            _ => return Err("that device name is too long".into()),
        })
    }
    fn of(a: &BtAudioAction) -> WireAction {
        match a.clone() {
            BtAudioAction::Connect { device } => WireAction::Connect { device },
            BtAudioAction::ConnectAt { address } => WireAction::ConnectAt { address },
            BtAudioAction::Disconnect => WireAction::Disconnect,
            BtAudioAction::Pairing { on } => WireAction::Pairing { on },
            BtAudioAction::SendStart { device, whole_computer, mute_speakers } => WireAction::SendStart { device, whole_computer, mute_speakers },
            BtAudioAction::SendStop => WireAction::SendStop,
            BtAudioAction::SendTone => WireAction::SendTone,
        }
    }
}

/// The core's Bluetooth audio route as the program holds it: every question and change is one call to the core's own listeners.
struct RemoteBtAudio {
    probe: RemoteSoundProbe,
}

impl RemoteBtAudio {
    fn ask<T: serde::de::DeserializeOwned>(&self, op: &str, arg: Value) -> Result<T, String> {
        self.probe.ask::<T>("bluetooth_audio_route", json!([op, arg]))
    }
}

impl BtAudio for RemoteBtAudio {
    fn receive_view(&self) -> AudioView {
        self.ask::<AudioView>("receive_view", Value::Null).unwrap_or_else(|why| AudioView { why_not: why, ..AudioView::default() })
    }
    fn send_view(&self) -> SendView {
        self.ask::<SendView>("send_view", Value::Null).unwrap_or_else(|why| SendView { why, ..SendView::default() })
    }
    fn sinks(&self) -> Vec<(String, String)> {
        self.ask("sinks", Value::Null).unwrap_or_default()
    }
    fn sound_line(&self) -> String {
        self.ask("sound_line", Value::Null).unwrap_or_else(|why| why)
    }
    fn remembered(&self) -> Option<(String, bool)> {
        self.ask::<Option<(String, bool)>>("remembered", Value::Null).unwrap_or(None)
    }
    fn plan(&self, action: &BtAudioAction) -> Result<String, String> {
        self.ask::<Result<String, String>>("plan", serde_json::to_value(WireAction::of(action)).unwrap_or(Value::Null))?
    }
    fn apply(&self, action: &BtAudioAction) -> Result<String, String> {
        self.ask::<Result<String, String>>("apply", serde_json::to_value(WireAction::of(action)).unwrap_or(Value::Null))?
    }
    fn clear_remote(&self) {
        let _ = self.ask::<bool>("clear_remote", Value::Null);
    }
}

impl RemoteSoundProbe {
    /// Ask the core for its sound probe object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteSoundProbe>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([]))?;
        Ok(Arc::new(RemoteSoundProbe { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl SoundProbeFacet for RemoteSoundProbe {
    /// The core's microphone, asked over the socket (KI-3990): the program holds no sound device of its own.
    fn system_recorders(&self) -> Option<Arc<dyn iyakki_voice_model::voicedesk::Recorders>> {
        match crate::CoreRecorders::connect(&self.rpc) {
            Ok(r) => Some(Arc::new(r)),
            Err(why) => {
                eprintln!("iyakki-ui: microphone: the core did not give one: {why}");
                None
            }
        }
    }

    fn audio_mixing(&self) -> bool {
        match self.ask::<bool>("audio_mixing", json!([])) {
            Ok(v) => v,
            Err(why) => {
                eprintln!("iyakki-ui: sound mixer state: {why}");
                false
            }
        }
    }

    fn web_mix_status_text(&self, web_mix: bool, mixer_on: bool, tap: Option<TapState>) -> &'static str {
        let word = match tap {
            None => "",
            Some(TapState::Idle) => "idle",
            Some(TapState::Carrying) => "carrying",
            Some(TapState::Refused) => "refused",
        };
        match self.ask::<String>("web_mix_status_text", json!([web_mix, mixer_on, word])) {
            Ok(text) => interned(text),
            Err(why) => interned(why),
        }
    }

    fn bluetooth_sound_view(&self) -> BtSoundView {
        match self.ask::<BtSoundView>("bluetooth_sound_view", json!([])) {
            Ok(v) => v,
            Err(why) => BtSoundView { line: why, ..BtSoundView::default() },
        }
    }

    fn bluetooth_sound_start(&self, _data: &Path, address: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("bluetooth_sound_start", json!([address]))?
    }

    fn bluetooth_sound_stop(&self, _data: &Path) -> Result<String, String> {
        self.ask::<Result<String, String>>("bluetooth_sound_stop", json!([]))?
    }

    // ---- lane CA2 (2026-12-02, D-1202-9, F-SDK-6731). Every folder, route and closure the caller passes is dropped: the core uses its own.

    /// A list longer than the core measures in one call, or a refusal, is 0 (the trait default).
    fn voice_peak(&self, pcm: &[i16]) -> i16 {
        if pcm.len() > MAX_SAMPLES {
            return 0;
        }
        self.ask::<i16>("voice_peak", json!([pcm])).unwrap_or(0)
    }

    fn t2_mic(&self, _proc_root: &Path) -> T2Mic {
        self.ask::<String>("t2_mic", json!([])).map(|w| t2_of(&w)).unwrap_or(T2Mic::Absent)
    }

    fn audio_outputs_at(&self, _proc_root: &Path) -> Vec<Output> {
        self.ask::<Vec<Output>>("audio_outputs_at", json!([])).unwrap_or_default()
    }

    fn audio_card_starting(&self, _proc_root: &Path, _sys: &Path) -> Option<u32> {
        self.ask::<Vec<u32>>("audio_card_starting", json!([])).ok().and_then(|v| v.first().copied())
    }

    /// The route the caller passes is dropped: the core looks through its own. A refusal (a plain person) is the quiet default of the trait.
    fn sounddoctor_scan_via(&self, _route: &dyn iyakki_core_api::AudioRoute, helper: u32, own_pid: u32, playing: bool) -> iyakki_shared::sounddoctor::Obs {
        match self.ask::<WireObs>("sounddoctor_scan_via", json!([helper, own_pid, playing])) {
            Ok(w) => obs_of(w),
            Err(_) => iyakki_shared::sounddoctor::Obs { playing: false, engine: iyakki_shared::sounddoctor::Engine::Closed, holder: None },
        }
    }

    fn sounddoctor_is_engine_via(&self, _route: &dyn iyakki_core_api::AudioRoute, helper: u32, pid: u32) -> bool {
        self.ask::<bool>("sounddoctor_is_engine_via", json!([helper, pid])).unwrap_or(false)
    }

    /// The closure is dropped (it names a program): the core uses the play command of the voice settings of the machine. Needs an administrator; a
    /// refusal is written to the program's log in words.
    fn bluetooth_audio_route(&self) -> Option<Arc<dyn BtAudio>> {
        Some(Arc::new(RemoteBtAudio { probe: RemoteSoundProbe { rpc: self.rpc.clone(), obj: self.obj } }))
    }

    fn bluetooth_audio_install(&self, _play_cmd: Box<dyn Fn() -> String + Send + Sync>) {
        if let Err(why) = self.ask::<bool>("bluetooth_audio_install", json!([])) {
            eprintln!("iyakki-ui: Bluetooth speaker command: {why}");
        }
    }
}
