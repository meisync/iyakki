//! DEV TOOLS on the UI SDK, the shell's side: the app's `DevToolsPort` over the same readers the usual DEV TOOLS screen uses (`devtools/mod.rs`: the person's
//! file rules, the picture writer and the clock for a saved QR picture, the audit line, the clipboard, and the shell's two network tools that open sockets,
//! `devtools/net.rs`). The app is the crate `iyakki-app-devtools`; the tile that carries it is `sdk_apps::DevToolsTile`, the person's choice under the id
//! `devtools` (`display_sdk_apps_set` with app `devtools`); the usual screen (`devtools/mod.rs` over `iyakki-tile-devtools`) stays the default.
//!
//! The network checks run on the threads `net.rs` starts, as in the usual screen; the app asks for what they wrote on every tick (`net_poll`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_ui_sdk::devtools::{uuid_time, DevToolsPort, NetState};

use super::devtools::net;
use super::AppCx;

pub struct CoreDevToolsPort {
    cx: AppCx,
    job: Option<Arc<net::Job>>,
}

impl CoreDevToolsPort {
    pub fn new(cx: &AppCx) -> CoreDevToolsPort {
        // the system's random bytes for UUIDs (the agent's generator: a tile does not read the kernel's devices itself)
        uuid_time::set_random(|n| crate::agent().sharedfolder_random_hex(n));
        CoreDevToolsPort { cx: cx.clone(), job: None }
    }

    fn home_pictures(&self) -> PathBuf {
        PathBuf::from(format!("/home/{}", self.cx.session.user)).join("Pictures")
    }

    fn replace(&mut self, j: Arc<net::Job>) {
        if let Some(old) = self.job.replace(j) {
            old.stop();
        }
    }
}

impl DevToolsPort for CoreDevToolsPort {
    fn read_text_file(&mut self, path: &str, max: u64) -> Result<String, String> {
        // the person's file rules, the size check and the read are the core's (F-SDK-1300): the program never opens the file
        let (core, user) = (&self.cx.core, &self.cx.session.user);
        let meta = core.port_files().stat(user, path).map_err(|e| format!("Cannot read {path}: {e}"))?;
        if !meta.is_file || meta.len > max {
            return Err(format!("{path} is not a file of at most {} MB.", max / 1024 / 1024));
        }
        let b = core.port_files().read(user, path, max).map_err(|e| format!("Cannot read {path}: {e}"))?;
        String::from_utf8(b).map_err(|_| format!("{path} is not UTF-8 text."))
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let dir = self.home_pictures();
        let path = super::chatpic::save_file(&self.cx.session.policy, &self.cx.session.user, Path::new(&dir), name, bytes)?;
        crate::camera::own::give_saved(&path);
        Ok(path.display().to_string())
    }

    fn png_with_dpi(&mut self, w: u32, h: u32, rgba: &[u8], dpi: f32) -> Result<Vec<u8>, String> {
        crate::camera::pixels::png_with_dpi(w, h, rgba, dpi)
    }

    fn stamp(&mut self) -> String {
        crate::camera::stamp()
    }

    fn audit(&mut self, action: &str, detail: &str) {
        self.cx.audit.record(&self.cx.session.user, action, detail);
    }

    fn net_ping(&mut self, host: &str, count: usize) -> Result<(), String> {
        let j = net::start_ping(host, count)?;
        self.replace(j);
        Ok(())
    }

    fn net_ports(&mut self, host: &str, spec: &str) -> Result<(), String> {
        let j = net::start_ports(host, spec)?;
        self.replace(j);
        Ok(())
    }

    fn net_poll(&mut self) -> Option<NetState> {
        let j = self.job.as_ref()?;
        let st = NetState { text: j.text(), finished: j.finished() };
        if st.finished {
            self.job = None;
        }
        Some(st)
    }

    fn net_stop(&mut self) {
        if let Some(j) = &self.job {
            j.stop();
        }
    }

    fn clipboard_paste(&mut self) -> Option<String> {
        crate::ui::clipboard::paste()
    }

    fn clipboard_copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_is_not_running_has_no_state_and_stop_is_harmless() {
        let cx = crate::apps::tests::cx_with_admin_store("devtools-sdk-port");
        let mut p = CoreDevToolsPort::new(&cx);
        assert!(p.net_poll().is_none());
        p.net_stop();
        assert!(p.net_ports("127.0.0.1", "not a port").is_err(), "a bad spec is refused in words");
        assert!(p.net_poll().is_none());
    }

    #[test]
    fn a_file_outside_the_accounts_rules_is_refused_in_words() {
        let cx = crate::apps::tests::cx_with_admin_store("devtools-sdk-port");
        let mut p = CoreDevToolsPort::new(&cx);
        let e = p.read_text_file("/etc/shadow", 1000).unwrap_err();
        assert!(e.contains("/etc/shadow"), "the refusal names the file: {e}");
    }
}
