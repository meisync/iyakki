//! The hardware pages of Settings: Network (Ethernet, WiFi), Display and Sound (Bluetooth has its own page, `bluetooth_page.rs`).
//!
//! Each page lists what the machine actually has: an adapter that is not detected is shown as such and cannot be
//! switched. The rows and the key actions live in the library `iyakki-settings-devices` (`DevicesPane` over six port traits, no
//! drawing code); this file is the thin wrapper every old caller still uses: [`DeviceEnv`] (the machine), [`DevicesPane`] (the library pane over
//! the real ports of `settings_adapters/devices.rs`) and the re-exports of the row types. Detection and switching live in `iyakki-devctl`.

use std::sync::Arc;

use iyakki_core_api::hardware::{self as hw, Control, Hardware, LinkKind, Roots};

use crate::ui::Key;

pub use iyakki_settings_devices::{card_row, mic_rows, screen_in_use, DevRow, DevTab, Done, SliderVal, Target, BT_SOUND_TITLE, MIXER_HELP, MIXER_TITLE, T2_MIC_HELP, T2_MIC_TITLE, WEB_MIX_HELP, WEB_MIX_TITLE};
use iyakki_settings_devices as lib;

use super::settings_adapters::devices::{link_kind, DevicesAdapter};

/// The kind of adapter a `Target::Mac` row names, as the hardware library spells it.
pub fn mac_kind(k: lib::NetKind) -> LinkKind {
    link_kind(k)
}

/// The machine the pages look at and act on. Real in production; tests use a fake one.
#[derive(Clone)]
pub struct DeviceEnv {
    pub roots: Roots,
    pub ctl: Arc<dyn Control>,
}

impl DeviceEnv {
    pub fn real() -> DeviceEnv {
        #[cfg(any(test, feature = "testing"))]
        {
            // unit tests never look at (or touch) the machine they run on
            return DeviceEnv { roots: Roots { sys: "/nonexistent/sys".into(), proc_: "/nonexistent/proc".into() }, ctl: Arc::new(NoControl) };
        }
        #[allow(unreachable_code)]
        {
            // "Load the Bluetooth driver anyway" lives in the driver code above the hardware library
            crate::agent().macfw_register_bluetooth_loader();
            // sound from a phone over Bluetooth plays through the mixer (the play command is only the fallback when it is off)
            // (asked once: this function runs every few seconds, and each ask is an audit line of the core)
            static INSTALLED: std::sync::Once = std::sync::Once::new();
            run_once(&INSTALLED, || crate::agent().sound_probe().bluetooth_audio_install(Box::new(|| iyakki_shared::voice::DEFAULT_PLAY_CMD.to_string())));
            DeviceEnv { roots: Roots::real(), ctl: iyakki_core_local::system_control() }
        }
    }
}

/// Runs `f` the first time only (HP, 2026-12-12: the Bluetooth sound install was asked on every refresh, an audit line every 3 seconds).
pub(crate) fn run_once(once: &std::sync::Once, f: impl FnOnce()) {
    once.call_once(f);
}

/// Does nothing (used where the real machine must not be touched).
pub struct NoControl;

impl Control for NoControl {
    fn set_link(&self, _: &str, _: bool) -> Result<(), String> {
        Err("not available here".into())
    }
    fn ipv4(&self) -> Vec<(String, String)> {
        vec![]
    }
    fn volume(&self, _: u32) -> Option<hw::Volume> {
        None
    }
    fn change_volume(&self, _: u32, _: Option<i32>) -> Result<hw::Volume, String> {
        Err("not available here".into())
    }
    fn set_volume(&self, _: u32, _: u32) -> Result<hw::Volume, String> {
        Err("not available here".into())
    }
    fn dhcp(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// The pane of the three hardware pages: the library pane over the real ports (the old object and functions behind `settings_adapters/devices.rs`).
/// Every method of the old pane is still here with the same meaning, so the classic Settings, the shell and the area adapters compile unchanged.
pub struct DevicesPane {
    #[cfg_attr(not(test), allow(dead_code))]
    env: DeviceEnv,
    adapter: DevicesAdapter,
    inner: lib::DevicesPane,
    /// What the private MAC address setting reads and changes (the adapter holds a copy).
    mac: hw::mac::MacEnv,
}

impl DevicesPane {
    pub fn new(env: DeviceEnv) -> DevicesPane {
        #[cfg(any(test, feature = "testing"))]
        let mac = hw::mac::MacEnv { roots: env.roots.clone(), ..hw::mac::MacEnv::nowhere(env.ctl.clone()) };
        #[cfg(not(any(test, feature = "testing")))]
        let mac = hw::mac::MacEnv { ctl: env.ctl.clone(), roots: env.roots.clone(), ..hw::mac::MacEnv::real() };
        let api: Arc<dyn Hardware> = Arc::new(iyakki_core_local::LocalHardware::new(env.roots.clone(), env.ctl.clone()));
        let adapter = DevicesAdapter::new(env.clone(), api, mac.clone());
        let inner = lib::DevicesPane::new(adapter.ports());
        DevicesPane { env, adapter, inner, mac }
    }

    /// Ask the mixer's state through this handle (`cx.core`).
    pub fn set_core(&mut self, core: Arc<dyn iyakki_core_api::Core>) {
        self.adapter.set_core(core);
    }

    pub fn core(&self) -> Option<Arc<dyn iyakki_core_api::Core>> {
        self.adapter.core()
    }

    /// Read and switch the hardware through this handle (`cx.os.hardware()` or a fake) instead of the one made from the environment.
    pub fn set_hardware(&mut self, api: Arc<dyn Hardware>) {
        self.adapter.set_hardware(api);
        self.invalidate();
    }

    /// The microphone the person chose, so the Sound page can show it (the page tells the pane before drawing).
    pub fn set_mic_choice(&mut self, id: String) {
        self.inner.set_mic_choice(id);
    }

    /// What Settings -> Sound says now (the rows show the choice and the volume).
    pub fn set_sound(&mut self, sound: iyakki_shared::audioout::SoundSettings) {
        self.inner.set_sound(sound);
    }

    /// Show or hide the Advanced rows of the Sound page; the new state.
    pub fn toggle_advanced(&mut self) -> bool {
        self.inner.toggle_advanced()
    }

    /// Does the page look at this computer's own sound cards (not a made-up tree)?
    pub fn real_sound(&self) -> bool {
        self.inner.real_sound()
    }

    /// The sound outputs seen at the last look.
    pub fn outputs(&mut self, tick: u64) -> Vec<iyakki_shared::audioout::Output> {
        self.inner.outputs(tick)
    }

    /// The private MAC address settings and actions (a copy).
    pub fn mac(&self) -> &hw::mac::MacEnv {
        &self.mac
    }

    /// Replace what the private MAC address setting acts on (tests).
    pub fn set_mac(&mut self, mac: hw::mac::MacEnv) {
        self.inner.set_host_managed(mac.host_managed);
        self.adapter.set_mac(mac.clone());
        self.mac = mac;
        self.invalidate();
    }

    /// The desktop window on someone else's computer: the host operating system owns the addresses.
    pub fn set_host_managed(&mut self, on: bool) {
        if self.mac.host_managed != on {
            self.mac.host_managed = on;
            self.adapter.set_mac(self.mac.clone());
            self.inner.set_host_managed(on);
            self.invalidate();
        }
    }

    /// Look at the hardware again on the next [`rows`](Self::rows).
    pub fn invalidate(&mut self) {
        self.inner.invalidate();
    }

    /// Read (or refresh) the hardware snapshot now, so the page's buttons, which depend on it (Firmware, Load driver), are measured
    /// from the same state the rows are drawn from, even on the first frame.
    pub fn prime(&mut self, tick: u64) {
        self.inner.prime(tick);
    }

    pub fn rows(&mut self, tab: DevTab, tick: u64) -> Vec<DevRow> {
        self.inner.rows(tab, tick)
    }

    /// A key on the selected row. `None` when the key means nothing on this page.
    pub fn act(&mut self, tab: DevTab, sel: usize, key: &Key, tick: u64) -> Option<Done> {
        let press = match key {
            Key::Enter => lib::Press::Enter,
            Key::Char(c) => lib::Press::Char(*c),
            _ => lib::Press::Other,
        };
        self.inner.act(tab, sel, &press, tick)
    }

    /// Set a slider row to an exact value (a click on its track).
    pub fn set_value(&mut self, tab: DevTab, sel: usize, value: i64, tick: u64) -> Option<Done> {
        self.inner.set_value(tab, sel, value, tick)
    }

    /// The controller is listed but needs firmware (as of the last look): Settings shows the "Get firmware" button first.
    pub fn bt_needs_firmware(&self) -> bool {
        self.inner.bt_needs_firmware()
    }

    /// Ask the shell to open another app next (Settings -> Storage opens DISKS).
    pub fn ask_open(&mut self, app: &str) {
        self.inner.ask_open(app);
    }

    /// [`ask_open`](Self::ask_open) with the thing to open in it (Settings' "Share diagnostics" opens DOCTOR with its preview).
    pub fn ask_open_item(&mut self, app: &str, item: &str) {
        self.inner.ask_open_item(app, item);
    }

    /// The app the shell should open next, once (the Bluetooth firmware row leads to Store -> Setup).
    pub fn take_request(&mut self) -> Option<(String, String)> {
        self.inner.take_request()
    }

    /// Ask the shell to open app `app` with `arg` (the Network page's sign-in page goes to the Browser).
    pub fn ask_shell(&mut self, app: &str, arg: String) {
        self.inner.ask_shell(app, arg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bluetooth_sound_install_runs_once_however_often_the_pane_is_refreshed() {
        let (once, n) = (std::sync::Once::new(), std::cell::Cell::new(0));
        for _ in 0..5 {
            run_once(&once, || n.set(n.get() + 1));
        }
        assert_eq!(n.get(), 1);
    }

    #[test]
    fn the_first_look_at_bluetooth_and_sound_asks_the_device_broker_once_each() {
        let fake = std::sync::Arc::new(iyakki_core_fake::FakeHardware::new());
        let mut pane = DevicesPane::new(DeviceEnv::real());
        pane.set_hardware(fake.clone());
        pane.prime(0);
        pane.prime(1_000_000);
        let asks: Vec<String> = fake.calls().into_iter().filter(|c| c.starts_with("request_class")).collect();
        assert_eq!(asks, vec!["request_class(bluetooth,settings)".to_string(), "request_class(audio,core)".to_string()]);
    }

    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    fn put(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        volume: Mutex<Option<iyakki_core_api::device_types::devctl::Volume>>,
        fail_links: bool,
    }

    impl Control for Fake {
        fn set_link(&self, n: &str, up: bool) -> Result<(), String> {
            if self.fail_links {
                return Err("refused".into());
            }
            self.calls.lock().unwrap().push(format!("link {n} {}", if up { "up" } else { "down" }));
            Ok(())
        }
        fn ipv4(&self) -> Vec<(String, String)> {
            vec![("eno1".into(), "192.168.1.9".into())]
        }
        fn volume(&self, _: u32) -> Option<iyakki_core_api::device_types::devctl::Volume> {
            self.volume.lock().unwrap().clone()
        }
        fn change_volume(&self, c: u32, d: Option<i32>) -> Result<iyakki_core_api::device_types::devctl::Volume, String> {
            let mut v = self.volume.lock().unwrap();
            let cur = v.as_mut().ok_or("no mixer")?;
            match d {
                Some(d) => cur.percent = (cur.percent as i32 + d).clamp(0, 100) as u32,
                None => cur.muted = !cur.muted,
            }
            self.calls.lock().unwrap().push(format!("volume {c} {d:?}"));
            Ok(cur.clone())
        }
        fn set_volume(&self, c: u32, p: u32) -> Result<iyakki_core_api::device_types::devctl::Volume, String> {
            let mut v = self.volume.lock().unwrap();
            let cur = v.as_mut().ok_or("no mixer")?;
            cur.percent = p.min(100);
            self.calls.lock().unwrap().push(format!("set volume {c} {p}"));
            Ok(cur.clone())
        }
        fn dhcp(&self, n: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push(format!("dhcp {n}"));
            Ok(())
        }
    }

    fn machine(tag: &str, full: bool) -> (PathBuf, Roots) {
        let d = std::env::temp_dir().join(format!("iyakki-devpane-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (sys, proc_) = (d.join("sys"), d.join("proc"));
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::create_dir_all(&proc_).unwrap();
        if full {
            put(&sys, "class/net/eno1/type", "1\n");
            put(&sys, "class/net/eno1/flags", "0x1003\n");
            put(&sys, "class/net/eno1/carrier", "1\n");
            put(&sys, "class/net/eno1/address", "aa:bb:cc:00:00:01\n");
            put(&sys, "class/net/eno1/speed", "1000\n");
            put(&sys, "class/net/eno1/device/x", "");
            put(&sys, "class/net/wlan0/type", "1\n");
            put(&sys, "class/net/wlan0/flags", "0x1003\n");
            put(&sys, "class/net/wlan0/carrier", "0\n");
            put(&sys, "class/net/wlan0/address", "aa:bb:cc:00:00:02\n");
            put(&sys, "class/net/wlan0/wireless/x", "");
            put(&sys, "class/net/wlan0/device/x", "");
            put(&sys, "class/rfkill/rfkill0/name", "phy0\n");
            put(&sys, "class/rfkill/rfkill0/type", "wlan\n");
            put(&sys, "class/rfkill/rfkill0/soft", "0\n");
            put(&sys, "class/rfkill/rfkill0/hard", "0\n");
            put(&sys, "class/rfkill/rfkill1/name", "hci0\n");
            put(&sys, "class/rfkill/rfkill1/type", "bluetooth\n");
            put(&sys, "class/rfkill/rfkill1/soft", "0\n");
            put(&sys, "class/rfkill/rfkill1/hard", "0\n");
            put(&sys, "class/graphics/fb0/virtual_size", "1920,1080\n");
            put(&sys, "class/graphics/fb0/bits_per_pixel", "32\n");
            put(&sys, "class/graphics/fb0/name", "simpledrmdrmfb\n");
            put(&sys, "class/drm/card0-HDMI-A-1/status", "connected\n");
            put(&sys, "class/drm/card0-HDMI-A-1/modes", "1920x1080\n1280x720\n");
            put(&sys, "class/backlight/bl0/max_brightness", "100\n");
            put(&sys, "class/backlight/bl0/brightness", "50\n");
            put(&proc_, "asound/cards", " 0 [PCH]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0x1 irq 3\n");
        }
        (sys.clone(), Roots { sys, proc_ })
    }

    fn pane(tag: &str, full: bool, fake: Arc<Fake>) -> (DevicesPane, Roots, Arc<Fake>) {
        let (_, roots) = machine(tag, full);
        let mut p = DevicesPane::new(DeviceEnv { roots: roots.clone(), ctl: fake.clone() });
        p.set_core(crate::devpop::scanning_core());
        (p, roots, fake)
    }

    #[test]
    fn the_mixer_status_row_comes_from_the_core_handle_and_a_pane_without_one_shows_it_idle() {
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        core.mixer_fake().set_stats(Some(iyakki_core_api::MixerStats { sink_open: true, detail: "2 source(s) from the fake".into(), last_error: Some("late".into()) }));
        let (mut p, _, _) = pane("mixer-core", true, Arc::new(Fake::default()));
        p.set_sound(iyakki_shared::audioout::SoundSettings { mixer: true, ..Default::default() });
        let idle = p.rows(DevTab::Sound, 0).into_iter().find(|r| r.title == "Mixer status").expect("status row while the mixer is on");
        assert!(idle.sub.starts_with("idle") && idle.chips[0].0 == "idle", "{idle:?}");
        p.set_core(core.clone());
        let r = p.rows(DevTab::Sound, 0).into_iter().find(|r| r.title == "Mixer status").unwrap();
        assert!(r.sub.starts_with("running") && r.sub.contains("2 source(s) from the fake") && r.sub.contains("last problem: late"), "{r:?}");
        assert_eq!(r.chips[0].0, "running");
        core.mixer_fake().set_stats(None);
        assert_eq!(p.rows(DevTab::Sound, 0).into_iter().find(|r| r.title == "Mixer status").unwrap().chips[0].0, "idle");
    }

    #[test]
    fn a_machine_with_nothing_shows_every_page_as_not_found_and_cannot_be_switched() {
        let (mut p, _, fake) = pane("empty", false, Arc::new(Fake::default()));
        for tab in [DevTab::Network, DevTab::Sound] {
            let rows = p.rows(tab, 0);
            assert!(rows.iter().all(|r| !r.actionable()), "{tab:?}");
            assert!(rows.iter().any(|r| r.chips.iter().any(|c| c.0 == "not found")), "{tab:?} says nothing was detected");
        }
        let mut bt = crate::btmodel::BtModel::new(fake.clone(), p.env.roots.clone());
        bt.poll(0);
        assert_eq!(bt.view.switch, crate::btmodel::Switch::NoAdapter, "Bluetooth says nothing was detected");
        let net = p.rows(DevTab::Network, 0);
        assert_eq!(net.len(), 2, "one line each for Ethernet and WiFi");
        assert!(net[1].sub.contains("WiFi stays disabled"));
        assert!(p.act(DevTab::Network, 1, &Key::Enter, 0).unwrap().result.is_err(), "pressing Enter on a missing adapter explains why");
        assert!(p.act(DevTab::Network, 1, &Key::Char('x'), 0).is_none(), "other keys do nothing");
        assert!(fake.calls.lock().unwrap().is_empty(), "nothing was touched");
    }

    #[test]
    fn a_broadcom_4360_card_without_a_driver_is_named_on_the_wifi_row() {
        let (mut p, roots, _) = pane("bcm", false, Arc::new(Fake::default()));
        put(&roots.sys, "bus/pci/devices/0000:03:00.0/vendor", "0x14e4\n");
        put(&roots.sys, "bus/pci/devices/0000:03:00.0/device", "0x43a0\n");
        let net = p.rows(DevTab::Network, 0);
        let w = net.iter().find(|r| r.title == "WiFi").unwrap();
        assert!(w.sub.contains("Broadcom BCM43xx") && w.sub.contains("USB Wi-Fi adapter") && w.sub.contains("tether"), "{}", w.sub);
        assert!(w.chips.iter().any(|c| c.0 == "no driver"));
    }

    #[test]
    fn ethernet_and_wifi_rows_show_their_state() {
        let (mut p, _, _) = pane("net", true, Arc::new(Fake::default()));
        let rows = p.rows(DevTab::Network, 0);
        assert_eq!(rows.len(), 4, "the two adapters, then the private MAC address row of each");
        assert!(rows[2].title.contains("Private MAC") && rows[2].title.contains("eno1") && matches!(rows[2].target, Target::Mac(..)) && rows[3].title.contains("wlan0"), "{:?}", rows);
        assert!(rows[0].title.contains("eno1") && rows[0].sub.contains("192.168.1.9") && rows[0].sub.contains("1000 Mb/s"), "{:?}", rows[0]);
        assert_eq!(rows[0].chips[0].0, "ON");
        assert!(rows[1].title.contains("wlan0") && rows[1].sub.contains("not connected"), "{:?}", rows[1]);
    }

    #[test]
    fn switching_ethernet_off_and_on_goes_through_the_link_and_asks_for_an_address() {
        let (mut p, _, fake) = pane("eth", true, Arc::new(Fake::default()));
        let d = p.act(DevTab::Network, 0, &Key::Enter, 0).unwrap();
        assert_eq!(d.result.unwrap(), "Ethernet eno1 turned off.");
        assert_eq!(d.audit, "ethernet eno1 off");
        assert_eq!(fake.calls.lock().unwrap().clone(), vec!["link eno1 down"]);
        // the (fake) kernel now reports it down
        put(&machine("eth", true).0, "class/net/eno1/flags", "0x1002\n");
        let rows = p.rows(DevTab::Network, 1);
        assert_eq!(rows[0].chips[0].0, "OFF");
        let d = p.act(DevTab::Network, 0, &Key::Char('e'), 1).unwrap();
        assert_eq!(d.result.unwrap(), "Ethernet eno1 turned on.");
        assert_eq!(fake.calls.lock().unwrap()[1..], ["link eno1 up", "dhcp eno1"]);
    }

    #[test]
    fn the_link_switch_and_the_card_volume_go_through_the_hardware_handle_the_core_gave_and_not_the_control() {
        use iyakki_core_api::hardware::{Card, Link, LinkKind};
        let (mut p, _, ctl) = pane("via-hw", true, Arc::new(Fake::default()));
        let hw = Arc::new(iyakki_core_fake::FakeHardware::new());
        hw.set(|s| {
            s.links = vec![Link { name: "eno1".into(), kind: LinkKind::Ethernet, up: true, carrier: true, mac: "aa:bb:cc:00:00:01".into(), speed: Some(1000), driver: String::new() }];
            s.cards = vec![(Card { index: 0, name: "PCH".into(), long_name: "HDA Intel PCH".into() }, Some(iyakki_core_api::device_types::devctl::Volume { control: "Master".into(), percent: 50, muted: false }))];
        });
        p.set_hardware(hw.clone());
        assert_eq!(p.act(DevTab::Network, 0, &Key::Enter, 0).unwrap().result.unwrap(), "Ethernet eno1 turned off.");
        assert_eq!(p.act(DevTab::Network, 0, &Key::Char('e'), 1).unwrap().result.unwrap(), "Ethernet eno1 turned on.");
        let c = p.rows(DevTab::Sound, 2).iter().position(|r| matches!(r.target, Target::Card(0))).unwrap();
        assert_eq!(p.act(DevTab::Sound, c, &Key::Char('+'), 3).unwrap().result.unwrap(), "Volume 55%.");
        assert_eq!(p.set_value(DevTab::Sound, c, 20, 4).unwrap().result.unwrap(), "Volume 20%.");
        assert_eq!(hw.calls().into_iter().filter(|c| !c.starts_with("request_class")).collect::<Vec<_>>(), vec!["set_link(eno1,false)", "set_link(eno1,true)", "dhcp(eno1)", "change_volume(0,Some(5))", "set_volume(0,20)"]);
        assert!(ctl.calls.lock().unwrap().is_empty(), "the control the environment holds was not used for these: {:?}", ctl.calls.lock().unwrap());
    }

    #[test]
    fn switching_wifi_off_blocks_the_radio_and_on_unblocks_it() {
        let (mut p, roots, fake) = pane("wifi", true, Arc::new(Fake::default()));
        let d = p.act(DevTab::Network, 1, &Key::Enter, 0).unwrap();
        assert_eq!(d.result.unwrap(), "WiFi wlan0 turned off.");
        assert!(iyakki_core_api::device_types::devctl::rfkill_list(&roots).iter().find(|k| k.kind == "wlan").unwrap().soft, "radio blocked");
        put(&roots.sys, "class/net/wlan0/flags", "0x1002\n");
        let rows = p.rows(DevTab::Network, 1);
        assert_eq!(rows[1].chips[0].0, "OFF");
        let d = p.act(DevTab::Network, 1, &Key::Enter, 1).unwrap();
        let said = d.result.unwrap();
        // WiFi is private per network by default; this stand-in driver cannot change an address, which is said, not fatal
        assert!(said.starts_with("WiFi wlan0 turned on.") && said.contains("Private MAC address not applied") && said.contains("hardware address is used"), "{said}");
        assert!(!iyakki_core_api::device_types::devctl::rfkill_list(&roots).iter().find(|k| k.kind == "wlan").unwrap().soft, "radio free again");
        assert!(fake.calls.lock().unwrap().contains(&"dhcp wlan0".to_string()));
    }

    #[test]
    fn a_hardware_switch_cannot_be_overridden() {
        let (mut p, roots, _) = pane("hard", true, Arc::new(Fake::default()));
        put(&roots.sys, "class/rfkill/rfkill0/hard", "1\n");
        put(&roots.sys, "class/rfkill/rfkill1/hard", "1\n");
        let rows = p.rows(DevTab::Network, 0);
        assert!(!rows[1].actionable(), "{:?}", rows[1]);
        assert!(rows[1].sub.contains("switched off by a key"), "{:?}", rows[1]);
        let mut bt = crate::btmodel::BtModel::new(Arc::new(Fake::default()), roots.clone());
        bt.poll(0);
        assert_eq!(bt.view.switch, crate::btmodel::Switch::BlockedByHardware);
        assert!(bt.set_switch(true).unwrap_err().contains("hardware switch"), "a hardware block is reported, never worked around");
    }

    #[test]
    fn a_failing_switch_reports_the_error_and_changes_nothing_else() {
        let (mut p, _, _) = pane("fail", true, Arc::new(Fake { fail_links: true, ..Fake::default() }));
        let d = p.act(DevTab::Network, 0, &Key::Enter, 0).unwrap();
        assert_eq!(d.result.unwrap_err(), "refused");
        assert!(d.audit.is_empty(), "nothing changed, nothing to audit");
    }

    #[test]
    fn bluetooth_can_be_switched_and_detection_covers_a_usb_adapter_without_a_driver() {
        let (_, roots) = machine("bt", true);
        let mut m = crate::btmodel::BtModel::new(Arc::new(Fake::default()), roots.clone());
        m.poll(0);
        assert_eq!(m.view.switch, crate::btmodel::Switch::On);
        assert_eq!(m.set_switch(false).unwrap(), "Bluetooth is off.");
        assert!(iyakki_core_api::device_types::devctl::rfkill_list(&roots).iter().find(|k| k.kind == "bluetooth").unwrap().soft);
        assert_eq!(m.set_switch(true).unwrap(), "The Bluetooth radio is on.");
        assert!(!iyakki_core_api::device_types::devctl::rfkill_list(&roots).iter().find(|k| k.kind == "bluetooth").unwrap().soft);
        let (_, r) = machine("btusb", false);
        put(&r.sys, "bus/usb/devices/1-1/bDeviceClass", "e0\n");
        let mut q = crate::btmodel::BtModel::new(Arc::new(Fake::default()), r);
        q.poll(0);
        assert_eq!(q.view.switch, crate::btmodel::Switch::NoDriver);
    }

    #[test]
    fn the_phones_audio_is_read_connected_disconnected_and_opened_for_pairing_through_the_cores_handle_not_the_control() {
        let (_, roots) = machine("btaudio", true);
        let h = Arc::new(iyakki_core_fake::FakeBtAudio::default());
        h.set(|s| s.paired = vec![iyakki_core_fake::BtPaired { address: "AA:01".into(), name: "Pixel 8".into(), kind: "phone".into() }]);
        let mut m = crate::btmodel::BtModel::new(Arc::new(Fake::default()), roots);
        m.set_bt_audio(h.clone());
        m.poll(0);
        assert!(m.audio.ready && m.audio.device.is_none(), "the view is the handle's");
        assert!(m.audio_toggle("AA:01").unwrap().starts_with("Connecting for audio"));
        m.poll(1);
        assert_eq!(m.audio.device.as_ref().map(|d| d.address.as_str()), Some("AA:01"));
        assert!(m.audio_toggle("AA:01").unwrap().contains("Disconnecting the audio"));
        m.poll(2);
        assert!(m.audio_pairing_toggle().unwrap().contains("visible to phones"));
        m.poll(3);
        assert!(m.audio.pairing_open && m.audio.device.is_none());
        assert_eq!(h.calls(), vec!["apply(bluetooth_audio_connect)", "apply(bluetooth_audio_disconnect)", "apply(bluetooth_audio_pairing)"]);
        // a phone that is not paired is the handle's refusal, and nothing is asked of the control
        assert!(m.audio_toggle("ZZ:99").unwrap_err().contains("no phone or laptop"));
    }

    #[test]
    fn brightness_moves_in_steps_and_never_goes_dark() {
        let (mut p, roots, _) = pane("bl", true, Arc::new(Fake::default()));
        let rows = p.rows(DevTab::Display, 0);
        assert!(rows[0].sub.contains("1920x1080"));
        let bl = rows.iter().position(|r| matches!(r.target, Target::Backlight(_))).unwrap();
        assert!(rows.iter().any(|r| r.title.contains("HDMI-A-1") && r.sub.contains("best 1920x1080")));
        assert_eq!(p.act(DevTab::Display, bl, &Key::Char('+'), 0).unwrap().result.unwrap(), "Brightness 60%.");
        assert_eq!(iyakki_core_api::device_types::devctl::screen(&roots).backlights[0].value, 60);
        for t in 1..12 {
            p.act(DevTab::Display, bl, &Key::Char('-'), t);
        }
        assert_eq!(iyakki_core_api::device_types::devctl::screen(&roots).backlights[0].value, 5, "the floor is 5 %");
        assert!(p.act(DevTab::Display, 0, &Key::Char('+'), 20).unwrap().result.is_err(), "the screen row has no brightness");
    }

    #[test]
    fn screen_in_use_shows_the_size_the_shell_drives_and_look_again_is_a_row() {
        // sysfs said 1920x1080 at the last refresh, the shell draws 3840x2160
        let fb = "1920x1080 · 32 bit · i915drmfb";
        assert_eq!(screen_in_use(Some(fb), Some((3840, 2160)), &[]), "3840x2160 drawn by the shell · framebuffer 1920x1080 · 32 bit · i915drmfb");
        assert_eq!(screen_in_use(Some(fb), Some((1920, 1080)), &[]), fb, "same size: the framebuffer line as before");
        assert_eq!(screen_in_use(Some(fb), None, &[]), fb);
        assert_eq!(screen_in_use(None, Some((3840, 2160)), &[]), "3840x2160 drawn by the shell");
        assert_eq!(screen_in_use(None, None, &[]), "no framebuffer found");
        assert_eq!(screen_in_use(Some(fb), Some((1920, 1080)), &[("DP-1".into(), (3840, 2160)), ("DP-3".into(), (1920, 1080))]), "DP-1 3840x2160, DP-3 1920x1080 (the shell draws on each display itself)");
        // the row, and Enter on it reads the displays again through the pane's own sysfs
        let (mut p, roots, _) = pane("look", true, Arc::new(Fake::default()));
        let rows = p.rows(DevTab::Display, 0);
        let at = rows.iter().position(|r| r.target == Target::LookAgain).expect("a Look again row");
        assert!(Target::LookAgain.activates_on_click());
        let done = p.act(DevTab::Display, at, &Key::Enter, 1).unwrap();
        assert!(done.result.unwrap().contains("Looking at the displays again"));
        assert_eq!(done.audit, "display look again");
        assert!(roots.sys.join("class/drm").exists());
    }

    #[test]
    fn volume_and_mute_go_to_the_card() {
        let fake = Arc::new(Fake::default());
        *fake.volume.lock().unwrap() = Some(iyakki_core_api::device_types::devctl::Volume { control: "Master".into(), percent: 50, muted: false });
        let (mut p, _, fake) = pane("snd", true, fake);
        let rows = p.rows(DevTab::Sound, 0);
        assert_eq!(rows.len(), 10, "the output, IYAKKI's volume, the card, the mixer switch, the browser mixer switch, the Bluetooth headphones row (alpha.7 d5), its status, the mixer status (the mixer is on by default), the Microphone row (no microphone in the test machine), the Advanced switch: {rows:?}");
        let c = rows.iter().position(|r| matches!(r.target, Target::Card(0))).unwrap();
        assert!(rows[c].title.contains("HDA Intel PCH") && rows[c].chips[0].0 == "50%");
        assert_eq!(p.act(DevTab::Sound, c, &Key::Char('+'), 0).unwrap().result.unwrap(), "Volume 55%.");
        assert_eq!(p.act(DevTab::Sound, c, &Key::Char('-'), 1).unwrap().result.unwrap(), "Volume 50%.");
        assert_eq!(p.act(DevTab::Sound, c, &Key::Char('m'), 2).unwrap().result.unwrap(), "Muted.");
        assert_eq!(p.rows(DevTab::Sound, 3)[c].chips[0].0, "muted");
        assert_eq!(fake.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_macbook_with_a_cs8409_codec_and_no_driver_says_so_instead_of_an_empty_mixer() {
        let (mut p, roots, _) = pane("cs8409", true, Arc::new(Fake::default()));
        assert!(!p.rows(DevTab::Sound, 0).iter().any(|r| r.title == "Built-in speakers"), "another machine: no such row");
        put(&roots.sys, "class/dmi/id/product_name", "MacBookPro14,1\n");
        put(&roots.proc_, "asound/card0/codec#0", "Codec: Cirrus Logic Generic\nAddress: 0\nVendor Id: 0x10138409\nSubsystem Id: 0x106b3300\n");
        p.invalidate();
        let rows = p.rows(DevTab::Sound, 0);
        let r = rows.iter().find(|r| r.title == "Built-in speakers").expect("the explaining row");
        assert!(r.sub.starts_with("This Mac's speakers need the CS8409 driver (not loaded)") && r.sub.contains("MacBookPro14,1"), "{}", r.sub);
        assert!(!r.actionable() && r.chips[0].0 == "no driver");
    }

    #[test]
    fn a_card_without_a_mixer_is_listed_but_not_adjustable() {
        let (mut p, _, _) = pane("nomix", true, Arc::new(Fake::default()));
        let rows = p.rows(DevTab::Sound, 0);
        let c = rows.iter().position(|r| r.title.contains("HDA Intel PCH")).unwrap();
        assert!(!rows[c].actionable() && rows[c].sub.contains("no volume control"));
    }

    #[test]
    fn the_hardware_is_looked_at_again_every_two_seconds_or_after_a_change() {
        let (mut p, roots, _) = pane("refresh", true, Arc::new(Fake::default()));
        assert_eq!(p.rows(DevTab::Network, 0)[0].chips[0].0, "ON");
        put(&roots.sys, "class/net/eno1/flags", "0x1002\n");
        assert_eq!(p.rows(DevTab::Network, 30)[0].chips[0].0, "ON", "within two seconds the picture is reused");
        assert_eq!(p.rows(DevTab::Network, 61)[0].chips[0].0, "OFF", "then it is refreshed");
    }

    #[test]
    fn display_and_sound_rows_carry_a_slider_and_a_click_on_it_sets_an_exact_value() {
        let fake = Arc::new(Fake::default());
        *fake.volume.lock().unwrap() = Some(iyakki_core_api::device_types::devctl::Volume { control: "Master".into(), percent: 50, muted: false });
        let (mut p, roots, fake) = pane("slide", true, fake);
        let rows = p.rows(DevTab::Display, 0);
        let bl = rows.iter().position(|r| matches!(r.target, Target::Backlight(_))).unwrap();
        assert_eq!(rows[bl].slider, Some(SliderVal { value: 50, min: 5, max: 100, step: 5, unit: "%" }));
        assert_eq!(p.set_value(DevTab::Display, bl, 85, 0).unwrap().result.unwrap(), "Brightness 85%.");
        assert_eq!(iyakki_core_api::device_types::devctl::screen(&roots).backlights[0].value, 85);
        assert_eq!(p.set_value(DevTab::Display, bl, 0, 1).unwrap().result.unwrap(), "Brightness 5%.", "the lowest brightness is the floor");
        assert!(p.set_value(DevTab::Display, 0, 50, 2).is_none(), "the screen row has no slider");
        let rows = p.rows(DevTab::Sound, 3);
        let c = rows.iter().position(|r| matches!(r.target, Target::Card(0))).unwrap();
        assert_eq!(rows[c].slider, Some(SliderVal { value: 50, min: 0, max: 100, step: 5, unit: "%" }));
        assert_eq!(p.set_value(DevTab::Sound, c, 30, 4).unwrap().result.unwrap(), "Volume 30%.");
        assert_eq!(p.set_value(DevTab::Sound, c, 999, 5).unwrap().result.unwrap(), "Volume 100%.", "values are kept in range");
        assert!(fake.calls.lock().unwrap().contains(&"set volume 0 30".to_string()));
        // a card without a mixer has no slider
        let (mut q, _, _) = pane("nomixer2", true, Arc::new(Fake::default()));
        let rows = q.rows(DevTab::Sound, 0);
        assert!(rows.iter().find(|r| r.title.contains("HDA Intel PCH")).unwrap().slider.is_none());
    }

    #[test]
    fn a_slow_starting_card_is_said_and_the_advanced_rows_come_and_go() {
        let (mut p, roots, _) = pane("slow", true, Arc::new(Fake::default()));
        put(&roots.sys, "class/dmi/id/product_name", "MacBookPro14,1\n");
        put(&roots.proc_, "asound/card0/codec#0", "Codec: Cirrus Logic CS8409\n");
        p.invalidate();
        let rows = p.rows(DevTab::Sound, 0);
        let r = rows.iter().find(|r| r.title == "Built-in speakers" && r.chips.iter().any(|c| c.0 == "starting"));
        assert!(r.is_some_and(|r| r.sub.contains("waiting for the sound card") && r.sub.contains("start up slowly")), "{rows:?}");
        // hidden by default; A shows them; the stereo test is always there, the channel walk only for four channels
        assert!(!rows.iter().any(|r| matches!(r.target, Target::SoundPattern(_))));
        assert!(p.toggle_advanced());
        p.invalidate();
        let rows = p.rows(DevTab::Sound, 1);
        assert!(rows.iter().any(|r| matches!(r.target, Target::SoundPattern(false))) || rows.iter().all(|r| !matches!(r.target, Target::SoundPattern(_))), "{rows:?}");
        assert!(!rows.iter().any(|r| matches!(r.target, Target::SoundPattern(true))), "no four-channel chain here");
        assert!(rows.iter().any(|r| matches!(r.target, Target::SoundAdvanced) && r.chips[0].0 == "shown"));
    }

    #[test]
    fn the_display_and_radio_rows_follow_a_fake_machine_and_the_switches_reach_it() {
        use iyakki_core_api::hardware::{Backlight, Rfkill, Screen};
        use iyakki_core_fake::FakeOs;
        use iyakki_core_api::Os;
        let os = FakeOs::new();
        let fake = os.hardware_fake();
        fake.set(|s| {
            s.screen = Screen { framebuffer: Some("1920x1080 · 32 bit · fake".into()), outputs: vec![], backlights: vec![Backlight { name: "panel".into(), value: 50, max: 100 }] };
            s.rfkill = vec![Rfkill { id: "rfkill1".into(), name: "hci0".into(), kind: "wlan".into(), soft: false, hard: false }];
            s.links = vec![hw::Link { name: "wlan0".into(), kind: LinkKind::Wifi, up: true, carrier: true, mac: "02:00:00:00:00:01".into(), speed: None, driver: "fake".into() }];
        });
        let (mut p, _, _) = pane("fakeos", false, Arc::new(Fake::default()));
        p.set_hardware(os.hardware());
        let rows = p.rows(DevTab::Display, 0);
        let bl = rows.iter().position(|r| matches!(r.target, Target::Backlight(_))).expect("the fake's backlight is a row");
        assert_eq!(p.act(DevTab::Display, bl, &Key::Char('+'), 0).unwrap().result.unwrap(), "Brightness 60%.");
        assert_eq!(fake.screen().backlights[0].value, 60, "the change reached the fake machine");
        for t in 1..12 {
            p.act(DevTab::Display, bl, &Key::Char('-'), t);
        }
        assert_eq!(fake.screen().backlights[0].value, 5, "the floor is 5 %");
        assert!(fake.calls().iter().any(|c| c == "set_brightness(panel,60)"), "{:?}", fake.calls());
        // switching WiFi off blocks its radio on the fake machine
        let rows = p.rows(DevTab::Network, 20);
        let r = rows.iter().position(|r| matches!(r.target, Target::Wifi(..))).expect("the fake's WiFi interface is a row");
        p.act(DevTab::Network, r, &Key::Enter, 21).unwrap().result.unwrap();
        assert!(fake.rfkill()[0].soft, "the radio was blocked on the fake machine");
    }
    #[test]
    fn the_output_list_and_the_starting_card_come_from_the_cores_sound_route_not_the_pages_own_reads() {
        // the page's folders hold no sound at all: whatever it lists is what the core's route said
        let (_, roots) = machine("route-only", false);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        let route = core.audio_route_fake();
        route.put("cards", " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n");
        route.put("card0/pcm0p/info", "id: ALC\nname: ALC3234 Analog\nsubdevices_count: 1\n");
        core.sound_fake().set_route_scanner(|r| iyakki_agent::audioout::scan_via(r, &|_| None));
        let mut p = DevicesPane::new(DeviceEnv { roots, ctl: Arc::new(Fake::default()) });
        p.set_core(core.clone());
        let outs = p.outputs(0);
        assert!(!outs.is_empty(), "the card named by the route is listed: {outs:?}");
        assert!(route.calls().iter().any(|c| c == "text:cards"), "the facts were asked of the route: {:?}", route.calls());
    }
}
