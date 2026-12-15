//! The cloud drive door of the Files app (F-SDK-9910): ONE call, [`Files::cloud_drive`](crate::files::Files::cloud_drive), that carries a [`DriveReq`] and answers a [`DriveReply`]. WHAT: Google Drive
//! first; the request names the provider's own steps (status, switches, sign-in, list, read, write, folders, trash, share, chunked upload). The core owns the network, the OAuth steps and the tokens
//! (the vault only); the app and the UI program see names, sizes and sentences, never a token, a client secret or a raw reply of the provider. WHY one call: the surface of the core API grows by one
//! method, and a second provider is one more `provider` name, not a new facet. Bytes travel as standard base64 text so the request stays plain JSON on the UI socket. HOW to remove: delete this
//! module, the `Files::cloud_drive` method and its arms in the served files, the fake and the agent; the Files app then shows no Drive place.

use serde::{Deserialize, Serialize};

/// The provider name of Google Drive in a request.
pub const GOOGLE: &str = "google";
/// The most bytes one read, one write or one upload chunk carries over the socket.
pub const MAX_DRIVE_BYTES: usize = 8 << 20;
/// F-SDK-9950b: the most bytes one ranged read carries; a file of any size is read in pieces of this size (`DriveReq::ReadOpen`, `DriveReq::ReadRange`), so no call holds more than this.
pub const MAX_RANGE_BYTES: usize = 4 << 20;
/// The most entries one listing carries (the rest is said with `truncated`).
pub const MAX_DRIVE_LIST: usize = 500;
pub const NO_CLOUD_DRIVE: &str = "this core has no cloud drives";

/// The switches of a drive: the place is shown only when `place` is on; a share link is made only when `share` is on (default off).
pub const SWITCH_PLACE: &str = "place";
pub const SWITCH_SHARE: &str = "share";
/// Ask Google for read-only access at the next sign-in (the place then refuses every change in words). Default off: the grant is `drive.file`.
pub const SWITCH_READONLY: &str = "readonly";
/// A service account place only: allow changes (the `drive` scope instead of `drive.readonly`). Default off.
pub const SWITCH_FULL: &str = "fullaccess";
/// The provider name of ONE Google service account is `google-sa:` and the person's label for it (F-SDK-9910b); the key is the vault entry `cloud/google-drive/service-account/<label>`.
pub const GOOGLE_SA_PREFIX: &str = "google-sa:";
/// The provider name that asks for the list of service accounts (`DriveReq::Accounts`).
pub const GOOGLE_SA: &str = "google-sa";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DriveReq {
    /// What the person may see: configured, switches, signed in, account, space.
    Status { provider: String },
    /// Turn the place or the share-link switch on or off.
    Switch { provider: String, which: String, on: bool },
    /// Start the sign-in: the reply carries the provider's own page address (to be shown on the open-address card) and waits for the person.
    ConnectBegin { provider: String },
    /// Is the sign-in finished? Waiting, done (the account) or failed (a sentence).
    ConnectPoll { provider: String },
    /// Stop a sign-in that waits (the person said no on the card, or closed it).
    ConnectCancel { provider: String },
    /// Revoke the grant at the provider and delete the vault entries.
    SignOut { provider: String },
    List { provider: String, dir: String },
    Read { provider: String, path: String, max: usize },
    Write { provider: String, path: String, b64: String, replace: bool },
    MakeDir { provider: String, path: String },
    /// Move to the provider's trash (never a permanent delete).
    Delete { provider: String, path: String },
    /// Rename or move inside the drive (`files.update` with the parents changed).
    Move { provider: String, from: String, to: String },
    /// Copy inside the drive (`files.copy`).
    Copy { provider: String, from: String, to: String },
    /// Ask for a share link: the reply is the card in words and a call; nothing is shared yet.
    ShareAsk { provider: String, path: String },
    /// The person's answer to the card: the link only for a yes, once.
    ShareAnswer { provider: String, call: String, approve: bool },
    UploadBegin { provider: String, path: String, total: u64, replace: bool },
    UploadChunk { provider: String, session: String, offset: u64, b64: String },
    UploadNext { provider: String, session: String },
    UploadFinish { provider: String, session: String },
    /// F-SDK-9950b: open a file for a read in ranges (any size; a Google document is not read this way). `resume_at` is how many bytes the reader already holds from an earlier try: the core
    /// hashes them again in pieces (it does not send them) so the md5 of the whole is still checked at the end. The reply is [`DriveReply::ReadInfo`].
    ReadOpen { provider: String, path: String, resume_at: u64 },
    /// F-SDK-9950b: the next bytes of an opened read, at most [`MAX_RANGE_BYTES`], starting exactly where the last range ended; the reply is [`DriveReply::Data`]. The last range ends the read and checks the md5.
    ReadRange { provider: String, session: String, offset: u64, len: usize },
    /// F-SDK-9910b: the service accounts of the person (`provider` is `google-sa`): label, email, on or off, access; never a key.
    Accounts { provider: String },
}

impl DriveReq {
    pub fn provider(&self) -> &str {
        match self {
            DriveReq::Status { provider }
            | DriveReq::Switch { provider, .. }
            | DriveReq::ConnectBegin { provider }
            | DriveReq::ConnectPoll { provider }
            | DriveReq::ConnectCancel { provider }
            | DriveReq::SignOut { provider }
            | DriveReq::List { provider, .. }
            | DriveReq::Read { provider, .. }
            | DriveReq::Write { provider, .. }
            | DriveReq::MakeDir { provider, .. }
            | DriveReq::Delete { provider, .. }
            | DriveReq::Move { provider, .. }
            | DriveReq::Copy { provider, .. }
            | DriveReq::ShareAsk { provider, .. }
            | DriveReq::ShareAnswer { provider, .. }
            | DriveReq::UploadBegin { provider, .. }
            | DriveReq::UploadChunk { provider, .. }
            | DriveReq::UploadNext { provider, .. }
            | DriveReq::UploadFinish { provider, .. }
            | DriveReq::ReadOpen { provider, .. }
            | DriveReq::ReadRange { provider, .. }
            | DriveReq::Accounts { provider } => provider,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveStatus {
    /// The client id and secret are in the vault (the owner's registration is in place).
    pub configured: bool,
    /// The place switch.
    pub enabled: bool,
    pub connected: bool,
    /// A sign-in waits for the person.
    pub waiting: bool,
    /// The account's name or address, once connected.
    pub account: String,
    /// What the grant allows, in words.
    pub scope_words: String,
    /// Space used and total, in words ("3 GB of 15 GB used"), when known.
    pub quota: String,
    /// The share-link switch (default off).
    pub share_enabled: bool,
    /// What to do next, in a sentence, when something is missing.
    pub note: String,
}

/// One service account as the person may see it: no secret.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveAccount {
    /// The person's own name for it (the last part of the vault entry's name).
    pub label: String,
    /// The account's email address (not a secret); empty when the key could not be read.
    pub email: String,
    pub enabled: bool,
    pub full_access: bool,
    /// What is wrong with the key, in words; empty when it is usable.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since 1970, when the provider says.
    pub modified: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum DriveReply {
    Status(DriveStatus),
    /// A sentence for the person ("Moved to the Google Drive trash: it stays there 30 days.").
    Done { words: String },
    /// The sign-in page address (for the open-address card) and the card in words.
    Connect { address: String, card: String },
    Poll { state: String, account: String, words: String },
    Listing { dir: String, entries: Vec<DriveEntry>, truncated: bool },
    Data { b64: String, note: String },
    Card { call: String, words: String },
    Link { url: String },
    Session { id: String },
    Next { offset: u64 },
    Accounts { accounts: Vec<DriveAccount> },
    /// F-SDK-9950b: an opened ranged read: its session, the size of the file, the md5 Google reports (empty when it says none) and a note.
    ReadInfo { session: String, size: u64, md5: String, note: String },
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding: the bytes of a request as plain text.
pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The bytes of standard base64 text (padding optional), or `None` for any other character.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        let v = B64.iter().position(|b| *b == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn plain(p: &str) -> bool {
    (p.is_empty() || p.split('/').all(|n| !n.is_empty() && n != "." && n != ".." && !n.contains('\\') && !n.chars().any(char::is_control) && n.len() <= 255)) && p.len() <= 1024
}

/// The checks every implementation shares: the provider, a plain path and the byte limits. A sentence when it fails.
pub fn check_drive_req(req: &DriveReq) -> Result<(), String> {
    let p = req.provider();
    let sa = p == GOOGLE_SA || p.strip_prefix(GOOGLE_SA_PREFIX).is_some_and(|l| !l.is_empty() && l.len() <= 28 && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')));
    if p != GOOGLE && !sa {
        return Err(format!("there is no cloud drive called {p}"));
    }
    if matches!(req, DriveReq::Accounts { .. }) != (p == GOOGLE_SA) {
        return Err("the list of service accounts is asked with the provider google-sa, and nothing else uses that name".into());
    }
    let path = match req {
        DriveReq::List { dir, .. } => Some(dir.as_str()),
        DriveReq::Read { path, .. } | DriveReq::ReadOpen { path, .. } | DriveReq::Write { path, .. } | DriveReq::MakeDir { path, .. } | DriveReq::Delete { path, .. } | DriveReq::ShareAsk { path, .. } | DriveReq::UploadBegin { path, .. } => Some(path.as_str()),
        _ => None,
    };
    if let Some(p) = path {
        if !plain(p) {
            return Err("That path is not allowed.".into());
        }
    }
    match req {
        DriveReq::Read { max, .. } if *max > MAX_DRIVE_BYTES => Err(format!("a read is at most {} MB", MAX_DRIVE_BYTES >> 20)),
        DriveReq::Write { b64, .. } | DriveReq::UploadChunk { b64, .. } if b64.len() > MAX_DRIVE_BYTES / 3 * 4 + 8 => Err(format!("one write or chunk is at most {} MB", MAX_DRIVE_BYTES >> 20)),
        DriveReq::ReadRange { len, .. } if *len == 0 || *len > MAX_RANGE_BYTES => Err(format!("a range is between 1 byte and {} MB", MAX_RANGE_BYTES >> 20)),
        DriveReq::Switch { which, .. } if which != SWITCH_PLACE && which != SWITCH_SHARE && which != SWITCH_READONLY && which != SWITCH_FULL => Err("the switches are `place`, `share`, `readonly` and `fullaccess`".into()),
        DriveReq::Move { from, to, .. } | DriveReq::Copy { from, to, .. } if from.is_empty() || to.is_empty() || [from, to].iter().any(|p| !plain(p)) => Err("That path is not allowed.".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(f: impl Fn(String) -> DriveReq, p: &str) -> Result<(), String> {
        check_drive_req(&f(p.to_string()))
    }

    #[test]
    fn a_ranged_read_is_checked_for_its_path_and_its_size_and_a_range_is_never_more_than_four_mb() {
        let open = |p: &str| DriveReq::ReadOpen { provider: GOOGLE.into(), path: p.into(), resume_at: 0 };
        assert!(check_drive_req(&open("a/b.bin")).is_ok());
        assert!(check_drive_req(&open("../b.bin")).is_err());
        let range = |n: usize| DriveReq::ReadRange { provider: GOOGLE.into(), session: "s".into(), offset: 0, len: n };
        assert!(check_drive_req(&range(MAX_RANGE_BYTES)).is_ok());
        assert!(check_drive_req(&range(MAX_RANGE_BYTES + 1)).is_err() && check_drive_req(&range(0)).is_err());
        assert!(MAX_RANGE_BYTES < MAX_DRIVE_BYTES);
        // the ranged read of a service account goes under its own provider name like every other call
        assert!(check_drive_req(&DriveReq::ReadOpen { provider: "google-sa:work".into(), path: "x".into(), resume_at: 5 }).is_ok());
    }

    #[test]
    fn the_checks_refuse_a_bad_provider_a_dotdot_path_and_a_big_read() {
        assert!(check_drive_req(&DriveReq::Status { provider: "dropbox".into() }).unwrap_err().contains("no cloud drive"));
        let list = |d: String| DriveReq::List { provider: GOOGLE.into(), dir: d };
        assert!(g(list, "").is_ok());
        assert!(g(list, "a/b").is_ok());
        for bad in ["../x", "a//b", "a/./b", "a\\b", "a/\u{0}"] {
            assert_eq!(g(list, bad).unwrap_err(), "That path is not allowed.", "{bad}");
        }
        let big = DriveReq::Read { provider: GOOGLE.into(), path: "a".into(), max: MAX_DRIVE_BYTES + 1 };
        assert!(check_drive_req(&big).unwrap_err().contains("at most 8 MB"));
        let sw = DriveReq::Switch { provider: GOOGLE.into(), which: "everything".into(), on: true };
        assert!(check_drive_req(&sw).is_err());
    }

    #[test]
    fn service_account_providers_name_one_account_by_label_and_the_list_has_its_own_name() {
        let st = |p: &str| check_drive_req(&DriveReq::Status { provider: p.into() });
        assert!(st("google-sa:work").is_ok() && st("google-sa:team.a_b-2").is_ok());
        for bad in ["google-sa:", "google-sa:a/b", "google-sa:a b", "google-sa", "google-sa:é", "google-sa:Work", "google-sa:aaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
            assert!(st(bad).is_err(), "{bad}");
        }
        assert!(check_drive_req(&DriveReq::Accounts { provider: GOOGLE_SA.into() }).is_ok());
        assert!(check_drive_req(&DriveReq::Accounts { provider: GOOGLE.into() }).is_err());
        assert!(check_drive_req(&DriveReq::Accounts { provider: "google-sa:work".into() }).is_err());
        let sw = |w: &str| check_drive_req(&DriveReq::Switch { provider: "google-sa:work".into(), which: w.into(), on: true });
        assert!(sw(SWITCH_FULL).is_ok() && sw(SWITCH_PLACE).is_ok() && sw("everything").is_err());
        let wire = serde_json::to_string(&DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap();
        assert!(wire.contains("\"op\":\"accounts\""), "{wire}");
    }

    #[test]
    fn base64_round_trips_and_refuses_other_characters() {
        for b in [&b""[..], b"a", b"ab", b"abc", b"hello drive\x00\xff"] {
            assert_eq!(b64_decode(&b64_encode(b)).unwrap(), b);
        }
        assert_eq!(b64_encode(b"hi"), "aGk=");
        assert!(b64_decode("a*b").is_none());
    }

    #[test]
    fn a_request_is_plain_json_and_comes_back_the_same() {
        let r = DriveReq::Write { provider: GOOGLE.into(), path: "a.txt".into(), b64: "aGk=".into(), replace: false };
        let text = serde_json::to_string(&r).unwrap();
        assert!(text.contains("\"op\":\"write\""), "{text}");
        assert_eq!(serde_json::from_str::<DriveReq>(&text).unwrap(), r);
        let p = DriveReply::Poll { state: "waiting".into(), account: String::new(), words: String::new() };
        assert_eq!(serde_json::from_str::<DriveReply>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
    }
}
