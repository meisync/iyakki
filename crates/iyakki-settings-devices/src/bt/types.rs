//! Plain values of the Bluetooth page: what the controller, the paired devices, a scan, a pairing, tethering and audio look like to the page.
//! They mirror what the hardware library answers (the adapter in `iyakki-apps` converts both ways) but name nothing of it, so the page logic
//! and its tests need no machine.

/// The kind of device an inquiry result looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Gamepad,
    Headphones,
    Speaker,
    Phone,
    Computer,
    Other,
}

/// Address types of a scanned device (the same numbers the kernel uses).
pub const ADDR_BREDR: u8 = 0;
pub const ADDR_LE_PUBLIC: u8 = 1;
pub const ADDR_LE_RANDOM: u8 = 2;

/// The word for a kind of device ("game pad" for a game pad).
pub fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Keyboard => "keyboard",
        Kind::Mouse => "mouse",
        Kind::Gamepad => "game pad",
        Kind::Headphones => "headphones",
        Kind::Speaker => "speaker",
        Kind::Phone => "phone",
        Kind::Computer => "computer",
        Kind::Other => "other",
    }
}

/// Used through a HID session: keyboards, mice and game pads.
pub fn is_hid_kind(k: Kind) -> bool {
    matches!(k, Kind::Keyboard | Kind::Mouse | Kind::Gamepad)
}

/// Devices this version can pair: input devices, phones, headphones and speakers.
pub fn is_pairable_for_sound_or_input(k: Kind) -> bool {
    is_hid_kind(k) || matches!(k, Kind::Phone | Kind::Headphones | Kind::Speaker)
}

/// One device the scan saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub address: String,
    pub addr_type: u8,
    pub rssi: i8,
    pub name: String,
    pub class: Option<u32>,
    pub appearance: Option<u16>,
    /// 16-bit service UUIDs seen in the data.
    pub services: Vec<u16>,
    pub kind: Kind,
}

/// Where a paired device is in its connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    Disconnected,
    Connecting,
    Connected,
    Failed(String),
}

/// One paired device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub address: String,
    pub addr_type: u8,
    pub name: String,
    /// The kind label ("keyboard", "phone", "game pad" ...).
    pub kind: String,
    pub state: LinkState,
}

impl DeviceView {
    /// The name, or the address when it has none.
    pub fn title(&self) -> String {
        if self.name.is_empty() { self.address.clone() } else { self.name.clone() }
    }
}

/// What pairing is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PairState {
    #[default]
    Idle,
    Running(String),
    /// Compare this number with the one on the device and confirm.
    Confirm(String, u32),
    /// A phone that shows no number: the person still says whether they want it paired.
    ConfirmNoNumber(String),
    /// Type this passkey on the other device.
    ShowPasskey(String, u32),
    /// Type this PIN on the other device.
    ShowPin(String, String),
    /// The other device shows a 6-digit passkey: the person types it here (the name only, never a number).
    TypePasskey(String),
    /// The other device shows a PIN (1 to 16 characters); the flag offers the common PINs as a hint.
    TypePin(String, bool),
    Done(Result<String, String>),
}

/// The checks made on a typed passkey (the page and the machine both make them), as a plain message.
pub fn check_typed_passkey(text: &str) -> Result<u32, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("Type the 6 digits shown on the other device.".into());
    }
    if !t.chars().all(|c| c.is_ascii_digit()) {
        return Err("A passkey has digits only.".into());
    }
    if t.len() != 6 {
        return Err(format!("A passkey has exactly 6 digits; {} typed so far.", t.len()));
    }
    t.parse::<u32>().map_err(|_| "A passkey has exactly 6 digits.".to_string())
}

/// The checks made on a typed PIN.
pub fn check_typed_pin(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Err("Type the PIN shown on the other device.".into());
    }
    if text.chars().count() > 16 || text.len() > 16 {
        return Err("A PIN has at most 16 characters.".into());
    }
    if text.chars().any(|c| c.is_control()) {
        return Err("A PIN has printable characters only.".into());
    }
    Ok(text.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TetherState {
    Idle,
    Connecting,
    Connected,
    /// The last try ended with this plain reason.
    Failed(String),
}

/// The phone-as-uplink connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TetherView {
    /// The phone of the current or last connection (empty: none yet).
    pub address: String,
    pub name: String,
    pub state: TetherState,
}

impl TetherView {
    pub fn idle() -> TetherView {
        TetherView { address: String::new(), name: String::new(), state: TetherState::Idle }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioState {
    /// Connected, no sound at the moment.
    Connected,
    Playing,
}

/// The phone that is connected to the audio sink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub address: String,
    pub name: String,
    pub state: AudioState,
    /// "SBC 44.1 kHz joint stereo" once the phone has chosen.
    pub codec: String,
    /// Why the sound stopped, when it did.
    pub error: Option<String>,
    pub packets: u64,
    pub lost: u64,
}

impl AudioDevice {
    pub fn title(&self) -> String {
        if self.name.is_empty() { self.address.clone() } else { self.name.clone() }
    }
}

/// Bluetooth audio as one view: whether the sink is listening, whether pairing is open, who is connected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioView {
    /// The sink answers phones.
    pub ready: bool,
    /// The plain reason it is not ready.
    pub why_not: String,
    /// A phone may pair with this computer now.
    pub pairing_open: bool,
    pub device: Option<AudioDevice>,
    /// What the person should know about AAC (empty when nothing is to be said).
    pub aac_note: String,
}

impl AudioView {
    /// One sentence for the audio card.
    pub fn line(&self) -> String {
        if let Some(d) = &self.device {
            let base = match d.state {
                AudioState::Playing => format!("playing from {}", d.title()),
                AudioState::Connected => format!("{} is connected, nothing is playing", d.title()),
            };
            let codec = if d.codec.is_empty() { String::new() } else { format!(" ({})", d.codec) };
            return match &d.error {
                Some(e) => format!("{base}{codec}; problem: {e}"),
                None => format!("{base}{codec}"),
            };
        }
        if !self.ready {
            return format!("not available: {}", self.why_not);
        }
        let base = if self.pairing_open {
            "waiting for a phone: it is discoverable now, choose this computer in the phone's Bluetooth list"
        } else {
            "ready: a paired phone can play through this computer; to pair a new one, let a phone pair"
        };
        if self.aac_note.is_empty() { base.into() } else { format!("{base}. {}", self.aac_note) }
    }
}

/// One radio switch (rfkill) of type bluetooth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioSwitch {
    pub soft: bool,
    pub hard: bool,
}

/// The controller the page switches and scans with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controller {
    pub index: u16,
    /// Set up with a valid address.
    pub configured: bool,
    pub address: String,
    pub powered: bool,
    /// `hci0`.
    pub hci: String,
}

/// The Bluetooth hardware as it is now (what the adapter read: the kernel's controller list, the radio switches, the firmware state).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BtState {
    /// How many controllers the kernel made.
    pub adapters: usize,
    /// A USB Bluetooth device is plugged in, whether or not a driver took it.
    pub usb_present: bool,
    pub switches: Vec<RadioSwitch>,
    /// The first controller that is set up (else the first).
    pub controller: Option<Controller>,
    /// The patch file the kernel asks for exists.
    pub fw_file: bool,
    /// The Bluetooth drivers are set aside until firmware exists.
    pub held: bool,
    /// A Mac whose Broadcom controller has no valid address and no patch file.
    pub needs_firmware: bool,
    /// `Controller hci0: BCM4364 ...` and its second line, made by the adapter (they name chips of the machine model).
    pub headline: Option<String>,
    pub detail: Option<String>,
    /// What the core tried when the controller did not answer (KI-5861), in words; `None` while nothing was tried.
    pub recovery: Option<String>,
}

impl BtState {
    pub fn controller(&self) -> Option<&Controller> {
        self.controller.as_ref()
    }
    /// Radio switched off by software on any switch.
    pub fn soft_blocked(&self) -> bool {
        self.switches.iter().any(|k| k.soft)
    }
    /// Radio switched off by a key or switch on the machine.
    pub fn hard_blocked(&self) -> bool {
        self.switches.iter().any(|k| k.hard)
    }
}
