//! Google Drive by SERVICE ACCOUNT (F-SDK-9910b), the second way to connect beside the OAuth sign-in of `gdrive.rs`. WHAT: the pieces that are not the Drive calls: reading the key file
//! Google gives for a service account (JSON with `type` = `service_account`), the signed JWT (RS256) that is traded at Google's token address for a short-lived access token, the
//! per-account on/off flag ([`AccountSwitch`]), the vault names (`cloud/google-drive/service-account/<label>`, one JSON key per entry, the `/` is the folder separator of the vault tree)
//! and the plain sentences for every way it can fail. SECRETS: the key is only ever read from the vault by the connector; no sentence, audit line or state file made here carries any part of
//! it (the JSON parser's own messages are never shown, because they can quote the text). The access token lives in memory only. HOW to remove: delete this file, its tests and the
//! `sa` field and arms of `DriveClient`, the `google-sa:` provider of the door.

use std::sync::{Arc, Mutex};

use iyakki_webcrypto::rs256::SigningKey;
use serde_json::{json, Value};

/// A key entry of the vault: this prefix and the person's label.
pub const VAULT_PREFIX: &str = "cloud/google-drive/service-account/";
pub const SCOPE_READONLY: &str = "https://www.googleapis.com/auth/drive.readonly";
pub const SCOPE_FULL: &str = "https://www.googleapis.com/auth/drive";
/// The only host a key may name as its token address.
const TOKEN_HOST: &str = "oauth2.googleapis.com";
const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
/// The claims live this long (Google allows at most an hour).
pub const JWT_LIFETIME: u64 = 3300;

/// A label is what the person calls the account: lowercase letters, digits, `.`, `_`, `-`, 1 to 28 characters (the vault's name rule is lowercase and 64 characters; the prefix takes 35).
pub fn valid_label(l: &str) -> bool {
    !l.is_empty() && l.len() <= 28 && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

pub fn vault_name(label: &str) -> String {
    format!("{VAULT_PREFIX}{label}")
}

/// The labels of the key entries among the vault's names (sorted).
pub fn labels_of(names: &[String]) -> Vec<String> {
    let mut v: Vec<String> = names.iter().filter_map(|n| n.strip_prefix(VAULT_PREFIX)).filter(|l| valid_label(l)).map(str::to_string).collect();
    v.sort();
    v.dedup();
    v
}

/// The on/off flag of each account. An entry with no flag is ENABLED. The vault-tree work gives the vault its own flag per entry; the core then wires this trait to it.
pub trait AccountSwitch: Send {
    fn enabled(&self, name: &str) -> bool;
    /// Refuses in words when the flag cannot be kept (a locked vault, an entry that is not there).
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), String>;
}

/// The made-up flags of the tests.
#[derive(Default)]
pub struct MemAccountSwitch(pub std::collections::BTreeMap<String, bool>);

impl AccountSwitch for MemAccountSwitch {
    fn enabled(&self, name: &str) -> bool {
        self.0.get(name).copied().unwrap_or(true)
    }
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.0.insert(name.into(), on);
        Ok(())
    }
}

/// The flags kept in a small file of the core's own folder (names of the disabled accounts, no secret) until the vault has its own flag.
pub struct FileAccountSwitch {
    path: std::path::PathBuf,
}

impl FileAccountSwitch {
    pub fn new(dir: &std::path::Path) -> FileAccountSwitch {
        FileAccountSwitch { path: dir.join("sa-disabled.json") }
    }
    fn disabled(&self) -> Vec<String> {
        std::fs::read(&self.path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

impl AccountSwitch for FileAccountSwitch {
    fn enabled(&self, name: &str) -> bool {
        !self.disabled().iter().any(|n| n == name)
    }
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), String> {
        let mut d = self.disabled();
        d.retain(|n| n != name);
        if !on {
            d.push(name.to_string());
        }
        if let Some(p) = self.path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        std::fs::write(&self.path, serde_json::to_vec(&d).unwrap_or_default()).map_err(|e| format!("could not keep the switch: {e}"))
    }
}

/// The flags of the person's own vault entries (the flag the Settings Vault page and the chat tools set): an entry that is there answers its own flag, one that is not
/// there (or a locked vault) answers "enabled" so the real reason (no key, locked) is the one the person reads. `set_enabled` takes the FULL vault name
/// (`cloud/google-drive/service-account/<label>`) and refuses in words when the vault cannot keep it.
pub struct ServicesSwitch {
    svc: Arc<crate::services::Services>,
    user: String,
}

impl ServicesSwitch {
    pub fn new(svc: Arc<crate::services::Services>, user: &str) -> ServicesSwitch {
        ServicesSwitch { svc, user: user.to_string() }
    }
}

impl AccountSwitch for ServicesSwitch {
    fn enabled(&self, name: &str) -> bool {
        match self.svc.user_entries(&self.user) {
            Ok(all) => all.iter().find(|e| e.name == name).is_none_or(|e| e.enabled),
            Err(_) => true,
        }
    }
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.svc.user_set_enabled(&self.user, name, on).map_err(|e| format!("could not switch `{name}` in your vault: {e}"))
    }
}

pub type SharedSwitch = Arc<Mutex<Box<dyn AccountSwitch>>>;

/// The parts of a service account key the connector uses.
pub struct SaKey {
    pub client_email: String,
    pub key_id: String,
    pub token_uri: String,
    signer: SigningKey,
}

impl std::fmt::Debug for SaKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SaKey({})", self.client_email)
    }
}

/// Read the JSON key. Every refusal is a sentence that quotes nothing of the text.
pub fn parse_key(text: &str) -> Result<SaKey, String> {
    let not_sa = || "That vault entry is not a Google service account key: store the whole JSON file Google gave you (it has \"type\": \"service_account\").".to_string();
    let v: Value = serde_json::from_str(text).map_err(|_| not_sa())?;
    if v["type"].as_str() != Some("service_account") {
        return Err(not_sa());
    }
    let email = v["client_email"].as_str().filter(|e| e.contains('@') && e.len() < 200 && !e.chars().any(char::is_control)).ok_or_else(not_sa)?;
    let pem = v["private_key"].as_str().filter(|p| !p.is_empty()).ok_or_else(not_sa)?;
    let token_uri = v["token_uri"].as_str().unwrap_or(DEFAULT_TOKEN_URI);
    check_token_uri(token_uri)?;
    let signer = SigningKey::from_pem(pem).map_err(|e| format!("The private key in the service account key cannot be used: {}. Download a new key from the Google Cloud console and store it again.", e.words()))?;
    Ok(SaKey { client_email: email.to_string(), key_id: v["private_key_id"].as_str().unwrap_or("").chars().take(80).collect(), token_uri: token_uri.to_string(), signer })
}

/// https only, and Google's own host: a key file cannot send the signed request anywhere else.
fn check_token_uri(u: &str) -> Result<(), String> {
    let rest = u.strip_prefix("https://").ok_or_else(|| "The key names a token address that is not https, so it was not used.".to_string())?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host != TOKEN_HOST {
        return Err(format!("The key names a token address that is not Google's ({TOKEN_HOST}), so it was not used."));
    }
    Ok(())
}

fn b64u(b: &[u8]) -> String {
    iyakki_webcrypto::b64::url(b)
}

impl SaKey {
    /// The signed assertion for `scope` at second `now`: header, claims (iss, scope, aud, iat, exp) and the RS256 signature.
    pub fn jwt(&self, scope: &str, now: u64) -> Result<String, String> {
        let mut header = json!({"alg": "RS256", "typ": "JWT"});
        if !self.key_id.is_empty() {
            header["kid"] = json!(self.key_id);
        }
        let claims = json!({"iss": self.client_email, "scope": scope, "aud": self.token_uri, "iat": now, "exp": now + JWT_LIFETIME});
        let signing_input = format!("{}.{}", b64u(header.to_string().as_bytes()), b64u(claims.to_string().as_bytes()));
        let sig = self.signer.sign(signing_input.as_bytes()).map_err(|_| "The private key could not sign the request.".to_string())?;
        Ok(format!("{signing_input}.{}", b64u(&sig)))
    }
}

/// Seconds since 1970 of an HTTP date like `Fri, 04 Dec 2026 10:00:00 GMT`.
pub fn parse_http_date(s: &str) -> Option<u64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    if p.len() < 5 {
        return None;
    }
    let (d, y) = (p[1].parse::<i64>().ok()?, p[3].parse::<i64>().ok()?);
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| *x == p[2])? as i64 + 1;
    let t: Vec<i64> = p[4].split(':').filter_map(|x| x.parse().ok()).collect();
    if t.len() != 3 {
        return None;
    }
    let iso = format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t[0], t[1], t[2]);
    crate::gdrive::parse_rfc3339(&iso)
}

/// What a refused token request means, in words. `date` is the reply's own clock (the `Date` header), `now` ours.
pub fn refusal_words(status: u16, body: &Value, date: Option<u64>, now: u64) -> String {
    let code = body["error"].as_str().unwrap_or("");
    let desc = body["error_description"].as_str().unwrap_or("");
    let skew = date.map(|d| d.abs_diff(now)).filter(|s| *s > 60);
    if let (Some(s), true) = (skew, code == "invalid_grant") {
        return format!("Google refused the key because the computer clock is off by {s} seconds. Set the date and time on this computer (Settings, Time), then try again.");
    }
    match code {
        "invalid_grant" if desc.contains("Signature") || desc.contains("signature") => "Google does not accept this key: it may have been deleted or disabled in the Google Cloud console. Create a new key and store it again.".into(),
        "invalid_grant" => "Google refused the key (invalid_grant). Check the key in the Google Cloud console (it may be deleted or disabled) and the date and time of this computer.".into(),
        "invalid_scope" => "Google refused the access that was asked for (invalid_scope).".into(),
        "invalid_client" | "unauthorized_client" => "Google does not know this service account. Check that the key is from the right project and not deleted.".into(),
        _ => format!("Google refused the key (error {status}). Try again in a moment."),
    }
}

pub const NOT_SHARED: &str = "Nothing is shared with this service account yet. In Google Drive, open a folder, press Share and add the account's email address (shown above) as Viewer, or as Editor if you turned full access on. A shared drive works too: add the email address as a member of it.";
pub const API_OFF: &str = "The Google Drive API is not turned on for the service account's project. In the Google Cloud console open APIs & Services, Library, Google Drive API and press Enable, wait a minute, then try again.";
pub const NO_KEY: &str = "This account has no key in your vault any more. Store the whole JSON key again under the same label (Settings, Account, Vault).";
