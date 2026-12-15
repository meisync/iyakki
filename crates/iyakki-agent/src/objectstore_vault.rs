//! F-SDK-9580: the connecting part of object storage. WHAT: the bucket address and the two keys of a saved store are read from the person's vault (names below, one set for each
//! label the person chose), the requests of the engine of F-SDK-5902 leave through the core's upstream (the network door, the same one the other connectors use) and the engine
//! comes back as an [`ObjectStore`]. The secret key is read once into the engine's zeroizing string and is in no answer, no error and no URL. An address that is not plain
//! (no bucket, a path below it, a query, a password in it) is refused in words that never repeat what was typed. Plain `http` is accepted only for this computer and the local
//! network (a NAS or a MinIO at home); a public server must be `https`. NOT here: the served core call that hands the store to the Files app and the bucket form in Settings.
//! HOW to remove: delete this file, `objectstore_vault_tests.rs` and their two lines in `lib.rs`.

use std::sync::Arc;

use iyakki_proxy::Upstream;
use iyakki_webcrypto::sigv4::uri_encode;

use crate::objectstore::{ObjectStore, S3Request, S3Response, S3Transport, StoreConfig};
use crate::remotefiles::Secrets;

/// The longest label of a saved store.
const MAX_LABEL: usize = 40;

/// The vault entries of one saved store. The region entry is optional (the default is `us-east-1`, what MinIO and most S3-compatible servers accept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultNames {
    /// `https://host[:port]/bucket` (path style).
    pub address: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
}

/// The entry names of the store called `label` (letters, digits, `-` and `_`, at most 40; anything else is refused so a label never climbs into another entry).
pub fn vault_names(label: &str) -> Result<VaultNames, String> {
    if label.is_empty() || label.len() > MAX_LABEL || !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("The name of a storage may have letters, digits, - and _ only, up to 40 characters.".into());
    }
    let n = |part: &str| format!("object-storage-{label}-{part}");
    Ok(VaultNames { address: n("address"), access_key: n("access-key"), secret_key: n("secret-key"), region: n("region") })
}

/// Whether plain `http` may be used for this host: this computer or the local network. The host is parsed (R-8): an address must be a loopback, private or
/// unique-local IP, and a name only `localhost` or `*.local`; a public name that merely starts with `10.` is not local.
fn local_host(host: &str) -> bool {
    let h = if let Some(v6) = host.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(host, |(a, _)| a)
    };
    let h = h.trim_end_matches('.').to_ascii_lowercase();
    match h.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        Err(_) => h == "localhost" || (h.ends_with(".local") && h.len() > ".local".len()),
    }
}

/// `(scheme, host[:port], bucket)` of an address, or a sentence that does not repeat the address.
pub(crate) fn parse_address(addr: &str) -> Result<(String, String, String), String> {
    let bad = || "The storage address must look like https://host/bucket, with the bucket name and nothing after it (no password, no question mark).".to_string();
    let (scheme, rest) = addr.trim().split_once("://").ok_or_else(bad)?;
    if scheme != "https" && scheme != "http" {
        return Err(bad());
    }
    let (host, bucket) = rest.split_once('/').ok_or_else(bad)?;
    let bucket = bucket.trim_end_matches('/');
    if host.is_empty() || host.contains(['@', '?', '#', ' ', '\\']) || bucket.is_empty() || bucket.contains(['/', '?', '#', ' ', '\\', '@']) {
        return Err(bad());
    }
    if scheme == "http" && !local_host(host) {
        return Err("A storage on the internet must use https:// in its address; plain http is only for this computer and the local network.".into());
    }
    Ok((scheme.to_string(), host.to_string(), bucket.to_string()))
}

/// The engine's transport over the core's upstream: the request becomes `scheme://host/path?query` and the upstream does the network.
struct UpstreamS3 {
    up: Arc<dyn Upstream>,
    scheme: String,
}

impl S3Transport for UpstreamS3 {
    fn send(&self, r: &S3Request) -> Result<S3Response, String> {
        let mut url = format!("{}://{}{}", self.scheme, r.host, r.path);
        if !r.query.is_empty() {
            let q: Vec<String> = r.query.iter().map(|(k, v)| format!("{}={}", uri_encode(k, false), uri_encode(v, false))).collect();
            url.push('?');
            url.push_str(&q.join("&"));
        }
        let (resp, headers) = self.up.request_full(&r.method, &url, &r.headers, &r.body)?;
        Ok(S3Response { status: resp.status, headers, body: resp.body })
    }
}

/// The object store saved as `label`, ready to use: reads the address and the two keys (and the region) from `secrets`. A missing entry is named (never its value); nothing
/// leaves the computer here.
pub fn open_store(secrets: &dyn Secrets, label: &str, up: Arc<dyn Upstream>, now: fn() -> i64) -> Result<ObjectStore, String> {
    let n = vault_names(label)?;
    let mut missing = Vec::new();
    let mut get = |name: &str| match secrets.get(name) {
        Ok(v) if !v.trim().is_empty() => Some(v),
        _ => {
            missing.push(name.to_string());
            None
        }
    };
    let (address, access, secret) = (get(&n.address), get(&n.access_key), get(&n.secret_key));
    let (Some(address), Some(access), Some(secret)) = (address, access, secret) else {
        return Err(format!("The storage {label} is not set up: add {} to your vault (Settings, Account, Vault).", missing.join(", ")));
    };
    let (scheme, host, bucket) = parse_address(&address)?;
    let region = secrets.get(&n.region).ok().map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).unwrap_or_else(|| "us-east-1".to_string());
    Ok(ObjectStore::new(StoreConfig { host, region, bucket }, access.trim(), secret.trim(), Box::new(UpstreamS3 { up, scheme }), now))
}
