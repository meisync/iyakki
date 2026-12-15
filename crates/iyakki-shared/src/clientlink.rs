//! Connecting a client (docs/development/CLIENT-SPLIT-DESIGN.md section 5): the experimental switch, the one-time link and the list of
//! enrolled client devices. EXPERIMENTAL and off by default.
//!
//! Files, all under `<data>/client/`, mode 0600, written atomically:
//! * `enabled` exists: the session endpoint answers. Absent: every route of it is a plain 404.
//! * `tokens.json`: one-time tokens as SHA-256 hashes (the token itself is shown once and never stored), with their expiry. A redeemed token
//!   stays as a used mark until it would have expired, so a second try says `used` and not `unknown`.
//! * `devices.json`: the enrolled devices: id, name, Ed25519 public key, who made the link, created, last seen, revoked.
//!
//! The challenge a device signs is the `IYAKKI-SIG` scheme of the vault (`iyakki_link::sigscheme`), over the method `GET`, the path
//! `/client/ws` and the challenge text of the connection, so a signature cannot be reused on another connection or for another route.
//! The shell's Settings and the session endpoint (`iyakki-remote`) share this module, so a revoke made in Settings is seen by an open session.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use iyakki_core_api::client::WS_PATH;
use iyakki_link::sigscheme::{hex, parse_authorization, parse_public};
/// The device key type, for the programs that make or test client keys without a second dependency.
pub use iyakki_link::sigscheme::DeviceKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A link lives this long unless asked for less.
pub const TOKEN_TTL_SECS: i64 = 600;
/// The longest a link can live.
pub const TOKEN_MAX_TTL_SECS: i64 = 900;
/// Links that are made and not yet redeemed or expired.
pub const MAX_OPEN_TOKENS: usize = 8;
/// Devices that are enrolled and not revoked.
pub const MAX_DEVICES: usize = 16;
/// Revoked devices remembered in the list (the oldest are dropped past this).
const MAX_REVOKED_KEPT: usize = 32;
/// How far the signed time may be from the instance's clock.
pub const SIG_WINDOW_SECS: u64 = 60;
/// `last_seen` is written at most this often per device.
const TOUCH_EVERY_SECS: i64 = 30;

static LOCK: Mutex<()> = Mutex::new(());

/// The lock on the client files: this process's mutex AND a lock file in the folder, so a second process (the endpoint and Settings run in
/// different programs on some machines) cannot spend the same token at the same instant. The file is made with `create_new`; one older than
/// [`STALE_SECS`] is a crashed holder's and is taken over; waiting is bounded.
struct Guard {
    _m: std::sync::MutexGuard<'static, ()>,
    file: Option<PathBuf>,
}

const STALE_SECS: u64 = 10;

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(f) = &self.file {
            let _ = std::fs::remove_file(f);
        }
    }
}

fn lock(data: &Path) -> Guard {
    let m = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder(data);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("lock");
    let started = std::time::Instant::now();
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Guard { _m: m, file: Some(path) },
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path).and_then(|md| md.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() >= STALE_SECS);
                if stale {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                if started.elapsed() > std::time::Duration::from_secs(3) {
                    // never block a person for a lock somebody else holds: go on without the file (the mutex still holds inside this process)
                    return Guard { _m: m, file: None };
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // a folder that cannot be written: the operations below fail on their own
            Err(_) => return Guard { _m: m, file: None },
        }
    }
}

fn folder(data: &Path) -> PathBuf {
    data.join("client")
}

/// Is the experimental session endpoint switched on?
pub fn enabled(data: &Path) -> bool {
    folder(data).join("enabled").is_file()
}

/// Does each person's client hear only that person's own sounds (the mixer's per-person buses, F-CLIENT-03) instead of the one sound of the
/// machine? Off unless this marker exists (decision D-CLIENT-03: one sound per machine stays the default).
pub fn sound_per_person(data: &Path) -> bool {
    folder(data).join("sound-per-person").exists()
}

pub fn set_sound_per_person(data: &Path, on: bool) -> Result<(), String> {
    let _g = lock(data);
    let marker = folder(data).join("sound-per-person");
    if on {
        write_private(&marker, b"1\n")
    } else {
        match std::fs::remove_file(&marker) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Does this computer answer `GET /.well-known/iyakki` (find computers, F-MOB-60)? On unless this marker exists: a phone on the same network can then
/// find it by its name and certificate fingerprint. The answer holds the product, the version, the name, the certificate fingerprint and whether client
/// connections are on, and nothing else.
pub fn discovery_on(data: &Path) -> bool {
    !folder(data).join("discovery-off").exists()
}

pub fn set_discovery(data: &Path, on: bool) -> Result<(), String> {
    let _g = lock(data);
    let marker = folder(data).join("discovery-off");
    if !on {
        write_private(&marker, b"1\n")
    } else {
        match std::fs::remove_file(&marker) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

static ONLINE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A session of a device is open as long as this guard lives (the endpoint holds one per open session).
pub struct OnlineGuard(String);

impl Drop for OnlineGuard {
    fn drop(&mut self) {
        let mut v = ONLINE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = v.iter().position(|x| *x == self.0) {
            v.remove(i);
        }
    }
}

/// Note that a session of the device is open (until the guard is dropped).
pub fn session_online(device: &str) -> OnlineGuard {
    ONLINE.lock().unwrap_or_else(|e| e.into_inner()).push(device.to_string());
    OnlineGuard(device.to_string())
}

/// Is a session of this device open now? (In this process; the endpoint that serves the sessions is in it.)
pub fn is_online(device: &str) -> bool {
    ONLINE.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|x| x == device)
}

pub fn set_enabled(data: &Path, on: bool) -> Result<(), String> {
    let _g = lock(data);
    let marker = folder(data).join("enabled");
    if on {
        write_private(&marker, b"1\n")
    } else {
        match std::fs::remove_file(&marker) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = path.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn random_hex(n: usize) -> Result<String, String> {
    let mut b = vec![0u8; n];
    iyakki_sec::random_fill(&mut b).map_err(|e| format!("no random numbers: {e:?}"))?;
    Ok(hex(&b))
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

// ------------------------------------------------------------------------------------------------------------------ tokens

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TokenRow {
    hash: String,
    expires: i64,
    by: String,
    #[serde(default)]
    used: bool,
}

fn read_tokens(data: &Path) -> Vec<TokenRow> {
    std::fs::read(folder(data).join("tokens.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_tokens(data: &Path, rows: &[TokenRow]) -> Result<(), String> {
    write_private(&folder(data).join("tokens.json"), serde_json::to_string(rows).map_err(|e| e.to_string())?.as_bytes())
}

/// Why a token was not accepted. The words are for the person; the codes of the wire are in `iyakki_core_api::client::ErrorCode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Unknown,
    Expired,
    Used,
}

/// Make a one-time token for `by` (the signed-in person who made the link). Returns the token, to be shown once.
pub fn create_token(data: &Path, by: &str, now: i64, ttl: i64) -> Result<String, String> {
    let _g = lock(data);
    let mut rows = read_tokens(data);
    rows.retain(|r| r.expires > now);
    if rows.iter().filter(|r| !r.used).count() >= MAX_OPEN_TOKENS {
        return Err(format!("{MAX_OPEN_TOKENS} links are open already: wait for one to expire"));
    }
    let token = random_hex(32)?;
    rows.push(TokenRow { hash: hash(&token), expires: now + ttl.clamp(30, TOKEN_MAX_TTL_SECS), by: by.chars().filter(|c| !c.is_control()).take(80).collect(), used: false });
    write_tokens(data, &rows)?;
    Ok(token)
}

/// Spend a token. On success, the person who made it. A token works once: the mark is written before this returns.
pub fn redeem_token(data: &Path, token: &str, now: i64) -> Result<String, TokenError> {
    let _g = lock(data);
    let mut rows = read_tokens(data);
    let h = hash(token);
    let Some(i) = rows.iter().position(|r| same(&r.hash, &h)) else { return Err(TokenError::Unknown) };
    if rows[i].used {
        return Err(TokenError::Used);
    }
    if rows[i].expires <= now {
        return Err(TokenError::Expired);
    }
    rows[i].used = true;
    let by = rows[i].by.clone();
    rows.retain(|r| r.expires > now || r.hash == h);
    // not written down means not spent: fail closed
    write_tokens(data, &rows).map_err(|_| TokenError::Unknown)?;
    Ok(by)
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// How many links are open (made, not redeemed, not expired).
pub fn open_tokens(data: &Path, now: i64) -> usize {
    read_tokens(data).iter().filter(|r| !r.used && r.expires > now).count()
}

/// One link that is open, as the list in Settings and the chat tool show it (F-MOB-07): a short public name (the first 16 characters of the
/// stored hash, so it never helps to guess the token), who made it and when it runs out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenToken {
    pub id: String,
    pub by: String,
    pub expires: i64,
}

/// The short public name of a token (what [`open_list`] shows), so the one who made it can find it again without keeping the token.
pub fn token_id(token: &str) -> String {
    hash(token).chars().take(16).collect()
}

/// The open links, oldest first.
pub fn open_list(data: &Path, now: i64) -> Vec<OpenToken> {
    read_tokens(data).into_iter().filter(|r| !r.used && r.expires > now).map(|r| OpenToken { id: r.hash.chars().take(16).collect(), by: r.by, expires: r.expires }).collect()
}

/// Cancel one open link by its whole short name. True when one was open and is gone, false when none was (used, run out or cancelled already).
pub fn cancel_token(data: &Path, id: &str, now: i64) -> Result<bool, String> {
    if id.len() != 16 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("that is not the name of an open offer".into());
    }
    let _g = lock(data);
    let mut rows = read_tokens(data);
    let is_it = |r: &TokenRow| !r.used && r.expires > now && same(&r.hash.chars().take(16).collect::<String>(), id);
    let found = rows.iter().any(is_it);
    rows.retain(|r| !is_it(r));
    write_tokens(data, &rows).map_err(|e| format!("not saved: {e}"))?;
    Ok(found)
}

/// The link to show: the address of the instance, `/connect`, and the token in the fragment (never sent to a server, so never in a log).
pub fn link_url(base: &str, token: &str) -> String {
    format!("{}/connect#{token}", base.trim_end_matches('/'))
}

/// The link with the instance's certificate fingerprint in it (`/connect?pin=HEX#token`), for a machine that has no public certificate: the
/// window program (`iyakki-connect window`) then pins that certificate at once and asks nothing. `pin` is the SHA-256 as `AB:CD:..` or hex;
/// anything else is left out (the link then works without it). The fingerprint is not secret.
pub fn link_url_pinned(base: &str, token: &str, pin: Option<&str>) -> String {
    let hex: String = pin.map(|p| p.chars().filter(|c| *c != ':' && !c.is_whitespace()).collect::<String>().to_ascii_lowercase()).unwrap_or_default();
    if hex.len() == 64 && hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        format!("{}/connect?pin={hex}#{token}", base.trim_end_matches('/'))
    } else {
        link_url(base, token)
    }
}

/// The most other addresses [`link_url_all`] puts in a link.
pub const MAX_ALT: usize = 3;

/// The pinned link for a computer that answers at several addresses (its name and each of its network addresses, as
/// `webaccess::urls` lists them): the first is the link's own address, up to [`MAX_ALT`] others follow the pin as
/// `&alt=HOST:PORT,HOST:PORT`. The phone app tries them all and uses the first that shows the pinned certificate, so a phone that cannot
/// look up the `.local` name still connects (F-MOB-22). The others are only carried with a fingerprint: it is what tells this computer
/// from a stranger at the same address. A browser and the window program ignore the extra field. Empty when there is no address.
pub fn link_url_all(urls: &[String], token: &str, pin: Option<&str>) -> String {
    let Some(base) = urls.first() else { return String::new() };
    let link = link_url_pinned(base, token, pin);
    if !link.contains("?pin=") {
        return link;
    }
    // only a plain `host:port` is carried: an IPv6 address, a path or a user name is left out
    let host_of = |u: &str| u.strip_prefix("https://").map(|r| r.trim_end_matches('/').to_string());
    let plain = |h: &str| !h.is_empty() && h.len() <= 64 && h.matches(':').count() == 1 && h.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b':'));
    let own = host_of(base);
    let mut others: Vec<String> = Vec::new();
    for h in urls[1..].iter().filter_map(|u| host_of(u)) {
        if plain(&h) && Some(&h) != own.as_ref() && !others.contains(&h) && others.len() < MAX_ALT {
            others.push(h);
        }
    }
    if others.is_empty() {
        return link;
    }
    link.replacen('#', &format!("&alt={}#", others.join(",")), 1)
}

// ------------------------------------------------------------------------------------------------------------------ devices

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Ed25519 public key, 64 hex digits.
    pub public: String,
    /// The person who made the link.
    pub by: String,
    pub created: i64,
    pub last_seen: i64,
    /// When it was revoked (none: active).
    #[serde(default)]
    pub revoked: Option<i64>,
}

impl Device {
    pub fn active(&self) -> bool {
        self.revoked.is_none()
    }

    pub fn public_key(&self) -> Option<[u8; 32]> {
        parse_public(&self.public).ok()
    }
}

fn read_devices(data: &Path) -> Vec<Device> {
    std::fs::read(folder(data).join("devices.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_devices(data: &Path, rows: &[Device]) -> Result<(), String> {
    write_private(&folder(data).join("devices.json"), serde_json::to_string(rows).map_err(|e| e.to_string())?.as_bytes())
}

/// A device name a person can read in a list: 1 to 60 characters, no control characters.
pub fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 60 || n.chars().any(|c| c.is_control()) {
        return Err("a device name is 1 to 60 characters, without control characters".into());
    }
    Ok(n.to_string())
}

/// Enrol a device: its public key (64 hex digits or an `ssh-ed25519` line) and name. The caller has already spent a token.
pub fn enrol_device(data: &Path, name: &str, public: &str, by: &str, now: i64) -> Result<Device, String> {
    let name = clean_name(name)?;
    let key = parse_public(public)?;
    let _g = lock(data);
    let mut rows = read_devices(data);
    if rows.iter().any(|d| d.active() && d.public_key() == Some(key)) {
        return Err("that device key is enrolled already".into());
    }
    if rows.iter().filter(|d| d.active()).count() >= MAX_DEVICES {
        return Err(format!("at most {MAX_DEVICES} devices: revoke one first"));
    }
    let dev = Device { id: format!("d{}", random_hex(10)?), name, public: hex(&key), by: by.chars().filter(|c| !c.is_control()).take(80).collect(), created: now, last_seen: 0, revoked: None };
    rows.push(dev.clone());
    let revoked = rows.iter().filter(|d| !d.active()).count();
    if revoked > MAX_REVOKED_KEPT {
        let mut drop = revoked - MAX_REVOKED_KEPT;
        rows.retain(|d| {
            if !d.active() && drop > 0 {
                drop -= 1;
                false
            } else {
                true
            }
        });
    }
    write_devices(data, &rows)?;
    Ok(dev)
}

/// Every device, newest first (revoked ones too, marked).
pub fn list_devices(data: &Path) -> Vec<Device> {
    let mut v = read_devices(data);
    v.reverse();
    v
}

pub fn get_device(data: &Path, id: &str) -> Option<Device> {
    read_devices(data).into_iter().find(|d| d.id == id)
}

/// Revoke a device. True when it was active. Its open sessions close within a second (the endpoint reads this file).
pub fn revoke_device(data: &Path, id: &str, now: i64) -> Result<bool, String> {
    let _g = lock(data);
    let mut rows = read_devices(data);
    let Some(d) = rows.iter_mut().find(|d| d.id == id && d.active()) else { return Ok(false) };
    d.revoked = Some(now);
    write_devices(data, &rows)?;
    drop(_g);
    // a removed device is not kept signed in (D-CONN-1)
    resume::forget_device(data, id);
    Ok(true)
}

/// Note that a device was seen (at most once in half a minute, so a busy session does not rewrite the file).
pub fn touch_device(data: &Path, id: &str, now: i64) {
    let _g = lock(data);
    let mut rows = read_devices(data);
    if let Some(d) = rows.iter_mut().find(|d| d.id == id) {
        if now - d.last_seen >= TOUCH_EVERY_SECS {
            d.last_seen = now;
            let _ = write_devices(data, &rows);
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------ challenge

/// A fresh challenge for one connection: 32 random bytes as hex.
pub fn new_challenge() -> Result<String, String> {
    random_hex(32)
}

/// Why a signed answer was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// Not an `IYAKKI-SIG` header, or it names another device.
    Malformed,
    /// Not signed by the device's key over this challenge, or the time is outside the window.
    BadSignature,
}

/// Check a device's answer to `challenge`: `authorization` must name `device`, carry a time within the window and be that device's
/// signature over (`GET`, [`WS_PATH`], the challenge).
pub fn verify_answer(device: &Device, authorization: &str, challenge: &str, now: u64) -> Result<(), AuthError> {
    let req = parse_authorization(authorization).ok_or(AuthError::Malformed)?;
    if req.id != device.id {
        return Err(AuthError::Malformed);
    }
    if req.ts.abs_diff(now) > SIG_WINDOW_SECS {
        return Err(AuthError::BadSignature);
    }
    let key = device.public_key().ok_or(AuthError::BadSignature)?;
    if req.verify(&key, "GET", WS_PATH, challenge.as_bytes()) {
        Ok(())
    } else {
        Err(AuthError::BadSignature)
    }
}

/// The client side of the same step (the engine, `iyakki-connect`, tests): sign `challenge` as `device_id`.
pub fn sign_answer(key: &DeviceKey, device_id: &str, challenge: &str, now: u64) -> Result<String, String> {
    key.sign_request(device_id, "GET", WS_PATH, now, challenge.as_bytes())
}

pub mod notify;
pub mod resume;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod resume_tests;
#[cfg(test)]
mod lane_h_process_tests;
