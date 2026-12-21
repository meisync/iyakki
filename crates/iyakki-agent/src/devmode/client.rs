//! The developer computer's side: its identity (an ed25519 key made once, kept private), the devices it paired with (address and
//! the certificate fingerprint it pinned), and a small HTTPS client that signs every request. Used by `iyakki dev` and by the IDE's
//! "paired device" deploy target.
//!
//! TLS is rustls (already in the tree for the web front end). The device's certificate is self-signed, so instead of a certificate
//! authority the client pins the certificate's SHA-256: at pairing the fingerprint seen in the handshake goes into the pairing proof
//! (a machine in the middle cannot pair), and from then on any other certificate at that address is refused.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::auth;

// -------------------------------------------------------------------------------------------- identity and devices

/// Where the computer keeps its key and its devices: `$IYAKKI_DEV_HOME`, else `$XDG_CONFIG_HOME/iyakki/dev`, else
/// `~/.config/iyakki/dev`.
pub fn default_home() -> PathBuf {
    if let Some(h) = std::env::var_os("IYAKKI_DEV_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(h);
    }
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(x).join("iyakki").join("dev");
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(".config").join("iyakki").join("dev")
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// A short name of your choice (the device's host name by default).
    pub name: String,
    /// The address or the name (`iyakki-0a1b2c.local`) the device was paired at. A name is looked up on the local network (mDNS) when
    /// the saved address does not answer; the pinned fingerprint decides whether it is the same device.
    pub host: String,
    pub port: u16,
    /// The last address a name was found at (empty for a device paired by address).
    #[serde(default)]
    pub addr: String,
    /// The SHA-256 of the device's certificate, pinned at pairing.
    pub fingerprint: String,
    /// The device account this computer acts as.
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub paired_at: i64,
    /// When this computer last got an answer from the device (unix seconds; 0 = not recorded yet). The address it answered at is
    /// `addr` (a device paired by name) or `host` (a device paired by address).
    #[serde(default)]
    pub seen_at: i64,
}

impl Device {
    /// The address the device was last reached at: the saved one for a device paired by name, else `host`.
    pub fn last_address(&self) -> &str {
        if self.addr.is_empty() { &self.host } else { &self.addr }
    }

    /// When it was last used or paired (unix seconds).
    pub fn last_used(&self) -> i64 {
        self.seen_at.max(self.paired_at)
    }

    /// The short key id of the pinned certificate: what the device announces as `fp=` (first 16 hex digits, upper case).
    pub fn key_id(&self) -> String {
        auth::key_id(&self.fingerprint)
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct DevicesFile {
    /// Layout of `devices.json` (see `iyakki-schema`): 0 = alpha.1.
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    default: String,
    #[serde(default)]
    devices: Vec<Device>,
    /// Fields a newer release wrote: kept, and written back.
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}

/// The paired devices of this computer (`devices.json`). Schema 1 stamps the alpha.1 layout.
pub const DEVICES_SCHEMA: iyakki_schema::Spec = iyakki_schema::Spec { name: "paired devices", current: 1, migrations: &[iyakki_schema::Migration { to: 1, what: "stamp the alpha.1 layout", run: |_| {} }] };

/// The computer's folder of developer mode.
#[derive(Clone, Debug)]
pub struct Home {
    dir: PathBuf,
}

impl Home {
    pub fn at(dir: &Path) -> Home {
        Home { dir: dir.to_path_buf() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The computer's key, made the first time (mode 0600).
    pub fn key(&self) -> Result<SigningKey, String> {
        let p = self.dir.join("id.key");
        if let Ok(t) = std::fs::read_to_string(&p) {
            return crate::pkg::signing_key_from_hex(t.trim()).map_err(|e| format!("{}: {e}", p.display()));
        }
        let k = crate::pkg::new_signing_key().map_err(|e| e.to_string())?;
        super::write_private(&p, crate::pkg::signing_key_hex(&k).as_bytes())?;
        super::write_private(&self.dir.join("id.pub"), format!("{}\n", crate::pkg::public_key_hex(&k)).as_bytes())?;
        Ok(k)
    }

    /// The computer's public key, if it has one already.
    pub fn public_key(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("id.key")).ok().and_then(|t| crate::pkg::signing_key_from_hex(t.trim()).ok()).map(|k| crate::pkg::public_key_hex(&k))
    }

    fn file(&self) -> DevicesFile {
        iyakki_schema::load_typed::<DevicesFile>(&DEVICES_SCHEMA, &self.dir.join("devices.json"), iyakki_schema::now_secs()).1
    }

    fn save(&self, f: &DevicesFile) -> Result<(), String> {
        // the file this rewrite replaces is kept as `devices.json.bak`; a backup that cannot be written stops the rewrite
        let p = self.dir.join("devices.json");
        if p.exists() {
            let bak = self.dir.join("devices.json.bak");
            std::fs::copy(&p, &bak).map_err(|e| format!("{}: the backup could not be written, nothing was changed: {e}", bak.display()))?;
        }
        iyakki_schema::save_typed(&DEVICES_SCHEMA, &self.dir.join("devices.json"), f, 0o600)
    }

    pub fn devices(&self) -> Vec<Device> {
        self.file().devices
    }

    pub fn default_name(&self) -> String {
        let f = self.file();
        if f.default.is_empty() { f.devices.first().map(|d| d.name.clone()).unwrap_or_default() } else { f.default }
    }

    /// Would saving a device called `name` with the certificate `fp` (found at `host`) overwrite another device's entry? The same
    /// certificate only refreshes the entry; another one is refused unless `force`.
    pub fn check_clash(&self, name: &str, fp: &str, host: &str, force: bool) -> Result<(), String> {
        let f = self.file();
        let Some(old) = f.devices.iter().find(|d| d.name == name) else { return Ok(()) };
        if force || auth::norm_fp(&old.fingerprint) == auth::norm_fp(fp) {
            return Ok(());
        }
        Err(format!(
            "A device called {name} is already saved here (at {}) with a different certificate, and the device at {host} is not that one. Nothing was paired or saved. Save this one under another name with --as NAME, or replace the saved entry with --force.",
            if old.addr.is_empty() { &old.host } else { &old.addr }
        ))
    }

    /// Keep a paired device (replacing one of the same name); the first one becomes the default.
    pub fn add(&self, d: Device) -> Result<(), String> {
        let mut f = self.file();
        f.devices.retain(|x| x.name != d.name);
        if f.default.is_empty() {
            f.default = d.name.clone();
        }
        f.devices.push(d);
        self.save(&f)
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        let mut f = self.file();
        let n = f.devices.len();
        f.devices.retain(|d| d.name != name);
        if f.devices.len() == n {
            return Err(format!("no paired device called {name}"));
        }
        if f.default == name {
            f.default = f.devices.first().map(|d| d.name.clone()).unwrap_or_default();
        }
        self.save(&f)
    }

    /// Remember the address a named device was last reached at.
    pub fn set_addr(&self, name: &str, addr: &str) -> Result<(), String> {
        let mut f = self.file();
        let d = f.devices.iter_mut().find(|d| d.name == name).ok_or_else(|| format!("no paired device called {name}"))?;
        d.addr = addr.to_string();
        self.save(&f)
    }

    /// A device paired by address moved: keep the new address (a name stays, and its address goes into `addr`).
    pub fn set_moved(&self, name: &str, ip: &str) -> Result<(), String> {
        let mut f = self.file();
        let d = f.devices.iter_mut().find(|d| d.name == name).ok_or_else(|| format!("no paired device called {name}"))?;
        if iyakki_core_local::devscan::is_local_name(&d.host) {
            d.addr = ip.to_string();
        } else {
            d.host = ip.to_string();
            d.addr = String::new();
        }
        d.seen_at = crate::clock::now_unix();
        self.save(&f)
    }

    /// Note that the device answered now (written at most every five minutes, so a busy session does not rewrite the file).
    pub fn mark_seen(&self, name: &str) {
        let now = crate::clock::now_unix();
        let mut f = self.file();
        if let Some(d) = f.devices.iter_mut().find(|d| d.name == name) {
            if now - d.seen_at >= 300 {
                d.seen_at = now;
                let _ = self.save(&f);
            }
        }
    }

    /// Give a paired device another name on this computer (the default follows it).
    pub fn rename(&self, old: &str, new: &str) -> Result<(), String> {
        if !super::valid_name(new) {
            return Err("the new name: letters, digits, - _ . (at most 40)".into());
        }
        let mut f = self.file();
        if old != new && f.devices.iter().any(|d| d.name == new) {
            return Err(format!("a device called {new} is already paired here"));
        }
        let d = f.devices.iter_mut().find(|d| d.name == old).ok_or_else(|| format!("no paired device called {old}"))?;
        d.name = new.to_string();
        if f.default == old {
            f.default = new.to_string();
        }
        self.save(&f)
    }

    /// Which entries are the same pairing twice: same pinned certificate and same account. Each pair is `(older, kept)`: the entry
    /// to drop and the one that stays (the most recently used; the default wins a tie).
    pub fn duplicates(&self) -> Vec<(Device, Device)> {
        let f = self.file();
        let def = if f.default.is_empty() { f.devices.first().map(|d| d.name.clone()).unwrap_or_default() } else { f.default.clone() };
        duplicates_in(&f.devices, &def)
    }

    /// A device was paired (again): drop the other entries that are the same pairing (same certificate and account, usually an old
    /// address), and make the new one the default when one of them was. Returns the names dropped.
    pub fn replace_duplicates_of(&self, new: &Device) -> Result<Vec<String>, String> {
        let mut f = self.file();
        let gone: Vec<String> = f.devices.iter().filter(|d| d.name != new.name && same_pairing(d, new)).map(|d| d.name.clone()).collect();
        if gone.is_empty() {
            return Ok(gone);
        }
        f.devices.retain(|d| !gone.contains(&d.name));
        if gone.contains(&f.default) {
            f.default = new.name.clone();
        }
        self.save(&f)?;
        Ok(gone)
    }

    /// Drop the named entries (a duplicate merge or a prune), keep the default pointing at something that exists.
    pub fn remove_many(&self, names: &[String]) -> Result<(), String> {
        let mut f = self.file();
        let was = f.default.clone();
        f.devices.retain(|d| !names.contains(&d.name));
        if !f.devices.iter().any(|d| d.name == was) {
            f.default = f.devices.first().map(|d| d.name.clone()).unwrap_or_default();
        }
        self.save(&f)
    }

    pub fn set_default(&self, name: &str) -> Result<(), String> {
        let mut f = self.file();
        if !f.devices.iter().any(|d| d.name == name) {
            return Err(format!("no paired device called {name}"));
        }
        f.default = name.into();
        self.save(&f)
    }

    /// The device called `name`, or the default one.
    pub fn device(&self, name: Option<&str>) -> Result<Device, String> {
        let want = name.map(str::to_string).unwrap_or_else(|| self.default_name());
        if want.is_empty() {
            return Err("no device is paired yet: run `iyakki dev pair <address>` first".into());
        }
        self.devices().into_iter().find(|d| d.name == want).ok_or_else(|| format!("no paired device called {want} (see `iyakki dev devices`)"))
    }
}

fn same_pairing(a: &Device, b: &Device) -> bool {
    auth::norm_fp(&a.fingerprint) == auth::norm_fp(&b.fingerprint) && a.account == b.account
}

/// `(dropped, kept)` for every entry that repeats another one (same certificate, same account). Among a group the kept entry is the
/// one used last (the default on a tie), the rest are dropped.
pub fn duplicates_in(list: &[Device], default: &str) -> Vec<(Device, Device)> {
    let mut out = Vec::new();
    for (i, d) in list.iter().enumerate() {
        // act once per group, at its first member
        if list[..i].iter().any(|o| same_pairing(o, d)) {
            continue;
        }
        let group: Vec<&Device> = list.iter().filter(|o| same_pairing(o, d)).collect();
        if group.len() < 2 {
            continue;
        }
        let keep = group.iter().max_by_key(|g| (g.last_used(), g.name == default)).copied().unwrap_or(d);
        for g in group.iter().filter(|g| g.name != keep.name) {
            out.push(((*g).clone(), keep.clone()));
        }
    }
    out
}

/// `host`, `host:port` or `[v6]:port`.
pub fn split_host(s: &str, default_port: u16) -> Result<(String, u16), String> {
    let s = s.trim().trim_start_matches("https://").trim_end_matches('/');
    if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '/') {
        return Err("give the device's address, for example 192.168.1.20 or iyakki.local:7979".into());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let (h, p) = rest.split_once(']').ok_or("bad IPv6 address")?;
        let port = match p.strip_prefix(':') {
            Some(p) => p.parse().map_err(|_| "bad port")?,
            None => default_port,
        };
        return Ok((h.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => Ok((h.to_string(), p.parse().map_err(|_| format!("bad port {p:?}"))?)),
        Some(_) => Ok((s.to_string(), default_port)),
        None => Ok((s.to_string(), default_port)),
    }
}

// -------------------------------------------------------------------------------------------- finding a device by its name

/// How long the name lookup waits for an answer.
pub const RESOLVE_WAIT: Duration = Duration::from_secs(2);

/// The addresses of `name.local` asked on the local network by our own resolver (no system resolver is involved).
pub fn resolve_local(name: &str) -> Vec<String> {
    iyakki_core_local::devscan::resolve(name, RESOLVE_WAIT).iter().map(|a| a.to_string()).collect()
}

/// Do `attempt` against the device's address. A device paired by name is tried at its saved address first; when that fails (no answer,
/// refused, or another device's certificate) the name is looked up again, every address found is tried, and the one that passes the
/// pinned-certificate check becomes the saved address (`note` says `NAME moved from OLD to NEW`). The fingerprint stays the security
/// anchor: an answer that points to the wrong machine is refused by `attempt` (the TLS check) and changes nothing.
pub fn reach<T>(d: &Device, home: Option<&Home>, resolver: &dyn Fn(&str) -> Vec<String>, attempt: &mut dyn FnMut(&str) -> Result<T, String>, note: &mut dyn FnMut(&str)) -> Result<T, String> {
    reach_by_key(d, home, resolver, &|_| vec![], attempt, note)
}

/// [`reach`] with a second way to find a device that moved: `by_key` returns the addresses of the devices announcing themselves with
/// this short key id (`fp=` in the `_iyakki-dev._tcp` announcement). It is used when the saved address (or the name) does not
/// answer, for a device paired by address as well as by name. Nothing an announcement says is trusted: every address it gives goes
/// through `attempt`, the pinned-certificate check, and a device whose certificate differs is refused.
pub fn reach_by_key<T>(d: &Device, home: Option<&Home>, resolver: &dyn Fn(&str) -> Vec<String>, by_key: &dyn Fn(&str) -> Vec<String>, attempt: &mut dyn FnMut(&str) -> Result<T, String>, note: &mut dyn FnMut(&str)) -> Result<T, String> {
    reach_by_key_sweep(d, home, resolver, by_key, &|_| super::findbykey::Sweep { addrs: vec![], said: String::new() }, attempt, note)
}

/// [`reach_by_key`] with a last way to find a device that moved: when the name and the key announcement found nothing (a network that blocks
/// multicast), `sweep` looks at the private network for the saved certificate (`findbykey`). It runs only then, never for a call that
/// succeeded; every address it returns still goes through `attempt`, the pinned-certificate check.
pub fn reach_by_key_sweep<T>(d: &Device, home: Option<&Home>, resolver: &dyn Fn(&str) -> Vec<String>, by_key: &dyn Fn(&str) -> Vec<String>, sweep: &dyn Fn(&Device) -> super::findbykey::Sweep, attempt: &mut dyn FnMut(&str) -> Result<T, String>, note: &mut dyn FnMut(&str)) -> Result<T, String> {
    let named = iyakki_core_local::devscan::is_local_name(&d.host);
    // only an IP address can be replaced by one found in an announcement; a DNS name is the person's own choice
    let is_ip = d.host.parse::<std::net::IpAddr>().is_ok();
    if !named && !is_ip {
        return attempt(&d.host);
    }
    let first = if named { (!d.addr.is_empty()).then(|| d.addr.clone()) } else { Some(d.host.clone()) };
    let ok = |v: T| {
        if let Some(h) = home {
            h.mark_seen(&d.name);
        }
        Ok(v)
    };
    let mut last = String::new();
    // an address that answered with another certificate: (address, whether the machine's own name led us there)
    let mut other: Option<(String, bool)> = None;
    if let Some(a) = &first {
        match attempt(a) {
            Ok(v) => return ok(v),
            Err(e) => {
                if e.contains(CERT_CHANGED) {
                    other = Some((a.clone(), false));
                }
                last = e;
            }
        }
    }
    let by_name: Vec<String> = if named { resolver(&d.host) } else { vec![] };
    if let Some((a, from_name)) = other.as_mut() {
        *from_name = by_name.contains(a);
    }
    let mut found: Vec<String> = by_name.clone();
    for ip in by_key(&d.key_id()) {
        if !found.contains(&ip) {
            found.push(ip);
        }
    }
    let mut swept = false;
    let mut looked = String::new();
    if found.is_empty() {
        let s = sweep(d);
        looked = s.said;
        swept = !s.addrs.is_empty();
        found = s.addrs;
    }
    if found.is_empty() {
        if let Some((a, _)) = &other {
            return Err(with_looked(different_machine(d, a), &looked));
        }
        return Err(with_looked(if named {
            if last.is_empty() { format!("cannot find {} on the local network (is the device on, on the same network, and announcing its name?)", d.host) } else { format!("{last}; and {} did not answer on the local network", d.host) }
        } else {
            format!("{last}; no device announcing this device's key was found on the local network either (is developer mode on, and the device on the same network?)")
        }, &looked));
    }
    for ip in found.iter().filter(|ip| Some(*ip) != first.as_ref()) {
        match attempt(ip) {
            Ok(v) => {
                let how = if swept { " (found by looking at the local network)" } else { "" };
                match &first {
                    Some(old) => note(&format!("{} moved from {old} to {ip}{how}", d.name)),
                    None => note(&format!("{} is at {ip}{how}", d.host)),
                }
                if let Some(h) = home {
                    let _ = h.set_moved(&d.name, ip);
                    if swept {
                        super::findbykey::record_move(h, &d.name, first.as_deref().unwrap_or(&d.host), ip, crate::clock::now_unix());
                    }
                }
                return Ok(v);
            }
            Err(e) => {
                if e.contains(CERT_CHANGED) {
                    other = Some((ip.clone(), by_name.contains(ip)));
                }
                last = e;
            }
        }
    }
    match other {
        Some((ip, true)) => Err(set_up_again(d, &ip)),
        Some((ip, false)) => Err(different_machine(d, &ip)),
        None => Err(last),
    }
}

/// The error with what the sweep looked at, when it ran.
fn with_looked(e: String, looked: &str) -> String {
    if looked.is_empty() { e } else { format!("{e}; {looked}") }
}

/// The words the pinned-certificate check uses when the certificate is not the paired one.
const CERT_CHANGED: &str = "certificate changed";

/// The address answers, but with another identity, and nothing announcing the saved key was found: another machine took the address.
fn different_machine(d: &Device, ip: &str) -> String {
    format!("a different machine is at {ip} (saved: {}); its certificate is not the one paired, so it was not trusted, and no machine announcing {}'s key was found on the local network (is it on, with developer mode on? `iyakki dev scan` lists what answers)", d.name, d.name)
}

/// The machine's own name answers, with a new certificate: it was reinstalled or reset, so the old pairing no longer holds.
fn set_up_again(d: &Device, ip: &str) -> String {
    format!("the machine {} was set up again (new certificate); pair again with `iyakki dev pair {}` (it answers at {ip} with a certificate that is not the one paired, so it was not trusted)", d.name, d.host)
}

/// The addresses of the devices that announce the short key id `key_id` (`fp=` in the `_iyakki-dev._tcp` TXT data), asked on the local
/// network by our own resolver. Link-local IPv6 addresses are left out (they need a scope).
pub fn find_by_key(key_id: &str) -> Vec<String> {
    addresses_for_key(&iyakki_core_local::devscan::scan(RESOLVE_WAIT), key_id)
}

/// The part of [`find_by_key`] that does not need the network: which of the announcements carry this key id.
pub fn addresses_for_key(found: &[iyakki_core_local::devscan::Found], key_id: &str) -> Vec<String> {
    let want = auth::norm_fp(key_id);
    if want.len() < 16 {
        return vec![];
    }
    found
        .iter()
        .filter(|f| f.services.iter().any(|(k, _)| k == iyakki_core_local::devscan::DEV_SERVICE))
        .filter(|f| f.txt_value("fp").is_some_and(|v| auth::norm_fp(v) == want))
        .flat_map(|f| f.addrs.iter())
        .filter(|a| !matches!(a, std::net::IpAddr::V6(v) if v.segments()[0] & 0xffc0 == 0xfe80))
        .map(|a| a.to_string())
        .collect()
}

// -------------------------------------------------------------------------------------------- TLS with a pinned certificate

#[derive(Debug)]
struct Pin {
    expect: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let fp = auth::fingerprint(end_entity.as_ref());
        if let Ok(mut s) = self.seen.lock() {
            *s = Some(fp.clone());
        }
        match &self.expect {
            Some(e) if auth::norm_fp(e) != auth::norm_fp(&fp) => Err(rustls::Error::General(format!("the device's certificate changed (it is {fp}, the one paired was {e}): if the device was reinstalled, pair again"))),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// An answer from the device.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    /// The fingerprint of the certificate the device showed.
    pub fingerprint: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The JSON body on success, the device's error sentence otherwise.
    pub fn ok_json(&self) -> Result<Value, String> {
        let v = self.json();
        if self.status == 200 {
            Ok(v)
        } else {
            Err(v["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("the device answered {}", self.status)))
        }
    }
}

const MAX_REPLY: usize = 16 << 20;

/// The TLS client settings of the developer-mode channel: the device's certificate is self-signed, so instead of a certificate authority the
/// connection is allowed only to the certificate whose SHA-256 is `expect` (anything when None); the fingerprint seen is left in `seen`.
/// The fleet's explicit-address transport (F-FLEET-08) uses the same settings.
/// The endpoint name of the developer-mode client in the post-quantum status (iyakki-tlsprov): the shared provider, the hybrid first.
pub(crate) const PQ_ENDPOINT: &str = "devmode";

pub(crate) fn pinned_client_config(expect: Option<&str>, seen: Arc<Mutex<Option<String>>>) -> Result<Arc<rustls::ClientConfig>, String> {
    let provider = iyakki_tlsprov::provider_for(PQ_ENDPOINT);
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin { expect: expect.map(str::to_string), seen, provider }))
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// One HTTPS request to `host:port` (the certificate pinned to `expect`, or anything when None, and the one seen is returned).
pub fn https(host: &str, port: u16, expect: Option<&str>, method: &str, target: &str, headers: &[(String, String)], body: &[u8], timeout: Duration) -> Result<Reply, String> {
    let seen = Arc::new(Mutex::new(None));
    let cfg = pinned_client_config(expect, seen.clone())?;
    let name = ServerName::try_from("iyakki-device").map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(cfg, name).map_err(|e| e.to_string())?;
    let addr = (host, port).to_socket_addrs().map_err(|e| format!("{host}: {e}"))?.next().ok_or_else(|| format!("{host}: no address"))?;
    let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| format!("cannot reach {host}:{port}: {e} (is developer mode on, and the port open?)"))?;
    let _ = sock.set_read_timeout(Some(timeout));
    let _ = sock.set_write_timeout(Some(timeout));
    let mut tls = rustls::StreamOwned::new(conn, sock);
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut out = req.into_bytes();
    out.extend_from_slice(body);
    let fp = || seen.lock().ok().and_then(|s| s.clone()).unwrap_or_default();
    tls.write_all(&out).and_then(|_| tls.flush()).map_err(|e| format!("sending to {host}:{port}: {e}"))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match tls.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_REPLY {
                    return Err("the device's answer is too large".into());
                }
                if complete(&buf) {
                    break;
                }
            }
            // a peer that closes without close_notify: fine once the whole answer is here
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("reading from {host}:{port}: {e}")),
        }
    }
    let (status, ct, body) = split_reply(&buf).ok_or("the device's answer was cut off")?;
    Ok(Reply { status, content_type: ct, body, fingerprint: fp() })
}

/// A signed request whose answer arrives in pieces (a chunked, line-delimited JSON body: the pushed events of F-CORE-18). Each line is handed to
/// `on_line` as it comes; `on_line` answers whether to go on listening. Over the same pinned TLS as [`https`]. `Ok(status)` when the stream ended or
/// the caller stopped it; a refusal before the stream starts (any status but 200) is returned as the device's own sentence.
#[allow(clippy::too_many_arguments)]
pub fn https_stream(host: &str, port: u16, expect: Option<&str>, method: &str, target: &str, headers: &[(String, String)], body: &[u8], idle: Duration, on_line: &mut dyn FnMut(&Value) -> bool) -> Result<u16, String> {
    let seen = Arc::new(Mutex::new(None));
    let cfg = pinned_client_config(expect, seen)?;
    let name = ServerName::try_from("iyakki-device").map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(cfg, name).map_err(|e| e.to_string())?;
    let addr = (host, port).to_socket_addrs().map_err(|e| format!("{host}: {e}"))?.next().ok_or_else(|| format!("{host}: no address"))?;
    let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| format!("cannot reach {host}:{port}: {e} (is developer mode on, and the port open?)"))?;
    let _ = sock.set_read_timeout(Some(idle));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(30)));
    let mut tls = rustls::StreamOwned::new(conn, sock);
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut out = req.into_bytes();
    out.extend_from_slice(body);
    tls.write_all(&out).and_then(|_| tls.flush()).map_err(|e| format!("sending to {host}:{port}: {e}"))?;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    // the head
    let (status, mut rest) = loop {
        if let Some(h) = head_end(&buf) {
            let head = String::from_utf8_lossy(&buf[..h]).into_owned();
            let status: u16 = head.split(' ').nth(1).and_then(|x| x.parse().ok()).ok_or("the device's answer was cut off")?;
            break (status, buf[h + 4..].to_vec());
        }
        match tls.read(&mut chunk) {
            Ok(0) => return Err("the device closed the connection before answering".into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) => return Err(format!("reading from {host}:{port}: {e}")),
        }
    };
    if status != 200 {
        // a refusal: the rest of the body is the device's sentence
        loop {
            match tls.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => rest.extend_from_slice(&chunk[..n]),
            }
            if rest.len() > 64 * 1024 {
                break;
            }
        }
        let v: Value = serde_json::from_slice(&rest).unwrap_or(Value::Null);
        return Err(v["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("the device answered {status}")));
    }
    // the chunks: `HEX\r\n data \r\n`, ended by `0\r\n\r\n`; the data is lines of JSON
    let mut line: Vec<u8> = Vec::new();
    loop {
        // take every whole chunk in `rest`
        loop {
            let Some(eol) = rest.windows(2).position(|w| w == b"\r\n") else { break };
            let size = usize::from_str_radix(String::from_utf8_lossy(&rest[..eol]).trim(), 16).map_err(|_| "the stream is damaged (bad chunk size)".to_string())?;
            if size == 0 {
                return Ok(status);
            }
            if size > 1 << 20 {
                return Err("the stream is damaged (a chunk is too large)".into());
            }
            if rest.len() < eol + 2 + size + 2 {
                break;
            }
            line.extend_from_slice(&rest[eol + 2..eol + 2 + size]);
            rest.drain(..eol + 2 + size + 2);
            while let Some(nl) = line.iter().position(|b| *b == b'\n') {
                let l: Vec<u8> = line.drain(..=nl).collect();
                if l.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                let v: Value = serde_json::from_slice(&l).map_err(|_| "the stream is damaged (a line is not JSON)".to_string())?;
                if !on_line(&v) {
                    return Ok(status);
                }
            }
        }
        match tls.read(&mut chunk) {
            Ok(0) => return Ok(status),
            Ok(n) => rest.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(status),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err("the stream went quiet for too long (no event and no sign of life)".into()),
            Err(e) => return Err(format!("reading from {host}:{port}: {e}")),
        }
    }
}

/// A WebSocket to the device over the same pinned TLS (a plain Rust client of the service's `/api/v1/events` stream and of any other
/// upgrade route). Frames are masked as RFC 6455 requires; the framing is the shared one in `iyakki_link::wsproto`.
pub struct WsClient {
    tls: rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
    parser: iyakki_link::wsproto::Parser,
    /// The fingerprint of the certificate the device showed.
    pub fingerprint: String,
}

impl WsClient {
    pub fn send_text(&mut self, text: &str) -> Result<(), String> {
        let mut mask = [0u8; 4];
        iyakki_sec::random_fill(&mut mask).map_err(|e| e.to_string())?;
        self.tls.write_all(&iyakki_link::wsproto::client_frame(0x1, text.as_bytes(), mask)).and_then(|_| self.tls.flush()).map_err(|e| format!("sending: {e}"))
    }

    pub fn send_close(&mut self) {
        let mut mask = [0u8; 4];
        let _ = iyakki_sec::random_fill(&mut mask);
        let _ = self.tls.write_all(&iyakki_link::wsproto::client_frame(0x8, &[], mask));
        let _ = self.tls.flush();
    }

    /// The next message, waiting up to `wait`; `None` when nothing came in time or the device closed the connection. Pings are
    /// answered here and not returned.
    pub fn recv(&mut self, wait: Duration) -> Result<Option<iyakki_link::wsproto::Message>, String> {
        use iyakki_link::wsproto::Message;
        let end = std::time::Instant::now() + wait;
        let mut chunk = [0u8; 4096];
        loop {
            match self.parser.next().map_err(|e| format!("{e:?}"))? {
                Some(Message::Ping(p)) => {
                    let mut mask = [0u8; 4];
                    let _ = iyakki_sec::random_fill(&mut mask);
                    let _ = self.tls.write_all(&iyakki_link::wsproto::client_frame(0xA, &p, mask));
                    let _ = self.tls.flush();
                    continue;
                }
                Some(Message::Close) => return Ok(None),
                Some(m) => return Ok(Some(m)),
                None => {}
            }
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let _ = self.tls.sock.set_read_timeout(Some(left.max(Duration::from_millis(1))));
            match self.tls.read(&mut chunk) {
                Ok(0) => return Ok(None),
                Ok(n) => self.parser.push(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(e) => return Err(format!("reading: {e}")),
            }
        }
    }
}

/// Open a WebSocket at `target` (the certificate pinned to `expect`, or anything when None). Fails with the device's own answer when
/// it does not switch protocols.
pub fn websocket(host: &str, port: u16, expect: Option<&str>, target: &str, headers: &[(String, String)], timeout: Duration) -> Result<WsClient, String> {
    let seen = Arc::new(Mutex::new(None));
    let cfg = pinned_client_config(expect, seen.clone())?;
    let name = ServerName::try_from("iyakki-device").map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(cfg, name).map_err(|e| e.to_string())?;
    let addr = (host, port).to_socket_addrs().map_err(|e| format!("{host}: {e}"))?.next().ok_or_else(|| format!("{host}: no address"))?;
    let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| format!("cannot reach {host}:{port}: {e}"))?;
    let _ = sock.set_read_timeout(Some(timeout));
    let _ = sock.set_write_timeout(Some(timeout));
    let mut tls = rustls::StreamOwned::new(conn, sock);
    let mut key = [0u8; 16];
    iyakki_sec::random_fill(&mut key).map_err(|e| e.to_string())?;
    let key = iyakki_link::wsproto::base64(&key);
    let mut req = format!("GET {target} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    tls.write_all(req.as_bytes()).and_then(|_| tls.flush()).map_err(|e| format!("sending to {host}:{port}: {e}"))?;
    // the answer head, byte by byte past the blank line (anything after it is the first frames and is kept)
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let end = loop {
        if let Some(h) = head_end(&buf) {
            break h;
        }
        if buf.len() > 16 * 1024 {
            return Err("the device's answer is not an HTTP answer".into());
        }
        match tls.read(&mut chunk) {
            Ok(0) => return Err("the device closed the connection".into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) => return Err(format!("reading from {host}:{port}: {e}")),
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    if !head.starts_with("HTTP/1.1 101") {
        return Err(format!("the device did not switch protocols: {}", head.lines().next().unwrap_or("")));
    }
    let want = iyakki_link::wsproto::accept_key(&key);
    if !head.lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == want)) {
        return Err("the device's answer does not prove it understood the WebSocket handshake".into());
    }
    let mut parser = iyakki_link::wsproto::Parser::for_client(1 << 20);
    parser.push(&buf[end + 4..]);
    let fingerprint = seen.lock().ok().and_then(|s| s.clone()).unwrap_or_default();
    Ok(WsClient { tls, parser, fingerprint })
}

fn head_end(b: &[u8]) -> Option<usize> {
    b.windows(4).position(|w| w == b"\r\n\r\n")
}

fn content_length(head: &str) -> Option<usize> {
    head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))
}

fn complete(b: &[u8]) -> bool {
    head_end(b).is_some_and(|h| content_length(&String::from_utf8_lossy(&b[..h])).is_some_and(|n| b.len() >= h + 4 + n))
}

fn split_reply(b: &[u8]) -> Option<(u16, String, Vec<u8>)> {
    let h = head_end(b)?;
    let head = String::from_utf8_lossy(&b[..h]).into_owned();
    let status = head.split(' ').nth(1)?.parse().ok()?;
    let ct = head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-type")).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    let n = content_length(&head).unwrap_or(b.len() - h - 4);
    let body = b.get(h + 4..h + 4 + n)?.to_vec();
    Some((status, ct, body))
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~:".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `path?k=v&...` with the values percent-encoded.
pub fn target(path: &str, query: &[(String, String)]) -> String {
    if query.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", query.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&"))
    }
}

// -------------------------------------------------------------------------------------------- pairing and signed requests

/// What a device says before pairing: its name, version, fingerprint and whether a pairing is open.
pub fn hello(host: &str, port: u16) -> Result<(String, Value), String> {
    let r = https(host, port, None, "GET", "/v1/dev/hello", &[], b"", Duration::from_secs(15))?;
    let v = r.ok_json()?;
    Ok((r.fingerprint, v))
}

/// Pair with the device at `host:port` using the code on its screen. `expect_fp`, if given, must be the fingerprint the device shows.
/// The device is kept in `home` (pinned) and returned.
pub fn pair(home: &Home, host: &str, port: u16, name: &str, code: &str, expect_fp: Option<&str>, device_name: Option<&str>) -> Result<Device, String> {
    pair_with(home, host, port, name, code, expect_fp, device_name, false)
}

/// The name a new device is saved under when the person gave none: its own label (reported by the device, else the mDNS name it
/// was found by), else `iyakki-<address>`. Never the shared host name (`iyakki`), which made two computers clash.
pub fn default_saved_name(info: &serde_json::Value, name_host: Option<&str>, host: &str) -> String {
    use iyakki_core_local::netscan::mdns::is_device_label;
    if let Some(l) = info["label"].as_str().filter(|l| is_device_label(l)) {
        return l.to_string();
    }
    if let Some(l) = name_host.and_then(|h| h.trim_end_matches('.').split('.').next()).map(str::to_ascii_lowercase).filter(|l| is_device_label(l)) {
        return l;
    }
    format!("iyakki-{}", host.replace(':', "-"))
}

/// [`pair`] with `force`: replace a saved entry of the same name that has another certificate.
#[allow(clippy::too_many_arguments)]
pub fn pair_with(home: &Home, host: &str, port: u16, name: &str, code: &str, expect_fp: Option<&str>, device_name: Option<&str>, force: bool) -> Result<Device, String> {
    if !super::valid_name(name) {
        return Err("the computer's name: letters, digits, - _ . (at most 40)".into());
    }
    let key = home.key()?;
    let pubhex = crate::pkg::public_key_hex(&key);
    // a name (`iyakki-0a1b2c.local`) is looked up now; the device keeps the name and the address it was found at
    let by_name = iyakki_core_local::devscan::is_local_name(host);
    let (name_host, host) = if by_name {
        let ip = resolve_local(host).into_iter().next().ok_or_else(|| format!("cannot find {host} on the local network (is the device on, on the same network, and announcing its name?)"))?;
        (Some(host.to_string()), ip)
    } else {
        (None, host.to_string())
    };
    let host = host.as_str();
    let (fp, info) = hello(host, port)?;
    if let Some(e) = expect_fp {
        if auth::norm_fp(e) != auth::norm_fp(&fp) {
            return Err(format!("the device at {host}:{port} shows the certificate {fp}, not {e}: nothing was paired"));
        }
    }
    let dname = match device_name {
        Some(n) if !super::valid_name(n) => return Err("the saved name (--as): letters, digits, - _ . (at most 40)".into()),
        Some(n) => n.to_string(),
        None => default_saved_name(&info, name_host.as_deref(), host),
    };
    // before the device is asked to pair: a refusal leaves both sides as they were
    home.check_clash(&dname, &fp, host, force)?;
    let pk = auth::pair_key(code, &fp)?;
    let body = serde_json::json!({ "name": name, "key": pubhex, "proof": auth::pair_proof(&pk, &fp, &pubhex, name) }).to_string();
    let r = https(host, port, Some(&fp), "POST", "/v1/dev/pair", &[("Content-Type".into(), "application/json".into())], body.as_bytes(), Duration::from_secs(30))?;
    let v = r.ok_json()?;
    let answer = v["answer"].as_str().unwrap_or("");
    if !auth::same(answer.as_bytes(), auth::pair_answer(&pk, &fp, &pubhex).as_bytes()) {
        return Err("the device did not prove that it knows the code: nothing was saved (something may be in the middle)".into());
    }
    let d = Device { name: dname, host: name_host.clone().unwrap_or_else(|| host.to_string()), addr: if by_name { host.to_string() } else { String::new() }, port, fingerprint: fp, account: v["account"].as_str().unwrap_or("").to_string(), paired_at: crate::clock::now_unix(), seen_at: crate::clock::now_unix() };
    home.add(d.clone())?;
    Ok(d)
}

/// A paired device and the key to sign with.
#[derive(Clone)]
pub struct DevClient {
    pub device: Device,
    key: SigningKey,
    pub timeout: Duration,
    /// Where a moved device's new address is saved.
    home: Option<Home>,
}

impl DevClient {
    pub fn new(home: &Home, device: Device) -> Result<DevClient, String> {
        Ok(DevClient { device, key: home.key()?, timeout: Duration::from_secs(120), home: Some(home.clone()) })
    }

    pub fn with_key(device: Device, key: SigningKey) -> DevClient {
        DevClient { device, key, timeout: Duration::from_secs(120), home: None }
    }

    /// A signed request.
    pub fn request(&self, method: &str, path: &str, query: &[(String, String)], body: &[u8]) -> Result<Reply, String> {
        let d = &self.device;
        let mut h = auth::sign_headers(&self.key, method, path, query, body, &d.fingerprint, crate::clock::now_unix())?;
        h.push(("Content-Type".into(), "application/octet-stream".into()));
        reach_by_key_sweep(d, self.home.as_ref(), &resolve_local, &find_by_key, &super::findbykey::sweep, &mut |host| https(host, d.port, Some(&d.fingerprint), method, &target(path, query), &h, body, self.timeout), &mut |n| crate::qeprintln!("{n}"))
    }

    /// A signed request whose answer is JSON (the device's error sentence on failure).
    pub fn call(&self, method: &str, path: &str, query: &[(&str, &str)], body: &[u8]) -> Result<Value, String> {
        let q: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.request(method, path, &q, body)?.ok_json()
    }

    /// A signed request whose answer is raw bytes (file chunks, pictures).
    pub fn call_bytes(&self, method: &str, path: &str, query: &[(&str, &str)], body: &[u8]) -> Result<Vec<u8>, String> {
        let q: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let r = self.request(method, path, &q, body)?;
        if r.status == 200 {
            Ok(r.body)
        } else {
            r.ok_json().and_then(|_| Err("unexpected answer".to_string()))
        }
    }

    /// Listen to the events the device pushes (F-CORE-18): `body` is `{"domain":"settings","call":"watch","args":{...},"max_ms":N}`. Every line the
    /// device writes (`{"ok":true,"result":{"events":[...],"next":N,"gap":false}}`) is handed to `on_line`, which returns whether to go on.
    pub fn push_events(&self, body: &Value, on_line: &mut dyn FnMut(&Value) -> bool) -> Result<(), String> {
        let d = &self.device;
        let text = body.to_string();
        let path = "/v1/dev/core/events/stream";
        let mut h = auth::sign_headers(&self.key, "POST", path, &[], text.as_bytes(), &d.fingerprint, crate::clock::now_unix())?;
        h.push(("Content-Type".into(), "application/json".into()));
        reach_by_key_sweep(d, self.home.as_ref(), &resolve_local, &find_by_key, &super::findbykey::sweep, &mut |host| https_stream(host, d.port, Some(&d.fingerprint), "POST", path, &h, text.as_bytes(), Duration::from_secs(30), &mut *on_line), &mut |n| crate::qeprintln!("{n}")).map(|_| ())
    }

    /// Like [`DevClient::call`] but keeps the status and the JSON of a refusal (for the `have` of a resumable push).
    pub fn call_status(&self, method: &str, path: &str, query: &[(&str, &str)], body: &[u8]) -> Result<(u16, Value), String> {
        let q: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let r = self.request(method, path, &q, body)?;
        Ok((r.status, r.json()))
    }

    pub fn whoami(&self) -> Result<Value, String> {
        self.call("GET", "/v1/dev/whoami", &[], b"")
    }

    pub fn install(&self, package: &[u8], shared: bool) -> Result<Value, String> {
        self.call("POST", "/v1/dev/install", if shared { &[("scope", "shared")] } else { &[] }, package)
    }

    pub fn uninstall(&self, id: &str) -> Result<Value, String> {
        self.call("POST", "/v1/dev/uninstall", &[("id", id)], b"")
    }

    pub fn list(&self, all: bool) -> Result<Value, String> {
        self.call("GET", "/v1/dev/list", if all { &[("all", "1")] } else { &[] }, b"")
    }

    pub fn logs(&self, id: &str, since: u64) -> Result<Value, String> {
        self.call("GET", "/v1/dev/logs", &[("id", id), ("since", &since.to_string())], b"")
    }

    pub fn open(&self, id: &str) -> Result<Value, String> {
        self.call("POST", "/v1/dev/open", &[("id", id)], b"")
    }

    /// A PNG of the device's screen.
    pub fn screenshot(&self) -> Result<Vec<u8>, String> {
        let r = self.request("GET", "/v1/dev/screenshot", &[], b"")?;
        if r.status == 200 && r.content_type.starts_with("image/png") {
            Ok(r.body)
        } else {
            r.ok_json().and_then(|_| Err("the device did not send a picture".to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_split_into_host_and_port() {
        assert_eq!(split_host("192.168.1.20", 7979), Ok(("192.168.1.20".into(), 7979)));
        assert_eq!(split_host("box.local:8000", 7979), Ok(("box.local".into(), 8000)));
        assert_eq!(split_host("https://box.local:8000/", 7979), Ok(("box.local".into(), 8000)));
        assert_eq!(split_host("[::1]:9000", 7979), Ok(("::1".into(), 9000)));
        assert_eq!(split_host("::1", 7979), Ok(("::1".into(), 7979)));
        assert!(split_host("", 1).is_err() && split_host("a b", 1).is_err() && split_host("h:x", 1).is_err());
    }

    #[test]
    fn the_home_keeps_one_private_key_and_the_paired_devices_with_a_default() {
        let d = std::env::temp_dir().join(format!("iyakki-devhome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let h = Home::at(&d);
        assert!(h.public_key().is_none());
        let k = h.key().unwrap();
        assert_eq!(crate::pkg::public_key_hex(&h.key().unwrap()), crate::pkg::public_key_hex(&k), "made once");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.join("id.key")).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(h.device(None).is_err());
        let dev = |n: &str| Device { name: n.into(), host: "127.0.0.1".into(), addr: String::new(), port: 1, fingerprint: "AA".into(), account: "root".into(), paired_at: 0, seen_at: 0 };
        h.add(dev("a")).unwrap();
        h.add(dev("b")).unwrap();
        assert_eq!(h.device(None).unwrap().name, "a", "the first is the default");
        h.set_default("b").unwrap();
        assert_eq!(h.device(None).unwrap().name, "b");
        h.remove("b").unwrap();
        assert_eq!(h.device(None).unwrap().name, "a");
        assert!(h.remove("zz").is_err() && h.set_default("zz").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn named(addr: &str) -> Device {
        Device { name: "mac".into(), host: "iyakki-0a1b2c.local".into(), addr: addr.into(), port: 7979, fingerprint: "AA:BB".into(), account: "admin".into(), paired_at: 0, seen_at: 0 }
    }

    /// The stand-in for TLS with a pin: only `good` shows the pinned certificate; `other` is another device that took the old address.
    fn tls(good: &'static str, other: &'static str) -> impl FnMut(&str) -> Result<String, String> {
        move |ip: &str| {
            if ip == good {
                Ok(format!("answered by {ip}"))
            } else if ip == other {
                Err("the device's certificate changed (it is 00:11, the one paired was AA:BB): if the device was reinstalled, pair again".into())
            } else {
                Err(format!("cannot reach {ip}:7979: timed out"))
            }
        }
    }

    #[test]
    fn a_device_that_moved_is_found_again_by_its_name_and_the_new_address_is_saved_and_said() {
        let dir = std::env::temp_dir().join(format!("iyakki-devmoved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home::at(&dir);
        home.add(named("192.168.50.67")).unwrap();
        let asked = std::cell::Cell::new(0);
        let resolver = |n: &str| {
            asked.set(asked.get() + 1);
            assert_eq!(n, "iyakki-0a1b2c.local");
            vec!["192.168.50.66".to_string()]
        };
        let mut notes = Vec::new();
        let r = reach(&named("192.168.50.67"), Some(&home), &resolver, &mut tls("192.168.50.66", "none"), &mut |n| notes.push(n.to_string())).unwrap();
        assert_eq!(r, "answered by 192.168.50.66");
        assert_eq!(notes, vec!["mac moved from 192.168.50.67 to 192.168.50.66".to_string()]);
        assert_eq!(home.device(Some("mac")).unwrap().addr, "192.168.50.66", "saved");
        assert_eq!(home.device(Some("mac")).unwrap().host, "iyakki-0a1b2c.local", "the name stays");
        // the saved address works: no lookup at all, nothing said
        let mut notes = Vec::new();
        reach(&home.device(Some("mac")).unwrap(), Some(&home), &resolver, &mut tls("192.168.50.66", "none"), &mut |n| notes.push(n.to_string())).unwrap();
        assert_eq!((asked.get(), notes.len()), (1, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_device_at_the_old_address_or_a_forged_answer_does_not_pass_the_pinned_certificate() {
        // the old address now belongs to another IYAKKI (its certificate differs): the name is looked up, and the real one is used
        let mut notes = Vec::new();
        let ok = reach(&named("192.168.50.67"), None, &|_| vec!["192.168.50.67".into(), "192.168.50.66".into()], &mut tls("192.168.50.66", "192.168.50.67"), &mut |n| notes.push(n.to_string())).unwrap();
        assert_eq!(ok, "answered by 192.168.50.66");
        assert_eq!(notes, vec!["mac moved from 192.168.50.67 to 192.168.50.66".to_string()]);
        // a spoofed answer that points only to a machine with another certificate: refused, nothing saved, the error says why
        let dir = std::env::temp_dir().join(format!("iyakki-devspoof-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home::at(&dir);
        home.add(named("192.168.50.67")).unwrap();
        let mut notes = Vec::new();
        let e = reach(&named("192.168.50.67"), Some(&home), &|_| vec!["192.168.50.99".to_string()], &mut tls("192.168.50.66", "192.168.50.99"), &mut |n| notes.push(n.to_string())).unwrap_err();
        assert!(e.contains("was set up again"), "{e}");
        assert!(notes.is_empty() && home.device(Some("mac")).unwrap().addr == "192.168.50.67", "the address is not replaced by a forged one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nobody_answering_and_devices_paired_by_address_are_handled() {
        let e = reach(&named("192.168.50.67"), None, &|_| vec![], &mut tls("x", "y"), &mut |_| {}).unwrap_err();
        assert!(e.contains("timed out") && e.contains("iyakki-0a1b2c.local did not answer"), "{e}");
        let e = reach(&named(""), None, &|_| vec![], &mut tls("x", "y"), &mut |_| {}).unwrap_err();
        assert!(e.contains("cannot find iyakki-0a1b2c.local on the local network"), "{e}");
        // a name that was never looked up gets its address from the first answer
        let mut notes = Vec::new();
        assert!(reach(&named(""), None, &|_| vec!["192.168.50.66".into()], &mut tls("192.168.50.66", "y"), &mut |n| notes.push(n.to_string())).is_ok());
        assert_eq!(notes, vec!["iyakki-0a1b2c.local is at 192.168.50.66".to_string()]);
        // an address is used as it is: no lookup, ever
        let mut d = named("");
        d.host = "192.168.50.66".into();
        assert!(reach(&d, None, &|_| panic!("no lookup for an address"), &mut tls("192.168.50.66", "y"), &mut |_| {}).is_ok());
        let mut d = named("");
        d.host = "box.example.com".into();
        assert!(reach(&d, None, &|_| panic!("no lookup for a DNS name"), &mut |h| Ok::<_, String>(h.to_string()), &mut |_| {}).is_ok());
    }

    #[test]
    fn an_old_devices_file_without_the_address_still_loads_and_the_name_is_kept() {
        let dir = std::env::temp_dir().join(format!("iyakki-devold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("devices.json"), r#"{"schema":1,"default":"a","devices":[{"name":"a","host":"192.168.1.2","port":7979,"fingerprint":"AA","account":"root","paired_at":1}]}"#).unwrap();
        let home = Home::at(&dir);
        assert_eq!(home.device(None).unwrap().addr, "");
        home.add(named("192.168.50.66")).unwrap();
        assert_eq!(Home::at(&dir).device(Some("mac")).unwrap().addr, "192.168.50.66");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reply_is_read_by_its_length_and_targets_are_encoded() {
        let b = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
        assert!(complete(b) && !complete(&b[..b.len() - 1]));
        assert_eq!(split_reply(b), Some((200, "application/json".into(), b"{}".to_vec())));
        assert_eq!(target("/v1/dev/logs", &[("id".into(), "my app".into()), ("since".into(), "3".into())]), "/v1/dev/logs?id=my%20app&since=3");
    }
}

#[cfg(test)]
#[path = "client_pq_tests.rs"]
mod pq_tests;
