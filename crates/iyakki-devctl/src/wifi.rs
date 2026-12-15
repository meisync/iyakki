//! WiFi: finding networks (`iw` scan), remembering the ones a person joined, and writing the supplicant's configuration for
//! all of them so the machine joins whichever is in range. Parsing and writing are plain functions (tested with real `iw`
//! output); only [`Wifi::scan`] and [`Wifi::apply`] run programs, and they look in a folder the tests can put stand-ins in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Security {
    Open,
    /// WEP (obsolete and broken: shown, never joined from here).
    Wep,
    /// The first WPA (TKIP).
    Wpa,
    Wpa2,
    Wpa2Wpa3,
    Wpa3,
    /// A company or school network that needs a user name and certificate.
    Enterprise,
}

impl Security {
    pub fn label(self) -> &'static str {
        match self {
            Security::Open => "open",
            Security::Wep => "WEP",
            Security::Wpa => "WPA",
            Security::Wpa2 => "WPA2",
            Security::Wpa2Wpa3 => "WPA2/WPA3",
            Security::Wpa3 => "WPA3",
            Security::Enterprise => "enterprise",
        }
    }

    /// Can be joined with just a passphrase (or nothing).
    pub fn joinable(self) -> bool {
        !matches!(self, Security::Wep | Security::Enterprise)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ap {
    pub ssid: String,
    pub bssid: String,
    pub freq_mhz: u32,
    pub signal_dbm: f32,
    pub security: Security,
    /// This is the network the machine is joined to now.
    pub connected: bool,
}

impl Ap {
    /// 0 to 4 bars from the signal strength.
    pub fn bars(&self) -> usize {
        match self.signal_dbm {
            s if s >= -55.0 => 4,
            s if s >= -67.0 => 3,
            s if s >= -75.0 => 2,
            s if s >= -85.0 => 1,
            _ => 0,
        }
    }

    pub fn band(&self) -> &'static str {
        if self.freq_mhz >= 5925 { "6 GHz" } else if self.freq_mhz >= 4900 { "5 GHz" } else { "2.4 GHz" }
    }
}

/// `iw` writes names it cannot show as `\xNN`; turn them back into characters.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() + 0 && b[i + 1] == b'x' && b[i + 2].is_ascii_hexdigit() && b[i + 3].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The networks in the output of `iw dev <interface> scan`: one entry per network name (the strongest access point of it),
/// the best signal first. Hidden networks (no name) are left out.
pub fn parse_scan(text: &str) -> Vec<Ap> {
    struct Cur {
        bssid: String,
        connected: bool,
        freq: u32,
        signal: f32,
        ssid: String,
        privacy: bool,
        in_rsn: bool,
        rsn: bool,
        wpa: bool,
        psk: bool,
        sae: bool,
        eap: bool,
    }
    fn finish(c: Cur, out: &mut Vec<Ap>) {
        let ssid = c.ssid.trim_matches('\0').to_string();
        if ssid.is_empty() || ssid.chars().all(|ch| ch == '\0') {
            return;
        }
        let security = if c.eap {
            Security::Enterprise
        } else if c.rsn && c.sae && c.psk {
            Security::Wpa2Wpa3
        } else if c.rsn && c.sae {
            Security::Wpa3
        } else if c.rsn {
            Security::Wpa2
        } else if c.wpa {
            Security::Wpa
        } else if c.privacy {
            Security::Wep
        } else {
            Security::Open
        };
        out.push(Ap { ssid, bssid: c.bssid, freq_mhz: c.freq, signal_dbm: c.signal, security, connected: c.connected });
    }
    let mut all: Vec<Ap> = Vec::new();
    let mut cur: Option<Cur> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("BSS ") {
            if let Some(c) = cur.take() {
                finish(c, &mut all);
            }
            let bssid: String = rest.chars().take_while(|c| c.is_ascii_hexdigit() || *c == ':').collect();
            cur = Some(Cur { bssid, connected: rest.contains("-- associated"), freq: 0, signal: -100.0, ssid: String::new(), privacy: false, in_rsn: false, rsn: false, wpa: false, psk: false, sae: false, eap: false });
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        let t = line.trim();
        if let Some(v) = t.strip_prefix("freq:") {
            c.freq = v.trim().parse::<f32>().unwrap_or(0.0) as u32;
        } else if let Some(v) = t.strip_prefix("signal:") {
            c.signal = v.trim().split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(-100.0);
        } else if let Some(v) = t.strip_prefix("SSID:") {
            c.ssid = unescape(v.trim_start_matches(' '));
        } else if t.starts_with("capability:") {
            c.privacy = t.contains("Privacy");
        } else if t.starts_with("RSN:") {
            c.rsn = true;
            c.in_rsn = true;
        } else if t.starts_with("WPA:") {
            c.wpa = true;
            c.in_rsn = true;
        } else if t.contains("Authentication suites:") {
            if c.in_rsn {
                c.psk |= t.contains("PSK");
                c.sae |= t.contains("SAE");
                c.eap |= t.contains("IEEE 802.1X") || t.contains("EAP");
            }
        } else if !line.starts_with('\t') || (t.ends_with(':') && !t.starts_with('*')) {
            // another information element starts: leave the security block
            if !(t.starts_with("RSN:") || t.starts_with("WPA:")) && !t.starts_with('*') && !t.is_empty() && line.starts_with('\t') && !line.starts_with("\t\t") {
                c.in_rsn = false;
            }
        }
    }
    if let Some(c) = cur.take() {
        finish(c, &mut all);
    }
    // one entry per name: the strongest
    let mut best: Vec<Ap> = Vec::new();
    for ap in all {
        match best.iter_mut().find(|b| b.ssid == ap.ssid) {
            Some(b) => {
                let connected = b.connected || ap.connected;
                if ap.signal_dbm > b.signal_dbm {
                    *b = ap;
                }
                b.connected = connected;
            }
            None => best.push(ap),
        }
    }
    best.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal_dbm.partial_cmp(&a.signal_dbm).unwrap_or(std::cmp::Ordering::Equal)));
    best
}

/// A name the supplicant's file can hold: 1 to 32 bytes of printable text with no quotes, backslashes or line breaks.
pub fn valid_ssid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && !s.chars().any(|c| c.is_control() || c == '"' || c == '\\')
}

pub fn valid_passphrase(s: &str) -> bool {
    (8..=63).contains(&s.chars().count()) && s.is_ascii() && !s.chars().any(|c| c.is_control() || c == '"' || c == '\\')
}

/// A network the machine knows how to join.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub ssid: String,
    /// The key as 64 hexadecimal characters (made from the passphrase, which is not kept) for WPA and WPA2 networks.
    #[serde(default)]
    pub psk: Option<String>,
    /// The passphrase itself, kept only for WPA3 networks (they need it as it is).
    #[serde(default)]
    pub passphrase: Option<String>,
    /// The network does not announce its name (the supplicant has to ask for it).
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub added: i64,
    /// A WPA enterprise login (kept in this owner-only file because the network has to come up before anyone signs in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enterprise: Option<crate::wifi_ext::Enterprise>,
    /// A WEP key as typed (WEP is broken: joined only after a plain warning).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wep_key: Option<String>,
}

impl Known {
    /// The entry for a WPA enterprise network (checked the way the supplicant block is).
    pub fn new_enterprise(ssid: &str, hidden: bool, e: crate::wifi_ext::Enterprise, now: i64) -> Result<Known, String> {
        crate::wifi_ext::enterprise_block(ssid, hidden, 1, &e)?;
        Ok(Known { ssid: ssid.to_string(), psk: None, passphrase: None, hidden, added: now, enterprise: Some(e), wep_key: None })
    }

    /// The entry for a WEP network.
    pub fn new_wep(ssid: &str, key: &str, hidden: bool, now: i64) -> Result<Known, String> {
        crate::wifi_ext::wep_block(ssid, hidden, 1, key)?;
        Ok(Known { ssid: ssid.to_string(), psk: None, passphrase: None, hidden, added: now, enterprise: None, wep_key: Some(key.to_string()) })
    }

    /// Build the entry for joining `ssid` with `passphrase` (empty for an open network) given what the network offers.
    pub fn new(ssid: &str, passphrase: &str, security: Security, hidden: bool, now: i64) -> Result<Known, String> {
        if !valid_ssid(ssid) {
            return Err("the network name must be 1 to 32 characters without quotes or backslashes".into());
        }
        if !security.joinable() {
            return Err(format!("{} networks cannot be joined from here", security.label()));
        }
        let (psk, pass) = match security {
            Security::Open => (None, None),
            Security::Wpa3 => {
                if !valid_passphrase(passphrase) {
                    return Err("the passphrase must be 8 to 63 characters (letters, digits and symbols, no quotes or backslashes)".into());
                }
                (None, Some(passphrase.to_string()))
            }
            _ => {
                if !valid_passphrase(passphrase) {
                    return Err("the passphrase must be 8 to 63 characters (letters, digits and symbols, no quotes or backslashes)".into());
                }
                (Some(iyakki_sec::wpa::wpa_psk_hex(passphrase, ssid)), None)
            }
        };
        Ok(Known { ssid: ssid.to_string(), psk, passphrase: pass, hidden, added: now, enterprise: None, wep_key: None })
    }
}

/// Join `k` now and remember it: the one path the Network page and the assistant's `wifi_join` share. Writes the entry (newest first),
/// applies the private MAC address when one is chosen for this network, writes the supplicant's file and starts it with the address
/// request. Returns the sentence to show.
pub fn join_now(w: &Wifi, store: &KnownStore, mac: &crate::mac::MacEnv, iface: &str, k: Known) -> Result<String, String> {
    let ssid = k.ssid.clone();
    store.add(k)?;
    // the private address for this network (when one is chosen) before anything is sent from the adapter
    let mode = mac.config().mode_for(crate::LinkKind::Wifi, iface, Some(&ssid));
    let (mut changed, mut note) = (false, String::new());
    if !mac.host_managed && (mode.is_private() || mac.infos().iter().any(|i| i.iface == iface && i.private)) {
        match mac.apply_now(iface, Some(&ssid), true) {
            Ok(m) => changed = !m.contains("already has"),
            Err(e) => note = format!(" Private MAC address not applied ({e}); the adapter keeps the address it has."),
        }
    }
    w.apply_with(iface, &store.list(), mode, changed)?;
    Ok(format!("Joining {ssid}. It is remembered and tried first the next time.{note}"))
}

/// The networks a person has joined, kept in one file (owner-only, in the data folder).
pub struct KnownStore {
    path: PathBuf,
}

impl KnownStore {
    pub fn new(path: &Path) -> KnownStore {
        KnownStore { path: path.into() }
    }

    /// The adapter the person chose when the computer has two or more, kept beside the saved networks (`wifi-adapter.txt`).
    pub fn chosen_adapter(&self) -> Option<String> {
        let t = std::fs::read_to_string(self.path.with_file_name("wifi-adapter.txt")).ok()?;
        let n = t.lines().next()?.trim();
        (!n.is_empty() && n.len() <= 15 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))).then(|| n.to_string())
    }

    /// Remembers the chosen adapter (`None` forgets it).
    pub fn set_chosen_adapter(&self, name: Option<&str>) -> Result<(), String> {
        let f = self.path.with_file_name("wifi-adapter.txt");
        match name {
            Some(n) => std::fs::write(&f, format!("{n}\n")).map_err(|e| e.to_string()),
            None => match std::fs::remove_file(&f) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    pub fn list(&self) -> Vec<Known> {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, v: &[Known]) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("tmp");
        let json = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(json.as_bytes())).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }

    /// Remember a network (replacing an older entry of the same name); the newest is tried first.
    pub fn add(&self, k: Known) -> Result<(), String> {
        let mut v = self.list();
        v.retain(|o| o.ssid != k.ssid);
        v.insert(0, k);
        v.truncate(50);
        self.save(&v)
    }

    pub fn forget(&self, ssid: &str) -> Result<bool, String> {
        let mut v = self.list();
        let n = v.len();
        v.retain(|o| o.ssid != ssid);
        self.save(&v)?;
        Ok(v.len() != n)
    }
}

/// The control directory the configuration names (`ctrl_interface=`): the supplicant's socket is `<CTRL_DIR>/<iface>`. Every `wpa_cli` call
/// passes it with `-p`, because on some images /var/run is not a link to /run and the program's own default finds nothing (HP, 2026-12-12).
pub const CTRL_DIR: &str = "/run/wpa_supplicant";

/// The supplicant's configuration for all the known networks, the newest with the highest priority.
pub fn wpa_conf_for(known: &[Known]) -> String {
    wpa_conf_for_mode(known, crate::mac::MacMode::Off)
}

/// The same with the scan randomisation that goes with a private MAC address (`mode` other than Off).
pub fn wpa_conf_for_mode(known: &[Known], mode: crate::mac::MacMode) -> String {
    let mut s = format!("ctrl_interface={CTRL_DIR}\nupdate_config=0\ncountry=00\n");
    s.push_str(crate::mac::supplicant_lines(mode));
    for (i, k) in known.iter().enumerate() {
        if !valid_ssid(&k.ssid) {
            continue;
        }
        if let Some(e) = &k.enterprise {
            if let Ok(b) = crate::wifi_ext::enterprise_block(&k.ssid, k.hidden, known.len() - i, e) {
                s.push_str(&b);
            }
            continue;
        }
        if let Some(w) = &k.wep_key {
            if let Ok(b) = crate::wifi_ext::wep_block(&k.ssid, k.hidden, known.len() - i, w) {
                s.push_str(&b);
            }
            continue;
        }
        s.push_str(&format!("network={{\n    ssid=\"{}\"\n    priority={}\n", k.ssid, known.len() - i));
        if k.hidden {
            s.push_str("    scan_ssid=1\n");
        }
        match (&k.psk, &k.passphrase) {
            (Some(p), _) if p.len() == 64 && p.chars().all(|c| c.is_ascii_hexdigit()) => s.push_str(&format!("    psk={p}\n    key_mgmt=WPA-PSK\n")),
            (_, Some(p)) if valid_passphrase(p) => s.push_str(&format!("    sae_password=\"{p}\"\n    psk=\"{p}\"\n    key_mgmt=SAE WPA-PSK\n    ieee80211w=2\n")),
            _ => s.push_str("    key_mgmt=NONE\n"),
        }
        s.push_str("}\n");
    }
    s
}

/// Stop every `wpa_supplicant` that runs for `iface` (its command line, read from `<proc>/<pid>/cmdline`, has `-i IFACE`) and wait for
/// each to be gone; returns how many were stopped. Never pid 0 or 1 or this process.
pub fn stop_supplicants(proc: &Path, iface: &str) -> usize {
    let me = std::process::id();
    let mut stopped = 0;
    let Ok(rd) = std::fs::read_dir(proc) else { return 0 };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if pid <= 1 || pid == me {
            continue;
        }
        let Ok(raw) = std::fs::read(e.path().join("cmdline")) else { continue };
        let args: Vec<String> = raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let is_sup = args.first().is_some_and(|a| a.rsplit('/').next() == Some("wpa_supplicant"));
        let for_iface = args.windows(2).any(|w| w[0] == "-i" && w[1] == iface);
        if !(is_sup && for_iface) {
            continue;
        }
        // SAFETY: SIGTERM to a process found by its own command line (never pid 0 or 1 or this process).
        #[cfg(unix)]
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
            for _ in 0..30 {
                if libc::kill(pid as libc::pid_t, 0) != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if libc::kill(pid as libc::pid_t, 0) == 0 {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        stopped += 1;
    }
    stopped
}

/// Runs the programs that scan and join. `path` is a folder to look in before the usual ones (tests put stand-ins there).
pub struct Wifi {
    pub run_dir: PathBuf,
    pub path: Option<PathBuf>,
}

fn run(w: &Wifi, program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    let base = std::env::var("PATH").unwrap_or_else(|_| "/usr/sbin:/usr/bin:/sbin:/bin".into());
    cmd.env("PATH", match &w.path {
        Some(p) => format!("{}:{base}", p.display()),
        None => base,
    });
    let o = cmd.output().map_err(|e| format!("{program}: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        // the first line the program said (on stderr, else on stdout), else how it ended: never an empty "it failed"
        let said = |b: &[u8]| String::from_utf8_lossy(b).lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string);
        let why = said(&o.stderr).or_else(|| said(&o.stdout)).unwrap_or_else(|| match o.status.code() {
            Some(c) => format!("it ended with exit code {c} and said nothing"),
            None => "it was stopped by a signal".to_string(),
        });
        Err(format!("{program}: {why}"))
    }
}

impl Wifi {
    pub fn real() -> Wifi {
        Wifi { run_dir: "/run".into(), path: None }
    }

    /// Look for networks with this interface (the radio is switched on first by the caller).
    pub fn scan(&self, iface: &str) -> Result<Vec<Ap>, String> {
        if iface.is_empty() || !iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return Err("not an interface name".into());
        }
        // the interface has to be up to scan
        let _ = run(self, "ip", &["link", "set", iface, "up"]);
        run(self, "iw", &["dev", iface, "scan"]).map(|t| parse_scan(&t)).map_err(|e| format!("could not scan: {e}"))
    }

    /// Write the configuration for every known network and make the supplicant use it (starting it, and the DHCP client, if
    /// they are not running).
    pub fn apply(&self, iface: &str, known: &[Known]) -> Result<(), String> {
        self.apply_with(iface, known, crate::mac::MacMode::Off, false)
    }

    /// [`apply`](Self::apply) for a private MAC address `mode`. `address_changed`: the adapter has a new address, so a DHCP
    /// client that holds a lease for the old one is stopped (releasing it) and a new one asks again.
    pub fn apply_with(&self, iface: &str, known: &[Known], mode: crate::mac::MacMode, address_changed: bool) -> Result<(), String> {
        self.apply_with_proc(iface, known, mode, address_changed, Path::new("/proc"))
    }

    /// [`apply_with`](Self::apply_with) looking for stale supplicants under `proc` (tests give their own).
    pub fn apply_with_proc(&self, iface: &str, known: &[Known], mode: crate::mac::MacMode, address_changed: bool, proc: &Path) -> Result<(), String> {
        if iface.is_empty() || !iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return Err("not an interface name".into());
        }
        let conf = self.run_dir.join(format!("wpa_supplicant-{iface}.conf"));
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::create_dir_all(&self.run_dir).map_err(|e| e.to_string())?;
            std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&conf).and_then(|mut f| f.write_all(wpa_conf_for_mode(known, mode).as_bytes())).map_err(|e| format!("{}: {e}", conf.display()))?;
        }
        let _ = run(self, "ip", &["link", "set", iface, "up"]);
        let ctrl = self.run_dir.join("wpa_supplicant").display().to_string();
        if run(self, "wpa_cli", &["-p", &ctrl, "-i", iface, "status"]).is_ok() {
            run(self, "wpa_cli", &["-p", &ctrl, "-i", iface, "reconfigure"]).map_err(|e| format!("could not make the supplicant read the new networks: {e}"))?;
        } else {
            let start = || {
                // -f: the supplicant's own log, so a refusal says why (the daemonised child has no stderr to show)
                let log = self.run_dir.join(format!("wpa_supplicant-{iface}.log"));
                let _ = std::fs::remove_file(&log);
                run(self, "wpa_supplicant", &["-B", "-i", iface, "-c", &conf.display().to_string(), "-f", &log.display().to_string()]).map_err(|e| {
                    let tail = std::fs::read_to_string(&log).ok().and_then(|t| t.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(str::to_string));
                    match tail {
                        Some(t) => format!("{e} ({t})"),
                        None => e,
                    }
                })
            };
            if let Err(first) = start() {
                // `status` failed, so nothing answers on the control socket; a supplicant that still owns the interface (it lost its
                // socket, or hangs) makes the new one refuse. Stop it and start again.
                if stop_supplicants(proc, iface) == 0 {
                    return Err(format!("could not start the WiFi supplicant: {first}"));
                }
                start().map_err(|e| format!("could not start the WiFi supplicant (after stopping an old one): {e}"))?;
            }
        }
        // an address for the link (the client keeps trying until the network is joined)
        self.dhcp(iface, address_changed)?;
        Ok(())
    }

    /// Make sure a DHCP client runs for `iface`. With `restart`, one that is running (it holds a lease for the old hardware
    /// address) is stopped first, which releases the lease, and a new one asks again.
    pub fn dhcp(&self, iface: &str, restart: bool) -> Result<(), String> {
        if iface.is_empty() || !iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return Err("not an interface name".into());
        }
        let pid = self.run_dir.join(format!("udhcpc-{iface}.pid"));
        let pid_of = || std::fs::read_to_string(&pid).ok().and_then(|p| p.trim().parse::<u32>().ok()).filter(|p| *p > 1);
        if restart {
            if let Some(p) = pid_of() {
                // SAFETY: SIGTERM to the DHCP client recorded in its own pid file (never pid 0 or 1).
                #[cfg(unix)]
                unsafe {
                    libc::kill(p as libc::pid_t, libc::SIGTERM);
                }
                for _ in 0..20 {
                    if !Path::new(&format!("/proc/{p}")).exists() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        }
        let running = pid_of().is_some_and(|p| Path::new(&format!("/proc/{p}")).exists());
        if !running {
            let args = crate::mac::dhcp_args(iface, &pid.display().to_string());
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run(self, "udhcpc", &args).map_err(|e| format!("could not ask for an address: {e}"))?;
        }
        Ok(())
    }

    /// The text of `iw dev X link` (None for an odd interface name or when the program fails).
    pub fn link_text(&self, iface: &str) -> Option<String> {
        if iface.is_empty() || !iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return None;
        }
        run(self, "iw", &["dev", iface, "link"]).ok()
    }

    /// The network the adapter is associated with now (`iw dev X link`).
    pub fn current_ssid(&self, iface: &str) -> Option<String> {
        if iface.is_empty() || !iface.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
            return None;
        }
        let out = run(self, "iw", &["dev", iface, "link"]).ok()?;
        out.lines().find_map(|l| l.trim().strip_prefix("SSID:").map(|s| s.trim().to_string())).filter(|s| valid_ssid(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `iw dev wlan0 scan` prints (shortened but in its real shape).
    const SCAN: &str = "\
BSS aa:bb:cc:00:00:01(on wlan0) -- associated
\tlast seen: 4143.352s [boottime]
\tfreq: 5180.0
\tbeacon interval: 100 TUs
\tcapability: ESS Privacy SpectrumMgmt RadioMeasure (0x1111)
\tsignal: -48.00 dBm
\tSSID: HomeNet
\tSupported rates: 6.0* 9.0 12.0* 18.0
\tRSN:\t * Version: 1
\t\t * Group cipher: CCMP
\t\t * Pairwise ciphers: CCMP
\t\t * Authentication suites: PSK SAE
\t\t * Capabilities: 1-PTKSA-RC 1-GTKSA-RC MFP-capable (0x008c)
\tHT capabilities:
\t\tCapabilities: 0x19ef
BSS aa:bb:cc:00:00:02(on wlan0)
\tfreq: 2437.0
\tcapability: ESS Privacy ShortSlotTime (0x0411)
\tsignal: -62.00 dBm
\tSSID: HomeNet
\tRSN:\t * Version: 1
\t\t * Authentication suites: PSK
BSS aa:bb:cc:00:00:03(on wlan0)
\tfreq: 2412.0
\tcapability: ESS (0x0401)
\tsignal: -80.00 dBm
\tSSID: Cafe Guest
BSS aa:bb:cc:00:00:04(on wlan0)
\tfreq: 2462.0
\tcapability: ESS Privacy (0x0411)
\tsignal: -70.50 dBm
\tSSID: OldRouter
BSS aa:bb:cc:00:00:05(on wlan0)
\tfreq: 2447.0
\tcapability: ESS Privacy (0x0411)
\tsignal: -71.00 dBm
\tSSID: Office
\tRSN:\t * Version: 1
\t\t * Authentication suites: IEEE 802.1X
BSS aa:bb:cc:00:00:06(on wlan0)
\tfreq: 2452.0
\tcapability: ESS Privacy (0x0411)
\tsignal: -55.00 dBm
\tSSID: Modern3
\tRSN:\t * Version: 1
\t\t * Authentication suites: SAE
BSS aa:bb:cc:00:00:07(on wlan0)
\tfreq: 2417.0
\tcapability: ESS Privacy (0x0411)
\tsignal: -60.00 dBm
\tSSID: \\x00\\x00\\x00\\x00
BSS aa:bb:cc:00:00:08(on wlan0)
\tfreq: 2422.0
\tcapability: ESS Privacy (0x0411)
\tsignal: -66.00 dBm
\tSSID: Caf\\xc3\\xa9 Wi-Fi
\tWPA:\t * Version: 1
\t\t * Authentication suites: PSK
";

    fn by<'a>(v: &'a [Ap], ssid: &str) -> &'a Ap {
        v.iter().find(|a| a.ssid == ssid).unwrap_or_else(|| panic!("no {ssid} in {:?}", v.iter().map(|a| &a.ssid).collect::<Vec<_>>()))
    }

    #[test]
    fn a_real_looking_scan_is_read_with_security_signal_and_the_connected_network_first() {
        let v = parse_scan(SCAN);
        assert_eq!(v.iter().map(|a| a.ssid.as_str()).collect::<Vec<_>>(), vec!["HomeNet", "Modern3", "Café Wi-Fi", "OldRouter", "Office", "Cafe Guest"], "connected first, then the strongest; a hidden name is left out");
        let home = by(&v, "HomeNet");
        assert_eq!((home.security, home.signal_dbm, home.freq_mhz, home.connected, home.bssid.as_str()), (Security::Wpa2Wpa3, -48.0, 5180, true, "aa:bb:cc:00:00:01"), "two access points of one name: the stronger one");
        assert_eq!((home.bars(), home.band()), (4, "5 GHz"));
        assert_eq!(by(&v, "Modern3").security, Security::Wpa3);
        assert_eq!(by(&v, "Cafe Guest").security, Security::Open);
        assert_eq!(by(&v, "OldRouter").security, Security::Wep);
        assert_eq!(by(&v, "Office").security, Security::Enterprise);
        assert_eq!(by(&v, "Café Wi-Fi").security, Security::Wpa, "escaped bytes become the characters they spell");
        assert!(!by(&v, "OldRouter").security.joinable() && !by(&v, "Office").security.joinable() && by(&v, "Cafe Guest").security.joinable());
        assert_eq!((by(&v, "Cafe Guest").bars(), by(&v, "Cafe Guest").band()), (1, "2.4 GHz"));
        assert!(parse_scan("").is_empty() && parse_scan("garbage\nmore").is_empty());
    }

    #[test]
    fn what_a_person_types_is_checked_and_turned_into_the_entry_to_keep() {
        let k = Known::new("HomeNet", "password", Security::Wpa2, false, 5).unwrap();
        assert_eq!(k.psk.as_deref().map(str::len), Some(64));
        assert!(k.passphrase.is_none(), "for WPA2 the passphrase itself is not kept");
        assert_eq!(Known::new("IEEE", "password", Security::Wpa2, false, 0).unwrap().psk.as_deref(), Some("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"));
        let k3 = Known::new("Modern3", "a long passphrase", Security::Wpa3, false, 5).unwrap();
        assert_eq!((k3.psk, k3.passphrase.as_deref()), (None, Some("a long passphrase")), "WPA3 needs the passphrase as it is");
        assert_eq!(Known::new("Cafe", "", Security::Open, false, 5).unwrap().psk, None);
        assert!(Known::new("HomeNet", "short", Security::Wpa2, false, 0).is_err());
        assert!(Known::new("Home\"Net", "password", Security::Wpa2, false, 0).is_err());
        assert!(Known::new(&"x".repeat(33), "password", Security::Wpa2, false, 0).is_err());
        assert!(Known::new("Old", "password", Security::Wep, false, 0).unwrap_err().contains("WEP"));
        assert!(Known::new("Office", "password", Security::Enterprise, false, 0).is_err());
        assert!(Known::new("Home", "pass\\\"word", Security::Wpa2, false, 0).is_err(), "no quotes or backslashes that would break the file");
        assert!(Known::new("Home", "pässwörd12", Security::Wpa2, false, 0).is_err(), "ASCII only");
    }

    #[test]
    fn networks_are_remembered_newest_first_forgotten_and_written_for_the_supplicant() {
        let d = std::env::temp_dir().join(format!("iyakki-wifi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let store = KnownStore::new(&d.join("wifi.json"));
        assert!(store.list().is_empty());
        store.add(Known::new("HomeNet", "password", Security::Wpa2, false, 1).unwrap()).unwrap();
        store.add(Known::new("Cafe", "", Security::Open, false, 2).unwrap()).unwrap();
        store.add(Known::new("Modern3", "a long passphrase", Security::Wpa3, true, 3).unwrap()).unwrap();
        store.add(Known::new("Cafe", "", Security::Open, false, 4).unwrap()).unwrap(); // joined again: moves to the front
        assert_eq!(store.list().iter().map(|k| k.ssid.as_str()).collect::<Vec<_>>(), vec!["Cafe", "Modern3", "HomeNet"]);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.join("wifi.json")).unwrap().permissions().mode() & 0o777, 0o600);
        let conf = wpa_conf_for(&store.list());
        assert!(conf.starts_with("ctrl_interface=/run/wpa_supplicant\n"));
        assert!(conf.contains("ssid=\"Cafe\"\n    priority=3\n    key_mgmt=NONE"), "{conf}");
        assert!(conf.contains("ssid=\"Modern3\"\n    priority=2\n    scan_ssid=1\n    sae_password=\"a long passphrase\""), "{conf}");
        assert!(conf.contains("ssid=\"HomeNet\"\n    priority=1\n    psk=") && conf.contains("key_mgmt=WPA-PSK\n"), "{conf}");
        assert!(!conf.contains("=\"password\""), "the WPA2 passphrase is not in the file: {conf}");
        assert!(store.forget("Modern3").unwrap() && !store.forget("Modern3").unwrap());
        assert_eq!(store.list().len(), 2);
        // a damaged entry never breaks the file
        assert!(!wpa_conf_for(&[Known { ssid: "x\"y".into(), psk: None, passphrase: None, hidden: false, added: 0, enterprise: None, wep_key: None }]).contains("network"));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn fake_tools(d: &Path, rec: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = d.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = |name: &str, body: &str| {
            let p = bin.join(name);
            std::fs::write(&p, format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", rec.display())).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        script("ip", "exit 0");
        script("iw", "cat <<'EOT'\nBSS aa:bb:cc:00:00:01(on wlan0)\n\tfreq: 2437.0\n\tcapability: ESS Privacy (0x0411)\n\tsignal: -50.00 dBm\n\tSSID: Seen\n\tRSN:\t * Version: 1\n\t\t * Authentication suites: PSK\nEOT");
        script("wpa_cli", "exit 1"); // the supplicant is not running yet
        script("wpa_supplicant", "exit 0");
        script("udhcpc", "exit 0");
        bin
    }

    #[test]
    fn scanning_and_joining_run_the_right_programs_with_the_conf_in_place_and_refuse_odd_interface_names() {
        let d = std::env::temp_dir().join(format!("iyakki-wifi-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rec = d.join("rec.log");
        let w = Wifi { run_dir: d.join("run"), path: Some(fake_tools(&d, &rec)) };
        let aps = w.scan("wlan0").unwrap();
        assert_eq!(aps.len(), 1);
        assert_eq!((aps[0].ssid.as_str(), aps[0].security), ("Seen", Security::Wpa2));
        let known = vec![Known::new("Seen", "password", Security::Wpa2, false, 1).unwrap()];
        w.apply("wlan0", &known).unwrap();
        let log = std::fs::read_to_string(&rec).unwrap();
        assert!(log.contains("iw dev wlan0 scan") && log.contains("ip link set wlan0 up"), "{log}");
        assert!(log.contains("wpa_cli -p ") && log.contains("-i wlan0 status") && log.contains(&format!("wpa_supplicant -B -i wlan0 -c {}", d.join("run/wpa_supplicant-wlan0.conf").display())), "a supplicant is started when none runs: {log}");
        assert!(log.contains("udhcpc -b -R -i wlan0 -p"), "{log}");
        assert!(std::fs::read_to_string(d.join("run/wpa_supplicant-wlan0.conf")).unwrap().contains("ssid=\"Seen\""));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.join("run/wpa_supplicant-wlan0.conf")).unwrap().permissions().mode() & 0o777, 0o600);
        // with a supplicant running it is only told to read the file again
        std::fs::write(d.join("bin/wpa_cli"), format!("#!/bin/sh\necho \"wpa_cli $*\" >> {}\nexit 0\n", rec.display())).unwrap();
        std::fs::write(&rec, "").unwrap();
        w.apply("wlan0", &known).unwrap();
        let log = std::fs::read_to_string(&rec).unwrap();
        assert!(log.contains("-i wlan0 reconfigure") && !log.contains("wpa_supplicant -B"), "{log}");
        assert!(w.scan("wlan0; reboot").is_err() && w.apply("../x", &known).is_err() && w.scan("").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A supplicant that is running but has no control socket (seen on the HP): `wpa_cli status` fails, a second start is refused
    /// because the first owns the interface. The stale one is stopped (found by "-i IFACE" in /proc), then a new one starts, and a
    /// failure says why (the log the supplicant wrote with -f, or its exit code), never just "it failed".
    #[test]
    fn a_stale_supplicant_that_owns_the_interface_is_stopped_and_the_start_is_repeated() {
        let d = std::env::temp_dir().join(format!("iyakki-wifi-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rec = d.join("rec.log");
        let bin = fake_tools(&d, &rec);
        // stand-ins: the stale supplicant for wlan0 and a supplicant for another adapter, each with an entry in a fake /proc
        let mut stale = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let mut other = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let (stale_pid, other_pid) = (stale.id(), other.id());
        let proc = d.join("proc");
        for (pid, line) in [(stale_pid, "/usr/sbin/wpa_supplicant\0-B\0-i\0wlan0\0-c\0/run/wpa_supplicant-wlan0.conf\0"), (other_pid, "wpa_supplicant\0-B\0-i\0wlan1\0"), (4_000_000, "sleep\0-i\0wlan0\0")] {
            std::fs::create_dir_all(proc.join(pid.to_string())).unwrap();
            std::fs::write(proc.join(pid.to_string()).join("cmdline"), line).unwrap();
        }
        let reaper = std::thread::spawn(move || stale.wait().unwrap());
        // the new supplicant is refused while the stale one is alive and accepted once it is gone
        let guard = format!("if kill -0 {stale_pid} 2>/dev/null; then echo 'ctrl_iface exists and seems to be in use' >&2; exit 255; fi\nexit 0");
        std::fs::write(bin.join("wpa_supplicant"), format!("#!/bin/sh\necho \"wpa_supplicant $*\" >> {}\n{guard}\n", rec.display())).unwrap();
        let w = Wifi { run_dir: d.join("run"), path: Some(bin.clone()) };
        let known = vec![Known::new("Seen", "password", Security::Wpa2, false, 1).unwrap()];
        w.apply_with_proc("wlan0", &known, crate::mac::MacMode::Off, false, &proc).unwrap();
        let st = reaper.join().unwrap();
        assert!(!st.success(), "the stale supplicant was terminated");
        assert!(other.try_wait().unwrap().is_none(), "a supplicant of another adapter is left alone");
        other.kill().unwrap();
        other.wait().unwrap();
        let log = std::fs::read_to_string(&rec).unwrap();
        assert!(log.matches("wpa_supplicant -B").count() == 2, "started, refused, started again: {log}");
        // a start that fails for another reason says why: the supplicant's own log, not "it failed"
        std::fs::write(bin.join("wpa_supplicant"), "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -f ] && echo 'nl80211: driver does not support the mode' > \"$2\"; shift; done\nexit 255\n").unwrap();
        let e = w.apply_with_proc("wlan0", &known, crate::mac::MacMode::Off, false, &proc).unwrap_err();
        assert!(e.contains("driver does not support the mode"), "{e}");
        // and with nothing at all to say, the exit code is named
        std::fs::write(bin.join("wpa_supplicant"), "#!/bin/sh\nexit 255\n").unwrap();
        let e = w.apply_with_proc("wlan0", &known, crate::mac::MacMode::Off, false, &proc).unwrap_err();
        assert!(e.contains("255") && !e.ends_with("it failed"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The HP: /var/run is a separate directory there, so `wpa_cli` without `-p` looked in /var/run/wpa_supplicant and failed while the
    /// supplicant's socket was in /run/wpa_supplicant. Every wpa_cli call names the control directory itself.
    #[test]
    fn wpa_cli_is_always_told_the_control_directory_the_conf_names() {
        let d = std::env::temp_dir().join(format!("iyakki-wifi-ctrl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rec = d.join("rec.log");
        let bin = fake_tools(&d, &rec);
        let want = d.join("run/wpa_supplicant");
        // answers only when asked with -p <run>/wpa_supplicant first (as the real one finds no socket in its default place)
        std::fs::write(bin.join("wpa_cli"), format!("#!/bin/sh\necho \"wpa_cli $*\" >> {}\n[ \"$1\" = -p ] && [ \"$2\" = {} ] && exit 0\necho 'Failed to connect to non-global ctrl_ifname: wlan0: No such file or directory' >&2\nexit 1\n", rec.display(), want.display())).unwrap();
        let w = Wifi { run_dir: d.join("run"), path: Some(bin) };
        let known = vec![Known::new("Seen", "password", Security::Wpa2, false, 1).unwrap()];
        w.apply("wlan0", &known).unwrap();
        let log = std::fs::read_to_string(&rec).unwrap();
        assert!(log.contains(&format!("wpa_cli -p {} -i wlan0 reconfigure", want.display())), "{log}");
        assert!(!log.contains("wpa_supplicant -B"), "a running supplicant is not started a second time: {log}");
        assert!(std::fs::read_to_string(d.join("run/wpa_supplicant-wlan0.conf")).unwrap().contains(&format!("ctrl_interface={CTRL_DIR}\n")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_private_address_adds_scan_randomisation_and_a_new_address_restarts_the_dhcp_client() {
        use crate::mac::MacMode;
        let d = std::env::temp_dir().join(format!("iyakki-wifi-mac-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rec = d.join("rec.log");
        let w = Wifi { run_dir: d.join("run"), path: Some(fake_tools(&d, &rec)) };
        let known = vec![Known::new("Seen", "password", Security::Wpa2, false, 1).unwrap()];
        assert_eq!(w.current_ssid("wlan0").as_deref(), Some("Seen"), "the network is read from the link report");
        assert_eq!(w.current_ssid("wlan0; x"), None);
        w.apply_with("wlan0", &known, MacMode::PerNetwork, false).unwrap();
        let conf = std::fs::read_to_string(d.join("run/wpa_supplicant-wlan0.conf")).unwrap();
        assert!(conf.contains("preassoc_mac_addr=1") && conf.contains("gas_rand_mac_addr=1"), "{conf}");
        assert!(!conf.contains("\nmac_addr="), "the supplicant must not change the address itself: {conf}");
        w.apply_with("wlan0", &known, MacMode::Off, false).unwrap();
        assert!(!std::fs::read_to_string(d.join("run/wpa_supplicant-wlan0.conf")).unwrap().contains("preassoc_mac_addr"), "Off leaves the supplicant alone");
        // an old DHCP client (a stand-in process) is stopped when the address changed, and a new one is started
        let old_id; let mut old = std::process::Command::new("sleep").arg("30").spawn().unwrap(); old_id = old.id();
        std::fs::write(d.join("run/udhcpc-wlan0.pid"), old_id.to_string()).unwrap();
        // reaped by a thread like init would, so it does not linger as a zombie that still looks alive
        let reaper = std::thread::spawn(move || old.wait().unwrap());
        std::fs::write(&rec, "").unwrap();
        w.apply_with("wlan0", &known, MacMode::PerNetwork, true).unwrap();
        let st = reaper.join().unwrap();
        assert!(!st.success(), "the old client was terminated");
        let log = std::fs::read_to_string(&rec).unwrap();
        assert!(log.contains("udhcpc -b -R -i wlan0 -p") && !log.contains(" -x") && !log.contains(" -F") && !log.contains(" -H"), "{log}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// The adapter to use among those that can join networks: the remembered choice while it is still there, else the first.
pub fn pick_adapter(all: &[String], chosen: Option<String>) -> Option<String> {
    chosen.filter(|c| all.contains(c)).or_else(|| all.first().cloned())
}
