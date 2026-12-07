//! The real ports of the shared Devices pane (`iyakki-settings-devices`): the six port traits over the same objects and functions the classic
//! pages use (`DeviceEnv`, the core's `Hardware`, the core's sound and mixer handles, the display hub, the agent's sound probe). One
//! [`DevicesAdapter`] answers all six; the wrapper `apps::devices::DevicesPane` makes one and hands it to the library pane.
//!
//! It names no shell context (`AppCx`): the pane's callers give it what it needs (the environment, the core handle, the hardware handle and the
//! private-address setting) and may change them later through the same adapter.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use iyakki_core_api::hardware::{self as hw, Hardware, LinkKind};
use iyakki_core_api::Core;
use iyakki_settings_devices as lib;
use iyakki_shared::voicedesk::{Mic, T2Mic};

use crate::apps::devices::DeviceEnv;

struct State {
    env: DeviceEnv,
    /// What the pages read and switch on the machine (`LocalHardware` over `env`, or a fake).
    api: Arc<dyn Hardware>,
    mac: hw::mac::MacEnv,
    /// The core, for the mixer's numbers and the sound route; without one the page shows the mixer as idle.
    core: Option<Arc<dyn Core>>,
}

/// One object behind the six ports. Cloning shares the state, so the pane and its wrapper see the same hardware handle and core.
#[derive(Clone)]
pub(crate) struct DevicesAdapter {
    st: Arc<Mutex<State>>,
}

pub(crate) fn net_kind(k: LinkKind) -> lib::NetKind {
    match k {
        LinkKind::Ethernet => lib::NetKind::Ethernet,
        LinkKind::Wifi => lib::NetKind::Wifi,
    }
}

pub(crate) fn link_kind(k: lib::NetKind) -> LinkKind {
    match k {
        lib::NetKind::Ethernet => LinkKind::Ethernet,
        lib::NetKind::Wifi => LinkKind::Wifi,
    }
}

fn volume(v: hw::Volume) -> lib::VolumeFacts {
    lib::VolumeFacts { control: v.control, percent: v.percent, muted: v.muted }
}

impl DevicesAdapter {
    /// `api` is what the pages read and switch (`LocalHardware` over the environment, made by the caller, or a fake).
    pub(crate) fn new(env: DeviceEnv, api: Arc<dyn Hardware>, mac: hw::mac::MacEnv) -> DevicesAdapter {
        DevicesAdapter { st: Arc::new(Mutex::new(State { env, api, mac, core: None })) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn api(&self) -> Arc<dyn Hardware> {
        self.lock().api.clone()
    }

    pub(crate) fn set_core(&self, core: Arc<dyn Core>) {
        self.lock().core = Some(core);
    }

    pub(crate) fn core(&self) -> Option<Arc<dyn Core>> {
        self.lock().core.clone()
    }

    pub(crate) fn set_hardware(&self, api: Arc<dyn Hardware>) {
        self.lock().api = api;
    }

    pub(crate) fn set_mac(&self, mac: hw::mac::MacEnv) {
        self.lock().mac = mac;
    }

    /// The six ports of the library pane, all over this adapter.
    pub(crate) fn ports(&self) -> lib::Ports {
        let me = Arc::new(self.clone());
        lib::Ports { network: me.clone(), mac: me.clone(), display: me.clone(), sound: me.clone(), bluetooth: me.clone(), broker: me }
    }
}

impl lib::NetworkPort for DevicesAdapter {
    /// F-SDK-9976a: the hardware facts as the core serves them.
    fn served(&self) -> bool {
        self.api().served()
    }
    fn links(&self) -> Vec<lib::NetLink> {
        self.api().links().into_iter().map(|l| lib::NetLink { name: l.name, kind: net_kind(l.kind), up: l.up, carrier: l.carrier, mac: l.mac, speed: l.speed }).collect()
    }
    fn ipv4(&self) -> Vec<(String, String)> {
        self.api().ipv4()
    }
    fn radios(&self) -> Vec<lib::Radio> {
        self.api().rfkill().into_iter().map(|k| lib::Radio { id: k.id, kind: k.kind, soft: k.soft, hard: k.hard }).collect()
    }
    fn wifi_without_driver(&self) -> Option<String> {
        self.api().broadcom_wifi_without_driver().then(|| hw::BROADCOM_NO_DRIVER_TEXT.to_string())
    }
    fn set_link(&self, name: &str, up: bool) -> Result<(), String> {
        self.api().set_link(name, up)
    }
    fn set_radio_blocked(&self, id: &str, blocked: bool) -> Result<(), String> {
        self.api().set_rfkill(id, blocked)
    }
    fn dhcp(&self, name: &str) -> Result<(), String> {
        self.api().dhcp(name)
    }
}

impl lib::MacPort for DevicesAdapter {
    fn served(&self) -> bool {
        self.api().served()
    }
    fn rows(&self) -> Vec<lib::MacRow> {
        let (api, cfg) = {
            let s = self.lock();
            (s.api.clone(), s.mac.config())
        };
        api.mac_infos(&cfg)
            .into_iter()
            .map(|i| lib::MacRow {
                iface: i.iface,
                kind: net_kind(i.kind),
                permanent: i.permanent,
                current: i.current,
                locally_administered: i.locally_administered,
                private: i.private,
                mode: match i.mode {
                    hw::mac::MacMode::Off => lib::MacChoice::Off,
                    hw::mac::MacMode::PerNetwork => lib::MacChoice::PerNetwork,
                    hw::mac::MacMode::Random => lib::MacChoice::Random,
                },
            })
            .collect()
    }

    /// Give the adapter its private address (when the setting calls for one) before it is switched on. A failure is said, never fatal: the
    /// adapter then keeps its hardware address.
    fn private_address_note(&self, name: &str) -> String {
        let (api, mac) = {
            let s = self.lock();
            (s.api.clone(), s.mac.clone())
        };
        if mac.host_managed {
            return String::new();
        }
        let cfg = mac.config();
        let kind = api.links().into_iter().find(|l| l.name == name).map(|l| l.kind);
        let Some(kind) = kind else { return String::new() };
        let ssid = if kind == LinkKind::Wifi { mac.preferred_ssid() } else { None };
        if !cfg.mode_for(kind, name, ssid.as_deref()).is_private() {
            return String::new();
        }
        match mac.apply_now(name, ssid.as_deref(), true) {
            Ok(m) => format!(" {m}"),
            Err(e) => format!(" Private MAC address not applied ({e}); the hardware address is used."),
        }
    }
}

impl lib::DisplayPort for DevicesAdapter {
    /// F-SDK-9976b: the outputs and backlights come from the hardware facts as the core serves them.
    fn served(&self) -> bool {
        self.api().served()
    }
    fn screen(&self) -> lib::ScreenFacts {
        let s = self.api().screen();
        lib::ScreenFacts {
            framebuffer: s.framebuffer,
            outputs: s.outputs.into_iter().map(|o| lib::OutputFacts { name: o.name, connected: o.connected, modes: o.modes }).collect(),
            backlights: s.backlights.iter().map(|b| lib::BacklightFacts { name: b.name.clone(), percent: b.percent() }).collect(),
        }
    }
    fn driven(&self) -> lib::DrivenFacts {
        let st = crate::display::outputs::hub().status();
        let kms = if st.kms { st.outputs.iter().filter(|o| o.connected).filter_map(|o| o.current.map(|c| (o.name.clone(), c))).collect() } else { Vec::new() };
        lib::DrivenFacts { driven: crate::display::driven(), kms }
    }
    fn set_brightness(&self, name: &str, percent: u32) -> Result<(), String> {
        self.api().set_brightness(name, percent)
    }
    fn look_again(&self) -> String {
        let sys = self.lock().env.roots.sys.clone();
        crate::display::look_again(&sys.join("class/drm"))
    }
}

impl lib::SoundPort for DevicesAdapter {
    /// F-SDK-9976a: the cards come from the hardware facts and the outputs from the core's sound facet (over the UI socket the second is a call that may not be answered).
    fn served(&self) -> bool {
        let (api, core) = {
            let s = self.lock();
            (s.api.clone(), s.core.clone())
        };
        api.served() && core.map(|c| c.sound().served()).unwrap_or(true)
    }
    fn is_real(&self) -> bool {
        self.lock().env.roots.proc_ == iyakki_core_api::device_types::devctl::Roots::real().proc_
    }
    fn cards(&self) -> Vec<lib::CardFacts> {
        self.api().cards().into_iter().map(|(c, v)| lib::CardFacts { index: c.index, name: c.name, long_name: c.long_name, volume: v.map(volume) }).collect()
    }
    fn state(&self) -> lib::SoundState {
        let (roots, core) = {
            let s = self.lock();
            (s.env.roots.clone(), s.core.clone())
        };
        let sound: &dyn iyakki_core_api::SoundControl = match &core {
            Some(c) => c.sound(),
            None => &iyakki_core_api::NoSound,
        };
        let route = match &core {
            Some(c) => c.audio_route_at(&roots.proc_, &roots.sys),
            None => Arc::new(iyakki_core_api::audioroute::NoAudioRoute),
        };
        let outputs = sound.outputs_via(&*route);
        let real = lib::SoundPort::is_real(self);
        let state = if real { sound.state() } else { Default::default() };
        let (mix_channels, starting, hw_ignored, busy) = if real {
            if state.active {
                (state.mix_channels, state.starting, state.hw_ignored, state.busy)
            } else {
                (None, None, None, None)
            }
        } else {
            (None, sound.card_starting_via(&*route).map(|_| iyakki_shared::audioout::STARTING_LINE.to_string()), None, None)
        };
        lib::SoundState { outputs, soft_card: state.softvol_card, mix_channels, starting, hw_ignored, busy }
    }
    fn cs8409_line(&self) -> Option<String> {
        self.api().cs8409_line()
    }
    fn mics(&self) -> (Vec<Mic>, T2Mic) {
        let proc_ = self.lock().env.roots.proc_.clone();
        (crate::agent().voicedesk_list_mics(&proc_), iyakki_shared::voicedesk::t2_mic(&proc_))
    }
    fn mixer(&self) -> Option<lib::MixerFacts> {
        let core = self.core()?;
        core.mixer().stats().map(|s| lib::MixerFacts { sink_open: s.sink_open, detail: s.detail, last_error: s.last_error })
    }
    fn bluetooth_sound(&self) -> lib::BtSound {
        let v = crate::agent().sound_probe().bluetooth_sound_view();
        lib::BtSound { active: v.active, line: v.line, sinks: v.sinks }
    }
    fn web_mix_status(&self, web_mix: bool, mixer: bool) -> String {
        crate::agent().sound_probe().web_mix_status_text(web_mix, mixer, crate::agent().webmix_tap_state()).to_string()
    }
    fn change_volume(&self, card: u32, delta: Option<i32>) -> Result<lib::VolumeFacts, String> {
        self.api().change_volume(card, delta).map(volume)
    }
    fn set_volume(&self, card: u32, percent: u32) -> Result<lib::VolumeFacts, String> {
        self.api().set_volume(card, percent).map(volume)
    }
}

impl lib::BluetoothPort for DevicesAdapter {
    fn needs_firmware(&self) -> bool {
        self.api().bluetooth().needs_firmware
    }
}

impl lib::BrokerPort for DevicesAdapter {
    fn request_class(&self, class: &str, who: &str) {
        let _ = self.api().request_class(class, who);
    }
}

// ---- one pane for the Settings areas ---------------------------------------------------------------------------------------------------

/// The one Devices pane of a Settings host (F-SDK-642). Display and Sound ask the machine through this very object, so a look at the hardware
/// (the sound cards, the backlight, the screens) is taken once and shared, and a change one area makes (the person's sound choice, a switch
/// of the hardware) is seen by the other on its next read. Cloning shares the pane. The pane is made on first use, so a host that never draws
/// these pages never looks at the machine.
#[derive(Clone)]
pub(crate) struct SharedDevices {
    core: Option<Arc<dyn Core>>,
    pane: Rc<RefCell<Option<crate::apps::devices::DevicesPane>>>,
    born: Instant,
}

impl SharedDevices {
    /// The shared pane of the real machine, asking the mixer through `core`.
    pub(crate) fn new(core: Arc<dyn Core>) -> SharedDevices {
        SharedDevices { core: Some(core), pane: Rc::new(RefCell::new(None)), born: Instant::now() }
    }

    /// A shared pane over a pane the caller made (a test hands one over a made-up machine).
    #[cfg(test)]
    pub(crate) fn over(pane: crate::apps::devices::DevicesPane) -> SharedDevices {
        SharedDevices { core: None, pane: Rc::new(RefCell::new(Some(pane))), born: Instant::now() }
    }

    /// Run `f` on the pane (made now when nobody has asked yet).
    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut crate::apps::devices::DevicesPane) -> R) -> R {
        let mut slot = self.pane.borrow_mut();
        let pane = slot.get_or_insert_with(|| {
            let mut p = crate::apps::devices::DevicesPane::new(DeviceEnv::real());
            if let Some(c) = &self.core {
                p.set_core(c.clone());
            }
            p
        });
        f(pane)
    }

    /// The beat the pane counts its refresh in (one count for every area that asks).
    pub(crate) fn tick(&self) -> u64 {
        (self.born.elapsed().as_millis() / 33) as u64
    }

    /// Is `other` the very same pane (not a second one made like it)?
    #[cfg(test)]
    pub(crate) fn is_same_as(&self, other: &SharedDevices) -> bool {
        Rc::ptr_eq(&self.pane, &other.pane)
    }
}
