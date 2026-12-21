//! "Serve this desktop to browsers" (Settings -> Remote access): the switch, the port and what the page shows. The listener itself
//! is the browser front end (`iyakki-remote`); the thread that opens and closes it with the switch, and the firewall rule, are in
//! `iyakki_remote::webswitch`.
//!
//! * Off by default. Always HTTPS (the certificate is the one in `<data>/tls`, self-signed the first time); plain HTTP stays a
//!   boot-time choice (`iyakki.web=http:...`, for a proxy that does the TLS) and is never offered by the switch.
//! * Signing in uses this machine's accounts. The switch is refused while no administrator account with a password exists.
//! * When the front end was already started at boot (`iyakki.web`, `--web`, `IYAKKI_WEB`) the switch does not start a second one:
//!   it says "on (set at boot)" and leaves that one alone.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 8443;
pub const STATUS_FILE: &str = "webaccess.json";
/// Startup registry id of the listener (Settings -> Startup).
pub const SERVICE_ID: &str = "webaccess";

/// What the audit line says and the page repeats before the person switches it on.
pub const EXPOSES: &str = "Anyone on this network who knows a sign-in can use this desktop. Sign-in uses this machine's accounts, so every account with a password can open its own session from another computer. Traffic is encrypted (HTTPS); the first time, compare the certificate fingerprint below.";

/// What Stop asks of the caller (D-RA-STOP): close at once, or put the lock-out question first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopPlan {
    Close,
    Ask,
}

/// The error text of `Services::stop_web_access` when the question has to be asked first (a computer with no screen and a boot door open).
pub const STOP_NEEDS_CARD: &str = "needs the question: this is the only way to reach this computer";

/// The question of the card (a computer with no screen), word for word from the owner's decision.
pub const STOP_CARD: &str = "This is the only way to reach this computer. Closing it locks you out unless you have another way in (a screen, SSH or the dev client). Close it?";

/// Which starter opened a door: the front end of the boot option, or the first-run adopt page (each owns its own firewall rule, D-FABLE-01).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorKind {
    Boot,
    Adopt,
}

/// The listeners of the web front end that the switch does not own: the one started at boot (`iyakki.web`, `--web`, `IYAKKI_WEB`) and the one the first-run
/// adopt page starts. Each registers a way to close it; Stop calls them (KI-3964). Kept as a value so the rules are tested without global state.
#[derive(Default)]
pub struct Doors {
    open: Mutex<Vec<(u64, u16, DoorKind, Box<dyn Fn() + Send + Sync>)>>,
    next: std::sync::atomic::AtomicU64,
    closed: AtomicBool,
    screen: Mutex<Option<Box<dyn Fn() -> bool + Send + Sync>>>,
}

impl Doors {
    /// The door's number, for [`Doors::forget`].
    pub fn register(&self, port: u16, stop: Box<dyn Fn() + Send + Sync>) -> u64 {
        self.register_kind(port, DoorKind::Boot, stop)
    }
    pub fn register_kind(&self, port: u16, kind: DoorKind, stop: Box<dyn Fn() + Send + Sync>) -> u64 {
        self.closed.store(false, Ordering::SeqCst);
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.open.lock().unwrap_or_else(PoisonError::into_inner).push((id, port, kind, stop));
        id
    }
    /// The open doors with the starter of each.
    pub fn listed(&self) -> Vec<(u16, DoorKind)> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(_, p, k, _)| (*p, *k)).collect()
    }
    /// The door closed by itself (the adopt page ended because the first administrator exists): it is no longer listed.
    pub fn forget(&self, id: u64) {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).retain(|(i, _, _, _)| *i != id);
    }
    pub fn ports(&self) -> Vec<u16> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(_, p, _, _)| *p).collect()
    }
    pub fn first_port(&self) -> Option<u16> {
        self.ports().first().copied()
    }
    /// Close every door; the ports that were closed. A second call closes nothing.
    pub fn close_all(&self) -> Vec<u16> {
        let doors = std::mem::take(&mut *self.open.lock().unwrap_or_else(PoisonError::into_inner));
        let ports: Vec<u16> = doors.iter().map(|(_, p, _, _)| *p).collect();
        for (_, _, _, stop) in &doors {
            stop();
        }
        if !ports.is_empty() {
            self.closed.store(true, Ordering::SeqCst);
        }
        ports
    }
    /// A Stop closed a boot door and none was opened since: the page says it stays closed until the next start.
    pub fn was_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    pub fn set_screen_probe(&self, f: Box<dyn Fn() -> bool + Send + Sync>) {
        *self.screen.lock().unwrap_or_else(PoisonError::into_inner) = Some(f);
    }
    /// Does this computer have a screen? False until the core says so (a computer that never said is treated as headless: it asks first).
    pub fn has_screen(&self) -> bool {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|f| f())
    }
    /// `switch_listens`: the switch itself is on (its own listener is open). With no screen, closing any listener asks first.
    pub fn stop_plan(&self, screen: bool, switch_listens: bool, confirmed: bool) -> StopPlan {
        if (self.ports().is_empty() && !switch_listens) || screen || confirmed { StopPlan::Close } else { StopPlan::Ask }
    }
}

fn doors() -> &'static Doors {
    static D: OnceLock<Doors> = OnceLock::new();
    D.get_or_init(Doors::default)
}

/// A front end that the switch does not own listens on `port` and `stop` closes it. Called by the starter (boot option, adopt page).
pub fn register_boot_door(port: u16, stop: Box<dyn Fn() + Send + Sync>) -> u64 {
    doors().register(port, stop)
}

/// The same for the first-run adopt page.
pub fn register_adopt_door(port: u16, stop: Box<dyn Fn() + Send + Sync>) -> u64 {
    doors().register_kind(port, DoorKind::Adopt, stop)
}

/// The open doors and who started each.
pub fn boot_doors() -> Vec<(u16, DoorKind)> {
    doors().listed()
}

/// A door that ended by itself is no longer listed.
pub fn forget_boot_door(id: u64) {
    doors().forget(id);
}

/// The port of the front end started at boot, if there is one.
pub fn boot_port() -> Option<u16> {
    doors().first_port()
}

/// The ports of every door that is open.
pub fn boot_ports() -> Vec<u16> {
    doors().ports()
}

/// Close every door (Stop). The ports closed.
pub fn close_boot_doors() -> Vec<u16> {
    doors().close_all()
}

pub fn boot_closed() -> bool {
    doors().was_closed()
}

/// The core says how to tell that this computer has a screen (`iyakki-core`, from the same fact the boot screen uses).
pub fn set_screen_probe(f: Box<dyn Fn() -> bool + Send + Sync>) {
    doors().set_screen_probe(f);
}

pub fn has_screen() -> bool {
    doors().has_screen()
}

/// Stop's decision for this computer now.
pub fn stop_plan(switch_listens: bool, confirmed: bool) -> StopPlan {
    doors().stop_plan(has_screen(), switch_listens, confirmed)
}

/// What the audit line `webaccess.stopped` says: counts and ports, nothing else.
pub fn stopped_detail(closed: &[u16]) -> String {
    match closed {
        [] => "the switch is off; no boot listener was open".into(),
        [p] => format!("the switch is off; closed 1 boot listener: port {p}"),
        many => format!("the switch is off; closed {} boot listeners: ports {}", many.len(), many.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")),
    }
}

/// The port to use for a stored value (0: the default).
pub fn effective_port(stored: u16) -> u16 {
    if stored == 0 { DEFAULT_PORT } else { stored }
}

/// A port a person may choose: 1024 to 65535 (ports below belong to the system's own services).
pub fn check_port(p: u16) -> Result<u16, String> {
    if p == 0 {
        return Ok(0);
    }
    if p < 1024 {
        return Err("Choose a port from 1024 to 65535 (lower ports belong to the system's own services).".into());
    }
    Ok(p)
}

/// Parse the text of the port field: empty means the default.
pub fn parse_port(t: &str) -> Result<u16, String> {
    let t = t.trim();
    if t.is_empty() {
        return Ok(0);
    }
    let p: u16 = t.parse().map_err(|_| "The port is a number from 1024 to 65535.".to_string())?;
    check_port(p)
}

/// Is there an administrator who can sign in with a password? (`users`: `(is administrator, has a password hash)`.)
pub fn has_admin_password(users: impl IntoIterator<Item = (bool, bool)>) -> bool {
    users.into_iter().any(|(admin, hash)| admin && hash)
}

/// What the listener reports about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Listening now.
    pub listening: bool,
    pub port: u16,
    /// The listener was started at boot, not by the switch.
    pub boot: bool,
    /// Why it is not listening although it is wanted (port in use, certificate), else empty.
    pub error: String,
    /// A Stop closed the front end of the boot (it is not opened again until the next start); the page says so.
    #[serde(default)]
    pub boot_closed: bool,
}

impl Status {
    /// One line for the screens, given whether the switch is on.
    pub fn line(&self, switch_on: bool) -> String {
        if self.listening && self.boot {
            format!("on (set at boot), port {}", self.port)
        } else if self.listening {
            format!("on, port {}", self.port)
        } else if !self.error.is_empty() {
            format!("not listening: {}", self.error)
        } else if switch_on {
            "starting".into()
        } else if self.boot_closed {
            "off: nothing listens (the boot front end stays closed until the next start)".into()
        } else {
            "off: nothing listens".into()
        }
    }
}

pub fn write_status(dir: &Path, s: &Status) {
    if let Ok(t) = serde_json::to_string(s) {
        let _ = iyakki_schema::write_atomic(&dir.join(STATUS_FILE), t.as_bytes(), 0o644);
    }
}

/// The status as the watcher last wrote it; a front end started at boot counts as listening even if the watcher is not running.
pub fn read_status(dir: &Path) -> Status {
    let mut s: Status = std::fs::read_to_string(dir.join(STATUS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if let Some(p) = boot_port() {
        s = Status { listening: true, port: p, boot: true, error: String::new(), boot_closed: false };
    }
    s
}

/// The addresses to type in a browser: the stable name first (`<label>.local`), then each IPv4 address (loopback left out).
/// The machine's IPv4 addresses without loopback (what the page offers as addresses to open).
pub fn local_ips() -> Vec<String> {
    iyakki_devctl::ipv4_addresses().into_iter().map(|(_, ip)| ip).filter(|ip| !ip.starts_with("127.")).collect()
}

pub fn urls(label: &str, ips: &[String], port: u16) -> Vec<String> {
    let mut v = vec![format!("https://{label}.local:{port}")];
    for ip in ips.iter().filter(|i| !i.starts_with("127.")) {
        let u = format!("https://{ip}:{port}");
        if !v.contains(&u) {
            v.push(u);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_default_and_limits() {
        assert_eq!(effective_port(0), 8443);
        assert_eq!(effective_port(9000), 9000);
        assert_eq!(parse_port(""), Ok(0));
        assert_eq!(parse_port(" 9443 "), Ok(9443));
        assert!(parse_port("80").is_err() && parse_port("abc").is_err() && parse_port("70000").is_err());
    }

    #[test]
    fn needs_an_administrator_with_a_password() {
        assert!(!has_admin_password([]));
        assert!(!has_admin_password([(false, true), (true, false)]));
        assert!(has_admin_password([(false, false), (true, true)]));
    }

    #[test]
    fn the_status_line_says_what_is_happening() {
        let mut s = Status::default();
        assert_eq!(s.line(false), "off: nothing listens");
        assert_eq!(s.line(true), "starting");
        s.error = "port 8443 is in use".into();
        assert!(s.line(true).contains("port 8443 is in use"));
        s = Status { listening: true, port: 8443, boot: true, error: String::new(), ..Status::default() };
        assert_eq!(s.line(true), "on (set at boot), port 8443");
        s.boot = false;
        assert_eq!(s.line(true), "on, port 8443");
    }


    #[test]
    fn stop_with_a_screen_closes_every_boot_door_and_says_which() {
        let d = Doors::default();
        let log = std::sync::Arc::new(Mutex::new(Vec::new()));
        for port in [8443u16, 9443] {
            let l = log.clone();
            d.register(port, Box::new(move || l.lock().unwrap().push(port)));
        }
        assert_eq!(d.ports(), vec![8443, 9443]);
        assert_eq!(d.first_port(), Some(8443));
        assert_eq!(d.stop_plan(true, false, false), StopPlan::Close);
        assert_eq!(d.close_all(), vec![8443, 9443]);
        assert_eq!(*log.lock().unwrap(), vec![8443, 9443]);
        assert!(d.ports().is_empty() && d.first_port().is_none() && d.was_closed());
        assert_eq!(d.close_all(), Vec::<u16>::new(), "a second Stop closes nothing");
    }

    #[test]
    fn stop_without_a_screen_asks_first_unless_it_was_answered_yes_or_nothing_listens() {
        let d = Doors::default();
        assert_eq!(d.stop_plan(false, false, false), StopPlan::Close, "nothing listens: nothing to lock anybody out of");
        assert_eq!(d.stop_plan(false, true, false), StopPlan::Ask, "the switch's own listener is the only way in too");
        assert_eq!(d.stop_plan(true, true, false), StopPlan::Close, "a screen: no card");
        d.register(8443, Box::new(|| {}));
        assert_eq!(d.stop_plan(false, false, false), StopPlan::Ask);
        assert_eq!(d.stop_plan(false, false, true), StopPlan::Close, "a yes");
        assert_eq!(d.stop_plan(true, false, false), StopPlan::Close, "a screen: no card");
        assert!(!d.was_closed(), "planning closes nothing");
    }

    #[test]
    fn the_status_line_says_the_boot_front_end_stays_closed_after_a_stop() {
        let s = Status { boot_closed: true, ..Status::default() };
        assert_eq!(s.line(false), "off: nothing listens (the boot front end stays closed until the next start)");
        assert_eq!(s.line(true), "starting");
        let on = Status { listening: true, port: 8443, boot_closed: true, ..Status::default() };
        assert_eq!(on.line(true), "on, port 8443");
    }

    #[test]
    fn the_stopped_audit_detail_names_ports_and_no_secrets() {
        assert_eq!(stopped_detail(&[8443]), "the switch is off; closed 1 boot listener: port 8443");
        assert_eq!(stopped_detail(&[8443, 9443]), "the switch is off; closed 2 boot listeners: ports 8443, 9443");
        assert_eq!(stopped_detail(&[]), "the switch is off; no boot listener was open");
    }

    #[test]
    fn the_screen_probe_defaults_to_no_screen() {
        let d = Doors::default();
        assert!(!d.has_screen());
        d.set_screen_probe(Box::new(|| true));
        assert!(d.has_screen());
    }

    #[test]
    fn urls_list_the_name_then_the_addresses_without_loopback() {
        let u = urls("iyakki-0a1b2c", &["127.0.0.1".into(), "192.0.2.10".into(), "192.0.2.10".into()], 8443);
        assert_eq!(u, vec!["https://iyakki-0a1b2c.local:8443", "https://192.0.2.10:8443"]);
    }

    #[test]
    fn status_round_trips_through_the_file() {
        let d = std::env::temp_dir().join(format!("iyakki-webaccess-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = Status { listening: false, port: 9443, boot: false, error: "in use".into(), boot_closed: false };
        write_status(&d, &s);
        assert_eq!(read_status(&d), s);
        let _ = std::fs::remove_dir_all(&d);
    }
}
