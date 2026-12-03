//! The machine's own devices as the pages want them (F-SDK-1820): microphones, cameras, the Apple keyboard drivers and the T2 microphone,
//! asked of the core's host facts and turned into the shared types the pages already use. A page never reads or names a kernel folder.

use iyakki_core_api::{HostFacts, T2MicState};
use iyakki_shared::browserdev::Cam;
use iyakki_shared::keyboard::AppleState;
use iyakki_shared::voicedesk::{Mic, T2Mic};

pub fn mics(h: &dyn HostFacts) -> Vec<Mic> {
    h.microphones().into_iter().map(|m| Mic { id: m.id, label: m.label, usb: m.usb }).collect()
}

pub fn cams(h: &dyn HostFacts) -> Vec<Cam> {
    h.cameras().into_iter().map(|c| Cam { id: c.id, label: c.label }).collect()
}

pub fn apple_state(h: &dyn HostFacts) -> AppleState {
    let a = h.apple_keyboard();
    AppleState { driver: a.driver, fnmode: a.fnmode, iso_layout: a.iso_layout, swap_opt_cmd: a.swap_opt_cmd, touchbar: a.touchbar, spi: a.spi, spi_fnmode: a.spi_fnmode }
}

pub fn t2_mic(h: &dyn HostFacts) -> T2Mic {
    match h.t2_microphone() {
        T2MicState::Absent => T2Mic::Absent,
        T2MicState::Off => T2Mic::Off,
        T2MicState::On => T2Mic::On,
    }
}
