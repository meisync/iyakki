//! F-SDK-9580: the object storage door (an S3-compatible bucket as a place of the Files app). ONE call of the Files facet, [`crate::files::Files::object_store`], carries every step
//! ([`ObjectReq`] and [`ObjectReply`]), the shape of the cloud drive door. The core reads the bucket address and the two keys from the person's vault, signs the requests and sends them through
//! its network door; the app sees names, sizes, bytes and sentences, never a key and never an address of the server in an error. The keys of a new store travel once, in [`ObjectReq::Save`], from
//! the person's own form to the core's vault, and are in no reply, no audit line and no `Debug` text (their wrapper prints `<hidden>`).
//! ADDITIVE: new items only (core surface); an older core answers [`NO_OBJECT_DOOR`]. HOW to remove: delete this file, its line in `lib.rs`, `Files::object_store` and the implementations.

use serde::{Deserialize, Serialize};

pub use crate::clouddrive::{b64_decode, b64_encode};

/// The version of this door (additive changes only; a breaking change is a new version and a fixture folder).
pub const OBJECT_FACET_VERSION: u32 = 1;
/// The words for a key that is not there and for a key that is taken (the places contract's own sentences, so the app turns them back into its errors).
pub const GONE: &str = "That is not there.";
pub const TAKEN: &str = "There is already a file with that name.";
pub const NO_OBJECT_DOOR: &str = "this core has no object storage";
/// The most bytes one request carries (a bigger file is refused in words; chunks are a later step).
pub const MAX_OBJECT_BYTES: usize = 8 << 20;
/// The most entries one listing carries.
pub const MAX_OBJECT_LIST: usize = 1000;
/// The longest a share link may live (seven days, the limit of the signature).
pub const MAX_OBJECT_LINK_SECS: u64 = 7 * 24 * 3600;
/// The longest label of a saved store and the longest key.
pub const MAX_LABEL: usize = 40;
pub const MAX_KEY: usize = 1024;

/// A secret in a request: it is serialised as plain text (it has to reach the vault) and is never shown by `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(pub String);

impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "req", rename_all = "snake_case")]
pub enum ObjectReq {
    /// The labels of the stores saved in the person's vault (a store is saved when its address and both keys are there).
    Places,
    /// One level under `prefix` (`""` is the top).
    List { label: String, prefix: String },
    Get { label: String, key: String },
    Exists { label: String, key: String },
    /// `bytes_b64` is the file as standard base64. Never replaces: a taken key is refused in words.
    Put { label: String, key: String, bytes_b64: String },
    Delete { label: String, key: String },
    /// A link that reads `key` for `secs` seconds (at most [`MAX_OBJECT_LINK_SECS`]). Carries the signature of the person's key; the app shows it only on a card.
    Link { label: String, key: String, secs: u64 },
    /// Save a store in the vault: `address` is `https://host[:port]/bucket`, the keys are the person's; `region` may be empty.
    Save { label: String, address: String, access_key: SecretText, secret_key: SecretText, region: String },
    /// Take the store's four vault entries away.
    Forget { label: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum ObjectReply {
    Places { labels: Vec<String> },
    Entries { bucket: String, entries: Vec<ObjectEntry>, truncated: bool },
    Bytes { bytes_b64: String },
    Flag { yes: bool },
    Text { text: String },
    Done { words: String },
}

impl ObjectReq {
    /// The label this request is about, when it has one.
    pub fn label(&self) -> Option<&str> {
        match self {
            ObjectReq::Places => None,
            ObjectReq::List { label, .. } | ObjectReq::Get { label, .. } | ObjectReq::Exists { label, .. } | ObjectReq::Put { label, .. } | ObjectReq::Delete { label, .. } | ObjectReq::Link { label, .. } | ObjectReq::Save { label, .. } | ObjectReq::Forget { label } => Some(label),
        }
    }
}

/// A label that cannot climb into another vault entry: letters, digits, `-` and `_`, at most [`MAX_LABEL`].
pub fn plain_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= MAX_LABEL && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn plain_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && !key.starts_with('/') && !key.contains(['\0', '\\']) && key.split('/').all(|p| p != "." && p != "..")
}

/// The checks every implementation shares: the label, a plain key, the byte and time limits. A sentence when one fails.
pub fn check_object_req(req: &ObjectReq) -> Result<(), String> {
    if let Some(l) = req.label() {
        if !plain_label(l) {
            return Err("The name of a storage may have letters, digits, - and _ only, up to 40 characters.".into());
        }
    }
    let bad_key = || Err("That path is not allowed.".to_string());
    match req {
        ObjectReq::Get { key, .. } | ObjectReq::Exists { key, .. } | ObjectReq::Delete { key, .. } if !plain_key(key) => return bad_key(),
        ObjectReq::Link { key, secs, .. } => {
            if !plain_key(key) {
                return bad_key();
            }
            if *secs == 0 || *secs > MAX_OBJECT_LINK_SECS {
                return Err("A link may live from one second to seven days.".into());
            }
        }
        ObjectReq::Put { key, bytes_b64, .. } => {
            if !plain_key(key) {
                return bad_key();
            }
            if bytes_b64.len() / 4 * 3 > MAX_OBJECT_BYTES + 3 {
                return Err(format!("A file of more than {} MB cannot be sent in one step yet.", MAX_OBJECT_BYTES >> 20));
            }
            if b64_decode(bytes_b64).is_none() {
                return Err("The file bytes are not valid base64.".into());
            }
        }
        ObjectReq::List { prefix, .. } if !prefix.is_empty() && !plain_key(prefix.trim_end_matches('/')) => return bad_key(),
        ObjectReq::Save { access_key, secret_key, address, .. } if access_key.0.trim().is_empty() || secret_key.0.trim().is_empty() || address.trim().is_empty() => {
            return Err("A storage needs its address, an access key and a secret key.".into());
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "objectdoor_tests.rs"]
mod tests;
