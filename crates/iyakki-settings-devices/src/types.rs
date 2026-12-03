//! The plain values the Devices pane reads and answers: rows, targets, and what the ports tell about the machine. No type of the hardware
//! library (`iyakki-devctl`) is named here, so the crate has no dependency on it; the adapter in `iyakki-apps` maps its own types to these.

/// A colour as the shell draws it (red, green, blue, alpha).
pub type Color = [u8; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r, g, b, 255]
}
/// The theme's dim and "good" colours (the values of `iyakki-uikit`), and the warning colour of the pages.
pub const DIM: Color = rgb(158, 165, 183);
pub const OK: Color = rgb(116, 214, 160);
pub const WARN: Color = rgb(255, 196, 94);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevTab {
    Network,
    Display,
    Sound,
}

/// The kind of a network adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetKind {
    Ethernet,
    Wifi,
}

/// A key press, as far as the pane tells keys apart: Enter, a character, or anything else (which the pane ignores).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Enter,
    Char(char),
    Other,
}

/// What a row acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Nothing,
    Ethernet(String),
    /// A WiFi interface and the radio switches that belong to it.
    Wifi(String, Vec<String>),
    Radio(Vec<String>),
    Backlight(String),
    Card(u32),
    /// The private MAC address setting of one adapter.
    Mac(String, NetKind),
    /// Settings -> Sound: which output IYAKKI plays on (Automatic or one device).
    SoundChoice,
    /// One sound output: its key (`PCH:3`) and ALSA device (`plughw:0,3`).
    SoundOut(String, String),
    /// IYAKKI's own volume and mute (applied in software).
    SoftVolume,
    /// Advanced: the software boost of this card (card id) in dB.
    SoundBoost(String),
    /// Advanced: which volume control this card uses (card id): Automatic, Hardware, Software.
    SoundVolMode(String),
    /// Advanced: "Does the hardware volume work?" (card, device, control name, card id).
    SoundHwCheck(u32, u32, String, String),
    /// Advanced: the stereo test (`false`) or the channel walk (`true`).
    SoundPattern(bool),
    /// Show or hide the Advanced rows.
    SoundAdvanced,
    /// Settings -> Sound: mix the sound of several apps (the IYAKKI mixer, experimental).
    SoundMixer,
    SoundWebMix,
    /// The Bluetooth headphones and speakers row (F-NET-28).
    SoundBluetooth,
    /// Settings -> Sound, Microphone: one input (its ALSA device, `plughw:2,0`; empty: Automatic).
    SoundMic(String),
    /// Settings -> Sound, Microphone: listen for three seconds and say how loud it was.
    SoundMicTest,
    /// Settings -> Display: ask the kernel to read the connected displays again (their modes), then draw at the best one.
    LookAgain,
    /// The Mac's built-in (T2) microphone: allow or forbid it (a risk card first).
    SoundT2Mic,
    /// Advanced: the highlight timing offset of read-aloud words, ms (-500..500).
    SoundHighlightOffset,
}

impl Target {
    /// A row that is a choice (an input, an output) or a harmless switch: a click or a touch does what Enter does, so the page is not
    /// keyboard-only. Rows that change the machine's connections stay select-then-press, as before.
    pub fn activates_on_click(&self) -> bool {
        matches!(self, Target::SoundChoice | Target::SoundOut(..) | Target::SoundMic(_) | Target::SoundMicTest | Target::SoundT2Mic | Target::SoundAdvanced | Target::LookAgain)
    }
}

/// A value the row can show as a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliderVal {
    pub value: i64,
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub unit: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DevRow {
    pub title: String,
    pub sub: String,
    pub chips: Vec<(String, Color)>,
    pub target: Target,
    /// Set for brightness and volume: the page draws a slider.
    pub slider: Option<SliderVal>,
}

impl DevRow {
    pub fn new(title: impl Into<String>, sub: impl Into<String>, target: Target) -> DevRow {
        DevRow { title: title.into(), sub: sub.into(), chips: vec![], target, slider: None }
    }
    pub fn with_slider(mut self, v: SliderVal) -> DevRow {
        self.slider = Some(v);
        self
    }
    pub fn chip(mut self, t: impl Into<String>, c: Color) -> DevRow {
        self.chips.push((t.into(), c));
        self
    }
    /// Can be switched or adjusted.
    pub fn actionable(&self) -> bool {
        self.target != Target::Nothing
    }
}

/// What one key press did.
pub struct Done {
    pub result: Result<String, String>,
    /// For the audit log: what changed (names only).
    pub audit: String,
}

// ---- what the ports answer ------------------------------------------------------------------------------------------------------------

/// One network adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetLink {
    pub name: String,
    pub kind: NetKind,
    /// The interface is up (administratively).
    pub up: bool,
    /// A cable is plugged in / the radio is associated.
    pub carrier: bool,
    pub mac: String,
    /// Link speed in Mb/s, when known.
    pub speed: Option<u32>,
}

/// One radio switch (rfkill).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Radio {
    pub id: String,
    /// "wlan", "bluetooth", "wwan", ...
    pub kind: String,
    /// Switched off by software (what we control).
    pub soft: bool,
    /// Switched off by a hardware key or switch (we cannot undo it).
    pub hard: bool,
}

/// A set of switches counts as on when none of them is blocked (no switch at all: not switchable, so on).
pub fn radio_on(switches: &[Radio]) -> bool {
    switches.iter().all(|k| !k.soft && !k.hard)
}

/// The private MAC address mode of an adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacChoice {
    Off,
    PerNetwork,
    Random,
}

impl MacChoice {
    /// The word used in `net.conf` and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            MacChoice::Off => "off",
            MacChoice::PerNetwork => "per-network",
            MacChoice::Random => "random",
        }
    }
}

/// The private MAC address facts of one adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacRow {
    pub iface: String,
    pub kind: NetKind,
    pub permanent: Option<String>,
    pub current: String,
    pub locally_administered: bool,
    /// The address is not the hardware's own.
    pub private: bool,
    pub mode: MacChoice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFacts {
    pub name: String,
    pub connected: bool,
    /// Modes the screen offers, best first ("3840x2160").
    pub modes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BacklightFacts {
    pub name: String,
    pub percent: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenFacts {
    /// The framebuffer the desktop draws on, e.g. "3840x2160 · 32 bit · i915drmfb".
    pub framebuffer: Option<String>,
    pub outputs: Vec<OutputFacts>,
    pub backlights: Vec<BacklightFacts>,
}

/// What the shell itself draws on, to say which size is really in use: the framebuffer size it drives, and the displays it drives by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrivenFacts {
    pub driven: Option<(u32, u32)>,
    pub kms: Vec<(String, (u32, u32))>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeFacts {
    pub control: String,
    pub percent: u32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFacts {
    pub index: u32,
    pub name: String,
    pub long_name: String,
    /// The playback volume, when the card has a control.
    pub volume: Option<VolumeFacts>,
}

/// What the sound system says about itself (the adapter has already decided whether it is this computer's own sound or a made-up tree).
#[derive(Clone, Debug, Default)]
pub struct SoundState {
    pub outputs: Vec<iyakki_shared::audioout::Output>,
    /// The card whose software volume (IYAKKI's ALSA softvol) carries the IYAKKI volume.
    pub soft_card: Option<u32>,
    /// Channels of the shared device behind the volume (4 on the MacBookPro14,1); None: not a shared device.
    pub mix_channels: Option<u32>,
    /// A sound card is still starting up (the sentence to show).
    pub starting: Option<String>,
    /// The card whose own hardware volume control is not used (it does nothing, or Software was chosen).
    pub hw_ignored: Option<u32>,
    /// The sound card is held by another program: the sentence to show.
    pub busy: Option<String>,
}

/// The mixer's live numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixerFacts {
    pub sink_open: bool,
    pub detail: String,
    pub last_error: Option<String>,
}

/// Sound over Bluetooth: whether it is being sent, what the page says about it, the paired headphones and speakers (address, name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BtSound {
    pub active: bool,
    pub line: String,
    pub sinks: Vec<(String, String)>,
}
