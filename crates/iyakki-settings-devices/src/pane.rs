//! The Devices pane: what Settings -> Network, Display and Sound list and what a key on a row does, over the six ports.

use std::collections::BTreeSet;

use crate::ports::Ports;
use crate::rows::{display_rows, network_rows, screen_in_use, sound_rows, Facts, Live};
use crate::types::*;

/// Seconds between looks at the hardware while a page is open, in ticks (30 per second).
const REFRESH_TICKS: u64 = 60;

pub struct DevicesPane {
    ports: Ports,
    snap: Option<Facts>,
    /// Hardware classes already asked for from the lazy device broker (once per pane).
    asked: BTreeSet<&'static str>,
    at: u64,
    /// The desktop window on someone else's computer: the host operating system owns the addresses.
    host_managed: bool,
    /// Settings -> Sound (output choice, IYAKKI's volume), given by the Settings app.
    sound: iyakki_shared::audioout::SoundSettings,
    /// The microphone the person chose (`VoiceSettings::mic`; empty: Automatic).
    mic_choice: String,
    /// The Advanced rows of the Sound page are shown.
    advanced: bool,
    /// An app the shell should open next (Bluetooth firmware -> Store, Setup): taken by [`DevicesPane::take_request`].
    request: Option<(String, String)>,
}

impl DevicesPane {
    pub fn new(ports: Ports) -> DevicesPane {
        DevicesPane { ports, snap: None, asked: Default::default(), at: 0, host_managed: false, sound: Default::default(), mic_choice: String::new(), advanced: false, request: None }
    }

    /// The microphone the person chose, so the Sound page can show it (the page tells the pane before drawing).
    pub fn set_mic_choice(&mut self, id: String) {
        self.mic_choice = id;
    }

    /// What Settings -> Sound says now (the rows show the choice and the volume).
    pub fn set_sound(&mut self, sound: iyakki_shared::audioout::SoundSettings) {
        self.sound = sound;
    }

    /// Show or hide the Advanced rows of the Sound page; the new state.
    pub fn toggle_advanced(&mut self) -> bool {
        self.advanced = !self.advanced;
        self.advanced
    }

    /// Does the page look at this computer's own sound cards (not a made-up tree)?
    pub fn real_sound(&self) -> bool {
        self.ports.sound.is_real()
    }

    /// The sound outputs seen at the last look.
    pub fn outputs(&mut self, tick: u64) -> Vec<iyakki_shared::audioout::Output> {
        self.snap(tick).sound.outputs.clone()
    }

    /// The desktop window on someone else's computer: the host operating system owns the addresses.
    pub fn set_host_managed(&mut self, on: bool) {
        if self.host_managed != on {
            self.host_managed = on;
            self.invalidate();
        }
    }

    pub fn host_managed(&self) -> bool {
        self.host_managed
    }

    /// Look at the hardware again on the next [`rows`](Self::rows).
    pub fn invalidate(&mut self) {
        self.snap = None;
    }

    fn refresh(&mut self, tick: u64) {
        let p = &self.ports;
        let cards = p.sound.cards();
        let mac = p.mac.rows();
        let sound = p.sound.state();
        // first use of Bluetooth and sound: the core's lazy device broker loads their drivers now (a no-op unless `iyakki.lazydrivers=1`)
        for (class, who) in [("bluetooth", "settings"), ("audio", "core")] {
            if self.asked.insert(class) {
                p.broker.request_class(class, who);
            }
        }
        let needs_firmware = p.bluetooth.needs_firmware();
        let cs8409 = p.sound.cs8409_line();
        let (mics, mic_t2) = p.sound.mics();
        self.snap = Some(Facts { links: p.network.links(), ips: p.network.ipv4(), radios: p.network.radios(), bcm_nodriver: p.network.wifi_without_driver(), screen: p.display.screen(), cards, sound, mac, needs_firmware, cs8409, mics, mic_t2, net_unserved: !(p.network.served() && p.mac.served()), sound_unserved: !p.sound.served(), display_unserved: !p.display.served() });
        self.at = tick;
    }

    /// Read (or refresh) the hardware snapshot now, so the page's buttons, which depend on it (Firmware, Load driver), are measured
    /// from the same state the rows are drawn from, even on the first frame.
    pub fn prime(&mut self, tick: u64) {
        let _ = self.snap(tick);
    }

    fn snap(&mut self, tick: u64) -> &Facts {
        if self.snap.is_none() || tick.saturating_sub(self.at) >= REFRESH_TICKS {
            self.refresh(tick);
        }
        self.snap.as_ref().expect("just refreshed")
    }

    pub fn rows(&mut self, tab: DevTab, tick: u64) -> Vec<DevRow> {
        let host = self.host_managed;
        let sound = self.sound.clone();
        let mic_choice = self.mic_choice.clone();
        let advanced = self.advanced;
        let live = (tab == DevTab::Sound).then(|| {
            let p = &self.ports.sound;
            Live { mixer: p.mixer(), bt: p.bluetooth_sound(), web_status: String::new() }
        });
        let driven = (tab == DevTab::Display).then(|| self.ports.display.driven());
        let web_status = (tab == DevTab::Sound).then(|| self.ports.sound.web_mix_status(sound.web_mix, sound.mixer));
        let s = self.snap(tick);
        match tab {
            DevTab::Network => network_rows(s, host),
            DevTab::Display => {
                let d = driven.unwrap_or_default();
                display_rows(s, &screen_in_use(s.screen.framebuffer.as_deref(), d.driven, &d.kms))
            }
            DevTab::Sound => {
                let mut live = live.expect("sound tab");
                live.web_status = web_status.unwrap_or_default();
                sound_rows(s, &sound, advanced, &mic_choice, &live)
            }
        }
    }

    /// A key on the selected row. `None` when the key means nothing on this page.
    pub fn act(&mut self, tab: DevTab, sel: usize, key: &Press, tick: u64) -> Option<Done> {
        let rows = self.rows(tab, tick);
        let row = rows.get(sel)?.clone();
        let toggle = matches!(key, Press::Enter | Press::Char('e' | ' '));
        let up = matches!(key, Press::Char('+' | '='));
        let down = matches!(key, Press::Char('-'));
        let done = match (&row.target, tab) {
            (Target::Nothing, _) => Some(Done { result: Err(format!("{}: nothing to switch here.", row.title)), audit: String::new() }).filter(|_| toggle || up || down),
            (Target::LookAgain, _) if toggle => Some(self.look_again()),
            (Target::Ethernet(name), _) if toggle => Some(self.toggle_link(name, &row)),
            (Target::Wifi(name, ids), _) if toggle => Some(self.toggle_wifi(name, ids, &row)),
            (Target::Radio(ids), _) if toggle => Some(self.toggle_radio(ids, &row)),
            (Target::Backlight(name), _) if up || down => {
                let cur = self.snap.as_ref().and_then(|s| s.screen.backlights.iter().find(|b| &b.name == name).map(|b| b.percent)).unwrap_or(50);
                let want = if up { (cur + 10).min(100) } else { cur.saturating_sub(10).max(5) };
                Some(match self.ports.display.set_brightness(name, want) {
                    Ok(()) => Done { result: Ok(format!("Brightness {want}%.")), audit: format!("brightness {name} {want}") },
                    Err(e) => Done { result: Err(e), audit: String::new() },
                })
            }
            (Target::Card(i), _) if up || down || matches!(key, Press::Char('m')) => {
                let delta = if up { Some(5) } else if down { Some(-5) } else { None };
                Some(match self.ports.sound.change_volume(*i, delta) {
                    Ok(v) => Done { result: Ok(if v.muted { "Muted.".to_string() } else { format!("Volume {}%.", v.percent) }), audit: format!("volume card{i}") },
                    Err(e) => Done { result: Err(e), audit: String::new() },
                })
            }
            _ => None,
        };
        if done.is_some() {
            self.invalidate();
        }
        done
    }

    /// Set a slider row to an exact value (a click on its track).
    pub fn set_value(&mut self, tab: DevTab, sel: usize, value: i64, tick: u64) -> Option<Done> {
        let rows = self.rows(tab, tick);
        let row = rows.get(sel)?.clone();
        let slider = row.slider?;
        let v = value.clamp(slider.min, slider.max);
        let done = match &row.target {
            Target::Backlight(name) => match self.ports.display.set_brightness(name, v as u32) {
                Ok(()) => Done { result: Ok(format!("Brightness {v}%.")), audit: format!("brightness {name} {v}") },
                Err(e) => Done { result: Err(e), audit: String::new() },
            },
            Target::Card(i) => match self.ports.sound.set_volume(*i, v as u32) {
                Ok(vol) => Done { result: Ok(if vol.muted { "Muted.".to_string() } else { format!("Volume {}%.", vol.percent) }), audit: format!("volume card{i}") },
                Err(e) => Done { result: Err(e), audit: String::new() },
            },
            _ => return None,
        };
        self.invalidate();
        Some(done)
    }

    fn toggle_link(&mut self, name: &str, row: &DevRow) -> Done {
        let on = row.chips.iter().any(|c| c.0 == "ON");
        let n = &self.ports.network;
        // switching on is a new connection: the private address (if chosen) is set while the link is still down
        let note = if on { String::new() } else { self.private_address_note(name) };
        let r = if on { n.set_link(name, false) } else { n.set_link(name, true).and_then(|_| n.dhcp(name)) };
        match r {
            Ok(()) => Done { result: Ok(format!("Ethernet {name} turned {}.{note}", if on { "off" } else { "on" })), audit: format!("ethernet {name} {}", if on { "off" } else { "on" }) },
            Err(e) => Done { result: Err(e), audit: String::new() },
        }
    }

    fn toggle_wifi(&mut self, name: &str, ids: &[String], row: &DevRow) -> Done {
        let on = row.chips.iter().any(|c| c.0 == "ON");
        let mut note = String::new();
        let res = (|| -> Result<(), String> {
            let n = &self.ports.network;
            if on {
                n.set_link(name, false)?;
                ids.iter().try_for_each(|id| n.set_radio_blocked(id, true))
            } else {
                ids.iter().try_for_each(|id| n.set_radio_blocked(id, false))?;
                note = self.private_address_note(name);
                n.set_link(name, true)?;
                n.dhcp(name)
            }
        })();
        match res {
            Ok(()) => Done { result: Ok(format!("WiFi {name} turned {}.{note}", if on { "off" } else { "on" })), audit: format!("wifi {name} {}", if on { "off" } else { "on" }) },
            Err(e) => Done { result: Err(e), audit: String::new() },
        }
    }

    /// Give the adapter its private address (when the setting calls for one) before it is switched on; nothing on a host-managed machine.
    fn private_address_note(&self, name: &str) -> String {
        if self.host_managed {
            return String::new();
        }
        self.ports.mac.private_address_note(name)
    }

    /// The controller is listed but needs firmware (as of the last look): Settings shows the "Get firmware" button first.
    pub fn bt_needs_firmware(&self) -> bool {
        self.snap.as_ref().is_some_and(|s| s.needs_firmware)
    }

    /// Ask the shell to open another app next (Settings -> Storage opens DISKS).
    pub fn ask_open(&mut self, app: &str) {
        self.request = Some((app.into(), String::new()));
    }

    /// [`ask_open`](Self::ask_open) with the thing to open in it (Settings' "Share diagnostics" opens DOCTOR with its preview).
    pub fn ask_open_item(&mut self, app: &str, item: &str) {
        self.request = Some((app.into(), item.into()));
    }

    /// The app the shell should open next, once (the Bluetooth firmware row leads to Store -> Setup).
    pub fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    /// Ask the shell to open app `app` with `arg` (the Network page's sign-in page goes to the Browser).
    pub fn ask_shell(&mut self, app: &str, arg: String) {
        self.request = Some((app.to_string(), arg));
    }

    /// "Look again": the kernel reads every connected display again, a few times in the background; when its mode list becomes right the
    /// screen is drawn again at the best mode.
    fn look_again(&mut self) -> Done {
        let line = self.ports.display.look_again();
        self.snap = None; // the next look reads the modes again
        Done { result: Ok(format!("Looking at the displays again: {line}. A display that now offers a bigger size is used within a few seconds.")), audit: "display look again".into() }
    }

    fn toggle_radio(&mut self, ids: &[String], row: &DevRow) -> Done {
        let on = row.chips.iter().any(|c| c.0 == "ON");
        match ids.iter().try_for_each(|id| self.ports.network.set_radio_blocked(id, on)) {
            Ok(()) => Done { result: Ok(format!("{} turned {}.", row.title, if on { "off" } else { "on" })), audit: format!("radio {} {}", ids.join(","), if on { "off" } else { "on" }) },
            Err(e) => Done { result: Err(e), audit: String::new() },
        }
    }
}
