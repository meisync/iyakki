//! What the pages ask the core about the machine's own devices (F-SDK-1820): the backlights, the Apple keyboard driver, the touch screen, the
//! microphones and cameras. Every answer is the core's reading of its own `/proc` and `/sys`; every change is the core's write, for an
//! administrator, with an audit line by names. A program never names a path (the old `proc_root` and `sys_root` hand-outs are gone).
//!
//! Plain data with serde, so the same types cross the UI socket and are held by the fake core.

use serde::{Deserialize, Serialize};

/// Which backlights a call is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightKind {
    /// The screen's own backlight (the first panel light, not the Touch Bar's).
    Panel,
    /// The keyboard light.
    Keyboard,
    /// Every backlight the kernel lists (read only).
    All,
}

/// One step of a light.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightOp {
    Up,
    Down,
    /// Off, or back to the level it had (the keyboard light only).
    Toggle,
}

/// A backlight as the kernel shows it now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightInfo {
    pub name: String,
    pub value: u32,
    pub max: u32,
}

impl LightInfo {
    pub fn fraction(&self) -> f32 {
        if self.max == 0 {
            0.0
        } else {
            (self.value as f32 / self.max as f32).clamp(0.0, 1.0)
        }
    }
    pub fn percent(&self) -> u32 {
        (self.fraction() * 100.0).round() as u32
    }
}

/// What a step of a light did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LightChange {
    pub name: String,
    pub value: u32,
    pub max: u32,
    pub fraction: f32,
    /// Nothing moved: already at the end of the range.
    pub at_end: bool,
}

/// What the Apple keyboard drivers and the Touch Bar have now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppleKeyboard {
    pub driver: bool,
    pub fnmode: Option<u32>,
    pub iso_layout: Option<bool>,
    pub swap_opt_cmd: Option<bool>,
    /// Touch Bar devices with their current mode.
    pub touchbar: Vec<(String, u32)>,
    pub spi: bool,
    pub spi_fnmode: Option<u32>,
}

/// A sound input.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicInfo {
    /// The ALSA device (`plughw:1,0`).
    pub id: String,
    pub label: String,
    pub usb: bool,
}

/// A camera.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CamInfo {
    pub id: String,
    pub label: String,
}

/// The T2 sound card's microphones: not there, there but hidden on purpose, or allowed by an administrator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum T2MicState {
    #[default]
    Absent,
    Off,
    On,
}

/// The answer of a call the core does not serve.
pub const DEVICES_NOT_SERVED: &str = "the core does not serve this";

// ---- the radio switches and the panel hold (F-SDK-2330): what the program's function keys, Touch Bar and screen saver asked the kernel directly

/// Which radios a key is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioKind {
    Wifi,
    Bluetooth,
    /// Every radio (airplane mode).
    All,
}

impl RadioKind {
    /// The name in a notice.
    pub fn name(self) -> &'static str {
        match self {
            RadioKind::Wifi => "WiFi",
            RadioKind::Bluetooth => "Bluetooth",
            RadioKind::All => "Airplane mode",
        }
    }
    fn takes(self, kernel_type: &str) -> bool {
        match self {
            RadioKind::Wifi => kernel_type == "wlan",
            RadioKind::Bluetooth => kernel_type == "bluetooth",
            RadioKind::All => true,
        }
    }
}

/// One radio switch of the kernel (rfkill) as it is now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadioSwitch {
    /// The kernel's name for it (`rfkill0`).
    pub id: String,
    /// The kernel's type (`wlan`, `bluetooth`, `wwan`...).
    pub kind: String,
    /// Switched off by software (what the core controls).
    pub soft: bool,
    /// Switched off by a hardware key or switch (nothing here can undo it).
    pub hard: bool,
}

/// What the state is now, as the notice says it (`WiFi off`, `Airplane mode on`, `No WiFi adapter`).
pub fn radio_notice(switches: &[RadioSwitch], r: RadioKind) -> String {
    let list: Vec<&RadioSwitch> = switches.iter().filter(|x| r.takes(&x.kind)).collect();
    if list.is_empty() {
        return match r {
            RadioKind::All => "No radios to switch".into(),
            _ => format!("No {} adapter", r.name()),
        };
    }
    let off = list.iter().all(|x| x.soft || x.hard);
    match r {
        RadioKind::All => format!("Airplane mode {}", if off { "on" } else { "off" }),
        _ => format!("{} {}", r.name(), if off { "off" } else { "on" }),
    }
}

/// What a press of a radio key does to the switches of its kind: `(id, block)` pairs to write (switch off when any is on, else on; a hardware switch is
/// never written to when the aim is to switch on), and whether the result stays off because of a hardware switch.
pub fn radio_toggle_plan(switches: &[RadioSwitch], r: RadioKind) -> (Vec<(String, bool)>, bool) {
    let list: Vec<&RadioSwitch> = switches.iter().filter(|x| r.takes(&x.kind)).collect();
    let block = list.iter().any(|x| !x.soft && !x.hard);
    let writes = list.iter().filter(|x| !(x.hard && !block)).map(|x| (x.id.clone(), block)).collect();
    (writes, !block && list.iter().any(|x| x.hard))
}

/// What the program asks the core to do with the panel's backlight for the screen saver's stages. The core keeps what the backlight was and puts it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelOp {
    /// At the start of the screen: put back a brightness an earlier run left on file, and raise a panel that is at 0.
    Prepare,
    /// Dim to this percent of what it was.
    Dim(u8),
    /// Backlight to 0.
    Off,
    /// Put every backlight back exactly where it was.
    Restore,
}

/// The panel after a [`PanelOp`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelState {
    /// The machine has a backlight to dim (a desktop monitor has none).
    pub has_backlight: bool,
    /// The core changed a backlight (and holds the old value) because of this or an earlier call.
    pub held: bool,
    /// What the call did: dimmed or switched off (`Dim`, `Off`), or put something back or raised a dark panel (`Prepare`, `Restore`).
    pub acted: bool,
}
