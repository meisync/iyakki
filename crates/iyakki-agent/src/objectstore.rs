//! F-SDK-5902: the core's object-storage engine: one bucket of an S3-compatible server (path style: `http://host/bucket/key`), list, read, write, copy,
//! delete and a share link, every request signed with AWS Signature Version 4 (`iyakki_webcrypto::sigv4`). The transport is a trait (the real one goes through the
//! core's network door; the tests use a made-up server that checks each signature). The keys are held in `Zeroizing` strings and appear in no answer, no error and
//! no log line. NOT here: the vault read of the two keys and the served core call that hands this to the Files app (F-SDK-9576).
//! HOW to remove: delete this file, `objectstore_tests.rs` and their two lines in `lib.rs`.

use iyakki_webcrypto::sigv4::{amz_date, presign_get, sha256_hex, sign_v4, uri_encode, EMPTY_SHA256};
use zeroize::Zeroizing;

/// A request on the wire: the path is already encoded, the query pairs are raw.
#[derive(Clone, Debug)]
pub struct S3Request {
    pub method: String,
    pub host: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct S3Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// How a request reaches the server. `Err` is a sentence for a server that could not be reached.
pub trait S3Transport {
    fn send(&self, req: &S3Request) -> Result<S3Response, String>;
}

#[derive(Clone, Debug)]
pub struct StoreConfig {
    pub host: String,
    pub region: String,
    pub bucket: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    NotFound,
    /// A write that does not replace found the key taken.
    Exists,
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// The longest a share link may live (seven days, the limit of SigV4).
pub const MAX_LINK_SECS: u64 = 7 * 24 * 3600;

pub struct ObjectStore {
    cfg: StoreConfig,
    access: Zeroizing<String>,
    secret: Zeroizing<String>,
    transport: Box<dyn S3Transport>,
    now: fn() -> i64,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let a = xml.find(&open)? + open.len();
    let b = xml[a..].find(&close)? + a;
    Some(&xml[a..b])
}

fn each<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(a) = rest.find(&open) {
        let from = a + open.len();
        let Some(b) = rest[from..].find(&close) else { break };
        out.push(&rest[from..from + b]);
        rest = &rest[from + b + close.len()..];
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

impl ObjectStore {
    pub fn new(cfg: StoreConfig, access: &str, secret: &str, transport: Box<dyn S3Transport>, now: fn() -> i64) -> ObjectStore {
        ObjectStore { cfg, access: Zeroizing::new(access.into()), secret: Zeroizing::new(secret.into()), transport, now }
    }

    fn path_of(&self, key: &str) -> String {
        if key.is_empty() {
            format!("/{}", uri_encode(&self.cfg.bucket, false))
        } else {
            format!("/{}/{}", uri_encode(&self.cfg.bucket, false), uri_encode(key, true))
        }
    }

    fn call(&self, method: &str, key: &str, query: &[(&str, &str)], extra: &[(&str, String)], body: &[u8]) -> Result<S3Response, StoreError> {
        let date = amz_date((self.now)());
        let payload = if body.is_empty() { EMPTY_SHA256.to_string() } else { sha256_hex(body) };
        let path = self.path_of(key);
        let mut headers: Vec<(String, String)> = vec![("host".into(), self.cfg.host.clone()), ("x-amz-content-sha256".into(), payload.clone()), ("x-amz-date".into(), date.clone())];
        headers.extend(extra.iter().map(|(k, v)| (k.to_string(), v.clone())));
        let hv: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let signed = sign_v4(&self.access, &self.secret, &self.cfg.region, "s3", method, &path, query, &hv, &payload, &date);
        headers.push(("authorization".into(), signed.authorization));
        let req = S3Request { method: method.into(), host: self.cfg.host.clone(), path, query: query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), headers, body: body.to_vec() };
        let r = self.transport.send(&req).map_err(|e| StoreError::Refused(format!("The storage did not answer: {e}.")))?;
        if r.status < 300 {
            return Ok(r);
        }
        let text = String::from_utf8_lossy(&r.body).to_string();
        let code = tag(&text, "Code").unwrap_or("").to_string();
        Err(match (r.status, code.as_str()) {
            (404, _) | (_, "NoSuchKey") => StoreError::NotFound,
            (_, "SignatureDoesNotMatch") | (_, "InvalidAccessKeyId") | (403, _) => StoreError::Refused("The storage refused the keys. Check the access key and the secret key in the vault.".into()),
            (_, "NoSuchBucket") => StoreError::Refused(format!("There is no bucket {} on this storage.", self.cfg.bucket)),
            (s, c) => StoreError::Refused(format!("The storage answered {s}{}.", if c.is_empty() { String::new() } else { format!(" ({c})") })),
        })
    }

    /// The entries one level under `prefix` ("" is the top): prefixes as folders first, then keys, all pages read.
    pub fn list(&self, prefix: &str) -> Result<Vec<Item>, StoreError> {
        let prefix = if prefix.is_empty() || prefix.ends_with('/') { prefix.to_string() } else { format!("{prefix}/") };
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        let mut token = String::new();
        for _ in 0..1000 {
            let mut q: Vec<(&str, &str)> = vec![("delimiter", "/"), ("list-type", "2"), ("prefix", prefix.as_str())];
            if !token.is_empty() {
                q.push(("continuation-token", token.as_str()));
            }
            let r = self.call("GET", "", &q, &[], &[])?;
            let xml = String::from_utf8_lossy(&r.body).to_string();
            for p in each(&xml, "CommonPrefixes") {
                let name = unescape(tag(p, "Prefix").unwrap_or(""));
                let name = name.strip_prefix(prefix.as_str()).unwrap_or(&name).trim_end_matches('/').to_string();
                if !name.is_empty() {
                    dirs.push(Item { name, is_dir: true, size: 0 });
                }
            }
            for c in each(&xml, "Contents") {
                let key = unescape(tag(c, "Key").unwrap_or(""));
                let name = key.strip_prefix(prefix.as_str()).unwrap_or(&key).to_string();
                // the marker key of an empty folder ("docs/") is the folder itself
                if name.is_empty() {
                    continue;
                }
                files.push(Item { name, is_dir: false, size: tag(c, "Size").and_then(|s| s.parse().ok()).unwrap_or(0) });
            }
            match (tag(&xml, "IsTruncated"), tag(&xml, "NextContinuationToken")) {
                (Some("true"), Some(t)) => token = unescape(t),
                _ => break,
            }
        }
        dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        dirs.dedup_by(|a, b| a.name == b.name);
        files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        dirs.extend(files);
        Ok(dirs)
    }

    pub fn exists(&self, key: &str) -> Result<bool, StoreError> {
        match self.call("HEAD", key, &[], &[], &[]) {
            Ok(_) => Ok(true),
            Err(StoreError::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn read(&self, key: &str) -> Result<Vec<u8>, StoreError> {
        Ok(self.call("GET", key, &[], &[], &[])?.body)
    }

    pub fn write(&self, key: &str, bytes: &[u8], replace: bool) -> Result<(), StoreError> {
        if !replace && self.exists(key)? {
            return Err(StoreError::Exists);
        }
        self.call("PUT", key, &[], &[], bytes).map(|_| ())
    }

    pub fn copy(&self, from: &str, to: &str) -> Result<(), StoreError> {
        let source = format!("/{}/{}", uri_encode(&self.cfg.bucket, false), uri_encode(from, true));
        self.call("PUT", to, &[], &[("x-amz-copy-source", source)], &[]).map(|_| ())
    }

    /// Delete a key; a key that is not there is `NotFound` (S3 itself says nothing).
    pub fn delete(&self, key: &str) -> Result<(), StoreError> {
        if !self.exists(key)? {
            return Err(StoreError::NotFound);
        }
        self.call("DELETE", key, &[], &[], &[]).map(|_| ())
    }

    /// A link anyone who holds it can read the key with, for `secs` seconds (1 to seven days); refused for a key that is not there.
    pub fn share_link(&self, key: &str, secs: u64) -> Result<String, StoreError> {
        if secs == 0 || secs > MAX_LINK_SECS {
            return Err(StoreError::Refused("A share link lives from one second to seven days.".into()));
        }
        if !self.exists(key)? {
            return Err(StoreError::NotFound);
        }
        let path = self.path_of(key);
        let q = presign_get(&self.access, &self.secret, &self.cfg.region, &self.cfg.host, &path, &amz_date((self.now)()), secs);
        Ok(format!("http://{}{path}?{q}", self.cfg.host))
    }
}
