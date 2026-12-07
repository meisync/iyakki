//! The Google Drive connector (F-SDK-9910): a client of Google's public Drive v3 REST API and OAuth endpoints, written in-house over the workspace's HTTP transport (`iyakki_proxy::Upstream`,
//! rustls). WHAT: sign-in (Authorization Code with PKCE on a loopback redirect, see `gdrive_oauth.rs`), tokens in the vault only and refreshed by this code (60 seconds early, and once after a
//! 401), list with paging, read (alt=media, or `files.export` for Google Docs, Sheets and Slides, which are never written as native), write (one multipart upload when small, a resumable
//! session in 256 KiB multiples with resume after a 5xx or a 308 when big), make a folder, trash (never a permanent delete), move and rename, copy, a share link (its own switch, default off,
//! its own card, one use), and the space used. Every refusal is a sentence for the person; a raw reply of Google is never shown. NOT here: the card of the open-address call (the app asks
//! it), the Files app's own questions, the audit (the door in `gdrive_door.rs` writes it). HOW the secrets are kept: the client id and secret the owner registered, the access token and the
//! refresh token live in the vault under the names below and nowhere else (the state file holds switches, the account's name and the token's expiry time, no secret). HOW to remove: delete
//! this file, `gdrive_oauth.rs`, `gdrive_door.rs`, their tests and their `mod` lines, and the `cloud_drive` arm of `impl Files for AgentCore`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::clouddrive::{DriveEntry, DriveStatus, MAX_DRIVE_LIST, MAX_RANGE_BYTES, SWITCH_PLACE, SWITCH_READONLY, SWITCH_SHARE};
use iyakki_proxy::Upstream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::gdrive_oauth::{auth_url, enc, form, pkce, random_token, start_loopback, Loopback};
use crate::remotefiles::Secrets;

/// The vault entries. The first two are the owner's registration (typed by the person in Settings, Account, Vault); the others are written by the sign-in.
pub const VAULT_CLIENT_ID: &str = "google-drive-client-id";
pub const VAULT_CLIENT_SECRET: &str = "google-drive-client-secret";
pub const VAULT_ACCESS: &str = "google-drive-access-token";
pub const VAULT_REFRESH: &str = "google-drive-refresh-token";

pub const SCOPE_FILE: &str = "https://www.googleapis.com/auth/drive.file";
pub const SCOPE_READONLY: &str = "https://www.googleapis.com/auth/drive.readonly";

const FOLDER: &str = "application/vnd.google-apps.folder";
const NATIVE_PREFIX: &str = "application/vnd.google-apps.";
const NOT_THERE: &str = "That is not there.";
const EXISTS: &str = "There is already a file with that name.";
/// Google wants every chunk of a resumable upload but the last in multiples of this.
const QUANTUM: usize = 256 * 1024;
/// A resumable upload sends when this much is waiting (a multiple of the quantum).
const FLUSH_AT: usize = 4 * QUANTUM;
/// Small files go in one request.
const FIELDS: &str = "id,name,mimeType,size,md5Checksum,modifiedTime,parents";
const SIGN_IN_TTL: Duration = Duration::from_secs(300);

/// The addresses of Google. The default is the real Google; a test (or a developer's fake) moves all of them under one base address.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub auth: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
    pub upload: String,
}

impl Endpoints {
    pub fn google() -> Endpoints {
        Endpoints {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
        }
    }

    /// Every address under `base` (no trailing slash), in the shape of Google's paths. For tests only.
    pub fn under(base: &str) -> Endpoints {
        Endpoints { auth: format!("{base}/auth"), token: format!("{base}/token"), revoke: format!("{base}/revoke"), api: format!("{base}/drive/v3"), upload: format!("{base}/upload/drive/v3") }
    }

    /// The real Google, unless `IYAKKI_GDRIVE_TEST_BASE` names a fake server (a `http://127.0.0.1:PORT` address; anything else is ignored). The variable exists for tests; a person never sets it.
    pub fn from_env() -> Endpoints {
        match std::env::var("IYAKKI_GDRIVE_TEST_BASE") {
            Ok(b) if b.starts_with("http://127.0.0.1:") => Endpoints::under(b.trim_end_matches('/')),
            _ => Endpoints::google(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Idle,
    Waiting,
    Done(String),
    Failed(String),
}

#[derive(Default, Serialize, Deserialize, Clone)]
struct St {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    share: bool,
    /// The person's wish for the NEXT sign-in.
    #[serde(default)]
    readonly: bool,
    /// What the grant in the vault allows.
    #[serde(default)]
    granted_readonly: bool,
    #[serde(default)]
    account: String,
    /// Service account only: the person's switch for full access (`drive` scope); default read only.
    #[serde(default)]
    full_access: bool,
    /// When the access token ends (seconds since 1970). Not a secret.
    #[serde(default)]
    expires_at: u64,
}

struct SignIn {
    lb: Arc<Loopback>,
    verifier: String,
    redirect: String,
    readonly: bool,
}

struct Up {
    uri: String,
    path: String,
    total: u64,
    /// Bytes the app handed over.
    received: u64,
    /// Bytes Google confirmed.
    sent: u64,
    buf: Vec<u8>,
    done: Option<String>,
    /// The md5 of every byte handed over, in order (F-SDK-9950): compared with the one Google reports for the finished file.
    md5: iyakki_devtools_engine::hashes::Md5,
}

/// F-SDK-9950b: a file opened for a read in ranges: where the next range must start and the running md5 of every byte handed out (or hashed again on a resume).
struct ReadSess {
    n: u64,
    id: String,
    name: String,
    size: u64,
    md5: Option<String>,
    hash: iyakki_devtools_engine::hashes::Md5,
    next: u64,
}

#[derive(Debug)]
/// What `read_open` says: the session to read from, the size of the file and the md5 Google reports for it, when it says.
pub struct ReadOpen {
    pub session: String,
    pub size: u64,
    pub md5: Option<String>,
    pub note: String,
}

#[derive(Default)]
struct Inner {
    reads: HashMap<String, ReadSess>,
    /// The real id of the top folder of the person's drive (asked once, to tell a rename from a move).
    root_id: Option<String>,
    sign_in: Option<SignIn>,
    shares: HashMap<String, (String, String, bool)>,
    uploads: HashMap<String, Up>,
    n: u64,
    quota: Option<(u64, String)>,
}

#[derive(Clone, Debug)]
struct Meta {
    id: String,
    name: String,
    mime: String,
    size: u64,
    md5: Option<String>,
    modified: Option<u64>,
    parent: String,
}

impl Meta {
    fn is_dir(&self) -> bool {
        self.mime == FOLDER
    }
    fn native(&self) -> bool {
        self.mime.starts_with(NATIVE_PREFIX) && !self.is_dir()
    }
}

/// (extension shown, MIME type of the export) of a native Google file, when it can be exported.
fn export_of(mime: &str) -> Option<(&'static str, &'static str)> {
    match mime {
        "application/vnd.google-apps.document" => Some(("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document")),
        "application/vnd.google-apps.spreadsheet" => Some(("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")),
        "application/vnd.google-apps.presentation" => Some(("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation")),
        "application/vnd.google-apps.drawing" => Some(("pdf", "application/pdf")),
        _ => None,
    }
}

/// The MIME type a native file has when its shown name ends in `ext`.
fn native_of_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "docx" => Some("application/vnd.google-apps.document"),
        "xlsx" => Some("application/vnd.google-apps.spreadsheet"),
        "pptx" => Some("application/vnd.google-apps.presentation"),
        "pdf" => Some("application/vnd.google-apps.drawing"),
        _ => None,
    }
}

struct Resp {
    status: u16,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Resp {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
}

/// Google's reason (a short code) and its own message of an error reply.
fn reason_of(v: &Value) -> (String, String) {
    let reason = v["error"]["errors"][0]["reason"].as_str().or_else(|| v["error"]["status"].as_str()).unwrap_or("").to_string();
    let msg = v["error"]["message"].as_str().or_else(|| v["error_description"].as_str()).unwrap_or("").chars().take(160).collect();
    (reason, msg)
}

fn is_rate_limit(status: u16, reason: &str) -> bool {
    status == 429 || (status == 403 && matches!(reason, "rateLimitExceeded" | "userRateLimitExceeded" | "dailyLimitExceeded" | "sharingRateLimitExceeded"))
}

/// A refusal of Google in words (never the raw reply).
fn words_for(r: &Resp) -> String {
    let (reason, msg) = reason_of(&r.json());
    match r.status {
        404 => NOT_THERE.into(),
        401 => "Google refused the sign-in. Connect Google Drive again.".into(),
        s if is_rate_limit(s, &reason) => "Google says too many requests came at once. Wait a minute and try again.".into(),
        403 if reason == "storageQuotaExceeded" => "Your Google Drive is full. Free some space at drive.google.com (or get more), then try again.".into(),
        403 if matches!(reason.as_str(), "fileNotDownloadable" | "fileNotExportable") => "Google does not let this file be downloaded or exported here.".into(),
        403 if reason == "accessNotConfigured" || r.body.windows(16).any(|w| w == b"SERVICE_DISABLED") || String::from_utf8_lossy(&r.body).contains("has not been used in project") => crate::gdrive_sa::API_OFF.into(),
        403 | 400 => format!("Google did not allow that{}. With the default access (only files this app creates) files made elsewhere are out of reach; the read-only switch shows the whole drive.", if msg.is_empty() { String::new() } else { format!(" ({msg})") }),
        s if s >= 500 => format!("Google Drive had a problem (error {s}). Try again in a moment."),
        s => format!("Google Drive answered with an error ({s}){}.", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
    }
}

/// Seconds since 1970 of an RFC 3339 time like `2026-12-01T10:00:00.000Z` (UTC; any offset is read as zero).
pub fn parse_rfc3339(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss).ok()
}

fn gb(n: u64) -> String {
    let g = n as f64 / (1u64 << 30) as f64;
    if g >= 10.0 || (g - g.round()).abs() < 0.05 {
        format!("{} GB", g.round() as u64)
    } else if g >= 0.1 {
        format!("{g:.1} GB")
    } else {
        format!("{} MB", n >> 20)
    }
}

pub struct DriveClient {
    up: Arc<dyn Upstream>,
    secrets: Arc<dyn Secrets>,
    ep: Endpoints,
    dir: PathBuf,
    now: Arc<dyn Fn() -> u64 + Send + Sync>,
    sleep: Arc<dyn Fn(u64) + Send + Sync>,
    inner: Mutex<Inner>,
    /// Set for a service account (F-SDK-9910b): the account's label, its on/off flag and its token (memory only).
    sa: Option<SaMode>,
}

struct SaMode {
    label: String,
    switch: crate::gdrive_sa::SharedSwitch,
    token: Mutex<Option<(String, u64)>>,
    /// The sentence of the last empty top-level listing (nothing shared), kept for the status.
    nothing_shared: Mutex<bool>,
}

impl DriveClient {
    /// A client for ONE service account (its key is the vault entry `cloud/google-drive/service-account/<label>`). `dir` is the account's own state folder.
    #[allow(clippy::too_many_arguments)]
    pub fn service_account(up: Arc<dyn Upstream>, secrets: Arc<dyn Secrets>, ep: Endpoints, dir: PathBuf, now: Arc<dyn Fn() -> u64 + Send + Sync>, sleep: Arc<dyn Fn(u64) + Send + Sync>, label: &str, switch: crate::gdrive_sa::SharedSwitch) -> DriveClient {
        let mut c = DriveClient::new(up, secrets, ep, dir, now, sleep);
        c.sa = Some(SaMode { label: label.to_string(), switch, token: Mutex::new(None), nothing_shared: Mutex::new(false) });
        c
    }

    /// `dir` holds the state file (switches, account name, token expiry: no secret). `now` is the clock in seconds, `sleep` waits that many milliseconds (both are replaced in tests).
    pub fn new(up: Arc<dyn Upstream>, secrets: Arc<dyn Secrets>, ep: Endpoints, dir: PathBuf, now: Arc<dyn Fn() -> u64 + Send + Sync>, sleep: Arc<dyn Fn(u64) + Send + Sync>) -> DriveClient {
        DriveClient { up, secrets, ep, dir, now, sleep, inner: Mutex::new(Inner::default()), sa: None }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn st(&self) -> St {
        std::fs::read(self.state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self, s: &St) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("could not keep the Google Drive switches: {e}"))?;
        let tmp = self.dir.join("state.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(s).unwrap_or_default()).and_then(|()| std::fs::rename(&tmp, self.state_path())).map_err(|e| format!("could not keep the Google Drive switches: {e}"))
    }

    fn vault(&self, name: &str) -> Option<String> {
        self.secrets.get(name).ok().map(|z| z.to_string()).filter(|s| !s.is_empty())
    }

    fn registration(&self) -> Option<(String, String)> {
        Some((self.vault(VAULT_CLIENT_ID)?, self.vault(VAULT_CLIENT_SECRET)?))
    }

    fn setup_note() -> String {
        format!("Google Drive is not set up yet: add two entries to your vault (Settings, Account, Vault): {VAULT_CLIENT_ID} and {VAULT_CLIENT_SECRET}, from the Google Cloud registration (docs/development/GOOGLE-DRIVE-SETUP.md).")
    }

    fn connected(&self) -> bool {
        self.vault(VAULT_REFRESH).is_some()
    }

    fn clear_grant(&self) {
        let _ = self.secrets.delete(VAULT_ACCESS);
        let _ = self.secrets.delete(VAULT_REFRESH);
        let mut s = self.st();
        s.account.clear();
        s.expires_at = 0;
        s.granted_readonly = false;
        let _ = self.save(&s);
        let mut i = self.lock();
        i.quota = None;
        i.uploads.clear();
        i.shares.clear();
    }

    fn scope_words(readonly: bool) -> &'static str {
        if readonly {
            "read-only: IYAKKI can see and read your whole Google Drive but cannot change, add or delete anything"
        } else {
            "only files this app creates or you open with it: IYAKKI cannot see the rest of your Google Drive"
        }
    }

    pub fn status(&self) -> DriveStatus {
        if self.sa.is_some() {
            return self.sa_status();
        }
        let s = self.st();
        let configured = self.registration().is_some();
        let connected = self.connected();
        let waiting = self.lock().sign_in.is_some();
        if connected {
            self.refresh_quota_if_old();
        }
        let quota = self.lock().quota.as_ref().map(|q| q.1.clone()).unwrap_or_default();
        let note = if !configured {
            Self::setup_note()
        } else if connected && s.readonly != s.granted_readonly {
            // F-SDK-9950: the switch no longer matches the sign-in in the vault; the old one keeps working until the new one is made
            format!("The read-only switch changed: press Connect Google Drive to sign in again and allow {}.", Self::scope_words(s.readonly))
        } else if !connected && !waiting {
            "Press Connect Google Drive: Google's own page opens in the Browser and asks you to allow IYAKKI.".to_string()
        } else {
            String::new()
        };
        DriveStatus { configured, enabled: s.enabled, connected, waiting, account: if connected { s.account.clone() } else { String::new() }, scope_words: if connected { Self::scope_words(s.granted_readonly).into() } else { String::new() }, quota: if connected { quota } else { String::new() }, share_enabled: s.share, note }
    }

    pub fn set_switch(&self, which: &str, on: bool) -> Result<String, String> {
        if self.sa.is_some() {
            return self.sa_set_switch(which, on);
        }
        if which == iyakki_core_api::clouddrive::SWITCH_FULL {
            return Err("full access is a switch of a service account place only".into());
        }
        let mut s = self.st();
        let words = match which {
            SWITCH_PLACE => {
                s.enabled = on;
                if on { "The Google Drive place is on in Files." } else { "The Google Drive place is hidden in Files. Your sign-in is kept; Remove this drive deletes it." }
            }
            SWITCH_SHARE => {
                s.share = on;
                if on { "Share links for Google Drive are on: each link still asks you first." } else { "Share links for Google Drive are off." }
            }
            SWITCH_READONLY => {
                let changed = s.readonly != on;
                s.readonly = on;
                // F-SDK-9950: a drive that is connected with the other access is signed in again (Connect works while the two differ)
                let again = changed && self.connected() && on != s.granted_readonly;
                match (on, again) {
                    (true, true) => "Google Drive will be read only once you sign in again: press Connect Google Drive.",
                    (false, true) => "Google Drive will ask for access to only files this app creates once you sign in again: press Connect Google Drive.",
                    (true, false) => "Google Drive will be read only the next time you connect.",
                    (false, false) => "Google Drive will ask for access to only files this app creates the next time you connect.",
                }
            }
            _ => return Err("the switches are place, share and readonly".into()),
        };
        self.save(&s)?;
        Ok(words.into())
    }

    // ---- sign-in ------------------------------------------------------------------------------------------------------------------------------------------

    /// Start the sign-in: a listener on the loopback address, and the address of Google's consent page plus the card in words. Nothing is opened here.
    pub fn connect_begin(&self) -> Result<(String, String), String> {
        if self.sa.is_some() {
            return Err("A service account needs no sign-in page.".into());
        }
        let Some((id, _)) = self.registration() else { return Err(Self::setup_note()) };
        let s = self.st();
        if self.connected() && s.readonly == s.granted_readonly {
            return Err("Google Drive is already connected. Remove this drive first to sign in as someone else.".into());
        }
        self.connect_cancel();
        let (p, state) = (pkce(), random_token(24));
        if p.verifier.is_empty() || state.is_empty() {
            return Err("This computer gave no random numbers, so the sign-in was not started.".into());
        }
        let lb = start_loopback(&state, SIGN_IN_TTL)?;
        let redirect = format!("http://127.0.0.1:{}/callback", lb.port);
        let scope = if s.readonly { SCOPE_READONLY } else { SCOPE_FILE };
        let address = auth_url(&self.ep.auth, &id, &redirect, &p.challenge, &state, scope);
        self.lock().sign_in = Some(SignIn { lb, verifier: p.verifier, redirect, readonly: s.readonly });
        let card = format!("Connect Google Drive: Google's own sign-in page opens in the Browser. You sign in there, never in IYAKKI. You allow {}. IYAKKI keeps the sign-in in your vault and you can remove it at any time with Remove this drive.", Self::scope_words(s.readonly));
        Ok((address, card))
    }

    pub fn connect_cancel(&self) {
        if let Some(si) = self.lock().sign_in.take() {
            si.lb.cancel();
        }
    }

    /// Where the sign-in stands. At the callback this makes the token request (the code and the PKCE verifier) and keeps the tokens in the vault.
    pub fn connect_poll(&self) -> Poll {
        let polled = match self.lock().sign_in.as_ref() {
            None => return Poll::Idle,
            Some(si) => si.lb.poll(),
        };
        let Some(got) = polled else { return Poll::Waiting };
        let Some(si) = self.lock().sign_in.take() else { return Poll::Idle };
        let code = match got {
            Ok(c) => c,
            Err(w) => return Poll::Failed(w),
        };
        match self.finish_sign_in(&code, &si) {
            Ok(account) => Poll::Done(account),
            Err(w) => Poll::Failed(w),
        }
    }

    fn token_request(&self, pairs: &[(&str, &str)]) -> Result<Resp, String> {
        self.send("POST", &self.ep.token, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], form(pairs).as_bytes())
    }

    fn finish_sign_in(&self, code: &str, si: &SignIn) -> Result<String, String> {
        let Some((id, secret)) = self.registration() else { return Err(Self::setup_note()) };
        let r = self.token_request(&[("code", code), ("client_id", &id), ("client_secret", &secret), ("redirect_uri", &si.redirect), ("grant_type", "authorization_code"), ("code_verifier", &si.verifier)])?;
        let v = r.json();
        if r.status != 200 {
            let (reason, _) = reason_of(&v);
            let e = v["error"].as_str().unwrap_or(&reason).to_string();
            return Err(match e.as_str() {
                "invalid_client" => "Google does not know this client id and secret: check the two vault entries against the Google Cloud console.".to_string(),
                "invalid_grant" => "Google refused the sign-in code (it may be used or too old). Connect Google Drive again.".to_string(),
                _ => format!("Google refused the sign-in (error {}). Connect Google Drive again.", r.status),
            });
        }
        let (Some(at), Some(rt)) = (v["access_token"].as_str(), v["refresh_token"].as_str()) else {
            return Err("Google sent no refresh token. Remove IYAKKI at myaccount.google.com/permissions and connect again.".into());
        };
        // F-SDK-9950: a sign-in again (the read-only switch changed) revokes the old grant at Google once the new one is safe in the vault
        let old = self.vault(VAULT_REFRESH).filter(|o| o != rt);
        self.secrets.set(VAULT_ACCESS, at)?;
        self.secrets.set(VAULT_REFRESH, rt)?;
        if let Some(o) = old {
            let _ = self.send("POST", &self.ep.revoke, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], form(&[("token", &o)]).as_bytes());
        }
        let mut s = self.st();
        s.expires_at = (self.now)() + v["expires_in"].as_u64().unwrap_or(3600);
        s.granted_readonly = si.readonly;
        self.save(&s)?;
        // who it is and how much room there is (a failure here does not undo the sign-in)
        let account = self.fetch_about().unwrap_or_default();
        let mut s = self.st();
        s.account = if account.is_empty() { "your Google account".into() } else { account };
        self.save(&s)?;
        Ok(s.account)
    }

    /// The account's name and address; the space used is kept for the status.
    fn fetch_about(&self) -> Result<String, String> {
        let r = self.authed("GET", &format!("{}/about?fields={}", self.ep.api, enc("user(displayName,emailAddress),storageQuota(limit,usage)")), &[], &[], true)?;
        let v = r.json();
        let usage = v["storageQuota"]["usage"].as_str().and_then(|s| s.parse::<u64>().ok());
        let limit = v["storageQuota"]["limit"].as_str().and_then(|s| s.parse::<u64>().ok());
        if let Some(u) = usage {
            let words = match limit {
                Some(l) => format!("{} of {} used", gb(u), gb(l)),
                None => format!("{} used", gb(u)),
            };
            self.lock().quota = Some(((self.now)(), words));
        }
        let (name, mail) = (v["user"]["displayName"].as_str().unwrap_or(""), v["user"]["emailAddress"].as_str().unwrap_or(""));
        Ok(match (name.is_empty(), mail.is_empty()) {
            (false, false) => format!("{name} ({mail})"),
            (false, true) => name.to_string(),
            (true, false) => mail.to_string(),
            _ => String::new(),
        })
    }

    fn refresh_quota_if_old(&self) {
        let old = self.lock().quota.as_ref().is_none_or(|q| (self.now)().saturating_sub(q.0) > 300);
        if old {
            let _ = self.fetch_about();
        }
    }

    /// Revoke at Google, then delete the vault entries and the account name. The registration (client id and secret) stays.
    pub fn sign_out(&self) -> Result<String, String> {
        if self.sa.is_some() {
            return Ok(self.sa_remove());
        }
        self.connect_cancel();
        let token = self.vault(VAULT_REFRESH).or_else(|| self.vault(VAULT_ACCESS));
        let Some(token) = token else { return Err("Google Drive is not connected.".into()) };
        let revoked = self.send("POST", &self.ep.revoke, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], form(&[("token", &token)]).as_bytes()).map(|r| r.status == 200).unwrap_or(false);
        self.clear_grant();
        Ok(if revoked {
            "Google Drive is disconnected: the access was revoked at Google and the saved sign-in was deleted from your vault. You can check https://myaccount.google.com/permissions too.".to_string()
        } else {
            "Google Drive is disconnected and the saved sign-in was deleted from your vault, but Google could not be reached to revoke it: remove IYAKKI at https://myaccount.google.com/permissions too.".to_string()
        })
    }

    // ---- service account (F-SDK-9910b) -------------------------------------------------------------------------------------------------------------------

    fn sa(&self) -> &SaMode {
        self.sa.as_ref().expect("service account mode")
    }

    /// The label of this account (a service account client only).
    pub fn sa_label(&self) -> Option<&str> {
        self.sa.as_ref().map(|s| s.label.as_str())
    }

    fn sa_name(&self) -> String {
        crate::gdrive_sa::vault_name(&self.sa().label)
    }

    /// The key from the vault, read and checked. The sentences quote nothing of it.
    fn sa_key(&self) -> Result<crate::gdrive_sa::SaKey, String> {
        let Some(text) = self.vault(&self.sa_name()) else { return Err(crate::gdrive_sa::NO_KEY.into()) };
        crate::gdrive_sa::parse_key(&text)
    }

    fn sa_enabled(&self) -> bool {
        self.sa().switch.lock().unwrap_or_else(std::sync::PoisonError::into_inner).enabled(&self.sa_name())
    }

    fn sa_scope(&self) -> &'static str {
        if self.st().full_access {
            crate::gdrive_sa::SCOPE_FULL
        } else {
            crate::gdrive_sa::SCOPE_READONLY
        }
    }

    fn sa_scope_words(&self) -> &'static str {
        if self.st().full_access {
            "full access: IYAKKI can read, add, rename and trash what is shared with this account as Editor"
        } else {
            "read only: IYAKKI can see and read what is shared with this account but cannot change anything"
        }
    }

    /// A valid access token held in memory: a new one is traded for a signed JWT when none is held or it ends within 60 seconds (or `force`).
    fn sa_token(&self, force: bool) -> Result<String, String> {
        let sa = self.sa();
        if !self.sa_enabled() {
            return Err("This service account is switched off. Switch it on first.".into());
        }
        let now = (self.now)();
        if !force {
            if let Some((t, exp)) = sa.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
                if now + 60 < *exp {
                    return Ok(t.clone());
                }
            }
        }
        let key = self.sa_key()?;
        let jwt = key.jwt(self.sa_scope(), now)?;
        // the real address is the key's own (checked to be Google's); only a test or a developer's fake moves it
        let target = if self.ep.token == Endpoints::google().token { key.token_uri.clone() } else { self.ep.token.clone() };
        let r = self.send("POST", &target, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &jwt)]).as_bytes())?;
        let v = r.json();
        let Some(at) = v["access_token"].as_str().filter(|_| r.status == 200) else {
            let date = r.header("date").and_then(crate::gdrive_sa::parse_http_date);
            return Err(crate::gdrive_sa::refusal_words(r.status, &v, date, now));
        };
        *sa.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((at.to_string(), now + v["expires_in"].as_u64().unwrap_or(3600)));
        Ok(at.to_string())
    }

    fn sa_status(&self) -> DriveStatus {
        let have = self.vault(&self.sa_name()).is_some();
        let enabled = self.sa_enabled();
        let (account, note, ok) = match self.sa_key() {
            Ok(k) => (k.client_email, String::new(), true),
            Err(e) => (String::new(), e, false),
        };
        let nothing = *self.sa().nothing_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let note = if ok && nothing { crate::gdrive_sa::NOT_SHARED.to_string() } else { note };
        let connected = have && ok && enabled;
        DriveStatus { configured: have, enabled, connected, waiting: false, account, scope_words: if connected { self.sa_scope_words().into() } else { String::new() }, quota: String::new(), share_enabled: false, note }
    }

    fn sa_set_switch(&self, which: &str, on: bool) -> Result<String, String> {
        let sa = self.sa();
        match which {
            iyakki_core_api::clouddrive::SWITCH_PLACE => {
                sa.switch.lock().unwrap_or_else(std::sync::PoisonError::into_inner).set_enabled(&self.sa_name(), on)?;
                *sa.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                Ok(if on { format!("The service account {} is switched on.", sa.label) } else { format!("The service account {} is switched off. Its key stays in your vault; delete it there to remove it.", sa.label) })
            }
            iyakki_core_api::clouddrive::SWITCH_FULL => {
                let mut s = self.st();
                s.full_access = on;
                self.save(&s)?;
                // the next token is asked for with the other scope; nothing signs in again
                *sa.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                Ok(if on {
                    format!("Full access is on for {}: IYAKKI can add, rename and trash in folders shared with it as Editor.", sa.label)
                } else {
                    format!("{} is read only again.", sa.label)
                })
            }
            _ => Err("the switches of a service account are place and fullaccess".into()),
        }
    }

    /// Check the key and ask Google for a token now, so a wrong key or a wrong clock is said at once. Nothing is stored but the token in memory.
    pub fn sa_connect(&self) -> Result<String, String> {
        self.sa_set_switch(iyakki_core_api::clouddrive::SWITCH_PLACE, true)?;
        let key = self.sa_key()?;
        self.sa_token(true)?;
        Ok(key.client_email)
    }

    /// What the person may see of this account: label, email, flags, what is wrong with the key (no secret).
    pub fn sa_account(&self) -> iyakki_core_api::clouddrive::DriveAccount {
        let (email, note) = match self.sa_key() {
            Ok(k) => (k.client_email, String::new()),
            Err(e) => (String::new(), e),
        };
        iyakki_core_api::clouddrive::DriveAccount { label: self.sa().label.clone(), email, enabled: self.sa_enabled(), full_access: self.st().full_access, note }
    }

    fn sa_remove(&self) -> String {
        let _ = self.sa_set_switch(iyakki_core_api::clouddrive::SWITCH_PLACE, false);
        let mut s = self.st();
        s.full_access = false;
        let _ = self.save(&s);
        format!("The service account {} is switched off and its access token was dropped. Its key is still in your vault: delete it there (Settings, Account, Vault) to remove it for good, and delete the key in the Google Cloud console to end it at Google.", self.sa().label)
    }

    // ---- the network --------------------------------------------------------------------------------------------------------------------------------------

    fn send(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<Resp, String> {
        match self.up.request_full(method, url, headers, body) {
            Ok((r, headers)) => Ok(Resp { status: r.status, body: r.body, headers }),
            Err(_) => Err("Google Drive could not be reached. Check the network and try again.".into()),
        }
    }

    /// A valid access token: from the vault, or a new one when it ends within 60 seconds (or `force`).
    fn token(&self, force: bool) -> Result<String, String> {
        if self.sa.is_some() {
            return self.sa_token(force);
        }
        let s = self.st();
        if !force && (self.now)() + 60 < s.expires_at {
            if let Some(t) = self.vault(VAULT_ACCESS) {
                return Ok(t);
            }
        }
        let Some(rt) = self.vault(VAULT_REFRESH) else { return Err("Google Drive is not connected. Press Connect Google Drive.".into()) };
        let Some((id, secret)) = self.registration() else { return Err(Self::setup_note()) };
        let r = self.token_request(&[("client_id", &id), ("client_secret", &secret), ("refresh_token", &rt), ("grant_type", "refresh_token")])?;
        let v = r.json();
        if r.status == 400 || r.status == 401 {
            self.clear_grant();
            return Err("Google ended the sign-in (it was removed at Google, or it ran out). Connect Google Drive again.".into());
        }
        let Some(at) = v["access_token"].as_str().filter(|_| r.status == 200) else { return Err(words_for(&r)) };
        self.secrets.set(VAULT_ACCESS, at)?;
        let mut s = self.st();
        s.expires_at = (self.now)() + v["expires_in"].as_u64().unwrap_or(3600);
        self.save(&s)?;
        Ok(at.to_string())
    }

    /// One call with the bearer token: refreshed once after a 401, retried with doubling waits (1, 2, 4, 8 s) when Google says slow down, and when `idem` also after a 5xx. Errors are sentences.
    fn authed(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8], idem: bool) -> Result<Resp, String> {
        let url = &self.drive_flags(url);
        let mut refreshed = false;
        let mut waits = 0u32;
        loop {
            let tok = self.token(false)?;
            let mut h = vec![("Authorization".to_string(), format!("Bearer {tok}"))];
            h.extend_from_slice(headers);
            let r = self.send(method, url, &h, body)?;
            if r.status == 401 && !refreshed {
                refreshed = true;
                self.token(true)?;
                continue;
            }
            let (reason, _) = reason_of(&r.json());
            let again = is_rate_limit(r.status, &reason) || (idem && r.status >= 500);
            if again && waits < 4 {
                (self.sleep)(1000u64 << waits);
                waits += 1;
                continue;
            }
            if r.status >= 300 {
                return Err(words_for(&r));
            }
            return Ok(r);
        }
    }

    /// F-SDK-9978: a service account is often a member of shared drives, whose files Google shows only to a call that says `supportsAllDrives` (and to a list that also
    /// says `includeItemsFromAllDrives` and `corpora=allDrives`). Every files call of a service account says so; the sign-in way (the person's own drive) is left as it was.
    fn drive_flags(&self, url: &str) -> String {
        let files = [format!("{}/files", self.ep.api), format!("{}/files", self.ep.upload)];
        if self.sa.is_none() || !files.iter().any(|f| url.starts_with(f.as_str())) {
            return url.to_string();
        }
        let sep = if url.contains('?') { '&' } else { '?' };
        let mut out = format!("{url}{sep}supportsAllDrives=true");
        if url.starts_with(files[0].as_str()) && url[files[0].len()..].starts_with("?q=") {
            out.push_str("&includeItemsFromAllDrives=true&corpora=allDrives");
        }
        out
    }

    /// The shared drives a service account belongs to (id, name), all pages.
    fn shared_drives(&self) -> Result<Vec<(String, String)>, String> {
        let mut out = Vec::new();
        let mut token = String::new();
        loop {
            let mut url = self.api(&format!("drives?pageSize=100&fields={}", enc("nextPageToken,drives(id,name)")));
            if !token.is_empty() {
                url.push_str(&format!("&pageToken={}", enc(&token)));
            }
            let v = self.get_json(&url)?;
            for d in v["drives"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                if let (Some(id), Some(name)) = (d["id"].as_str(), d["name"].as_str()) {
                    out.push((id.to_string(), name.to_string()));
                }
            }
            token = v["nextPageToken"].as_str().unwrap_or("").to_string();
            if token.is_empty() || out.len() >= MAX_DRIVE_LIST {
                return Ok(out);
            }
        }
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        Ok(self.authed("GET", url, &[], &[], true)?.json())
    }

    fn api(&self, tail: &str) -> String {
        format!("{}/{tail}", self.ep.api)
    }

    // ---- paths --------------------------------------------------------------------------------------------------------------------------------------------

    fn meta_of(v: &Value) -> Meta {
        Meta {
            id: v["id"].as_str().unwrap_or("").into(),
            name: v["name"].as_str().unwrap_or("").into(),
            mime: v["mimeType"].as_str().unwrap_or("").into(),
            size: v["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
            md5: v["md5Checksum"].as_str().map(str::to_string),
            modified: v["modifiedTime"].as_str().and_then(parse_rfc3339),
            parent: v["parents"][0].as_str().unwrap_or("").into(),
        }
    }

    fn root() -> Meta {
        Meta { id: "root".into(), name: String::new(), mime: FOLDER.into(), size: 0, md5: None, modified: None, parent: String::new() }
    }

    /// The query part that names the children of `parent`. At the top of a service account that is what was shared with the account (it has no drive of its own to browse).
    fn parent_clause(&self, parent: &str) -> String {
        if self.sa.is_some() && parent == "root" {
            "sharedWithMe = true".to_string()
        } else {
            format!("'{}' in parents", Self::quote(parent))
        }
    }

    fn quote(s: &str) -> String {
        s.replace('\\', "\\\\").replace('\'', "\\'")
    }

    /// One child by the name the person sees (a native Google file is shown with the extension of its export).
    fn child(&self, parent: &str, name: &str) -> Result<Option<Meta>, String> {
        let q = |n: &str, mime: Option<&str>| -> Result<Option<Meta>, String> {
            let mut query = format!("{} and name = '{}' and trashed = false", self.parent_clause(parent), Self::quote(n));
            if let Some(m) = mime {
                query.push_str(&format!(" and mimeType = '{m}'"));
            }
            let v = self.get_json(&self.api(&format!("files?q={}&pageSize=10&fields={}", enc(&query), enc(&format!("files({FIELDS})")))))?;
            Ok(v["files"].as_array().and_then(|a| a.first()).map(Self::meta_of))
        };
        if let Some(m) = q(name, None)? {
            return Ok(Some(m));
        }
        // the top of a service account also holds its shared drives (F-SDK-9978), each opened as a folder whose id is the drive's
        if self.sa.is_some() && parent == "root" {
            if let Some((id, n)) = self.shared_drives()?.into_iter().find(|(_, n)| n == name) {
                return Ok(Some(Meta { id, name: n, mime: FOLDER.into(), size: 0, md5: None, modified: None, parent: String::new() }));
            }
        }
        if let Some((base, ext)) = name.rsplit_once('.') {
            if let Some(native) = native_of_ext(ext) {
                return q(base, Some(native));
            }
        }
        Ok(None)
    }

    fn resolve(&self, path: &str) -> Result<Meta, String> {
        let mut cur = Self::root();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !cur.is_dir() {
                return Err(NOT_THERE.into());
            }
            cur = self.child(&cur.id, part)?.ok_or_else(|| NOT_THERE.to_string())?;
        }
        Ok(cur)
    }

    fn split(path: &str) -> (&str, &str) {
        path.rsplit_once('/').unwrap_or(("", path))
    }

    fn parent_folder(&self, path: &str) -> Result<(Meta, String), String> {
        let (dir, name) = Self::split(path);
        let p = self.resolve(dir).map_err(|e| if e == NOT_THERE { format!("The folder {} is not there.", if dir.is_empty() { "at the top" } else { dir }) } else { e })?;
        if !p.is_dir() {
            return Err(format!("{dir} is not a folder."));
        }
        Ok((p, name.to_string()))
    }

    fn can_change(&self) -> Result<(), String> {
        if self.sa.is_some() {
            if !self.st().full_access {
                return Err("This service account is read only: nothing can be changed here. Turn full access on for it (it asks you first) to allow changes.".into());
            }
            return Ok(());
        }
        if self.st().granted_readonly {
            return Err("Google Drive is connected read only: nothing can be changed here. Turn the read-only switch off, remove this drive and connect again to allow changes.".into());
        }
        Ok(())
    }

    // ---- files --------------------------------------------------------------------------------------------------------------------------------------------

    pub fn list(&self, dir: &str) -> Result<(Vec<DriveEntry>, bool), String> {
        let d = self.resolve(dir)?;
        if !d.is_dir() {
            return Err(format!("{dir} is not a folder."));
        }
        let query = format!("{} and trashed = false", self.parent_clause(&d.id));
        let mut out: Vec<DriveEntry> = Vec::new();
        let mut token = String::new();
        let mut truncated = false;
        loop {
            let mut url = self.api(&format!("files?q={}&pageSize=100&fields={}", enc(&query), enc(&format!("nextPageToken,files({FIELDS})"))));
            if !token.is_empty() {
                url.push_str(&format!("&pageToken={}", enc(&token)));
            }
            let v = self.get_json(&url)?;
            for f in v["files"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                let m = Self::meta_of(f);
                if out.len() >= MAX_DRIVE_LIST {
                    truncated = true;
                    break;
                }
                let name = match export_of(&m.mime) {
                    Some((ext, _)) => format!("{}.{ext}", m.name),
                    None => m.name.clone(),
                };
                out.push(DriveEntry { name, is_dir: m.is_dir(), size: m.size, modified: m.modified });
            }
            token = v["nextPageToken"].as_str().unwrap_or("").to_string();
            if token.is_empty() || truncated {
                truncated |= !token.is_empty();
                break;
            }
        }
        if self.sa.is_some() && d.id == "root" {
            for (_, n) in self.shared_drives()? {
                if !out.iter().any(|e| e.name == n) {
                    out.push(DriveEntry { name: n, is_dir: true, size: 0, modified: None });
                }
            }
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        if let Some(sa) = &self.sa {
            let empty_top = out.is_empty() && d.id == "root";
            *sa.nothing_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = empty_top;
            if empty_top {
                return Err(crate::gdrive_sa::NOT_SHARED.into());
            }
        }
        Ok((out, truncated))
    }

    /// The bytes of a file and a note ("exported ...") when it was a Google document. At most `max` bytes: a bigger file is refused, never cut.
    pub fn read(&self, path: &str, max: usize) -> Result<(Vec<u8>, String), String> {
        let m = self.resolve(path)?;
        if m.is_dir() {
            return Err(format!("{path} is a folder."));
        }
        if m.native() {
            let Some((ext, mime)) = export_of(&m.mime) else { return Err("Google does not let this kind of Google file be exported here.".into()) };
            let r = self.authed("GET", &self.api(&format!("files/{}/export?mimeType={}", enc(&m.id), enc(mime))), &[], &[], true)?;
            if r.body.len() > max {
                return Err(format!("That file is bigger than a read here allows ({} bytes).", max));
            }
            return Ok((r.body, format!("This is a Google document, exported as .{ext}: the original stays as it is.")));
        }
        if m.size as usize > max {
            return Err(format!("That file is bigger than a read here allows ({} bytes).", max));
        }
        let r = self.authed("GET", &self.api(&format!("files/{}?alt=media", enc(&m.id))), &[], &[], true)?;
        if let Some(sum) = &m.md5 {
            if iyakki_devtools_engine::hashes::hex(&iyakki_devtools_engine::hashes::md5(&r.body)) != *sum {
                return Err("The file did not arrive intact (its checksum differs from Google's). Try again.".into());
            }
        }
        Ok((r.body, String::new()))
    }

    // ---- a read in ranges (F-SDK-9950b) -----------------------------------------------------------------------------------------------------------------------

    /// One piece of a file by a `Range` read: exactly `len` bytes from `start`, or a sentence. Google answers 206; a 200 is accepted only when it is no bigger than the piece asked for.
    fn fetch_range(&self, id: &str, start: u64, len: usize) -> Result<Vec<u8>, String> {
        let end = start + len as u64 - 1;
        let r = self.authed("GET", &self.api(&format!("files/{}?alt=media", enc(id))), &[("Range".into(), format!("bytes={start}-{end}"))], &[], true)?;
        if r.status != 206 && !(r.status == 200 && start == 0 && r.body.len() <= len) {
            return Err("Google Drive did not answer the range that was asked for. Try again.".into());
        }
        if r.body.len() != len {
            return Err("Google Drive sent a different number of bytes than were asked for. Try again.".into());
        }
        Ok(r.body)
    }

    /// Open a file for a read in ranges of at most [`MAX_RANGE_BYTES`]: no size limit, a bounded body each. `resume_at` bytes are already held by the reader: they are hashed again in pieces (and not sent)
    /// so the md5 of the whole is still checked. A folder and a Google document are refused (a document is exported whole by `read`).
    pub fn read_open(&self, path: &str, resume_at: u64) -> Result<ReadOpen, String> {
        let m = self.resolve(path)?;
        if m.is_dir() {
            return Err(format!("{path} is a folder."));
        }
        if m.native() {
            return Err(format!("{} is a Google document: it is exported whole, not read in ranges.", m.name));
        }
        if resume_at > m.size {
            return Err(format!("{} holds {} bytes: a read cannot continue from byte {resume_at}.", m.name, m.size));
        }
        let mut hash = iyakki_devtools_engine::hashes::Md5::new();
        let mut at = 0u64;
        while at < resume_at {
            let n = (resume_at - at).min(MAX_RANGE_BYTES as u64) as usize;
            hash.update(&self.fetch_range(&m.id, at, n)?);
            at += n as u64;
        }
        let mut i = self.lock();
        i.n += 1;
        let n = i.n;
        if i.reads.len() >= 8 {
            if let Some(oldest) = i.reads.iter().min_by_key(|(_, r)| r.n).map(|(k, _)| k.clone()) {
                i.reads.remove(&oldest);
            }
        }
        let session = random_token(18);
        i.reads.insert(session.clone(), ReadSess { n, id: m.id.clone(), name: m.name.clone(), size: m.size, md5: m.md5.clone(), hash, next: resume_at });
        Ok(ReadOpen { session, size: m.size, md5: m.md5, note: String::new() })
    }

    /// The next bytes of an opened read: at most `len` (and at most [`MAX_RANGE_BYTES`]), exactly where the last range ended. The range that reaches the end closes the session and checks the md5.
    pub fn read_range(&self, session: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        let (id, name, size, next) = {
            let i = self.lock();
            let r = i.reads.get(session).ok_or_else(|| "That read is not open any more: open the file again.".to_string())?;
            (r.id.clone(), r.name.clone(), r.size, r.next)
        };
        if offset != next {
            return Err(format!("The read continues from byte {next}."));
        }
        let n = (size - next).min(len.min(MAX_RANGE_BYTES) as u64) as usize;
        let bytes = if n == 0 { Vec::new() } else { self.fetch_range(&id, next, n)? };
        let mut i = self.lock();
        let Some(r) = i.reads.get_mut(session) else { return Err("That read is not open any more: open the file again.".into()) };
        r.hash.update(&bytes);
        r.next += bytes.len() as u64;
        if r.next < r.size {
            return Ok(bytes);
        }
        let done = i.reads.remove(session).expect("it was just here");
        if let Some(sum) = &done.md5 {
            if iyakki_devtools_engine::hashes::hex(&done.hash.clone().finish()) != *sum {
                return Err(format!("{name} did not arrive intact (its checksum differs from Google's). Try again."));
            }
        }
        Ok(bytes)
    }

    fn check_new_name(&self, path: &str, replace: bool) -> Result<(Meta, String, Option<Meta>), String> {
        self.can_change()?;
        if path.is_empty() {
            return Err("That path is not allowed.".into());
        }
        let (parent, name) = self.parent_folder(path)?;
        if self.sa.is_some() && parent.id == "root" {
            return Err("Open a shared folder first: the top shows only what was shared with the account, and a service account has no space of its own to put files in.".into());
        }
        let existing = self.child(&parent.id, &name)?;
        if let Some(e) = &existing {
            if e.native() {
                return Err(format!("{name} is a Google document: Google Docs, Sheets and Slides are never written as Google documents from here. Save the file under another name."));
            }
            if !replace {
                return Err(EXISTS.into());
            }
            if e.is_dir() {
                return Err(format!("{name} is a folder."));
            }
        }
        Ok((parent, name, existing))
    }

    fn done_words(verb: &str, name: &str) -> String {
        format!("{verb} {name} on Google Drive.")
    }

    pub fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<String, String> {
        let (parent, name, existing) = self.check_new_name(path, replace)?;
        let r = if let Some(e) = existing {
            self.authed("PATCH", &format!("{}/files/{}?uploadType=media&fields={}", self.ep.upload, enc(&e.id), enc(FIELDS)), &[("Content-Type".into(), "application/octet-stream".into())], bytes, true)?
        } else {
            let b = random_token(18);
            let meta = json!({"name": name, "parents": [parent.id]}).to_string();
            let mut body = format!("--{b}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{b}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
            body.extend_from_slice(bytes);
            body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
            self.authed("POST", &format!("{}/files?uploadType=multipart&fields={}", self.ep.upload, enc(FIELDS)), &[("Content-Type".into(), format!("multipart/related; boundary={b}"))], &body, false)?
        };
        let got = Self::meta_of(&r.json());
        if let Some(sum) = &got.md5 {
            if iyakki_devtools_engine::hashes::hex(&iyakki_devtools_engine::hashes::md5(bytes)) != *sum {
                return Err(format!("The copy of {name} on Google Drive does not match what was sent (its checksum differs). It was left there: check it before you use it."));
            }
        }
        Ok(Self::done_words("Saved", &name))
    }

    pub fn make_dir(&self, path: &str) -> Result<String, String> {
        let (parent, name, existing) = self.check_new_name(path, false)?;
        debug_assert!(existing.is_none());
        let body = json!({"name": name, "mimeType": FOLDER, "parents": [parent.id]}).to_string();
        self.authed("POST", &self.api(&format!("files?fields={}", enc(FIELDS))), &[("Content-Type".into(), "application/json".into())], body.as_bytes(), false)?;
        Ok(Self::done_words("Made the folder", &name))
    }

    /// Move to the trash. Nothing is removed for good: Google keeps a trashed file for 30 days.
    pub fn delete(&self, path: &str) -> Result<String, String> {
        self.can_change()?;
        if path.is_empty() {
            return Err("That path is not allowed.".into());
        }
        let m = self.resolve(path)?;
        if self.sa.is_some() && m.parent.is_empty() {
            return Err("A folder shared with the account is not removed from here: its owner does that in Google Drive.".into());
        }
        self.authed("PATCH", &self.api(&format!("files/{}?fields=id", enc(&m.id))), &[("Content-Type".into(), "application/json".into())], br#"{"trashed":true}"#, true)?;
        Ok(format!("Moved {} to the Google Drive trash. It stays there for 30 days: restore it from drive.google.com/drive/trash.", m.name))
    }

    /// Rename (same folder, new name) or move (another folder, the name kept or new): `files.update`. A rename sends no parent at all: Google refuses to add the parent a file has.
    pub fn move_to(&self, from: &str, to: &str) -> Result<String, String> {
        self.can_change()?;
        let m = self.resolve(from)?;
        if self.sa.is_some() && m.parent.is_empty() {
            return Err("A folder shared with the account cannot be moved or renamed from here: its owner does that in Google Drive.".into());
        }
        let (parent, name, _) = self.check_new_name(to, false)?;
        let body = json!({"name": name}).to_string();
        let same = self.same_folder(&parent.id, &m.parent)?;
        let url = if same { self.api(&format!("files/{}?fields=id", enc(&m.id))) } else { self.api(&format!("files/{}?addParents={}&removeParents={}&fields=id", enc(&m.id), enc(&parent.id), enc(&m.parent))) };
        self.authed("PATCH", &url, &[("Content-Type".into(), "application/json".into())], body.as_bytes(), true)?;
        Ok(if same { format!("Renamed {} to {name} on Google Drive.", m.name) } else { format!("Moved {} to {to} on Google Drive.", m.name) })
    }

    /// Is `a` the same folder as `b`? The top of the person's drive is `root` in a path and its real id in a file's `parents`.
    fn same_folder(&self, a: &str, b: &str) -> Result<bool, String> {
        if a == b {
            return Ok(true);
        }
        let (top, other) = if a == "root" { (a, b) } else if b == "root" { (b, a) } else { return Ok(false) };
        let _ = top;
        let known = self.lock().root_id.clone();
        let real = match known {
            Some(r) => r,
            None => {
                let r = self.get_json(&self.api("files/root?fields=id"))?["id"].as_str().unwrap_or("").to_string();
                self.lock().root_id = Some(r.clone());
                r
            }
        };
        Ok(!real.is_empty() && real == other)
    }

    pub fn copy(&self, from: &str, to: &str) -> Result<String, String> {
        let m = self.resolve(from)?;
        let (parent, name, _) = self.check_new_name(to, false)?;
        let body = json!({"name": name, "parents": [parent.id]}).to_string();
        self.authed("POST", &self.api(&format!("files/{}/copy?fields=id", enc(&m.id))), &[("Content-Type".into(), "application/json".into())], body.as_bytes(), false)?;
        Ok(Self::done_words("Copied to", &name))
    }

    // ---- share link ---------------------------------------------------------------------------------------------------------------------------------------

    pub fn share_ask(&self, path: &str) -> Result<(String, String), String> {
        if self.sa.is_some() {
            return Err("A service account does not make share links: share the folder with the people in Google Drive.".into());
        }
        if !self.st().share {
            return Err("The share-link switch for Google Drive is off. Turn it on first (Files, the Google Drive place, Share links), then ask again.".into());
        }
        if path.is_empty() {
            return Err("Pick a file or folder to share.".into());
        }
        let m = self.resolve(path)?;
        let call = random_token(18);
        self.lock().shares.insert(call.clone(), (m.id.clone(), m.name.clone(), m.is_dir()));
        let account = self.st().account;
        Ok((call, format!("Make a link to {} on Google Drive that anyone who has the link can read, without signing in? Only people you give the link to will find it, and you can stop sharing in Google Drive any time. (Account: {account}.)", m.name)))
    }

    /// The link only for a yes, once; a no shares nothing.
    pub fn share_answer(&self, call: &str, approve: bool) -> Result<Option<String>, String> {
        let Some((id, _name, dir)) = self.lock().shares.remove(call) else { return Err("That question is not waiting any more.".into()) };
        if !approve {
            return Ok(None);
        }
        if !self.st().share {
            return Err("The share-link switch for Google Drive was turned off meanwhile, so nothing was shared.".into());
        }
        self.authed("POST", &self.api(&format!("files/{}/permissions?fields=id", enc(&id))), &[("Content-Type".into(), "application/json".into())], br#"{"type":"anyone","role":"reader"}"#, false)?;
        Ok(Some(if dir { format!("https://drive.google.com/drive/folders/{id}?usp=sharing") } else { format!("https://drive.google.com/file/d/{id}/view?usp=sharing") }))
    }

    // ---- resumable upload ---------------------------------------------------------------------------------------------------------------------------------

    pub fn upload_begin(&self, path: &str, total: u64, replace: bool) -> Result<String, String> {
        let (parent, name, existing) = self.check_new_name(path, replace)?;
        let h = vec![("Content-Type".to_string(), "application/json; charset=UTF-8".to_string()), ("X-Upload-Content-Type".to_string(), "application/octet-stream".to_string()), ("X-Upload-Content-Length".to_string(), total.to_string())];
        let r = match &existing {
            Some(e) => self.authed("PATCH", &format!("{}/files/{}?uploadType=resumable&fields={}", self.ep.upload, enc(&e.id), enc(FIELDS)), &h, b"{}", true)?,
            None => self.authed("POST", &format!("{}/files?uploadType=resumable&fields={}", self.ep.upload, enc(FIELDS)), &h, json!({"name": name, "parents": [parent.id]}).to_string().as_bytes(), false)?,
        };
        let Some(uri) = r.header("location").map(str::to_string) else { return Err("Google Drive did not start the upload. Try again.".into()) };
        let mut i = self.lock();
        i.n += 1;
        let id = format!("up{}", i.n);
        i.uploads.insert(id.clone(), Up { uri, path: path.to_string(), total, received: 0, sent: 0, buf: Vec::new(), done: None, md5: iyakki_devtools_engine::hashes::Md5::new() });
        Ok(id)
    }

    /// Hand over the bytes that begin at `offset`. They are sent to Google in 256 KiB multiples as soon as enough wait, the last piece at the end. The next offset comes back; a wrong
    /// offset answers where to continue.
    pub fn upload_chunk(&self, session: &str, offset: u64, bytes: &[u8]) -> Result<u64, String> {
        let (received, total) = {
            let i = self.lock();
            let u = i.uploads.get(session).ok_or_else(|| NOT_THERE.to_string())?;
            (u.received, u.total)
        };
        if offset != received {
            return Err(format!("The upload continues from byte {received}."));
        }
        if received + bytes.len() as u64 > total {
            return Err("More bytes arrived than the upload announced.".into());
        }
        {
            let mut i = self.lock();
            let u = i.uploads.get_mut(session).ok_or_else(|| NOT_THERE.to_string())?;
            u.buf.extend_from_slice(bytes);
            u.md5.update(bytes);
            u.received += bytes.len() as u64;
        }
        self.flush(session)?;
        Ok(received + bytes.len() as u64)
    }

    fn flush(&self, session: &str) -> Result<(), String> {
        loop {
            let (uri, sent, total, chunk, last) = {
                let i = self.lock();
                let u = i.uploads.get(session).ok_or_else(|| NOT_THERE.to_string())?;
                let all = u.sent + u.buf.len() as u64 == u.total;
                let n = if all && !u.buf.is_empty() { u.buf.len() } else if u.buf.len() >= FLUSH_AT { u.buf.len() / QUANTUM * QUANTUM } else { 0 };
                if n == 0 {
                    return Ok(());
                }
                (u.uri.clone(), u.sent, u.total, u.buf[..n].to_vec(), all && n == u.buf.len())
            };
            let outcome = self.put_chunk(&uri, sent, total, &chunk)?;
            let mut i = self.lock();
            let u = i.uploads.get_mut(session).ok_or_else(|| NOT_THERE.to_string())?;
            match outcome {
                Put::Held(n) => {
                    // Google holds bytes up to `n` (possibly less than we sent): keep what it does not hold
                    let took = (n.saturating_sub(u.sent) as usize).min(u.buf.len());
                    u.buf.drain(..took);
                    u.sent += took as u64;
                }
                Put::Finished(size, sum) => {
                    if size.is_some_and(|s| s != u.total) {
                        return Err("Google Drive reports a different size for the finished upload than was sent. Check the file before you use it.".into());
                    }
                    // F-SDK-9950: the checksum Google reports against the one of the bytes handed over (a missing one, as for an empty file, is not a mismatch)
                    if let Some(sum) = sum {
                        if iyakki_devtools_engine::hashes::hex(&u.md5.clone().finish()) != sum {
                            return Err("The upload did not arrive intact: its checksum differs from Google's. The file at Google may be damaged; look at it and upload it again.".into());
                        }
                    }
                    u.sent = u.total;
                    u.buf.clear();
                    u.done = Some(u.path.rsplit('/').next().unwrap_or(&u.path).to_string());
                }
            }
            if last || u.done.is_some() {
                return Ok(());
            }
        }
    }

    /// One PUT of a piece, with the resume rules: a 5xx or a lost connection asks Google how much it holds (`bytes */total`) and sends the rest.
    fn put_chunk(&self, uri: &str, start: u64, total: u64, chunk: &[u8]) -> Result<Put, String> {
        let mut at = start;
        let mut piece = chunk;
        let mut tries = 0u32;
        loop {
            let end = at + piece.len() as u64;
            let range = if piece.is_empty() { format!("bytes */{total}") } else { format!("bytes {at}-{}/{total}", end - 1) };
            let r = self.send("PUT", uri, &[("Content-Range".into(), range)], piece);
            match &r {
                Ok(r) if r.status == 200 || r.status == 201 => return Ok(Put::Finished(size_of(r), md5_of(r))),
                Ok(r) if r.status == 308 => {
                    let held = r.header("range").and_then(|v| v.rsplit('-').next()).and_then(|n| n.parse::<u64>().ok()).map(|n| n + 1).unwrap_or(0);
                    if piece.is_empty() || held >= end {
                        return Ok(Put::Held(held.max(at)));
                    }
                    // Google holds less than was sent: send the rest from where it holds
                    let skip = held.saturating_sub(at) as usize;
                    if held < at {
                        return Ok(Put::Held(held));
                    }
                    at = held;
                    piece = &piece[skip.min(piece.len())..];
                    continue;
                }
                Ok(r) if r.status >= 500 || r.status == 429 => {}
                Ok(r) => return Err(words_for(r)),
                Err(_) => {}
            }
            tries += 1;
            if tries > 5 {
                return Err(format!("Google Drive stopped answering during the upload. It can continue from byte {at}: ask again."));
            }
            (self.sleep)(500u64 << tries.min(5));
            // how much does Google hold now?
            if let Ok(q) = self.send("PUT", uri, &[("Content-Range".into(), format!("bytes */{total}"))], b"") {
                match q.status {
                    200 | 201 => return Ok(Put::Finished(size_of(&q), md5_of(&q))),
                    308 => {
                        let held = q.header("range").and_then(|v| v.rsplit('-').next()).and_then(|n| n.parse::<u64>().ok()).map(|n| n + 1).unwrap_or(0);
                        if held >= start && held <= end {
                            let skip = (held - start) as usize;
                            at = held;
                            piece = &chunk[skip.min(chunk.len())..];
                            if piece.is_empty() {
                                return Ok(Put::Held(held));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn upload_next(&self, session: &str) -> Result<u64, String> {
        self.lock().uploads.get(session).map(|u| u.received).ok_or_else(|| NOT_THERE.to_string())
    }

    pub fn upload_finish(&self, session: &str) -> Result<String, String> {
        let (path, total, received, done) = {
            let i = self.lock();
            let u = i.uploads.get(session).ok_or_else(|| NOT_THERE.to_string())?;
            (u.path.clone(), u.total, u.received, u.done.clone())
        };
        if received != total {
            return Err(format!("{received} of {total} bytes arrived: send the rest first."));
        }
        if total == 0 && done.is_none() {
            self.lock().uploads.remove(session);
            return self.write(&path, b"", true);
        }
        self.flush(session)?;
        let done = self.lock().uploads.get(session).and_then(|u| u.done.clone());
        match done {
            Some(name) => {
                self.lock().uploads.remove(session);
                Ok(Self::done_words("Saved", &name))
            }
            None => Err("Google Drive has not confirmed the last bytes yet. Ask again.".into()),
        }
    }
}

enum Put {
    /// Google holds this many bytes from the start.
    Held(u64),
    /// The file is complete (the size and the md5 Google reports, when it says).
    Finished(Option<u64>, Option<String>),
}

/// The md5 Google reports for a finished upload, when it says.
fn md5_of(r: &Resp) -> Option<String> {
    r.json()["md5Checksum"].as_str().map(str::to_string)
}

/// The size Google reports for a finished upload, when it says.
fn size_of(r: &Resp) -> Option<u64> {
    r.json()["size"].as_str().and_then(|s| s.parse().ok())
}
