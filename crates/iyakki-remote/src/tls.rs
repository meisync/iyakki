//! HTTPS: the server's certificate. One is made for this machine the first time (self-signed, kept next to the data) unless
//! the administrator has put their own `cert.pem` and `key.pem` in that folder.

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;

pub struct Identity {
    pub config: Arc<rustls::ServerConfig>,
    /// SHA-256 of the certificate, to compare in the browser's warning page.
    pub fingerprint: String,
    pub self_signed: bool,
}

pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// The endpoint name of remote access in the post-quantum status (iyakki-tlsprov).
pub const ENDPOINT: &str = "remote";

/// Load `cert.pem` + `key.pem` from `dir`, or make a self-signed pair for `names` and keep it there. The TLS provider is the shared one
/// (aws-lc-rs, hybrid X25519MLKEM768 first unless the person switched the offer off for "remote").
pub fn identity(dir: &Path, names: &[String]) -> Result<Identity, String> {
    identity_on(dir, names, ENDPOINT)
}

/// [`identity`] for a named endpoint (the tests use their own names so the shared switch of "remote" is not touched).
pub fn identity_on(dir: &Path, names: &[String], endpoint: &str) -> Result<Identity, String> {
    let (cert_path, key_path) = (dir.join("cert.pem"), dir.join("key.pem"));
    let mut self_signed = false;
    if !cert_path.exists() || !key_path.exists() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut names: Vec<String> = names.to_vec();
        for n in ["localhost", "iyakki"] {
            if !names.iter().any(|x| x == n) {
                names.push(n.into());
            }
        }
        let cert = rcgen::generate_simple_self_signed(names).map_err(|e| format!("could not make a certificate: {e}"))?;
        std::fs::write(&cert_path, cert.cert.pem()).map_err(|e| format!("{}: {e}", cert_path.display()))?;
        write_private(&key_path, cert.key_pair.serialize_pem().as_bytes())?;
        self_signed = true;
    }
    let cert_pem = std::fs::read(&cert_path).map_err(|e| format!("{}: {e}", cert_path.display()))?;
    let key_pem = std::fs::read(&key_path).map_err(|e| format!("{}: {e}", key_path.display()))?;
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&cert_pem).collect::<Result<_, _>>().map_err(|e| format!("cert.pem: {e}"))?;
    let key = PrivateKeyDer::from_pem_slice(&key_pem).map_err(|e| format!("key.pem: {e}"))?;
    let first = certs.first().ok_or("cert.pem has no certificate")?;
    let fp = fingerprint(first);
    let mut config = iyakki_tlsprov::server_config_builder(endpoint)
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("certificate and key do not fit: {e}"))?;
    // the resolver remembers what the client's hello offered, so the accept sites can tell a downgrade from a peer that never offered the hybrid
    config.cert_resolver = iyakki_tlsprov::probed_resolver(config.cert_resolver.clone());
    Ok(Identity { config: Arc::new(config), fingerprint: fp, self_signed })
}

fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(data))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_certificate_is_made_once_kept_and_reloaded_with_the_same_fingerprint() {
        let dir = std::env::temp_dir().join(format!("iyakki-tls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = identity(&dir, &["box.local".into()]).expect("made");
        assert!(a.self_signed && a.fingerprint.len() == 95);
        let b = identity(&dir, &[]).expect("reloaded");
        assert!(!b.self_signed);
        assert_eq!(a.fingerprint, b.fingerprint);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.join("key.pem")).unwrap().permissions().mode() & 0o777, 0o600, "the key is private");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_key_file_is_reported_not_ignored() {
        let dir = std::env::temp_dir().join(format!("iyakki-tls-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cert.pem"), "nonsense").unwrap();
        std::fs::write(dir.join("key.pem"), "nonsense").unwrap();
        assert!(identity(&dir, &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The hybrid (F-PQ-01): a client on the shared provider that trusts the kept certificate ends on X25519MLKEM768 against the identity's configuration; an
    /// endpoint whose offer was switched off ends on a classical group; the accepted connection is recorded by the endpoint name only.
    fn negotiated(endpoint: &str, name: &str) -> (String, String) {
        let dir = std::env::temp_dir().join(format!("iyakki-tls-pq-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = identity_on(&dir, &["localhost".into()], endpoint).expect("made");
        let pem = std::fs::read(dir.join("cert.pem")).unwrap();
        let der = CertificateDer::pem_slice_iter(&pem).next().unwrap().unwrap();
        let (c, s) = iyakki_tlsprov::testing::handshake(id.config.clone(), iyakki_tlsprov::testing::pinned_client(iyakki_tlsprov::provider(), der), "localhost");
        let _ = std::fs::remove_dir_all(&dir);
        (format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), iyakki_tlsprov::note_server(endpoint, &s))
    }

    #[test]
    fn the_identity_offers_the_hybrid_and_a_switched_off_endpoint_does_not() {
        let (g, line) = negotiated("remote-pq-on", "on");
        assert_eq!(g, "X25519MLKEM768");
        assert_eq!(line, "tls.group endpoint=remote-pq-on group=X25519MLKEM768 hybrid=yes");
        iyakki_tlsprov::set_hybrid("remote-pq-off", false);
        let (g, line) = negotiated("remote-pq-off", "off");
        assert_eq!(g, "X25519");
        assert!(line.ends_with("hybrid=no downgrade=yes"), "{line}");
    }
}
