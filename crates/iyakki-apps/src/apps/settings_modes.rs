//! Settings -> Remote access -> "Remote client mode (EXPERIMENTAL)" (F-SDK-1424, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 7): how a browser on another
//! computer shows this machine (the frame, the screen picture, the person's own browser). The choices belong to the core: the program `iyakki-ui` asks
//! it over the socket (`iyakki_shared::remotemodes::client`, which names the person and is held by the core to the account signed in on the connection);
//! a build with the shell inside the core reads and writes the same file through a book of its own. The audit line `remote.mode.set` (old and new) is
//! written by the book, never by this page.
//!
//! This file is shared by the old page (`settings_remote.rs`) and the real port of the SDK page (`settings_adapters/netservices.rs`).

use std::path::Path;
use std::sync::Arc;

use iyakki_shared::remotemodes::{Mode, ModeBook, ModeEnv, ModeStatus, Readiness};

/// The book of this process, for a build that has no socket (the core's own process).
struct LocalEnv {
    user: String,
    admin: bool,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ModeEnv for LocalEnv {
    fn readiness(&self, mode: Mode, who: &str) -> Readiness {
        iyakki_shared::remotemodes::installed_readiness(mode, who)
    }
    fn is_admin(&self, who: &str) -> bool {
        self.admin && who == self.user
    }
    fn audit(&self, _who: &str, action: &str, detail: &str) {
        (self.audit)(action, detail)
    }
}

/// Where the choices are read and written.
pub(crate) struct Modes {
    user: String,
    admin: bool,
    root: std::path::PathBuf,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl Modes {
    pub(crate) fn new(user: &str, admin: bool, root: &Path, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Modes {
        Modes { user: user.to_string(), admin, root: root.to_path_buf(), audit }
    }

    /// A page that writes its audit lines itself (the old page): the book's lines are kept in the returned list and the page writes them.
    pub(crate) fn collecting(user: &str, admin: bool, root: &Path) -> (Modes, Arc<std::sync::Mutex<Vec<(String, String)>>>) {
        let lines: Arc<std::sync::Mutex<Vec<(String, String)>>> = Arc::default();
        let sink = lines.clone();
        (Modes::new(user, admin, root, Arc::new(move |a, d| sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((a.to_string(), d.to_string())))), lines)
    }

    fn book(&self) -> ModeBook {
        ModeBook::open(&self.root, Arc::new(LocalEnv { user: self.user.clone(), admin: self.admin, audit: self.audit.clone() }))
    }

    pub(crate) fn status(&self) -> Result<ModeStatus, String> {
        match iyakki_shared::remotemodes::client() {
            Some(c) => c.status(&self.user),
            None => Ok(self.book().status(&self.user)),
        }
    }

    /// Choose a mode: `machine` is the machine's default (administrators), else the person's own (`default` goes back to the machine's).
    pub(crate) fn set(&self, machine: bool, name: &str) -> Result<ModeStatus, String> {
        let mode = if name == "default" { None } else { Some(Mode::parse(name).ok_or_else(|| format!("{name} is not a remote client mode"))?) };
        match (iyakki_shared::remotemodes::client(), machine) {
            (Some(c), true) => c.set_default(&self.user, mode.ok_or("The machine default is one of the three modes.")?),
            (Some(c), false) => c.set_person(&self.user, mode),
            (None, true) => self.book().set_default(&self.user, mode.ok_or("The machine default is one of the three modes.")?).map_err(|e| e.to_string()),
            (None, false) => self.book().set_person(&self.user, mode).map_err(|e| e.to_string()),
        }
    }

    /// The lines of the page: `(text, kind)` where kind is 0 for a heading, 1 for text, 2 for a warning, 3 for a good state.
    pub(crate) fn lines(&self) -> Vec<(String, u8)> {
        let mut v = vec![
            ("Remote client mode (EXPERIMENTAL)".to_string(), 0),
            ("How a browser on another computer shows this machine: the Frame (plain pages, the least data), the Screen picture (every app, the most data) or My browser (your own browser, tied to this machine by the IYAKKI connect program). Experimental and off by default: it is only reachable while Serve this desktop to browsers is on. When the mode asked for cannot be served, the browser says so and shows the screen picture.".to_string(), 1),
        ];
        match self.status() {
            Err(e) => v.push((format!("The remote client modes are not available: {e}"), 2)),
            Ok(st) => {
                v.push((format!("Machine default: {}", st.machine_default.label()), 1));
                v.push((st.person.map_or("Your own choice: none, you follow the machine default".to_string(), |m| format!("Your own choice: {}", m.label())), 1));
                v.push((st.serving.map_or("Served now: nothing (see the reasons below)".to_string(), |m| format!("Served now: {}", m.label())), if st.serving.is_some() { 3 } else { 2 }));
                for r in &st.rows {
                    if r.ready {
                        v.push((format!("{}: ready. {}", r.label, r.cost), 1));
                    } else {
                        v.push((format!("{}: not ready ({}): {}", r.label, r.code.map_or("", |c| c.as_str()), r.reason), 2));
                    }
                }
                if let Some(f) = st.last_fallback {
                    v.push((format!("Last fallback: {}", f.banner.text), 2));
                }
                v.push(("v changes your own choice, V (administrators) the machine's default. Every change is written to the audit log with the old and the new mode.".to_string(), 1));
            }
        }
        v
    }

    /// The next word after the current choice (`machine`: frame, pixel, browser; own: frame, pixel, browser, default).
    pub(crate) fn next(&self, machine: bool) -> &'static str {
        const W: [&str; 4] = ["frame", "pixel", "browser", "default"];
        let Ok(st) = self.status() else { return "frame" };
        let now = if machine { st.machine_default.name() } else { st.person.map_or("default", Mode::name) };
        let at = W.iter().position(|w| *w == now).unwrap_or(0);
        W[(at + 1) % if machine { 3 } else { 4 }]
    }
}
