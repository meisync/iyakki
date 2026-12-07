//! The part of `settings_device_port.rs` that belongs to the `sound_keys` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---- System sounds -------------------------------------------------------------------------------------------------------------------

/// What the System sounds page asks: the cue settings (read and change), whether IYAKKI is muted, and a preview that runs off the page's
/// thread.
pub(crate) trait SystemSoundsPort: UserPort {
    fn system_sounds(&self) -> iyakki_shared::syssounds::SystemSounds;
    /// Change the cue settings and save them (the closure runs once); the new settings, or why not.
    fn update_system_sounds(&self, f: &mut dyn FnMut(&mut iyakki_shared::syssounds::SystemSounds)) -> Result<iyakki_shared::syssounds::SystemSounds, String>;
    /// IYAKKI's sound is muted (the cues are silent then).
    fn sound_muted(&self) -> bool;
    /// The work of a preview of `cue`, to run on a job thread (it plays the cue and answers with the sentence to show).
    fn preview_job(&self, cue: iyakki_core_api::soundtypes::Cue) -> Box<dyn FnOnce() -> Result<String, String> + Send>;
}

impl SystemSoundsPort for AppCx {
    fn system_sounds(&self) -> iyakki_shared::syssounds::SystemSounds {
        self.services.system_sounds()
    }
    fn update_system_sounds(&self, f: &mut dyn FnMut(&mut iyakki_shared::syssounds::SystemSounds)) -> Result<iyakki_shared::syssounds::SystemSounds, String> {
        self.services.update_system_sounds_with(f)
    }
    fn sound_muted(&self) -> bool {
        self.sound_settings().muted
    }
    fn preview_job(&self, cue: iyakki_core_api::soundtypes::Cue) -> Box<dyn FnOnce() -> Result<String, String> + Send> {
        let svc = self.services.clone();
        let out = svc.cue_out();
        Box::new(move || svc.preview_cue(cue, out))
    }
}

impl SoundPort for AppCx {
    fn sound_settings(&self) -> iyakki_shared::audioout::SoundSettings {
        iyakki_chatrun::apps::RunCx::sound_settings(&self.0)
    }
    fn refresh_starting(&self) -> Option<String> {
        self.core.sound().refresh_starting()
    }
    fn update_sound(&self, f: &mut dyn FnMut(&mut iyakki_shared::audioout::SoundSettings)) -> Result<iyakki_shared::audioout::SoundSettings, String> {
        self.services.update_sound_with(f)
    }
    fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings {
        iyakki_chatrun::apps::RunCx::voice_settings(&self.0)
    }
    fn set_voice_mic(&self, id: &str) -> Result<(), String> {
        self.services.set_voice_mic(id)
    }
    fn sound_server_running(&self) -> bool {
        self.core.sound().server_running()
    }
    fn test_sound_job(&self, device: Option<String>) -> SoundJob {
        let svc = self.services.clone();
        Box::new(move || svc.test_sound(device.as_deref()))
    }
    fn test_pattern_job(&self, walk: bool) -> SoundJob {
        let svc = self.services.clone();
        Box::new(move || svc.test_pattern(walk))
    }
    fn hw_volume_check_job(&self, card: u32, device: u32, control: String) -> SoundJob {
        let svc = self.services.clone();
        Box::new(move || svc.hw_volume_check(card, device, &control))
    }
    fn bluetooth_sound_view(&self) -> iyakki_agent_api::BtSoundView {
        crate::agent().sound_probe().bluetooth_sound_view()
    }
    fn bluetooth_sound_start(&self, address: &str) -> Result<String, String> {
        crate::agent().sound_probe().bluetooth_sound_start(AppCx::data_dir(self), address)
    }
    fn bluetooth_sound_stop(&self) -> Result<String, String> {
        crate::agent().sound_probe().bluetooth_sound_stop(AppCx::data_dir(self))
    }
    fn t2_mic(&self) -> iyakki_shared::voicedesk::T2Mic {
        crate::hostdev::t2_mic(self.core.host())
    }
    fn set_t2_capture(&self, on: bool) -> Result<(), String> {
        self.core.host().set_t2_microphone(on)
    }
    fn list_mics(&self) -> Vec<iyakki_shared::voicedesk::Mic> {
        crate::hostdev::mics(self.core.host())
    }
    fn record_cmd_for(&self, base: &str, mic: Option<&iyakki_shared::voicedesk::Mic>) -> String {
        self.agent.voicedesk_record_cmd_for(base, mic)
    }
    fn mic_test_job(&self, label: String, cmd: String) -> SoundJob {
        Box::new(move || {
            let recorders = crate::recorders();
            recorders.person_asked("dictation")?;
            let rec = recorders.start(&cmd, iyakki_shared::voicedesk::MAX_RECORD_SECS)?;
            let pk = iyakki_shared::voicedesk::listen_peak(rec, std::time::Duration::from_millis(3000))?;
            if pk < 150 {
                Err(format!("{label} opened but it is silent (peak {pk}). Check that it is not muted or too quiet."))
            } else {
                Ok(format!("{label} works: peak level {pk} of 32767."))
            }
        })
    }
}

// ---- Keyboard ------------------------------------------------------------------------------------------------------------------------

/// What the Keyboard page asks besides the machine's settings file and the sound settings: the Apple keyboard driver's state, the touch
/// screen probes and resets, and whether a sound output exists.
pub(crate) trait KeyboardPort: SettingsDataPort + SoundPort {
    fn apple_state(&self) -> iyakki_shared::keyboard::AppleState;
    fn touch_panel_names(&self) -> Vec<String>;
    fn touch_recover_status(&self) -> String;
    /// The next step of the touch-screen probe ladder.
    fn touch_next_level(&self) -> u8;
    /// The work of probing the touch screen at `level` (the words for the person).
    fn touch_probe_job(&self, level: u8) -> Box<dyn FnOnce() -> String + Send>;
    /// The work of resetting the touch screen now.
    fn touch_reset_job(&self) -> Box<dyn FnOnce() -> String + Send>;
    /// The machine has a sound output.
    fn sound_output_present(&self) -> bool;
}

impl KeyboardPort for AppCx {
    fn apple_state(&self) -> iyakki_shared::keyboard::AppleState {
        crate::hostdev::apple_state(self.core.host())
    }
    fn touch_panel_names(&self) -> Vec<String> {
        self.core.host().touch_screens()
    }
    fn touch_recover_status(&self) -> String {
        self.agent.touchrecover_status()
    }
    fn touch_next_level(&self) -> u8 {
        self.agent.touchprobe_next_level()
    }
    fn touch_probe_job(&self, level: u8) -> Box<dyn FnOnce() -> String + Send> {
        let core = self.core.clone();
        Box::new(move || core.host().touch_probe(level).unwrap_or_else(|e| e))
    }
    fn touch_reset_job(&self) -> Box<dyn FnOnce() -> String + Send> {
        let up = self.agent.doctor_uptime_secs();
        let agent = self.agent.clone();
        Box::new(move || agent.helpers_b4().touch_reset_now(up))
    }
    fn sound_output_present(&self) -> bool {
        crate::fnkeys::sound_present(&*self.core)
    }
}

#[cfg(test)]
impl SystemSoundsPort for FakeDevicePort {
    fn system_sounds(&self) -> iyakki_shared::syssounds::SystemSounds {
        self.sysnd.lock().unwrap().clone()
    }
    fn update_system_sounds(&self, f: &mut dyn FnMut(&mut iyakki_shared::syssounds::SystemSounds)) -> Result<iyakki_shared::syssounds::SystemSounds, String> {
        if let Some(e) = self.sysnd_refuses.lock().unwrap().clone() {
            return Err(e);
        }
        let mut cur = self.sysnd.lock().unwrap();
        f(&mut cur);
        Ok(cur.clone())
    }
    fn sound_muted(&self) -> bool {
        self.muted.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn preview_job(&self, cue: iyakki_core_api::soundtypes::Cue) -> Box<dyn FnOnce() -> Result<String, String> + Send> {
        let log = self.previewed.clone();
        Box::new(move || {
            log.lock().unwrap().push(cue);
            Ok(format!("Played the {} cue.", cue.id()))
        })
    }
}

#[cfg(test)]
impl SoundPort for FakeDevicePort {
    fn sound_settings(&self) -> iyakki_shared::audioout::SoundSettings {
        self.sound.lock().unwrap().clone()
    }
    fn refresh_starting(&self) -> Option<String> {
        None
    }
    fn update_sound(&self, f: &mut dyn FnMut(&mut iyakki_shared::audioout::SoundSettings)) -> Result<iyakki_shared::audioout::SoundSettings, String> {
        if let Some(e) = self.sound_refuses.lock().unwrap().clone() {
            return Err(e);
        }
        let mut cur = self.sound.lock().unwrap();
        f(&mut cur);
        Ok(cur.clone())
    }
    fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings {
        self.voice_cfg.lock().unwrap().clone()
    }
    fn set_voice_mic(&self, id: &str) -> Result<(), String> {
        if let Some(e) = self.sound_refuses.lock().unwrap().clone() {
            return Err(e);
        }
        self.voice_cfg.lock().unwrap().mic = id.to_string();
        Ok(())
    }
    fn sound_server_running(&self) -> bool {
        self.server_running.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn test_sound_job(&self, device: Option<String>) -> SoundJob {
        let log = self.sound_jobs.clone();
        Box::new(move || {
            log.lock().unwrap().push(format!("test sound on {}", device.as_deref().unwrap_or("default")));
            Ok("Played a test sound.".to_string())
        })
    }
    fn test_pattern_job(&self, walk: bool) -> SoundJob {
        let log = self.sound_jobs.clone();
        Box::new(move || {
            log.lock().unwrap().push(format!("pattern walk={walk}"));
            Ok("Played the pattern.".to_string())
        })
    }
    fn hw_volume_check_job(&self, card: u32, device: u32, control: String) -> SoundJob {
        let log = self.sound_jobs.clone();
        Box::new(move || {
            log.lock().unwrap().push(format!("hw check {card},{device} {control}"));
            Ok("Played two tones.".to_string())
        })
    }
    fn bluetooth_sound_view(&self) -> iyakki_agent_api::BtSoundView {
        self.bt_view.lock().unwrap().clone()
    }
    fn bluetooth_sound_start(&self, address: &str) -> Result<String, String> {
        self.bt_calls.lock().unwrap().push(format!("start {address}"));
        self.bt_view.lock().unwrap().active = true;
        Ok("Sending the computer's sound to the headphones.".into())
    }
    fn bluetooth_sound_stop(&self) -> Result<String, String> {
        self.bt_calls.lock().unwrap().push("stop".into());
        self.bt_view.lock().unwrap().active = false;
        Ok("Sound plays on the speakers again.".into())
    }
    fn t2_mic(&self) -> iyakki_shared::voicedesk::T2Mic {
        *self.t2.lock().unwrap()
    }
    fn set_t2_capture(&self, on: bool) -> Result<(), String> {
        let mut t = self.t2.lock().unwrap();
        if *t == iyakki_shared::voicedesk::T2Mic::Absent {
            return Err("This computer has no T2 sound chip.".into());
        }
        *t = if on { iyakki_shared::voicedesk::T2Mic::On } else { iyakki_shared::voicedesk::T2Mic::Off };
        Ok(())
    }
    fn list_mics(&self) -> Vec<iyakki_shared::voicedesk::Mic> {
        self.mics.lock().unwrap().clone()
    }
    fn record_cmd_for(&self, base: &str, mic: Option<&iyakki_shared::voicedesk::Mic>) -> String {
        format!("{base} -D {}", mic.map(|m| m.id.as_str()).unwrap_or("default"))
    }
    fn mic_test_job(&self, label: String, cmd: String) -> SoundJob {
        let log = self.sound_jobs.clone();
        let peak = self.mic_peak.load(std::sync::atomic::Ordering::SeqCst);
        Box::new(move || {
            log.lock().unwrap().push(format!("mic test {cmd}"));
            if peak < 150 {
                Err(format!("{label} opened but it is silent (peak {peak})."))
            } else {
                Ok(format!("{label} works: peak level {peak} of 32767."))
            }
        })
    }
}

#[cfg(test)]
impl KeyboardPort for FakeDevicePort {
    fn apple_state(&self) -> iyakki_shared::keyboard::AppleState {
        self.apple.lock().unwrap().clone()
    }
    fn touch_panel_names(&self) -> Vec<String> {
        self.panels.lock().unwrap().clone()
    }
    fn touch_recover_status(&self) -> String {
        "idle".into()
    }
    fn touch_next_level(&self) -> u8 {
        self.touch_level.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn touch_probe_job(&self, level: u8) -> Box<dyn FnOnce() -> String + Send> {
        let log = self.sound_jobs.clone();
        Box::new(move || {
            log.lock().unwrap().push(format!("touch probe {level}"));
            format!("Probed at step {level}.")
        })
    }
    fn touch_reset_job(&self) -> Box<dyn FnOnce() -> String + Send> {
        let log = self.sound_jobs.clone();
        Box::new(move || {
            log.lock().unwrap().push("touch reset".into());
            "Reset the touch screen.".to_string()
        })
    }
    fn sound_output_present(&self) -> bool {
        self.sound_out.load(std::sync::atomic::Ordering::SeqCst)
    }
}
