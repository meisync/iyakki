//! The small traits through which the Devices pane reaches the machine, one per concern. Each answers plain values (and sentences the adapter
//! makes); none names a type of the hardware library or the core. `iyakki-apps` implements them over the old objects and functions the classic
//! pages use; [`crate::fakes`] implements them in memory.

use std::sync::Arc;

use crate::types::*;
use iyakki_shared::voicedesk::{Mic, T2Mic};

/// Ethernet and Wi-Fi: the adapters, their addresses and the radio switches, and what switches them.
pub trait NetworkPort: Send + Sync {
    /// F-SDK-9976a: whether the core serves the network facts at all. False is "the core did not serve this" (the page says so and does not call it "not found"); true with an empty list is
    /// "no adapter". The default is true.
    fn served(&self) -> bool {
        true
    }
    fn links(&self) -> Vec<NetLink>;
    /// Addresses of the interfaces (interface name, IPv4).
    fn ipv4(&self) -> Vec<(String, String)>;
    fn radios(&self) -> Vec<Radio>;
    /// The sentence naming a Wi-Fi card that is in the machine but has no driver here (a Broadcom 4360 family card), if there is one.
    fn wifi_without_driver(&self) -> Option<String>;
    fn set_link(&self, name: &str, up: bool) -> Result<(), String>;
    /// Block (`blocked`) or free one radio switch.
    fn set_radio_blocked(&self, id: &str, blocked: bool) -> Result<(), String>;
    /// Ask for an address on a link that was just switched on.
    fn dhcp(&self, name: &str) -> Result<(), String>;
}

/// The private MAC address setting of each adapter.
pub trait MacPort: Send + Sync {
    /// F-SDK-9976a: whether the core serves the private-address facts at all (see [`NetworkPort::served`]). The default is true.
    fn served(&self) -> bool {
        true
    }
    /// The facts of each adapter under the current setting.
    fn rows(&self) -> Vec<MacRow>;
    /// Give the adapter its private address (when the setting calls for one) before it is switched on, and say what happened as a sentence
    /// starting with a space; empty when nothing was needed. A failure is said, never fatal.
    fn private_address_note(&self, name: &str) -> String;
}

/// The screen: outputs, backlights, the size in use, and "look again".
pub trait DisplayPort: Send + Sync {
    /// F-SDK-9976b: whether the core serves the display facts (outputs, backlights) at all (see [`NetworkPort::served`]). The default is true.
    fn served(&self) -> bool {
        true
    }
    fn screen(&self) -> ScreenFacts;
    /// What the shell draws on right now (not what sysfs said at the last look).
    fn driven(&self) -> DrivenFacts;
    fn set_brightness(&self, name: &str, percent: u32) -> Result<(), String>;
    /// The kernel reads every connected display again; the sentence that says what was started.
    fn look_again(&self) -> String;
}

/// Sound cards, outputs, microphones, the mixer and the sounds over Bluetooth.
pub trait SoundPort: Send + Sync {
    /// F-SDK-9976a: whether the core serves the sound facts at all (see [`NetworkPort::served`]). The default is true.
    fn served(&self) -> bool {
        true
    }
    /// Does the pane look at this computer's own sound cards (not a made-up tree)?
    fn is_real(&self) -> bool;
    fn cards(&self) -> Vec<CardFacts>;
    fn state(&self) -> SoundState;
    /// A MacBookPro13,x/14,x or iMac whose CS8409 codec has no driver: the line to show instead of an empty mixer.
    fn cs8409_line(&self) -> Option<String>;
    fn mics(&self) -> (Vec<Mic>, T2Mic);
    /// The mixer's numbers; None when there is no core to ask or the mixer has none.
    fn mixer(&self) -> Option<MixerFacts>;
    fn bluetooth_sound(&self) -> BtSound;
    /// The line of the "Browser sound status" row.
    fn web_mix_status(&self, web_mix: bool, mixer: bool) -> String;
    fn change_volume(&self, card: u32, delta: Option<i32>) -> Result<VolumeFacts, String>;
    fn set_volume(&self, card: u32, percent: u32) -> Result<VolumeFacts, String>;
}

/// The Bluetooth hardware, as far as the Devices pane needs it (the Bluetooth page itself is its own page).
pub trait BluetoothPort: Send + Sync {
    /// The controller is listed but needs firmware (Settings shows the "Get firmware" button first).
    fn needs_firmware(&self) -> bool;
}

/// The core's lazy device broker: first use of a hardware class by someone.
pub trait BrokerPort: Send + Sync {
    fn request_class(&self, class: &str, who: &str);
}

/// The six ports of one pane.
#[derive(Clone)]
pub struct Ports {
    pub network: Arc<dyn NetworkPort>,
    pub mac: Arc<dyn MacPort>,
    pub display: Arc<dyn DisplayPort>,
    pub sound: Arc<dyn SoundPort>,
    pub bluetooth: Arc<dyn BluetoothPort>,
    pub broker: Arc<dyn BrokerPort>,
}
