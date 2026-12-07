//! F-SDK-5902: AWS Signature Version 4, the way S3 and every S3-compatible server checks a request: the canonical request, the string to sign, the four-step
//! key from the secret, and the query-string form for a share link. Written here from the public specification over the HMAC and SHA-256 already in this crate
//! (`kdf::hmac_sha256`, `sha2`); checked against the worked examples of the AWS documentation (`sigv4_tests.rs`). It signs; it never sends and never keeps a key.

use sha2::{Digest, Sha256};

use crate::kdf::hmac_sha256;

/// SHA-256 of nothing: the payload hash of a request with no body.
pub const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256_hex(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

/// URI-encode as SigV4 wants: letters, digits and `-_.~` stay, everything else is `%XX` (capitals); `/` stays only in a path.
pub fn uri_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') || (keep_slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub struct Signed {
    pub authorization: String,
    pub canonical_request: String,
    pub signature: String,
}

fn signing_key(secret: &str, day: &str, region: &str, service: &str) -> [u8; 32] {
    let k_date = hmac_sha256(format!("AWS4{secret}").as_bytes(), day.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    hmac_sha256(&k_service, b"aws4_request")
}

fn canonical_query(query: &[(&str, &str)]) -> String {
    let mut q: Vec<(String, String)> = query.iter().map(|(k, v)| (uri_encode(k, false), uri_encode(v, false))).collect();
    q.sort();
    q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")
}

/// One request, signed. `path` is the URI path as it goes on the wire (already encoded), `query` the raw pairs, `headers` every header that is to be signed
/// (names are lower-cased here; include `host` and the `x-amz-*` ones).
#[allow(clippy::too_many_arguments)]
pub fn sign_v4(access: &str, secret: &str, region: &str, service: &str, method: &str, path: &str, query: &[(&str, &str)], headers: &[(&str, &str)], payload_hash: &str, amz_date: &str) -> Signed {
    let mut h: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())).collect();
    h.sort();
    let canonical_headers: String = h.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers = h.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
    let canonical_request = format!("{method}\n{path}\n{}\n{canonical_headers}\n{signed_headers}\n{payload_hash}", canonical_query(query));
    let day = &amz_date[..8];
    let scope = format!("{day}/{region}/{service}/aws4_request");
    let to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", sha256_hex(canonical_request.as_bytes()));
    let signature = hex(&hmac_sha256(&signing_key(secret, day, region, service), to_sign.as_bytes()));
    Signed { authorization: format!("AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"), canonical_request, signature }
}

/// A share link: the query-string form of the signature for a GET of `path` on `host`, good for `expires_secs`. Returns the query (after the `?`).
pub fn presign_get(access: &str, secret: &str, region: &str, host: &str, path: &str, amz_date: &str, expires_secs: u64) -> String {
    let day = &amz_date[..8];
    let scope = format!("{day}/{region}/s3/aws4_request");
    let credential = format!("{access}/{scope}");
    let expires = expires_secs.to_string();
    let base = [("X-Amz-Algorithm", "AWS4-HMAC-SHA256"), ("X-Amz-Credential", credential.as_str()), ("X-Amz-Date", amz_date), ("X-Amz-Expires", expires.as_str()), ("X-Amz-SignedHeaders", "host")];
    let canonical_request = format!("GET\n{path}\n{}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD", canonical_query(&base));
    let to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", sha256_hex(canonical_request.as_bytes()));
    let signature = hex(&hmac_sha256(&signing_key(secret, day, region, "s3"), to_sign.as_bytes()));
    format!("{}&X-Amz-Signature={signature}", canonical_query(&base))
}

/// `20130524T000000Z` from seconds since the epoch.
pub fn amz_date(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", t / 3600, (t % 3600) / 60, t % 60)
}

/// Days since 1970-01-01 to (year, month, day) in the proleptic Gregorian calendar.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
