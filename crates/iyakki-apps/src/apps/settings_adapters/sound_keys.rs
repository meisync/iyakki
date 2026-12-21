//! The real ports of the `sound-keys` Settings area (Sound, System sounds, Keyboard): the area crate's traits over the same old port objects the
//! classic pages use (the sound settings, the sound server, the system sound cues, the keyboard settings and the input layer). The panel writes the
//! audit line of what the person did; the adapter writes none of its own. The jobs that take time (a test chime, a stereo test, the microphone test, the
//! touch probe) run on a worker thread; `SoundInfo::busy` says so while one runs and the result of a failed one is said in the output line.
//!
//! The card mixers, the volume-control mode of each card and the hardware-volume check come from the Devices pane the Display area shares (F-SDK-642).
//! The Keyboard page's scroll test is a part of the SDK panel itself (F-SDK-4300).

use crate::safeclamp::SafeClamp;
use std::sync::{Arc, Mutex};

use iyakki_app_settings_sound_keys::ports::{self as p, BoostRow, BtSound, Cue as CueRow, InfoRow, MicRow, OutputRow, SoundInfo, SystemSounds, Who};
use iyakki_app_settings_sound_keys::Ports;
use iyakki_core_api::soundtypes::Cue;
use iyakki_shared::audioout;
use iyakki_shared::inputprofile;
use iyakki_shared::keyboard::KeyboardSettings;

use super::devices::SharedDevices;
use super::Env;
use crate::apps::devices::{DevTab, Target};
use iyakki_core_api::soundtypes::VolumeMode;

/// The three real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> Ports {
    Ports { sound: Box::new(RealSound::new(env)), system_sounds: Box::new(RealSystemSounds { env: env.clone() }), keyboard: Box::new(RealKeyboard::new(env)) }
}

macro_rules! who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

/// What a worker thread is doing and how the last one ended.
#[derive(Default)]
struct Work {
    busy: Option<String>,
    failed: Option<String>,
    /// How the last test ended when it went well (the microphone's peak level, for one): said in the output line like a failure is (KI-10401).
    done: Option<String>,
    /// The two tones of a hardware check were played: the card and how it ended, until the page takes it.
    hw: Option<(String, Result<String, String>)>,
}

fn work_lock(w: &Mutex<Work>) -> std::sync::MutexGuard<'_, Work> {
    w.lock().unwrap_or_else(|e| e.into_inner())
}

/// Run `job` on a thread; `busy` says `what` until it ends.
fn spawn(work: &Arc<Mutex<Work>>, what: &str, job: Box<dyn FnOnce() -> Result<String, String> + Send>) -> Result<String, String> {
    {
        let mut w = work_lock(work);
        if w.busy.is_some() {
            return Err("Wait until the test that is running has finished.".into());
        }
        w.busy = Some(what.to_string());
        w.failed = None;
        w.done = None;
    }
    let w2 = work.clone();
    let started = crate::tab::spawn_named("iyakki-settings-job", None, move || {
        let r = job();
        let mut w = work_lock(&w2);
        w.busy = None;
        match r {
            Err(e) => w.failed = Some(e),
            Ok(m) => w.done = Some(m),
        }
    });
    if started.is_err() {
        work_lock(work).busy = None;
        return Err("The test could not be started.".into());
    }
    Ok(format!("Started: {what}."))
}

// ---- Sound ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealSound {
    env: Env,
    /// The Devices pane shared with the Display area.
    pane: SharedDevices,
    work: Arc<Mutex<Work>>,
}

who!(RealSound);

fn mode_index(m: VolumeMode) -> usize {
    match m {
        VolumeMode::Automatic => 0,
        VolumeMode::Hardware => 1,
        VolumeMode::Software => 2,
    }
}

fn mode_of(i: usize) -> Option<VolumeMode> {
    [VolumeMode::Automatic, VolumeMode::Hardware, VolumeMode::Software].get(i).copied()
}

impl RealSound {
    pub(crate) fn new(env: &Env) -> RealSound {
        RealSound { env: env.clone(), pane: env.devices.clone(), work: Arc::default() }
    }

    fn tick(&self) -> u64 {
        self.pane.tick()
    }

    /// The pane this port reads (a test asks whether Display has the very same one).
    #[cfg(test)]
    pub(crate) fn shared(&self) -> &SharedDevices {
        &self.pane
    }

    /// The rows of the Sound page of the shared pane, with the Advanced rows shown (the hardware check and the volume control are among them).
    fn sound_rows(&self, prefs: &audioout::SoundSettings) -> Vec<crate::apps::devices::DevRow> {
        let tick = self.tick();
        self.pane.with(|p| {
            p.set_sound(prefs.clone());
            if !p.toggle_advanced() {
                p.toggle_advanced();
            }
            p.rows(DevTab::Sound, tick)
        })
    }

    /// The mixer of each card and the volume control of each card, read from the pane's rows.
    fn mixers(&self, prefs: &audioout::SoundSettings, names: &[(String, String)]) -> (Vec<p::CardMix>, Vec<p::VolControl>) {
        let rows = self.sound_rows(prefs);
        let mut cards = Vec::new();
        let mut controls = Vec::new();
        for r in &rows {
            match &r.target {
                Target::Card(i) => cards.push(p::CardMix {
                    index: *i,
                    label: r.title.trim_start_matches("Sound \u{b7} ").to_string(),
                    control: r.sub.split(" volume").next().unwrap_or("").split(" \u{b7} ").next().unwrap_or("").to_string(),
                    percent: r.slider.map_or(0, |s| s.value.clamp(0, 100) as u32),
                    muted: r.chips.iter().any(|c| c.0 == "muted"),
                }),
                Target::SoundVolMode(id) => {
                    let check = rows.iter().find_map(|x| match &x.target {
                        Target::SoundHwCheck(_, _, ctl, cid) if cid == id => Some(ctl.clone()),
                        _ => None,
                    });
                    let using = r.sub.strip_prefix("Now using ").and_then(|t| t.split(". Enter").next()).unwrap_or("").to_string();
                    controls.push(p::VolControl {
                        card_id: id.clone(),
                        label: names.iter().find(|(cid, _)| cid == id).map_or_else(|| id.clone(), |(_, n)| n.clone()),
                        mode: mode_index(prefs.volume_mode_for(id)),
                        using,
                        control: check.unwrap_or_default(),
                    });
                }
                _ => {}
            }
        }
        (cards, controls)
    }

    fn update(&self, f: &mut dyn FnMut(&mut audioout::SoundSettings)) -> Result<audioout::SoundSettings, String> {
        self.env.need_admin()?;
        let now = self.env.sound.update_sound(f)?;
        self.pane.with(|p| {
            p.set_sound(now.clone());
            p.invalidate();
        });
        Ok(now)
    }

    fn mic_choice(&self) -> String {
        self.env.sound.voice_settings().mic
    }
}

impl p::SoundPort for RealSound {
    /// F-SDK-9976c: the outputs come from the hardware facts and the core's sound facet (over the UI socket a call that may not be answered).
    fn served(&self) -> bool {
        self.env.core.sound().served()
    }
    fn info(&self) -> SoundInfo {
        let prefs = self.env.sound.sound_settings();
        let outs = self.pane.with(|p| {
            p.set_sound(prefs.clone());
            p.outputs(self.pane.tick())
        });
        let choice = audioout::choose(&outs, &prefs.output);
        let mut line = match &choice.output {
            Some(o) => format!("playing on {} · {}", o.label(), choice.reason),
            None => choice.reason.clone(),
        };
        let (busy, failed, done) = {
            let w = work_lock(&self.work);
            (w.busy.clone(), w.failed.clone(), w.done.clone())
        };
        if let Some(f) = failed.or(done) {
            line = format!("{line} · last test: {f}");
        }
        let mut cards: Vec<(String, String)> = Vec::new();
        for o in &outs {
            if !cards.iter().any(|(id, _)| *id == o.card_id) {
                cards.push((o.card_id.clone(), o.card_name.clone()));
            }
        }
        let view = self.env.sound.bluetooth_sound_view();
        let (mixers, controls) = self.mixers(&prefs, &cards);
        SoundInfo {
            volume_pct: prefs.volume_pct,
            muted: prefs.muted,
            output: prefs.output.clone(),
            outputs: outs.iter().map(|o| OutputRow { key: o.key(), label: o.label(), state: o.state() }).collect(),
            output_line: line,
            mixer: prefs.mixer,
            web_mix: prefs.web_mix,
            player_builtin: prefs.player_builtin,
            highlight_offset_ms: prefs.highlight_offset_ms,
            boost: cards.into_iter().map(|(id, name)| BoostRow { db: prefs.boosts.get(&id).copied().unwrap_or(0), id, label: name }).collect(),
            cards: mixers,
            controls,
            mic: self.mic_choice(),
            mics: self.env.sound.list_mics().into_iter().map(|m| MicRow { id: m.id, label: m.label }).collect(),
            t2_mic: match self.env.sound.t2_mic() {
                iyakki_shared::voicedesk::T2Mic::Absent => None,
                iyakki_shared::voicedesk::T2Mic::Off => Some(false),
                iyakki_shared::voicedesk::T2Mic::On => Some(true),
            },
            bluetooth: BtSound { active: view.active, sinks: view.sinks },
            busy,
        }
    }
    fn set_output(&mut self, key: &str) -> Result<String, String> {
        self.update(&mut |s| s.output = key.to_string())?;
        Ok(if key.is_empty() { "Sound output: Automatic. The next sound plays there.".to_string() } else { format!("Sound output: {key}. The next sound plays there.") })
    }
    fn set_volume(&mut self, percent: u32) -> Result<String, String> {
        let now = self.update(&mut |s| {
            s.volume_pct = percent.min(100);
            s.muted = false;
        })?;
        Ok(format!("IYAKKI volume {}%.", now.volume_pct))
    }
    fn set_muted(&mut self, muted: bool) -> Result<String, String> {
        self.update(&mut |s| s.muted = muted)?;
        Ok(if muted { "IYAKKI sound muted.".into() } else { "IYAKKI sound is on.".into() })
    }
    fn set_mixer(&mut self, on: bool) -> Result<String, String> {
        self.update(&mut |s| s.mixer = on)?;
        Ok(if on { "Sound mixer on: sounds from several apps can play together. It applies from the next sound.".into() } else { "Sound mixer off: one app at a time, as before. It applies from the next sound.".into() })
    }
    fn set_player_builtin(&mut self, on: bool) -> Result<String, String> {
        self.update(&mut |s| s.player_builtin = on)?;
        Ok(iyakki_app_settings_sound_keys::ports::player_said(on).to_string())
    }
    fn set_web_mix(&mut self, on: bool) -> Result<String, String> {
        let now = self.update(&mut |s| s.web_mix = on)?;
        Ok(if !on {
            "Browser sound through the mixer off: the browser opens the sound card itself again from the next web engine start.".into()
        } else if now.mixer {
            "Browser sound through the mixer on (experimental, untested on real hardware). It applies the next time the web engine starts.".into()
        } else {
            "Browser sound through the mixer on, but it does nothing until the mixer is on.".into()
        })
    }
    fn set_highlight_offset(&mut self, ms: i32) -> Result<String, String> {
        let ms = ms.clamp(-500, 500);
        self.update(&mut |s| s.highlight_offset_ms = ms)?;
        Ok(format!("Read-aloud highlight offset: {ms} ms."))
    }
    fn set_boost(&mut self, card: &str, db: u32) -> Result<String, String> {
        self.update(&mut |s| s.set_boost(card, db))?;
        Ok(format!("Boost of {card}: {} dB.", db.min(p::MAX_BOOST_DB as u32)))
    }
    fn set_mic(&mut self, id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.sound.set_voice_mic(id).map_err(|e| format!("Could not save the choice: {e}"))?;
        Ok(if id.is_empty() { "The microphone is chosen automatically.".into() } else { format!("Recording from {id} (also for web pages in the Browser).") })
    }
    fn test_sound(&mut self) -> Result<String, String> {
        self.env.need_admin()?;
        let prefs = self.env.sound.sound_settings();
        let outs = self.pane.with(|p| p.outputs(self.pane.tick()));
        let c = audioout::choose(&outs, &prefs.output);
        let dev = match c.output {
            // a sound server chooses for itself in automatic mode
            Some(_) if !c.chosen && self.env.sound.sound_server_running() => None,
            Some(o) => Some(o.alsa()),
            None if outs.is_empty() => None,
            None => return Err(c.reason),
        };
        spawn(&self.work, "playing a test sound", self.env.sound.test_sound_job(dev))
    }
    fn test_mic(&mut self) -> Result<String, String> {
        self.env.need_admin()?;
        let v = self.env.sound.voice_settings();
        let mics = self.env.sound.list_mics();
        let Some(m) = iyakki_shared::voicedesk::pick_mic(&mics, &v.mic) else { return Err("No microphone found: plug in a USB microphone or a camera that has one.".into()) };
        let cmd = self.env.sound.record_cmd_for(&v.record_cmd, Some(m));
        spawn(&self.work, "listening to the microphone (speak now)", self.env.sound.mic_test_job(m.label.clone(), cmd))
    }
    fn test_pattern(&mut self, walk: bool) -> Result<String, String> {
        self.env.need_admin()?;
        spawn(&self.work, if walk { "the channel walk" } else { "the stereo test" }, self.env.sound.test_pattern_job(walk))
    }
    fn set_card_volume(&mut self, card: u32, percent: u32) -> Result<String, String> {
        self.env.need_admin()?;
        let prefs = self.env.sound.sound_settings();
        let at = self.sound_rows(&prefs).iter().position(|r| r.target == Target::Card(card)).ok_or("That sound card has no volume control.")?;
        let tick = self.tick();
        match self.pane.with(|p| p.set_value(DevTab::Sound, at, i64::from(percent), tick)) {
            Some(d) => d.result,
            None => Err("That sound card has no volume control.".into()),
        }
    }
    fn toggle_card_mute(&mut self, card: u32) -> Result<String, String> {
        self.env.need_admin()?;
        let prefs = self.env.sound.sound_settings();
        let at = self.sound_rows(&prefs).iter().position(|r| r.target == Target::Card(card)).ok_or("That sound card has no volume control.")?;
        let tick = self.tick();
        match self.pane.with(|p| p.act(DevTab::Sound, at, &crate::ui::Key::Char('m'), tick)) {
            Some(d) => d.result,
            None => Err("That sound card has no volume control.".into()),
        }
    }
    fn set_volume_mode(&mut self, card_id: &str, mode: usize) -> Result<String, String> {
        let Some(m) = mode_of(mode) else { return Err("There is no such way to control the volume.".into()) };
        let id = card_id.to_string();
        self.update(&mut |s| s.set_volume_mode(&id, m))?;
        Ok(format!("Volume control: {}.", m.label()))
    }
    fn start_hw_check(&mut self, card_id: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let prefs = self.env.sound.sound_settings();
        let params = self.sound_rows(&prefs).into_iter().find_map(|r| match r.target {
            Target::SoundHwCheck(card, device, control, id) if id == card_id => Some((card, device, control)),
            _ => None,
        });
        let Some((card, device, control)) = params else { return Err("That card has no hardware volume to check.".into()) };
        let job = self.env.sound.hw_volume_check_job(card, device, control);
        let id = card_id.to_string();
        let work = self.work.clone();
        let words = "playing two tones";
        {
            let mut w = work_lock(&work);
            if w.busy.is_some() {
                return Err("Wait until the test that is running has finished.".into());
            }
            w.busy = Some(words.to_string());
            w.failed = None;
            w.hw = None;
        }
        let w2 = work.clone();
        let started = crate::tab::spawn_named("iyakki-settings-job", None, move || {
            let r = job();
            let mut w = work_lock(&w2);
            w.busy = None;
            w.hw = Some((id, r));
        });
        if started.is_err() {
            work_lock(&work).busy = None;
            return Err("The test could not be started.".into());
        }
        Ok(format!("Started: {words}."))
    }
    fn take_hw_check(&mut self) -> Option<(String, Result<String, String>)> {
        work_lock(&self.work).hw.take()
    }
    fn answer_hw_check(&mut self, card_id: &str, quieter: bool) -> Result<String, String> {
        let mode = if quieter { 1 } else { 2 };
        self.set_volume_mode(card_id, mode)?;
        Ok(if quieter { "The hardware volume is used for this card.".into() } else { "This card's hardware volume does nothing: IYAKKI's software volume is used.".into() })
    }
    fn set_t2_mic(&mut self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.sound.set_t2_capture(on)?;
        Ok(if on { "The built-in microphone is allowed until the next restart.".into() } else { "The built-in microphone is hidden again.".into() })
    }
    fn bluetooth_start(&mut self, address: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.sound.bluetooth_sound_start(address)
    }
    fn bluetooth_stop(&mut self) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.sound.bluetooth_sound_stop()
    }
}

// ---- System sounds --------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealSystemSounds {
    env: Env,
}

who!(RealSystemSounds);

fn cue_of(id: &str) -> Option<Cue> {
    Cue::ALL.iter().copied().find(|c| c.id() == id)
}

impl p::SystemSoundsPort for RealSystemSounds {
    fn get(&self) -> SystemSounds {
        let s = self.env.syssounds.system_sounds();
        SystemSounds { enabled: s.enabled, offset_db: s.offset_db, cues: Cue::ALL.iter().map(|c| CueRow { id: c.id().to_string(), label: c.label().to_string(), feel: c.feel().to_string(), on: s.get(*c) }).collect() }
    }
    fn set_enabled(&mut self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.syssounds.update_system_sounds(&mut |s| s.enabled = on)?;
        Ok(if on { "System sounds are on.".into() } else { "System sounds are off.".into() })
    }
    fn set_offset(&mut self, db: i32) -> Result<String, String> {
        self.env.need_admin()?;
        let db = db.clamp_safe(p::MIN_OFFSET_DB as i32, p::MAX_OFFSET_DB as i32);
        let n = self.env.syssounds.update_system_sounds(&mut |s| s.offset_db = db)?;
        Ok(format!("System sounds are {} dB from IYAKKI's volume.", n.offset_db))
    }
    fn set_cue(&mut self, id: &str, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let Some(c) = cue_of(id) else { return Err("That sound is not known.".into()) };
        self.env.syssounds.update_system_sounds(&mut |s| s.set(c, on))?;
        Ok(format!("{} sound: {}.", c.label(), if on { "on" } else { "off" }))
    }
    fn preview(&mut self, id: &str) -> Result<String, String> {
        let Some(c) = cue_of(id) else { return Err("That sound is not known.".into()) };
        let job = self.env.syssounds.preview_job(c);
        crate::tab::spawn_named("iyakki-settings-job", None, move || {
            let _ = job();
        })
        .map_err(|_| "The sound could not be played.".to_string())?;
        Ok("Playing the sound.".into())
    }
    fn muted(&self) -> bool {
        self.env.syssounds.sound_muted()
    }
}

// ---- Keyboard -------------------------------------------------------------------------------------------------------------------------

const WHEEL_LINES: [u32; 6] = [1, 2, 3, 5, 8, 10];
const DELAYS: [u32; 7] = [0, 200, 300, 400, 500, 700, 1000];
const RATES: [u32; 6] = [0, 10, 15, 20, 30, 40];
const STRIP_SETS: [&[&str]; 8] = [&[], &["system", "recent"], &["system", "ai"], &["system", "recent", "ai"], &["system"], &["recent"], &["ai"], &["app"]];
const FN_MODES: [&str; 4] = ["", "media", "fkeys", "auto"];
const TOUCHBARS: [&str; 4] = ["", "strip", "keys", "off"];

pub(crate) struct RealKeyboard {
    env: Env,
    work: Arc<Mutex<Work>>,
}

who!(RealKeyboard);

fn tri(v: Option<bool>) -> i64 {
    match v {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

fn tri_of(v: i64) -> Option<bool> {
    match v {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn index_of(list: &[u32], v: u32) -> i64 {
    list.iter().position(|x| *x == v).unwrap_or(0) as i64
}

impl RealKeyboard {
    pub(crate) fn new(env: &Env) -> RealKeyboard {
        RealKeyboard { env: env.clone(), work: Arc::default() }
    }

    fn settings(&self) -> KeyboardSettings {
        self.env.kbd.settings_get().keyboard
    }
}

impl p::KeyboardPort for RealKeyboard {
    fn get(&self, key: &str) -> i64 {
        let k = self.settings();
        let sc = k.scroll();
        let (tap, natural) = k.trackpad();
        let (mouse, pad) = k.pointer_speeds();
        match key {
            "profile" => inputprofile::PROFILES.iter().position(|x| *x == k.profile).unwrap_or(0) as i64,
            "fn_mode" => FN_MODES.iter().position(|x| *x == k.fn_mode).unwrap_or(0) as i64,
            "osk_button" => iyakki_shared::keyboard::OSK_BUTTON_MODES.iter().position(|x| *x == k.osk_button).unwrap_or(0) as i64,
            "tap" => i64::from(tap),
            "natural" => i64::from(natural),
            "drag3" => i64::from(k.three_finger_drag_on()),
            "swipe" => i64::from(k.home_swipe_on()),
            "swipe_fingers" => i64::from(k.home_swipe_fingers_n()),
            "touch_swipe" => i64::from(k.touch_multi_swipe_on()),
            "smooth" => i64::from(sc.smooth),
            "momentum" => i64::from(sc.momentum),
            "wheel_natural" => i64::from(sc.wheel_natural),
            "scroll_speed" => i64::from(sc.speed_pct),
            "wheel_lines" => index_of(&WHEEL_LINES, sc.wheel_lines),
            "mouse_speed" => i64::from(mouse),
            "pad_speed" => i64::from(pad),
            "touchbar" => TOUCHBARS.iter().position(|x| *x == k.touchbar).unwrap_or(0) as i64,
            "strips" => STRIP_SETS.iter().position(|set| set.iter().map(|x| x.to_string()).collect::<Vec<_>>() == k.touchbar_strips).unwrap_or(0) as i64,
            "flip" => i64::from(k.touchbar_flip),
            "iso" => tri(k.iso_layout),
            "swap" => tri(k.swap_opt_cmd),
            "repeat_delay" => index_of(&DELAYS, k.repeat_delay_ms),
            "repeat_rate" => index_of(&RATES, k.repeat_rate),
            _ => 0,
        }
    }

    fn set(&mut self, key: &str, value: i64) -> Result<String, String> {
        self.env.need_admin()?;
        let at = |list: &[u32]| list.get(value.max(0) as usize).copied().unwrap_or(0);
        let on = value != 0;
        let pick = |list: &'static [&'static str]| list.get(value.max(0) as usize).copied().unwrap_or("").to_string();
        let strips: Vec<String> = STRIP_SETS.get(value.max(0) as usize).map(|s| s.iter().map(|x| x.to_string()).collect()).unwrap_or_default();
        let key = key.to_string();
        let known = p::KEYS.contains(&key.as_str());
        if !known {
            return Err("That setting is not known.".into());
        }
        self.env.kbd.settings_update(&mut |s| {
            let k = &mut s.keyboard;
            match key.as_str() {
                "profile" => k.profile = inputprofile::PROFILES.get(value.max(0) as usize).copied().unwrap_or("").to_string(),
                "fn_mode" => k.fn_mode = pick(&FN_MODES),
                "osk_button" => k.osk_button = pick(&iyakki_shared::keyboard::OSK_BUTTON_MODES),
                "tap" => k.trackpad_tap = Some(on),
                "natural" => k.trackpad_natural = Some(on),
                "drag3" => k.three_finger_drag = Some(on),
                "swipe" => k.home_swipe = Some(on),
                "touch_swipe" => k.touch_multi_swipe = Some(on),
                "swipe_fingers" => k.home_swipe_fingers = if value == 3 { 3 } else { 2 },
                "smooth" => k.scroll_smooth = Some(on),
                "momentum" => k.scroll_momentum = Some(on),
                "wheel_natural" => k.wheel_natural = Some(on),
                "scroll_speed" => k.scroll_speed_pct = value.clamp(0, 1000) as u32,
                "wheel_lines" => k.wheel_lines = at(&WHEEL_LINES),
                "mouse_speed" => k.pointer_speed_pct = value.clamp(0, 1000) as u32,
                "pad_speed" => k.touchpad_speed_pct = value.clamp(0, 1000) as u32,
                "touchbar" => k.touchbar = pick(&TOUCHBARS),
                "strips" => k.touchbar_strips = strips.clone(),
                "flip" => k.touchbar_flip = (value.max(0) as u8) % 4,
                "iso" => k.iso_layout = tri_of(value),
                "swap" => k.swap_opt_cmd = tri_of(value),
                "repeat_delay" => k.repeat_delay_ms = at(&DELAYS),
                "repeat_rate" => k.repeat_rate = at(&RATES),
                _ => {}
            }
        })
        .map_err(|e| e.message())?;
        let k = self.settings();
        match crate::apps::settings::apply_keyboard(&k) {
            Ok(()) => Ok(String::new()),
            Err(e) => Err(format!("Saved, but not applied now: {e}")),
        }
    }

    fn reset_pointer(&mut self) -> Result<String, String> {
        self.env.need_admin()?;
        let profile = crate::inputprofile::resolved();
        let name = if profile == inputprofile::Resolved::Mac { "Mac" } else { "PC" };
        self.env.kbd.settings_update(&mut |s| s.keyboard.reset_pointer(profile)).map_err(|e| e.message())?;
        crate::apps::settings::apply_keyboard(&self.settings()).map_err(|e| format!("Saved, but not applied now: {e}"))?;
        Ok(format!("Pointer choices are back to the {name} profile's defaults."))
    }

    fn info(&self) -> Vec<InfoRow> {
        let k = self.settings();
        let a = self.env.kbd.apple_state();
        let row = |label: &str, value: String| InfoRow { label: label.into(), value, warn: false };
        let (last_key, last_scroll) = crate::inputprofile::live_rows();
        let (tap, natural) = k.trackpad();
        let (mouse, pad) = k.pointer_speeds();
        let mut v = vec![
            row("Input profile", format!("{}: {}", inputprofile::label(&k.profile), crate::inputprofile::status_line())),
            row("Last key", last_key),
            row("Last scroll", last_scroll),
            row(
                "Apple keyboard driver",
                match (a.driver, a.spi) {
                    (true, false) => format!("hid_apple loaded, fnmode {}", a.fnmode.map_or("?".to_string(), |m| m.to_string())),
                    (false, true) => format!("applespi (built-in MacBook keyboard) loaded, fnmode {}", a.spi_fnmode.map_or("?".to_string(), |m| m.to_string())),
                    (true, true) => "hid_apple and applespi loaded".to_string(),
                    (false, false) => "not loaded (no Apple keyboard here, or the driver is missing)".to_string(),
                },
            ),
            row("Trackpad", format!("tap to click {}, natural scrolling {}", if tap { "on" } else { "off" }, if natural { "on" } else { "off" })),
            row("Pointer speed", format!("mouse {mouse}%, touchpad {pad}%")),
            row("Touch Bar keys", if a.touchbar.is_empty() { "not found".to_string() } else { format!("{} device(s), mode {}", a.touchbar.len(), a.touchbar[0].1) }),
        ];
        let panels = self.env.kbd.touch_panel_names();
        v.push(row("Touch screen", crate::touchfacts::settings_line(&panels, crate::touchmap::current_report().as_ref())));
        v.push(row("Touch recovery", self.env.kbd.touch_recover_status()));
        let snd = self.env.kbd.sound_settings();
        v.push(InfoRow { label: "Sound".into(), value: format!("IYAKKI volume {}%{}{}", snd.volume_pct, if snd.muted { ", muted" } else { "" }, if self.env.kbd.sound_output_present() { "" } else { " (no sound output found)" }), warn: !self.env.kbd.sound_output_present() });
        v
    }

    fn keys_table(&self) -> Vec<(String, String)> {
        crate::fnkeys::KEYS.iter().map(|k| (format!("{} {}", k.code, k.name), k.action.to_string())).collect()
    }

    fn run(&mut self, job: &str) -> Result<String, String> {
        self.env.need_admin()?;
        match job {
            "brightness" => spawn(&self.work, "testing the screen brightness", Box::new(move || crate::host().backlight_test(iyakki_core_api::LightKind::Panel))),
            "light" => spawn(
                &self.work,
                "switching the keyboard light off and on",
                Box::new(move || crate::host().backlight_test(iyakki_core_api::LightKind::Keyboard)),
            ),
            "probe" => {
                let level = self.env.kbd.touch_next_level();
                let job = self.env.kbd.touch_probe_job(level);
                spawn(&self.work, "probing the touch screen", Box::new(move || Ok(job())))
            }
            "touchreset" => {
                let job = self.env.kbd.touch_reset_job();
                spawn(&self.work, "resetting the touch screen (touch it now and then)", Box::new(move || Ok(job())))
            }
            "sound" => spawn(&self.work, "playing a test sound", self.env.kbd.test_sound_job(None)),
            _ => Err("That job is not known.".into()),
        }
    }
}
