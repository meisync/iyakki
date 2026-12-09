//! The certificate and key the owner gives on the command line, as a rustls server. The key is read once, never printed and never
//! written anywhere; every error here names the file and what is wrong with it, not its content.

use std::sync::Arc;

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use rustls::crypto::CryptoProvider;
use rustls::ServerConfig;

/// The endpoint name the relay is listed under in the post-quantum status (iyakki-tlsprov).
pub const ENDPOINT: &str = "relay";

/// The crypto provider of the relay: aws-lc-rs, whose first key exchange group is the post-quantum hybrid X25519MLKEM768 (docs/development/POST-QUANTUM-PLAN.md).
/// It comes from the shared crate `iyakki-tlsprov`. The classical groups stay in the list, so a peer without the hybrid still connects: the client offers, the server decides.
pub fn provider() -> Arc<CryptoProvider> {
    iyakki_tlsprov::provider_for(ENDPOINT)
}

/// Build the server configuration from PEM text (a chain, leaf first, and one private key).
pub fn config_from_pem(chain_pem: &str, key_pem: &str) -> Result<Arc<ServerConfig>, String> {
    config_from_pem_with_provider(chain_pem, key_pem, provider())
}

/// The same with a given provider (tests use one without the hybrid group).
pub fn config_from_pem_with_provider(chain_pem: &str, key_pem: &str, provider: Arc<CryptoProvider>) -> Result<Arc<ServerConfig>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<_, _>>().map_err(|_| "the certificate file is not PEM".to_string())?;
    if chain.is_empty() {
        return Err("no certificate found in the certificate file (expected -----BEGIN CERTIFICATE-----)".into());
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|_| "the key file holds no private key in PEM".to_string())?;
    let cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|_| "the certificate and the key do not belong together, or the key type is not supported".to_string())?;
    Ok(Arc::new(cfg))
}

/// Read the two files and build the configuration. On Unix a key readable by group or others is refused.
pub fn config_from_files(cert: &str, key: &str) -> Result<Arc<ServerConfig>, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(key).map_err(|e| format!("cannot read the key file: {e}"))?.permissions().mode();
        if mode & 0o077 != 0 {
            return Err("the key file can be read by others: run chmod 600 on it".into());
        }
    }
    let c = std::fs::read_to_string(cert).map_err(|e| format!("cannot read the certificate file: {e}"))?;
    let k = std::fs::read_to_string(key).map_err(|e| format!("cannot read the key file: {e}"))?;
    config_from_pem(&c, &k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, NamedGroup, RootCertStore, ServerConnection};

    /// A fresh self-signed certificate for `localhost`: (chain PEM, key PEM, certificate DER).
    fn self_signed() -> (String, String, CertificateDer<'static>) {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        (ck.cert.pem(), ck.key_pair.serialize_pem(), ck.cert.der().clone())
    }

    fn client_config(provider: Arc<CryptoProvider>, cert: CertificateDer<'static>) -> Arc<ClientConfig> {
        let mut roots = RootCertStore::empty();
        roots.add(cert).unwrap();
        Arc::new(ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap().with_root_certificates(roots).with_no_client_auth())
    }

    /// Run a whole handshake in memory and return the key exchange group the client saw.
    fn handshake(server: Arc<ServerConfig>, client: Arc<ClientConfig>) -> NamedGroup {
        let mut c = ClientConnection::new(client, ServerName::try_from("localhost").unwrap()).unwrap();
        let mut s = ServerConnection::new(server).unwrap();
        for _ in 0..20 {
            let mut buf = Vec::new();
            while c.wants_write() {
                c.write_tls(&mut buf).unwrap();
            }
            if !buf.is_empty() {
                s.read_tls(&mut &buf[..]).unwrap();
                s.process_new_packets().unwrap();
            }
            let mut buf = Vec::new();
            while s.wants_write() {
                s.write_tls(&mut buf).unwrap();
            }
            if !buf.is_empty() {
                c.read_tls(&mut &buf[..]).unwrap();
                c.process_new_packets().unwrap();
            }
            if !c.is_handshaking() && !s.is_handshaking() {
                break;
            }
        }
        assert!(!c.is_handshaking(), "the handshake did not finish");
        c.negotiated_key_exchange_group().expect("a group was negotiated").name()
    }

    fn only_x25519() -> Arc<CryptoProvider> {
        let mut p = provider().as_ref().clone();
        p.kx_groups.retain(|g| g.name() == NamedGroup::X25519);
        assert_eq!(p.kx_groups.len(), 1);
        Arc::new(p)
    }

    #[test]
    fn provider_prefers_the_hybrid_group_first() {
        let p = provider();
        assert_eq!(p.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
        assert!(p.kx_groups.iter().any(|g| g.name() == NamedGroup::X25519), "a classical group stays for servers without the hybrid");
    }

    #[test]
    fn local_server_and_client_negotiate_x25519mlkem768() {
        let (chain, key, der) = self_signed();
        let server = config_from_pem(&chain, &key).unwrap();
        assert_eq!(handshake(server, client_config(provider(), der)), NamedGroup::X25519MLKEM768);
    }

    #[test]
    fn client_without_the_hybrid_still_connects_to_our_server() {
        let (chain, key, der) = self_signed();
        let server = config_from_pem(&chain, &key).unwrap();
        assert_eq!(handshake(server, client_config(only_x25519(), der)), NamedGroup::X25519);
    }

    #[test]
    fn hybrid_client_still_connects_to_a_server_without_the_hybrid() {
        let (chain, key, der) = self_signed();
        let server = config_from_pem_with_provider(&chain, &key, only_x25519()).unwrap();
        assert_eq!(handshake(server, client_config(provider(), der)), NamedGroup::X25519);
    }

    #[test]
    fn client_and_server_both_without_the_hybrid_connect() {
        let (chain, key, der) = self_signed();
        let server = config_from_pem_with_provider(&chain, &key, only_x25519()).unwrap();
        assert_eq!(handshake(server, client_config(only_x25519(), der)), NamedGroup::X25519);
    }

    #[test]
    fn garbage_and_mismatches_are_named_without_content() {
        let e = config_from_pem("nothing", "nothing").unwrap_err();
        assert!(e.contains("no certificate"), "{e}");
        let e = config_from_pem("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n", "secret-bytes-here").unwrap_err();
        assert!(!e.contains("secret-bytes-here"));
    }

    #[test]
    fn missing_files_say_which_kind() {
        let e = config_from_files("/nonexistent/c.pem", "/nonexistent/k.pem").unwrap_err();
        assert!(e.contains("key file") || e.contains("certificate file"), "{e}");
    }
}
