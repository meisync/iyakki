//! The part of `settings_device_port.rs` that belongs to the `screen` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---- Accessibility -------------------------------------------------------------------------------------------------------------------

/// What the Accessibility page asks besides the person's own files: is a reading voice installed, say a test sentence, what the braille
/// display answers.
pub(crate) trait AccessPort: UserPort {
    /// A reading voice is installed (the screen reader can speak).
    fn voice_ready(&self) -> bool;
    /// Say `text` with the system voice.
    fn speak_test(&self, text: &str) -> Result<(), String>;
    /// What the braille link says about the connected display.
    fn braille_status(&self) -> String;
}

impl AccessPort for AppCx {
    fn voice_ready(&self) -> bool {
        self.b4().voice_ready()
    }
    fn speak_test(&self, text: &str) -> Result<(), String> {
        self.services.system_speaker().say(text).map_err(|e| e.to_string())
    }
    fn braille_status(&self) -> String {
        self.core.braille().status()
    }
}

// ---- Displays ------------------------------------------------------------------------------------------------------------------------

/// What the Displays page asks of the core: the monitors that answer over DDC/CI, and the machine's memory (the Screen features gate).
pub(crate) trait DisplaysPort: UserPort {
    /// Every screen with a DDC channel (a slow read: only when the person asks).
    fn monitors_list(&self) -> Vec<iyakki_core_api::MonitorInfo>;
    /// Choose the one screen that may be written to (`None`: none).
    fn monitor_choose(&self, id: Option<&str>) -> Result<(), String>;
    /// Set the brightness (1 to 100) of the chosen screen; the value read back.
    fn monitor_brightness(&self, percent: u8) -> Result<u8, String>;
    /// The machine's memory now.
    fn mem_facts(&self) -> crate::memgate::MemFacts;
}

impl DisplaysPort for AppCx {
    fn monitors_list(&self) -> Vec<iyakki_core_api::MonitorInfo> {
        self.core.monitors().list()
    }
    fn monitor_choose(&self, id: Option<&str>) -> Result<(), String> {
        self.core.monitors().choose(id)
    }
    fn monitor_brightness(&self, percent: u8) -> Result<u8, String> {
        self.core.monitors().set_brightness(percent)
    }
    fn mem_facts(&self) -> crate::memgate::MemFacts {
        crate::memgate::read_mem_os(&*self.os)
    }
}

// ---- Screen saver --------------------------------------------------------------------------------------------------------------------

/// What the Screen saver page asks besides the person's own files and the machine's settings: is this a guest (no password to lock with).
pub(crate) trait ScreenSaverPort: UserPort + SettingsDataPort {
    fn is_guest(&self) -> bool;
}

impl ScreenSaverPort for AppCx {
    fn is_guest(&self) -> bool {
        self.session.role == iyakki_sec::policy::Role::Guest
    }
}

#[cfg(test)]
impl AccessPort for FakeDevicePort {
    fn voice_ready(&self) -> bool {
        self.voice.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn speak_test(&self, text: &str) -> Result<(), String> {
        if let Some(e) = self.speak_error.lock().unwrap().clone() {
            return Err(e);
        }
        self.spoken.lock().unwrap().push(text.to_string());
        Ok(())
    }
    fn braille_status(&self) -> String {
        self.braille.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl DisplaysPort for FakeDevicePort {
    fn monitors_list(&self) -> Vec<iyakki_core_api::MonitorInfo> {
        self.monitors.lock().unwrap().clone()
    }
    fn monitor_choose(&self, id: Option<&str>) -> Result<(), String> {
        if let Some(e) = self.monitor_error.lock().unwrap().clone() {
            return Err(e);
        }
        let mut m = self.monitors.lock().unwrap();
        if let Some(i) = id {
            if !m.iter().any(|x| x.id.as_deref() == Some(i)) {
                return Err("That screen does not answer now.".into());
            }
        }
        for x in m.iter_mut() {
            x.chosen = id.is_some() && x.id.as_deref() == id;
        }
        Ok(())
    }
    fn monitor_brightness(&self, percent: u8) -> Result<u8, String> {
        if let Some(e) = self.monitor_error.lock().unwrap().clone() {
            return Err(e);
        }
        let mut m = self.monitors.lock().unwrap();
        let Some(x) = m.iter_mut().find(|x| x.chosen) else { return Err("No screen is chosen.".into()) };
        x.percent = Ok(percent);
        Ok(percent)
    }
    fn mem_facts(&self) -> crate::memgate::MemFacts {
        *self.mem.lock().unwrap()
    }
}

#[cfg(test)]
impl ScreenSaverPort for FakeDevicePort {
    fn is_guest(&self) -> bool {
        self.guest.load(std::sync::atomic::Ordering::SeqCst)
    }
}
