//! In-memory fakes of the six ports: one [`FakeDevices`] holds a made-up machine and answers all of them, and keeps the list of changes asked
//! of it. Used by the tests of the pane and by area crates that need a pane without a machine.

use std::sync::{Arc, Mutex};

use crate::ports::*;
use crate::types::*;
use iyakki_shared::voicedesk::{Mic, T2Mic};

/// The made-up machine. Change it with [`FakeDevices::set`]; read what was asked of it with [`FakeDevices::calls`].
#[derive(Clone, Default)]
pub struct Machine {
    pub links: Vec<NetLink>,
    pub ips: Vec<(String, String)>,
    pub radios: Vec<Radio>,
    pub wifi_without_driver: Option<String>,
    pub mac: Vec<MacRow>,
    /// What the private-address note says when an adapter is switched on (empty: no private address was needed).
    pub mac_note: String,
    pub screen: ScreenFacts,
    pub driven: DrivenFacts,
    pub cards: Vec<CardFacts>,
    pub sound: SoundState,
    pub real_sound: bool,
    pub cs8409: Option<String>,
    pub mics: Vec<Mic>,
    pub t2: Option<T2Mic>,
    pub mixer: Option<MixerFacts>,
    pub bt_sound: BtSound,
    pub needs_firmware: bool,
    /// Switches (link, radio, brightness, volume) fail with this sentence when set.
    pub fail: Option<String>,
    /// F-SDK-9976a: the made-up core does not serve the network facts / the sound facts.
    pub net_unserved: bool,
    pub sound_unserved: bool,
    /// F-SDK-9976b: the same for the displays and backlights.
    pub display_unserved: bool,
}

/// One fake machine behind all six ports.
#[derive(Clone, Default)]
pub struct FakeDevices {
    m: Arc<Mutex<Machine>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakeDevices {
    pub fn new() -> FakeDevices {
        FakeDevices::default()
    }

    /// Change the made-up machine.
    pub fn set(&self, f: impl FnOnce(&mut Machine)) {
        f(&mut self.m.lock().unwrap());
    }

    /// What was asked of the machine, in order (`set_link(eth0,false)`, `dhcp(eth0)`, `request_class(audio,core)` ...).
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn log(&self, c: String) {
        self.calls.lock().unwrap().push(c);
    }

    fn failed(&self) -> Result<(), String> {
        match &self.m.lock().unwrap().fail {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    /// The six ports, all over this one machine.
    pub fn ports(&self) -> Ports {
        let me = Arc::new(self.clone());
        Ports { network: me.clone(), mac: me.clone(), display: me.clone(), sound: me.clone(), bluetooth: me.clone(), broker: me }
    }
}

impl NetworkPort for FakeDevices {
    fn served(&self) -> bool {
        !self.m.lock().unwrap().net_unserved
    }
    fn links(&self) -> Vec<NetLink> {
        self.m.lock().unwrap().links.clone()
    }
    fn ipv4(&self) -> Vec<(String, String)> {
        self.m.lock().unwrap().ips.clone()
    }
    fn radios(&self) -> Vec<Radio> {
        self.m.lock().unwrap().radios.clone()
    }
    fn wifi_without_driver(&self) -> Option<String> {
        self.m.lock().unwrap().wifi_without_driver.clone()
    }
    fn set_link(&self, name: &str, up: bool) -> Result<(), String> {
        self.failed()?;
        self.log(format!("set_link({name},{up})"));
        if let Some(l) = self.m.lock().unwrap().links.iter_mut().find(|l| l.name == name) {
            l.up = up;
        }
        Ok(())
    }
    fn set_radio_blocked(&self, id: &str, blocked: bool) -> Result<(), String> {
        self.failed()?;
        self.log(format!("set_radio_blocked({id},{blocked})"));
        if let Some(r) = self.m.lock().unwrap().radios.iter_mut().find(|r| r.id == id) {
            r.soft = blocked;
        }
        Ok(())
    }
    fn dhcp(&self, name: &str) -> Result<(), String> {
        self.log(format!("dhcp({name})"));
        Ok(())
    }
}

impl MacPort for FakeDevices {
    fn served(&self) -> bool {
        !self.m.lock().unwrap().net_unserved
    }
    fn rows(&self) -> Vec<MacRow> {
        self.m.lock().unwrap().mac.clone()
    }
    fn private_address_note(&self, name: &str) -> String {
        self.log(format!("private_address_note({name})"));
        self.m.lock().unwrap().mac_note.clone()
    }
}

impl DisplayPort for FakeDevices {
    fn served(&self) -> bool {
        !self.m.lock().unwrap().display_unserved
    }
    fn screen(&self) -> ScreenFacts {
        self.m.lock().unwrap().screen.clone()
    }
    fn driven(&self) -> DrivenFacts {
        self.m.lock().unwrap().driven.clone()
    }
    fn set_brightness(&self, name: &str, percent: u32) -> Result<(), String> {
        self.failed()?;
        self.log(format!("set_brightness({name},{percent})"));
        if let Some(b) = self.m.lock().unwrap().screen.backlights.iter_mut().find(|b| b.name == name) {
            b.percent = percent;
        }
        Ok(())
    }
    fn look_again(&self) -> String {
        self.log("look_again".into());
        "asked the kernel to read the displays again".into()
    }
}

impl SoundPort for FakeDevices {
    fn served(&self) -> bool {
        !self.m.lock().unwrap().sound_unserved
    }
    fn is_real(&self) -> bool {
        self.m.lock().unwrap().real_sound
    }
    fn cards(&self) -> Vec<CardFacts> {
        self.m.lock().unwrap().cards.clone()
    }
    fn state(&self) -> SoundState {
        self.m.lock().unwrap().sound.clone()
    }
    fn cs8409_line(&self) -> Option<String> {
        self.m.lock().unwrap().cs8409.clone()
    }
    fn mics(&self) -> (Vec<Mic>, T2Mic) {
        let m = self.m.lock().unwrap();
        (m.mics.clone(), m.t2.unwrap_or(T2Mic::Absent))
    }
    fn mixer(&self) -> Option<MixerFacts> {
        self.m.lock().unwrap().mixer.clone()
    }
    fn bluetooth_sound(&self) -> BtSound {
        self.m.lock().unwrap().bt_sound.clone()
    }
    fn web_mix_status(&self, web_mix: bool, mixer: bool) -> String {
        match (web_mix, mixer) {
            (true, true) => "browser sound goes through the mixer".into(),
            (true, false) => "needs the mixer".into(),
            _ => "off".into(),
        }
    }
    fn change_volume(&self, card: u32, delta: Option<i32>) -> Result<VolumeFacts, String> {
        self.failed()?;
        self.log(format!("change_volume({card},{delta:?})"));
        let mut m = self.m.lock().unwrap();
        let v = m.cards.iter_mut().find(|c| c.index == card).and_then(|c| c.volume.as_mut()).ok_or("no mixer")?;
        match delta {
            Some(d) => v.percent = (v.percent as i32 + d).clamp(0, 100) as u32,
            None => v.muted = !v.muted,
        }
        Ok(v.clone())
    }
    fn set_volume(&self, card: u32, percent: u32) -> Result<VolumeFacts, String> {
        self.failed()?;
        self.log(format!("set_volume({card},{percent})"));
        let mut m = self.m.lock().unwrap();
        let v = m.cards.iter_mut().find(|c| c.index == card).and_then(|c| c.volume.as_mut()).ok_or("no mixer")?;
        v.percent = percent.min(100);
        Ok(v.clone())
    }
}

impl BluetoothPort for FakeDevices {
    fn needs_firmware(&self) -> bool {
        self.m.lock().unwrap().needs_firmware
    }
}

impl BrokerPort for FakeDevices {
    fn request_class(&self, class: &str, who: &str) {
        self.log(format!("request_class({class},{who})"));
    }
}
