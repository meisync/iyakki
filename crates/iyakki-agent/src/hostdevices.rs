//! The core's own reading and writing of the machine's devices for the pages (F-SDK-1820): backlights, the Apple keyboard drivers, the USB touch
//! screens, microphones, cameras and the T2 microphone switch. [`DeviceRoots`] holds the two kernel folders (the real `/proc` and `/sys`, or a
//! made-up tree in a test); `LocalHost` answers the `HostFacts` calls with the real ones. A page never names a folder.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use iyakki_core_api::{AppleKeyboard, CamInfo, LightChange, LightInfo, LightKind, LightOp, MicInfo, PanelOp, PanelState, RadioKind, RadioSwitch, T2MicState};
use iyakki_core_local::backlight::{self, Change, KbdOp};

/// The kernel's `/proc` and `/sys` as this core reads them.
#[derive(Clone, Debug)]
pub struct DeviceRoots {
    pub proc: PathBuf,
    pub sys: PathBuf,
}

/// The level the keyboard light had before it was switched off (the toggle puts it back).
static KBD_LAST: AtomicU32 = AtomicU32::new(0); // flaky-ok: one number the toggle remembers between two calls, as the old key handler did in the shell

fn change_of(c: Change) -> LightChange {
    LightChange { name: c.name, value: c.value, max: c.max, fraction: c.fraction, at_end: c.at_end }
}

fn info(l: backlight::Light) -> LightInfo {
    LightInfo { name: l.name, value: l.value, max: l.max }
}

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static TEST_ROOTS: std::cell::RefCell<Option<DeviceRoots>> = const { std::cell::RefCell::new(None) };
    static TEST_RESTORE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// In a test: the panel's restore file of THIS thread is this path until the guard is dropped (the file the saver tests look at).
#[cfg(any(test, feature = "testing"))]
pub struct TestRestore(Option<PathBuf>);

#[cfg(any(test, feature = "testing"))]
impl TestRestore {
    pub fn set(file: PathBuf) -> TestRestore {
        TestRestore(TEST_RESTORE.with(|t| t.borrow_mut().replace(file)))
    }
}

#[cfg(any(test, feature = "testing"))]
impl Drop for TestRestore {
    fn drop(&mut self) {
        TEST_RESTORE.with(|t| *t.borrow_mut() = self.0.take());
    }
}

/// In a test: the core of THIS thread answers from a made-up `/proc` and `/sys` until the guard is dropped (then what the thread had before).
#[cfg(any(test, feature = "testing"))]
pub struct TestRoots(Option<DeviceRoots>);

#[cfg(any(test, feature = "testing"))]
impl TestRoots {
    pub fn set(proc: PathBuf, sys: PathBuf) -> TestRoots {
        TestRoots(TEST_ROOTS.with(|t| t.borrow_mut().replace(DeviceRoots { proc, sys })))
    }
}

#[cfg(any(test, feature = "testing"))]
impl Drop for TestRoots {
    fn drop(&mut self) {
        TEST_ROOTS.with(|t| *t.borrow_mut() = self.0.take());
    }
}

/// The made-up roots of this thread, to hand to a worker thread a test starts (`(proc, sys)`).
#[cfg(any(test, feature = "testing"))]
pub fn test_roots_snapshot() -> Option<(PathBuf, PathBuf)> {
    TEST_ROOTS.with(|t| t.borrow().as_ref().map(|r| (r.proc.clone(), r.sys.clone())))
}

impl DeviceRoots {
    pub fn real() -> DeviceRoots {
        #[cfg(any(test, feature = "testing"))]
        if let Some(r) = TEST_ROOTS.with(|t| t.borrow().clone()) {
            return r;
        }
        DeviceRoots { proc: crate::sysinfo::proc_root().to_path_buf(), sys: crate::sysinfo::sys_root().to_path_buf() }
    }

    pub fn backlights(&self, which: LightKind) -> Vec<LightInfo> {
        let v = match which {
            LightKind::Panel => backlight::panel_backlights(&self.sys),
            LightKind::Keyboard => backlight::kbd_backlights(&self.sys),
            LightKind::All => backlight::all_backlights(&self.sys),
        };
        v.into_iter().map(info).collect()
    }

    pub fn backlight_step(&self, which: LightKind, op: LightOp) -> Result<LightChange, String> {
        match (which, op) {
            (LightKind::Panel, LightOp::Up | LightOp::Down) => backlight::adjust_panel(&self.sys, op == LightOp::Up).map(change_of),
            (LightKind::Keyboard, _) => {
                let kop = match op {
                    LightOp::Up => KbdOp::Up,
                    LightOp::Down => KbdOp::Down,
                    LightOp::Toggle => KbdOp::Toggle,
                };
                let mut last = KBD_LAST.load(Ordering::Relaxed);
                let r = backlight::adjust_kbd(&self.sys, kop, &mut last);
                KBD_LAST.store(last, Ordering::Relaxed);
                r.map(change_of)
            }
            _ => Err("that light cannot be changed that way".into()),
        }
    }

    pub fn backlight_test(&self, which: LightKind) -> Result<String, String> {
        match which {
            LightKind::Panel => backlight::test_panel(&self.sys),
            LightKind::Keyboard => {
                let mut last = 0;
                backlight::adjust_kbd(&self.sys, KbdOp::Toggle, &mut last).and_then(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(350));
                    backlight::adjust_kbd(&self.sys, KbdOp::Toggle, &mut last)
                })?;
                Ok("The keyboard light went off and on again.".into())
            }
            LightKind::All => Err("name the screen or the keyboard light".into()),
        }
    }

    /// The screen light or the keyboard light at `percent` of its range (the Touch Bar's sliders); the screen never goes fully dark (its lowest step).
    pub fn backlight_set(&self, which: LightKind, percent: u8) -> Result<LightChange, String> {
        let (lights, what) = match which {
            LightKind::Panel => (backlight::panel_backlights(&self.sys), backlight::NO_PANEL),
            LightKind::Keyboard => (backlight::kbd_backlights(&self.sys), backlight::NO_KBD),
            LightKind::All => return Err("name the screen or the keyboard light".into()),
        };
        let l = lights.first().ok_or_else(|| what.to_string())?;
        let floor = if which == LightKind::Panel { backlight::brightness_levels(l.max).into_iter().find(|v| *v > 0).unwrap_or(1) } else { 0 };
        let value = ((l.max as f32 * percent.min(100) as f32 / 100.0).round() as u32).max(floor).min(l.max);
        let before = l.value;
        backlight::write_light(l, value, if which == LightKind::Panel { "brightness" } else { "keyboard backlight" })?;
        Ok(LightChange { name: l.name.clone(), value, max: l.max, fraction: if l.max == 0 { 0.0 } else { value as f32 / l.max as f32 }, at_end: before == value })
    }

    fn rfkill_roots(&self) -> iyakki_core_api::device_types::devctl::Roots {
        iyakki_core_api::device_types::devctl::Roots { sys: self.sys.clone(), proc_: self.proc.clone() }
    }

    /// The radio switches (rfkill) the kernel lists.
    pub fn radio_switches(&self) -> Vec<RadioSwitch> {
        iyakki_core_api::device_types::devctl::rfkill_list(&self.rfkill_roots()).into_iter().map(|x| RadioSwitch { id: x.id, kind: x.kind, soft: x.soft, hard: x.hard }).collect()
    }

    /// A radio key: the plan is `iyakki_core_api::radio_toggle_plan` (off when any is on, else on; a hardware switch is said, not undone); the answer is the notice.
    pub fn radio_toggle(&self, kind: RadioKind) -> Result<String, String> {
        let before = self.radio_switches();
        if !before.iter().any(|x| match kind {
            RadioKind::Wifi => x.kind == "wlan",
            RadioKind::Bluetooth => x.kind == "bluetooth",
            RadioKind::All => true,
        }) {
            return Ok(iyakki_core_api::radio_notice(&before, kind));
        }
        let (writes, hard_off) = iyakki_core_api::radio_toggle_plan(&before, kind);
        for (id, block) in writes {
            iyakki_core_api::device_types::devctl::rfkill_set(&self.rfkill_roots(), &id, block)?;
        }
        if hard_off {
            return Ok(format!("{} is off by a hardware switch", kind.name()));
        }
        Ok(iyakki_core_api::radio_notice(&self.radio_switches(), kind))
    }

    /// Where the panel's old brightness is kept: the core's own file in RAM (a test may name another).
    fn restore_file(&self) -> PathBuf {
        #[cfg(any(test, feature = "testing"))]
        if let Some(p) = TEST_RESTORE.with(|t| t.borrow().clone()) {
            return p;
        }
        if self.sys == std::path::Path::new("/sys") {
            PathBuf::from(iyakki_core_local::panelhold::RESTORE_FILE)
        } else {
            self.sys.join(".iyakki-backlight-restore")
        }
    }

    /// The panel's backlight for the screen saver: dim, off, back, and the start-up repair (`iyakki_core_local::panelhold`).
    pub fn panel_hold(&self, op: PanelOp) -> PanelState {
        iyakki_core_local::panelhold::hold(&self.sys, &self.restore_file(), op)
    }

    pub fn apple_keyboard(&self) -> AppleKeyboard {
        let a = crate::keyboard::apple_state(&self.sys);
        AppleKeyboard { driver: a.driver, fnmode: a.fnmode, iso_layout: a.iso_layout, swap_opt_cmd: a.swap_opt_cmd, touchbar: a.touchbar, spi: a.spi, spi_fnmode: a.spi_fnmode }
    }

    pub fn apple_keyboard_apply(&self, keyboard_settings_json: &str) -> Result<Vec<String>, String> {
        let k: iyakki_shared::keyboard::KeyboardSettings = serde_json::from_str(keyboard_settings_json).map_err(|e| format!("those are not keyboard settings: {e}"))?;
        crate::keyboard::apply_apple(&self.sys, &k)
    }

    pub fn touch_screens(&self) -> Vec<String> {
        crate::touchprobe::panels(&self.sys).into_iter().map(|p| p.name).collect()
    }

    pub fn touch_probe(&self, level: u8) -> String {
        crate::touchprobe::probe(&self.sys, level)
    }

    pub fn microphones(&self) -> Vec<MicInfo> {
        crate::voicedesk::list_mics(&self.proc).into_iter().map(|m| MicInfo { id: m.id, label: m.label, usb: m.usb }).collect()
    }

    pub fn cameras(&self) -> Vec<CamInfo> {
        crate::browserdev::list_cameras(&self.sys).into_iter().map(|c| CamInfo { id: c.id, label: c.label }).collect()
    }

    pub fn t2_microphone(&self) -> T2MicState {
        match crate::voicedesk::t2_mic(&self.proc) {
            iyakki_shared::voicedesk::T2Mic::Absent => T2MicState::Absent,
            iyakki_shared::voicedesk::T2Mic::Off => T2MicState::Off,
            iyakki_shared::voicedesk::T2Mic::On => T2MicState::On,
        }
    }

    pub fn set_t2_microphone(&self, on: bool) -> Result<(), String> {
        crate::voicedesk::set_t2_capture(&self.proc, on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-hostdevices-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (class, name, value, max) in [("backlight", "intel_backlight", 400, 800), ("leds", "smc::kbd_backlight", 0, 255)] {
            let l = d.join("sys/class").join(class).join(name);
            std::fs::create_dir_all(&l).unwrap();
            std::fs::write(l.join("brightness"), value.to_string()).unwrap();
            std::fs::write(l.join("max_brightness"), max.to_string()).unwrap();
        }
        std::fs::create_dir_all(d.join("proc/asound")).unwrap();
        d
    }

    #[test]
    fn the_core_reads_and_steps_the_lights_of_the_tree_it_was_given_and_nothing_else() {
        let d = tree("lights");
        let r = DeviceRoots { proc: d.join("proc"), sys: d.join("sys") };
        assert_eq!(r.backlights(LightKind::Panel).len(), 1);
        assert_eq!(r.backlights(LightKind::Keyboard)[0].name, "smc::kbd_backlight");
        let up = r.backlight_step(LightKind::Panel, LightOp::Up).unwrap();
        assert!(up.value > 400 && !up.at_end, "{up:?}");
        assert_eq!(std::fs::read_to_string(d.join("sys/class/backlight/intel_backlight/brightness")).unwrap().trim(), up.value.to_string());
        assert!(r.backlight_step(LightKind::Panel, LightOp::Toggle).is_err(), "the screen has no toggle");
        assert!(r.backlight_step(LightKind::All, LightOp::Up).is_err());
        let k = r.backlight_step(LightKind::Keyboard, LightOp::Up).unwrap();
        assert!(k.value > 0);
        assert!(r.backlight_test(LightKind::All).is_err());
        assert!(r.backlight_test(LightKind::Panel).unwrap().contains("restored"));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn put(root: &std::path::Path, rel: &str, content: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn rfkill(root: &std::path::Path, id: &str, kind: &str, soft: u8, hard: u8) {
        put(root, &format!("class/rfkill/{id}/type"), &format!("{kind}\n"));
        put(root, &format!("class/rfkill/{id}/name"), &format!("{id}\n"));
        put(root, &format!("class/rfkill/{id}/soft"), &format!("{soft}\n"));
        put(root, &format!("class/rfkill/{id}/hard"), &format!("{hard}\n"));
    }

    fn soft(d: &std::path::Path, id: &str) -> String {
        std::fs::read_to_string(d.join(format!("sys/class/rfkill/{id}/soft"))).unwrap().trim().to_string()
    }

    #[test]
    fn wifi_bluetooth_and_airplane_keys_switch_radios_in_the_core_with_a_notice() {
        let d = tree("radios");
        let r = DeviceRoots { proc: d.join("proc"), sys: d.join("sys") };
        assert_eq!(r.radio_toggle(RadioKind::Wifi).unwrap(), "No WiFi adapter");
        assert!(r.radio_switches().is_empty());
        rfkill(&d.join("sys"), "rfkill0", "wlan", 0, 0);
        rfkill(&d.join("sys"), "rfkill1", "bluetooth", 0, 0);
        assert_eq!(r.radio_switches().len(), 2);
        assert_eq!(r.radio_toggle(RadioKind::Wifi).unwrap(), "WiFi off");
        assert_eq!(soft(&d, "rfkill0"), "1");
        assert_eq!(soft(&d, "rfkill1"), "0", "Bluetooth is untouched");
        assert_eq!(r.radio_toggle(RadioKind::Wifi).unwrap(), "WiFi on");
        assert_eq!(r.radio_toggle(RadioKind::Bluetooth).unwrap(), "Bluetooth off");
        assert_eq!(r.radio_toggle(RadioKind::All).unwrap(), "Airplane mode on", "one radio was still on: everything goes off");
        assert_eq!(soft(&d, "rfkill0"), "1");
        assert_eq!(r.radio_toggle(RadioKind::All).unwrap(), "Airplane mode off");
        assert_eq!(soft(&d, "rfkill1"), "0");
        // a hardware switch cannot be undone from here
        rfkill(&d.join("sys"), "rfkill0", "wlan", 1, 1);
        assert_eq!(r.radio_toggle(RadioKind::Wifi).unwrap(), "WiFi is off by a hardware switch");
        assert_eq!(soft(&d, "rfkill0"), "1");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_touch_bar_sliders_set_a_percent_and_the_screen_never_goes_fully_dark() {
        let d = tree("set");
        let r = DeviceRoots { proc: d.join("proc"), sys: d.join("sys") };
        let c = r.backlight_set(LightKind::Panel, 50).unwrap();
        assert_eq!((c.value, c.max), (400, 800));
        let c = r.backlight_set(LightKind::Panel, 0).unwrap();
        assert!(c.value > 0, "never fully dark: {c:?}");
        let c = r.backlight_set(LightKind::Panel, 250).unwrap();
        assert_eq!(c.value, 800, "above 100 is 100");
        let k = r.backlight_set(LightKind::Keyboard, 0).unwrap();
        assert_eq!(k.value, 0, "the keyboard light may be off");
        assert!(r.backlight_set(LightKind::All, 10).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_panel_hold_of_the_core_keeps_and_restores_the_screen_light_through_its_restore_file() {
        let d = tree("hold");
        let r = DeviceRoots { proc: d.join("proc"), sys: d.join("sys") };
        let file = d.join("sys/.iyakki-backlight-restore");
        let s = r.panel_hold(PanelOp::Dim(50));
        assert!(s.has_backlight && s.held && s.acted, "{s:?}");
        assert_eq!(std::fs::read_to_string(d.join("sys/class/backlight/intel_backlight/brightness")).unwrap().trim(), "200");
        assert!(file.is_file(), "the core's own file holds the old value");
        assert!(r.panel_hold(PanelOp::Restore).acted);
        assert_eq!(std::fs::read_to_string(d.join("sys/class/backlight/intel_backlight/brightness")).unwrap().trim(), "400");
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keyboard_settings_must_be_keyboard_settings_and_a_machine_without_the_drivers_changes_nothing() {
        let d = tree("apple");
        let r = DeviceRoots { proc: d.join("proc"), sys: d.join("sys") };
        assert!(r.apple_keyboard_apply("not json").unwrap_err().contains("not keyboard settings"));
        assert_eq!(r.apple_keyboard_apply("{}"), Ok(vec![]));
        assert!(!r.apple_keyboard().driver);
        assert!(r.microphones().is_empty() && r.cameras().is_empty() && r.touch_screens().is_empty());
        assert_eq!(r.t2_microphone(), T2MicState::Absent);
        assert!(r.set_t2_microphone(true).unwrap_err().contains("no switch"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
