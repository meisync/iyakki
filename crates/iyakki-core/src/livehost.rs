//! What the running core offers a live push (`iyakki dev push-apps`, docs/development/LIVE-RESTART.md, section "Hot push"). The developer-mode API
//! (`iyakki-agent`, route `POST /v1/dev/patch/live`, scope `update` and the patch approval card) calls this; the core is root, so it can write the
//! request file that no paired computer can write. Nothing here is reachable without that route.

use std::path::{Path, PathBuf};

use iyakki_agent::devmode::patch::live::Host;

use crate::liverestart::{self, Paths};

/// Where the programs of live pushes are made (memory: gone with a restart of the device).
pub const DIR: &str = "/run/iyakki/live";

pub struct CoreHost;

static LAST_ERROR: std::sync::Mutex<Option<(u64, String)>> = std::sync::Mutex::new(None);

/// The thread that carries out requests says the new program could not be started (the old one keeps running): the copy kept for the next start is
/// dropped and the status tells the waiting client.
pub fn request_failed(why: &str) {
    *LAST_ERROR.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((now(), why.to_string()));
    if let Some(id) = iyakki_agent::devmode::patch::live::discard_real(Path::new(crate::boot::DATA_DIR), Path::new(DIR)) {
        log::warn!("live restart: the copy kept for the next start ({id}) was dropped");
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Host for CoreHost {
    fn enabled(&self) -> bool {
        liverestart::enabled(&Paths::real())
    }

    fn blocked(&self) -> Option<String> {
        liverestart::reboot_needed(&Paths::real()).then(|| "the last live restart did not come up and was rolled back".to_string())
    }

    fn running_program(&self) -> PathBuf {
        "/proc/self/exe".into()
    }

    fn dir(&self) -> PathBuf {
        DIR.into()
    }

    fn request_core(&self, exe: &Path) -> Result<(), String> {
        liverestart::write_request(&Paths::real(), exe, now())
    }

    fn ui_supervised(&self) -> bool {
        crate::uiprocess_live::supervised()
    }

    fn running_ui(&self) -> Option<PathBuf> {
        crate::uiprocess_live::current_exe()
    }

    fn ui_pid(&self) -> Option<u32> {
        crate::uiprocess_live::child_pids(Path::new("/proc"), std::process::id()).first().copied()
    }

    fn live_phase(&self) -> Option<String> {
        liverestart::read_state(&Paths::real()).map(|s| format!("{:?}", s.phase))
    }

    fn uptime_secs(&self) -> f64 {
        iyakki_core_local::doctorsys::uptime_secs() as f64
    }

    fn last_error(&self) -> Option<(u64, String)> {
        LAST_ERROR.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn restart_ui(&self, exe: &Path) -> Result<(), String> {
        crate::uiprocess_live::request_restart(exe)
    }
}
