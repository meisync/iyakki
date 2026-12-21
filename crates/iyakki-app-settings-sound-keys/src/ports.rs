//! The ports of the pages of the `sound-keys` area (plan 2.2): Sound, System sounds and Keyboard each take everything from one small trait; nothing here
//! reaches the machine. Every port says who is asking and takes the audit line the page writes after a change that went through. The in-memory fakes
//! are the real thing for the tests and the browser preview; the shell's adapters implement the same traits over the core (the sound settings, the
//! sound server, the keyboard settings and the input threads).
//!
//! The Sound page's output list, the card mixers and the volume-control mode of each card are rows of the shared `DevicesPane` (the library
//! `iyakki-settings-devices`). [`SoundPort::info`] gives the page the outputs, microphones, boost cards, the mixer of each card (`cards`) and the
//! volume-control mode of each card (`controls`) the adapter reads from it; the hardware-volume check is a job the page starts and reads
//! ([`SoundPort::take_hw_check`]) and then asks the person about ([`SoundPort::answer_hw_check`]). The Keyboard page's scroll-test area needs no port: it is the page kit's inner
//! list (F-SDK-4300, `kit.rs`).

use std::cell::RefCell;
use std::rc::Rc;

/// Who is asking, and where the audit line goes.
pub trait Who {
    fn is_admin(&self) -> bool;
    fn audit(&mut self, action: &str, detail: &str);
}

/// What every fake keeps: the role, the audit lines, and a refusal to hand back from the next call.
#[derive(Clone, Debug)]
pub struct Base {
    pub admin: bool,
    pub audits: Vec<(String, String)>,
    pub fail: Option<String>,
}

impl Default for Base {
    fn default() -> Base {
        Base { admin: true, audits: Vec::new(), fail: None }
    }
}

impl Base {
    /// The refusal set for the next call, once.
    pub fn check(&mut self) -> Result<(), String> {
        match self.fail.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

macro_rules! mem_who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.0.borrow().base.admin
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.0.borrow_mut().base.audits.push((action.into(), detail.into()));
            }
        }
    };
}

// ---- Sound ----

/// One sound output the machine has: its key (what the settings keep), its words and whether it is the one in use by choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputRow {
    pub key: String,
    pub label: String,
    /// "ready", "no monitor on this port", ...
    pub state: String,
}

/// One microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicRow {
    pub id: String,
    pub label: String,
}

/// A card whose volume can be boosted in software.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostRow {
    pub id: String,
    pub label: String,
    pub db: u32,
}

/// The mixer of one sound card: its own volume and mute (a card with no volume control is not listed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardMix {
    pub index: u32,
    pub label: String,
    /// What the control is called ("PCM", "Master").
    pub control: String,
    pub percent: u32,
    pub muted: bool,
}

/// The words of the three ways a card's volume is controlled, in the order of [`VolControl::mode`].
pub const VOLUME_MODES: [&str; 3] = ["Automatic", "Hardware", "Software"];

/// How one card's volume is controlled (a card whose hardware has a volume control to choose against IYAKKI's own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolControl {
    pub card_id: String,
    pub label: String,
    /// Index into [`VOLUME_MODES`].
    pub mode: usize,
    /// What is in use now, in words ("the card's hardware control").
    pub using: String,
    /// The control the hardware check plays against.
    pub control: String,
}

/// Where the computer's sound goes over Bluetooth.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BtSound {
    /// All sound is going to a Bluetooth device now.
    pub active: bool,
    /// The paired headphones and speakers: (address, name).
    pub sinks: Vec<(String, String)>,
}

/// Everything the Sound page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundInfo {
    pub volume_pct: u32,
    pub muted: bool,
    /// The output chosen by hand (its key); empty is Automatic.
    pub output: String,
    pub outputs: Vec<OutputRow>,
    /// What plays where and why, in one line.
    pub output_line: String,
    pub mixer: bool,
    pub web_mix: bool,
    /// Player: built-in (new) / aplay (old).
    pub player_builtin: bool,
    pub highlight_offset_ms: i32,
    pub boost: Vec<BoostRow>,
    /// The mixer of each sound card that has a volume control.
    pub cards: Vec<CardMix>,
    /// How each card's volume is controlled.
    pub controls: Vec<VolControl>,
    /// The microphone chosen by hand (its id); empty is automatic.
    pub mic: String,
    pub mics: Vec<MicRow>,
    /// `None` when this computer has no T2 sound chip; else whether its built-in microphone is allowed.
    pub t2_mic: Option<bool>,
    pub bluetooth: BtSound,
    /// A test is running now (the words of what it does); the test buttons wait.
    pub busy: Option<String>,
}

pub const MAX_BOOST_DB: i64 = 12;

pub trait SoundPort: Who {
    fn info(&self) -> SoundInfo;
    /// F-SDK-9976c: whether the core served the sound and the hardware facts; false means the empty lists in [`SoundPort::info`] are "the core did not answer", not "none".
    fn served(&self) -> bool {
        true
    }
    fn set_output(&mut self, key: &str) -> Result<String, String>;
    fn set_volume(&mut self, percent: u32) -> Result<String, String>;
    fn set_muted(&mut self, muted: bool) -> Result<String, String>;
    fn set_mixer(&mut self, on: bool) -> Result<String, String>;
    fn set_web_mix(&mut self, on: bool) -> Result<String, String>;
    /// Player: built-in (new) when `on`, aplay (old) when off.
    fn set_player_builtin(&mut self, on: bool) -> Result<String, String>;
    fn set_highlight_offset(&mut self, ms: i32) -> Result<String, String>;
    fn set_boost(&mut self, card: &str, db: u32) -> Result<String, String>;
    fn set_mic(&mut self, id: &str) -> Result<String, String>;
    /// A test chime on the output in use (or `Some(alsa device)`); starts a job and returns at once.
    fn test_sound(&mut self) -> Result<String, String>;
    /// Listen to the microphone for a moment and say how loud it was.
    fn test_mic(&mut self) -> Result<String, String>;
    /// The stereo test, or the channel walk.
    fn test_pattern(&mut self, walk: bool) -> Result<String, String>;
    fn set_t2_mic(&mut self, on: bool) -> Result<String, String>;
    /// Set the volume of one card's own mixer (an administrator's).
    fn set_card_volume(&mut self, card: u32, percent: u32) -> Result<String, String>;
    /// Mute or unmute one card's own mixer.
    fn toggle_card_mute(&mut self, card: u32) -> Result<String, String>;
    /// Choose how the volume of a card is controlled: an index into [`VOLUME_MODES`].
    fn set_volume_mode(&mut self, card_id: &str, mode: usize) -> Result<String, String>;
    /// Play the two tones of the hardware-volume check (a job; returns at once).
    fn start_hw_check(&mut self, card_id: &str) -> Result<String, String>;
    /// The two tones were played (or could not be): the card and the sentence, once.
    fn take_hw_check(&mut self) -> Option<(String, Result<String, String>)>;
    /// The person's answer to "was the second tone quieter?": the hardware volume is used when it was, IYAKKI's own when it was not.
    fn answer_hw_check(&mut self, card_id: &str, quieter: bool) -> Result<String, String>;
    fn bluetooth_start(&mut self, address: &str) -> Result<String, String>;
    fn bluetooth_stop(&mut self) -> Result<String, String>;
}

#[derive(Clone, Debug)]
pub struct SoundMem {
    pub base: Base,
    pub info: SoundInfo,
    pub tests: u32,
    pub mic_tests: u32,
    pub patterns: Vec<bool>,
    /// The hardware checks that were started (card ids) and the one whose answer is waiting.
    pub checks: Vec<String>,
    pub check_done: Option<(String, Result<String, String>)>,
    /// F-SDK-9976c: the core did not serve the sound facet (the fake says so through `served`).
    pub unserved: bool,
}

#[derive(Clone)]
pub struct MemSound(pub Rc<RefCell<SoundMem>>);

impl MemSound {
    pub fn new() -> MemSound {
        let info = SoundInfo {
            volume_pct: 50,
            muted: false,
            output: String::new(),
            outputs: vec![OutputRow { key: "hdmi0".into(), label: "HDMI: PDM-15T".into(), state: "ready".into() }, OutputRow { key: "usb1".into(), label: "USB: Headset".into(), state: "ready".into() }],
            output_line: "Sound plays on HDMI: PDM-15T (Automatic).".into(),
            mixer: false,
            web_mix: false,
            player_builtin: false,
            highlight_offset_ms: 0,
            boost: vec![BoostRow { id: "card0".into(), label: "HDA Intel".into(), db: 0 }],
            cards: vec![CardMix { index: 0, label: "HDA Intel PCH".into(), control: "Master".into(), percent: 60, muted: false }],
            controls: vec![VolControl { card_id: "card0".into(), label: "HDA Intel PCH".into(), mode: 0, using: "the card's hardware control".into(), control: "Master".into() }],
            mic: String::new(),
            mics: vec![MicRow { id: "usbmic".into(), label: "USB microphone".into() }],
            t2_mic: None,
            bluetooth: BtSound { active: false, sinks: vec![("AA:BB".into(), "Headphones".into())] },
            busy: None,
        };
        MemSound(Rc::new(RefCell::new(SoundMem { base: Base::default(), info, tests: 0, mic_tests: 0, patterns: Vec::new(), checks: Vec::new(), check_done: None, unserved: false })))
    }
}

impl Default for MemSound {
    fn default() -> Self {
        MemSound::new()
    }
}

mem_who!(MemSound);

impl SoundPort for MemSound {
    fn info(&self) -> SoundInfo {
        self.0.borrow().info.clone()
    }
    fn served(&self) -> bool {
        !self.0.borrow().unserved
    }
    fn set_output(&mut self, key: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.output = key.to_string();
        Ok(if key.is_empty() { "Sound output: Automatic. The next sound plays there.".into() } else { format!("Sound output: {key}. The next sound plays there.") })
    }
    fn set_volume(&mut self, percent: u32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.volume_pct = percent.min(100);
        s.info.muted = false;
        Ok(format!("IYAKKI volume {}%.", s.info.volume_pct))
    }
    fn set_muted(&mut self, muted: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.muted = muted;
        Ok(if muted { "IYAKKI sound muted.".into() } else { format!("IYAKKI volume {}%.", s.info.volume_pct) })
    }
    fn set_mixer(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.mixer = on;
        Ok(if on { "Sound mixer on: sounds from several apps can play together. It applies from the next sound.".into() } else { "Sound mixer off: one app at a time, as before. It applies from the next sound.".into() })
    }
    fn set_player_builtin(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.player_builtin = on;
        Ok(player_said(on).to_string())
    }
    fn set_web_mix(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.web_mix = on;
        Ok(if on { "Browser sound through the mixer on (experimental). It applies the next time the web engine starts.".into() } else { "Browser sound through the mixer off.".into() })
    }
    fn set_highlight_offset(&mut self, ms: i32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.highlight_offset_ms = ms.clamp(-500, 500);
        Ok(format!("Highlight timing offset {:+} ms.", s.info.highlight_offset_ms))
    }
    fn set_boost(&mut self, card: &str, db: u32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        match s.info.boost.iter_mut().find(|b| b.id == card) {
            Some(b) => {
                b.db = db.min(MAX_BOOST_DB as u32);
                Ok(if b.db == 0 { "Boost off.".into() } else { format!("Boost +{} dB. Loud sound may distort. It applies from the next sound.", b.db) })
            }
            None => Err("That card is not known.".into()),
        }
    }
    fn set_mic(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.mic = id.to_string();
        let name = s.info.mics.iter().find(|m| m.id == id).map(|m| m.label.clone());
        Ok(match name {
            Some(n) => format!("Recording from {n} (also for web pages in the Browser)."),
            None => "The microphone is chosen automatically.".into(),
        })
    }
    fn test_sound(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if s.info.busy.is_some() {
            return Err("Another test is still running.".into());
        }
        s.tests += 1;
        s.info.busy = Some("playing a test sound".into());
        Ok("Playing a test sound.".into())
    }
    fn test_mic(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if s.info.mics.is_empty() {
            return Err("No microphone found: plug in a USB microphone or a camera that has one.".into());
        }
        s.mic_tests += 1;
        Ok("Listening to the microphone (speak now).".into())
    }
    fn test_pattern(&mut self, walk: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.patterns.push(walk);
        Ok(if walk { "Playing the channel walk.".into() } else { "Playing the stereo test.".into() })
    }
    fn set_t2_mic(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if s.info.t2_mic.is_none() {
            return Err("This computer has no T2 sound chip.".into());
        }
        s.info.t2_mic = Some(on);
        Ok(if on { "The built-in microphone is allowed until the next restart.".into() } else { "The built-in microphone is hidden again.".into() })
    }
    fn set_card_volume(&mut self, card: u32, percent: u32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(c) = s.info.cards.iter_mut().find(|c| c.index == card) else { return Err("That sound card has no volume control.".into()) };
        c.percent = percent.min(100);
        c.muted = false;
        Ok(format!("Volume {}%.", c.percent))
    }
    fn toggle_card_mute(&mut self, card: u32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(c) = s.info.cards.iter_mut().find(|c| c.index == card) else { return Err("That sound card has no volume control.".into()) };
        c.muted = !c.muted;
        Ok(if c.muted { "Muted.".into() } else { format!("Volume {}%.", c.percent) })
    }
    fn set_volume_mode(&mut self, card_id: &str, mode: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if mode >= VOLUME_MODES.len() {
            return Err("There is no such way to control the volume.".into());
        }
        let Some(c) = s.info.controls.iter_mut().find(|c| c.card_id == card_id) else { return Err("That card is not known.".into()) };
        c.mode = mode;
        Ok(format!("Volume control: {}.", VOLUME_MODES[mode]))
    }
    fn start_hw_check(&mut self, card_id: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if !s.info.controls.iter().any(|c| c.card_id == card_id) {
            return Err("That card has no hardware volume to check.".into());
        }
        if s.info.busy.is_some() {
            return Err("Wait until the test that is running has finished.".into());
        }
        s.checks.push(card_id.to_string());
        s.check_done = Some((card_id.to_string(), Ok("Played two tones.".into())));
        Ok("Started: playing two tones.".into())
    }
    fn take_hw_check(&mut self) -> Option<(String, Result<String, String>)> {
        self.0.borrow_mut().check_done.take()
    }
    fn answer_hw_check(&mut self, card_id: &str, quieter: bool) -> Result<String, String> {
        let mode = if quieter { 1 } else { 2 };
        self.set_volume_mode(card_id, mode)?;
        Ok(if quieter { "The hardware volume is used for this card.".into() } else { "This card's hardware volume does nothing: IYAKKI's software volume is used.".into() })
    }
    fn bluetooth_start(&mut self, address: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some((_, name)) = s.info.bluetooth.sinks.iter().find(|x| x.0 == address).cloned() else { return Err("That device is not paired.".into()) };
        s.info.bluetooth.active = true;
        Ok(format!("All sound now goes to {name}."))
    }
    fn bluetooth_stop(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.info.bluetooth.active = false;
        Ok("The computer's own speakers play again.".into())
    }
}

// ---- System sounds ----

/// One cue: its id, its name, how it feels, and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    pub id: String,
    pub label: String,
    pub feel: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSounds {
    pub enabled: bool,
    /// How far below IYAKKI's volume the cues are, in dB (-30 to 0).
    pub offset_db: i32,
    pub cues: Vec<Cue>,
}

pub const MIN_OFFSET_DB: i64 = -30;
pub const MAX_OFFSET_DB: i64 = 0;

pub trait SystemSoundsPort: Who {
    fn get(&self) -> SystemSounds;
    fn set_enabled(&mut self, on: bool) -> Result<String, String>;
    fn set_offset(&mut self, db: i32) -> Result<String, String>;
    fn set_cue(&mut self, id: &str, on: bool) -> Result<String, String>;
    /// Play one cue through the output and volume of Sound; starts a job and returns at once.
    fn preview(&mut self, id: &str) -> Result<String, String>;
    /// Sound is muted, so the cues are silent too.
    fn muted(&self) -> bool;
}

#[derive(Clone, Debug)]
pub struct SysSoundsMem {
    pub base: Base,
    pub sounds: SystemSounds,
    pub muted: bool,
    pub previewed: Vec<String>,
}

#[derive(Clone)]
pub struct MemSystemSounds(pub Rc<RefCell<SysSoundsMem>>);

impl MemSystemSounds {
    pub fn new() -> MemSystemSounds {
        let cue = |id: &str, label: &str, feel: &str| Cue { id: id.into(), label: label.into(), feel: feel.into(), on: true };
        MemSystemSounds(Rc::new(RefCell::new(SysSoundsMem {
            base: Base::default(),
            sounds: SystemSounds { enabled: true, offset_db: -12, cues: vec![cue("login", "Sign in", "A soft rising chime."), cue("logout", "Sign out", "A soft falling chime."), cue("notify", "New notification", "A short tick."), cue("job_done", "Job finished", "Two short notes.")] },
            muted: false,
            previewed: Vec::new(),
        })))
    }
}

impl Default for MemSystemSounds {
    fn default() -> Self {
        MemSystemSounds::new()
    }
}

mem_who!(MemSystemSounds);

impl SystemSoundsPort for MemSystemSounds {
    fn get(&self) -> SystemSounds {
        self.0.borrow().sounds.clone()
    }
    fn set_enabled(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.sounds.enabled = on;
        Ok(if on { "System sounds are on.".into() } else { "System sounds are off.".into() })
    }
    fn set_offset(&mut self, db: i32) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.sounds.offset_db = db.clamp(MIN_OFFSET_DB as i32, MAX_OFFSET_DB as i32);
        Ok(format!("System sounds are {} dB from IYAKKI's volume.", s.sounds.offset_db))
    }
    fn set_cue(&mut self, id: &str, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        match s.sounds.cues.iter_mut().find(|c| c.id == id) {
            Some(c) => {
                c.on = on;
                Ok(format!("{} sound: {}.", c.label, if on { "on" } else { "off" }))
            }
            None => Err("That sound is not known.".into()),
        }
    }
    fn preview(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.previewed.push(id.to_string());
        Ok("Playing the sound.".into())
    }
    fn muted(&self) -> bool {
        self.0.borrow().muted
    }
}

// ---- Keyboard ----

/// One line of what the keyboard page reads from the machine: a label, its value, and whether it is a warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
    pub warn: bool,
}

/// The keys of the settings rows (the page's table has the words; the port keeps the numbers).
///
/// `profile` 0 automatic, 1 Mac, 2 PC; `fn_mode` 0 not changed, 1 media keys first, 2 F-keys first, 3 automatic; `touchbar` 0 default, 1 IYAKKI strip,
/// 2 the firmware's keys, 3 off; `strips` an index into the sets of strips; `flip` 0 to 3; `iso` and `swap` 0 not changed, 1 on, 2 off; the switches
/// 0 or 1; `scroll_speed` and the two pointer speeds a percentage; `wheel_lines`, `repeat_delay` and `repeat_rate` an index into the page's lists.
pub const KEYS: [&str; 23] = ["osk_button","profile", "fn_mode", "tap", "natural", "drag3", "swipe", "swipe_fingers", "touch_swipe", "smooth", "momentum", "wheel_natural", "scroll_speed", "wheel_lines", "mouse_speed", "pad_speed", "touchbar", "strips", "flip", "iso", "swap", "repeat_delay", "repeat_rate"];

pub trait KeyboardPort: Who {
    /// The value of a setting row (see [`KEYS`]; `repeat_rate` too).
    fn get(&self, key: &str) -> i64;
    /// Save and apply one setting. An `Err` is said as it is: "Saved, but not applied now: ..." when only the applying failed.
    fn set(&mut self, key: &str, value: i64) -> Result<String, String>;
    /// Put the pointer choices back to the active profile's defaults.
    fn reset_pointer(&mut self) -> Result<String, String>;
    /// What the machine says: the profile line, the last key and scroll, the Apple driver, the Touch Bar, touch screens, backlights, the sound.
    fn info(&self) -> Vec<InfoRow>;
    /// The keys IYAKKI reacts to: (code and name, action).
    fn keys_table(&self) -> Vec<(String, String)>;
    /// The jobs of the page: the brightness test, the touch probe, the touch reset, the keyboard light, a test sound. Each starts at once.
    fn run(&mut self, job: &str) -> Result<String, String>;
}

#[derive(Clone, Debug)]
pub struct KeyboardMem {
    pub base: Base,
    pub values: std::collections::BTreeMap<String, i64>,
    pub jobs: Vec<String>,
    pub info: Vec<InfoRow>,
    pub reset: u32,
}

#[derive(Clone)]
pub struct MemKeyboard(pub Rc<RefCell<KeyboardMem>>);

impl MemKeyboard {
    pub fn new() -> MemKeyboard {
        let mut values = std::collections::BTreeMap::new();
        for (k, v) in [("scroll_speed", 100), ("mouse_speed", 100), ("pad_speed", 100), ("tap", 1), ("natural", 1), ("wheel_lines", 2), ("swipe", 1), ("touch_swipe", 1)] {
            values.insert(k.to_string(), v);
        }
        let info = vec![InfoRow { label: "Input profile".into(), value: "Automatic: PC".into(), warn: false }, InfoRow { label: "Apple keyboard driver".into(), value: "not loaded (no Apple keyboard here, or the driver is missing)".into(), warn: false }];
        MemKeyboard(Rc::new(RefCell::new(KeyboardMem { base: Base::default(), values, jobs: Vec::new(), info, reset: 0 })))
    }
}

impl Default for MemKeyboard {
    fn default() -> Self {
        MemKeyboard::new()
    }
}

mem_who!(MemKeyboard);

impl KeyboardPort for MemKeyboard {
    fn get(&self, key: &str) -> i64 {
        self.0.borrow().values.get(key).copied().unwrap_or(0)
    }
    fn set(&mut self, key: &str, value: i64) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.values.insert(key.to_string(), value);
        Ok(format!("{key} saved."))
    }
    fn reset_pointer(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.reset += 1;
        for k in ["mouse_speed", "pad_speed", "scroll_speed"] {
            s.values.insert(k.to_string(), 100);
        }
        Ok("Pointer choices are back to the PC profile's defaults.".into())
    }
    fn info(&self) -> Vec<InfoRow> {
        self.0.borrow().info.clone()
    }
    fn keys_table(&self) -> Vec<(String, String)> {
        vec![("224 Mute".into(), "Mute IYAKKI's sound".into()), ("225 Volume up".into(), "Louder".into())]
    }
    fn run(&mut self, job: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.jobs.push(job.to_string());
        Ok(format!("Started: {job}."))
    }
}

/// What the page says after the player switch (the same sentence from the fake and the real port).
pub fn player_said(on: bool) -> &'static str {
    if on {
        "Player: built-in (new). IYAKKI writes to the sound card itself; if it cannot open the card, aplay plays. Sound that is playing moves over after a short gap."
    } else {
        "Player: aplay (old). Sound that is playing moves over after a short gap."
    }
}
