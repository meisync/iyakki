//! The certificate checks of the routes (rustls and rcgen live here, below the shared route table).

use iyakki_shared::cloudroute::{CertInfo, WARN_DAYS, name_covers, read_cert};

/// A certificate chain and private key (PEM), for `host`, at `now` (Unix seconds). Returns what it found and the line to show (a warning
/// when it runs out within [`WARN_DAYS`]).
pub fn check_certificate(chain_pem: &str, key_pem: &str, host: &str, now: i64) -> Result<(CertInfo, String), String> {
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<_, _>>().map_err(|e| format!("the certificate is not PEM: {e}"))?;
    let Some(first) = chain.first() else { return Err("no certificate found in the file (expected -----BEGIN CERTIFICATE-----)".into()) };
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|_| "the private key is not PEM (expected -----BEGIN PRIVATE KEY-----)".to_string())?;
    let signer = rustls::crypto::aws_lc_rs::sign::any_supported_type(&key).map_err(|_| "the private key type is not supported (use RSA, ECDSA P-256/P-384 or Ed25519)".to_string())?;
    let certified = rustls::sign::CertifiedKey::new(chain.clone(), signer);
    certified.keys_match().map_err(|_| "the private key does not belong to this certificate".to_string())?;
    let info = read_cert(first.as_ref()).ok_or("the certificate could not be read")?;
    if info.names.is_empty() {
        return Err("the certificate has no Subject Alternative Names; browsers need them".into());
    }
    if !info.names.iter().any(|n| name_covers(n, host)) {
        return Err(format!("the certificate covers {} and not {host}", info.names.join(", ")));
    }
    if now < info.not_before {
        return Err("the certificate is not valid yet".into());
    }
    if now >= info.not_after {
        return Err("the certificate has expired".into());
    }
    let days = (info.not_after - now) / 86400;
    let line = if days <= WARN_DAYS { format!("valid, but runs out in {days} day(s): renew it soon") } else { format!("valid for {days} more days") };
    Ok((info, line))
}

/// The chain and key as something rustls can serve with (the listener, `cloudlisten.rs`). Call [`check_certificate`] first: this only
/// parses. The errors never contain key material.
pub fn load_certified(chain_pem: &str, key_pem: &str) -> Result<rustls::sign::CertifiedKey, String> {
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<_, _>>().map_err(|e| format!("the certificate is not PEM: {e}"))?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|_| "the private key is not PEM".to_string())?;
    let signer = rustls::crypto::aws_lc_rs::sign::any_supported_type(&key).map_err(|_| "the private key type is not supported".to_string())?;
    Ok(rustls::sign::CertifiedKey::new(chain, signer))
}

/// A self-signed certificate and key for a local trial: (chain PEM, key PEM). Marked as such by the caller; browsers will not trust it.
pub fn self_signed(host: &str) -> Result<(String, String), String> {
    self_signed_at(host, crate::clock::now_unix())
}

/// [`self_signed`] at a given time (Unix seconds): the caller's own clock, so a manager with a test clock makes a certificate that is valid for IT.
pub fn self_signed_at(host: &str, now: i64) -> Result<(String, String), String> {
    if !iyakki_shared::cloudroute::wildcard_or_host(host) && host != "localhost" {
        return Err(format!("\"{host}\" is not a host name"));
    }
    // rcgen's default validity is 1975 to 4096 (KI-3976): a trial certificate starts a day early (a clock a little behind) and ends in a year
    let date = |secs: i64| {
        let (y, m, d) = civil_from_unix(secs);
        rcgen::date_time_ymd(y, m, d)
    };
    let mut params = rcgen::CertificateParams::new(vec![host.to_string()]).map_err(|e| e.to_string())?;
    params.not_before = date(now - 86_400);
    params.not_after = date(now + TRIAL_DAYS * 86_400);
    let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
    let c = params.self_signed(&key).map_err(|e| e.to_string())?;
    Ok((c.pem(), key.serialize_pem()))
}

/// How long a trial certificate lasts.
pub const TRIAL_DAYS: i64 = 365;

/// The calendar day (UTC) of a Unix time (the civil-from-days algorithm; no date library is needed for a validity date).
pub(crate) fn civil_from_unix(secs: i64) -> (i32, u8, u8) {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = (yoe + era * 400 + i64::from(m <= 2)) as i32;
    (y, m, d)
}

