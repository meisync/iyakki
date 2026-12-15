//! mDNS for the stable device name: the device announces `iyakki-<random id>.local` (and `_iyakki-dev._tcp` for developer mode),
//! and `iyakki dev` finds a device by that name when its address has changed. A small in-house implementation of the part of RFC
//! 6762 this needs ([`wire`]: packets, [`responder`]: the device's state machine, [`net`]: sockets, the announcer thread and the
//! resolver). No cache, no forwarding, answers only for its own names. The certificate fingerprint pinned at pairing stays the
//! security anchor: a forged mDNS answer can send a computer to the wrong address, but not past the TLS check.

pub mod net;
pub mod responder;
pub mod wire;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ids_tests;
#[cfg(all(test, target_os = "linux"))]
mod real_avahi_tests;

/// The service types of IYAKKI devices.
pub const DEV_SERVICE: &str = "_iyakki-dev._tcp";
pub const WEB_SERVICE: &str = "_iyakki-web._tcp";

/// Is this a name `iyakki dev` should look up with mDNS?
pub fn is_local_name(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h.len() > 6 && h.ends_with(".local") && h.split('.').all(|l| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

/// A device label from random bytes: `iyakki-` and six hex digits. Never made from a person's name or the host name.
pub fn label_from(bytes: [u8; 3]) -> String {
    format!("iyakki-{:02x}{:02x}{:02x}", bytes[0], bytes[1], bytes[2])
}

/// Is this a label this module could have made: `iyakki-` and six hex digits (the old random form, still valid everywhere) or
/// `iyakki-` and eight lowercase base36 characters (the form made from the machine, [`label_from_ids`])?
pub fn is_device_label(s: &str) -> bool {
    let Some(body) = s.strip_prefix("iyakki-") else { return false };
    match body.len() {
        6 => body.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        8 => body.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()),
        _ => false,
    }
}

/// The salt of the label hash: it keeps the label from being a plain hash of the machine id and the MAC, so neither can be
/// guessed back from a name that is announced to the whole network.
const LABEL_SALT: &[u8] = b"iyakki device label v1 / base36";

/// The device label from the machine id and the MAC of the first wired interface: `iyakki-` and 8 base36 characters (0-9, a-z) of
/// a salted SHA-256. A pure function: the same pair always gives the same label, and neither input can be read back.
pub fn label_from_ids(machine_id: &str, mac: &str) -> String {
    use sha2::{Digest, Sha256};
    let mac: String = mac.bytes().filter(u8::is_ascii_hexdigit).map(|b| b.to_ascii_lowercase() as char).collect();
    let mut h = Sha256::new();
    h.update(LABEL_SALT);
    h.update([0]);
    h.update(machine_id.trim().to_ascii_lowercase().as_bytes());
    h.update([0]);
    h.update(mac.as_bytes());
    let d = h.finalize();
    // 128 bits modulo 36^8: the bias is below one part in 10^26
    let mut n = u128::from_be_bytes(d[..16].try_into().unwrap_or([0; 16])) % 36u128.pow(8);
    let mut out = [b'0'; 8];
    for c in out.iter_mut().rev() {
        *c = b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize];
        n /= 36;
    }
    format!("iyakki-{}", String::from_utf8_lossy(&out))
}

/// A well-formed MAC: six hex pairs, not all zero, not the broadcast address. Returned lowercase with colons.
fn clean_mac(m: &str) -> Option<String> {
    let parts: Vec<&str> = m.trim().split([':', '-']).collect();
    if parts.len() != 6 || parts.iter().any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_hexdigit())) {
        return None;
    }
    let s = parts.join(":").to_ascii_lowercase();
    (s != "00:00:00:00:00:00" && s != "ff:ff:ff:ff:ff:ff").then_some(s)
}

/// The MAC of the first wired interface: the lowest name among `eth*` and `en*` with a real MAC. Loopback, bridges, docker, flannel,
/// veth, wireless and the rest are never chosen. `ifaces` is (name, MAC).
pub fn pick_wired_mac(ifaces: &[(String, String)]) -> Option<String> {
    let mut v: Vec<&(String, String)> = ifaces.iter().filter(|(n, _)| n.starts_with("eth") || n.starts_with("en")).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().find_map(|(_, m)| clean_mac(m))
}

/// Where the machine id and the interfaces come from (a fake in tests, [`FsIds`] on a real machine).
pub trait IdReader {
    fn machine_id(&self) -> Option<String>;
    /// (interface name, MAC) of the physical network interfaces.
    fn interfaces(&self) -> Vec<(String, String)>;
}

/// Reads `<root>/etc/machine-id` and `<root>/sys/class/net/*/address` (only interfaces with a `device` entry, which a virtual one
/// has not). `root` is `/` on a real machine.
pub struct FsIds {
    pub root: std::path::PathBuf,
}

impl FsIds {
    pub fn system() -> FsIds {
        FsIds { root: std::path::PathBuf::from("/") }
    }
}

impl IdReader for FsIds {
    fn machine_id(&self) -> Option<String> {
        let t = std::fs::read_to_string(self.root.join("etc/machine-id")).ok()?;
        let t = t.trim();
        (!t.is_empty()).then(|| t.to_string())
    }

    fn interfaces(&self) -> Vec<(String, String)> {
        let base = self.root.join("sys/class/net");
        let Ok(rd) = std::fs::read_dir(&base) else { return Vec::new() };
        rd.flatten()
            .filter(|e| e.path().join("device").exists())
            .filter_map(|e| Some((e.file_name().to_str()?.to_string(), std::fs::read_to_string(e.path().join("address")).ok()?.trim().to_string())))
            .collect()
    }
}

/// The label for this machine: from the ids when both are there, else the old random form from `random`.
pub fn label_from_reader(r: &dyn IdReader, random: [u8; 3]) -> String {
    let id = r.machine_id().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    match (id, pick_wired_mac(&r.interfaces())) {
        (Some(id), Some(mac)) => label_from_ids(&id, &mac),
        _ => label_from(random),
    }
}
