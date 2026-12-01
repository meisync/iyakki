//! The mode of `iyakki-connect window` (F-SDK-1423, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 5 and 8, EXPERIMENTAL): `--mode browser` (the
//! default) is the person's own browser tied to the instance by this program (the loopback window, the pinned connection, the device key here);
//! `--mode pixel` opens the instance's own screen-picture page and `--mode frame` its frame page in the installed browser, without the window.
//!
//! The mode asked for is kept per instance in `<config>/instance-modes.json` (no secret in it), so the next `window NAME` starts the way the person
//! last chose. When the person's own browser mode cannot be served (the instance answers 404 or nothing for the page, because client connections
//! are off there), the program does NOT go on silently: it says so on the screen in words with the reason, and opens the screen picture of the
//! instance instead. The certificate of that page is not pinned by the browser the way the window pins it: the program prints the pinned fingerprint
//! to compare with the browser's warning.

use std::path::{Path, PathBuf};
use std::time::Duration;

use iyakki_link::cloudclient::Target;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Browser,
    Pixel,
    Frame,
}

impl Mode {
    pub const WORDS: &'static str = "browser, pixel or frame";

    pub fn word(self) -> &'static str {
        match self {
            Mode::Browser => "browser",
            Mode::Pixel => "pixel",
            Mode::Frame => "frame",
        }
    }

    pub fn parse(w: &str) -> Option<Mode> {
        match w.trim().to_ascii_lowercase().as_str() {
            "browser" | "my-browser" | "connect" => Some(Mode::Browser),
            "pixel" | "pixel-stream" | "screen" => Some(Mode::Pixel),
            "frame" | "proxy" => Some(Mode::Frame),
            _ => None,
        }
    }

    /// The path of the instance's page for this mode when the window is not used.
    pub fn path(self) -> &'static str {
        match self {
            Mode::Browser | Mode::Pixel => "/",
            Mode::Frame => "/frame/",
        }
    }
}

/// `--mode WORD` among the arguments: `Ok(None)` when it is absent, an error naming the three words when it is not one of them.
pub fn from_args(rest: &[String]) -> Result<Option<Mode>, String> {
    let Some(i) = rest.iter().position(|a| a == "--mode") else { return Ok(None) };
    let w = rest.get(i + 1).ok_or_else(|| format!("--mode needs a word: {}", Mode::WORDS))?;
    Mode::parse(w).map(Some).ok_or_else(|| format!("{w:?} is not a mode: use {}", Mode::WORDS))
}

/// The mode last asked for per instance (`<config>/instance-modes.json`).
pub struct Saved {
    path: PathBuf,
}

impl Saved {
    pub fn new(config_dir: &Path) -> Saved {
        Saved { path: config_dir.join("instance-modes.json") }
    }

    fn all(&self) -> serde_json::Map<String, serde_json::Value> {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn get(&self, addr: &str) -> Option<Mode> {
        self.all().get(addr).and_then(|v| v.as_str()).and_then(Mode::parse)
    }

    pub fn set(&self, addr: &str, mode: Mode) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        let mut m = self.all();
        m.insert(addr.to_string(), serde_json::Value::String(mode.word().into()));
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::Value::Object(m).to_string()).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

/// Can the instance serve its own-browser page?
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Served,
    /// No, for this reason in words.
    NotServed(String),
}

/// Ask the instance (over the pinned connection, nothing secret sent) for the page of the own-browser mode.
pub fn probe(t: &Target) -> Probe {
    match iyakki_link::pinned::get(t, "/connect", Duration::from_secs(6)) {
        Ok(r) if r.status == 200 => Probe::Served,
        Ok(r) if r.status == 404 => Probe::NotServed("the instance answers 404 for it: client connections (experimental) are off there (Settings, Remote access, Connect a client)".into()),
        Ok(r) => Probe::NotServed(format!("the instance answered {} for it", r.status)),
        Err(e) => Probe::NotServed(e.text().to_string()),
    }
}

/// What to do with the mode asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub asked: Mode,
    /// The mode the person gets.
    pub shown: Mode,
    /// `None`: the loopback window of the program (own-browser mode); else the address to open in the browser.
    pub direct: Option<String>,
    /// Said on the screen, loud, when the mode asked for is not the one shown.
    pub notice: Option<String>,
}

/// The plan for `asked`. `probe` is the answer of [`probe`] (only read for the own-browser mode).
pub fn plan(asked: Mode, probe: &Probe, addr: &str) -> Plan {
    let direct = |m: Mode| Some(format!("https://{addr}{}", m.path()));
    match (asked, probe) {
        (Mode::Browser, Probe::Served) => Plan { asked, shown: Mode::Browser, direct: None, notice: None },
        (Mode::Browser, Probe::NotServed(why)) => Plan {
            asked,
            shown: Mode::Pixel,
            direct: direct(Mode::Pixel),
            notice: Some(format!("Your own browser mode is not available on {addr}: {why}. Showing the screen picture of the machine in your browser instead; sign in there with your account. The browser will warn about the certificate: compare it with the fingerprint printed above.")),
        },
        (m, _) => Plan { asked, shown: m, direct: direct(m), notice: None },
    }
}

#[cfg(test)]
#[path = "mode_tests.rs"]
mod tests;
