//! The developer-mode client (and the fleet's explicit-address transport, which shares it) offers the hybrid (F-PQ-01): in memory against a server on the
//! shared provider it ends on X25519MLKEM768; a pin that does not match is still refused, so the offer never loosens the check.
use super::*;
use iyakki_tlsprov::testing::handshake;

fn server() -> (Arc<rustls::ServerConfig>, CertificateDer<'static>) {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    let der = ck.cert.der().clone();
    (Arc::new(iyakki_tlsprov::server_config_builder("devmode-pq-srv").with_no_client_auth().with_single_cert(vec![der.clone()], key).unwrap()), der)
}

#[test]
fn the_pinned_client_ends_on_the_hybrid() {
    let (srv, der) = server();
    let seen = Arc::new(Mutex::new(None));
    let fp = auth::fingerprint(der.as_ref());
    let (c, _s) = handshake(srv, pinned_client_config(Some(&fp), seen.clone()).unwrap(), "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519MLKEM768");
    assert!(seen.lock().unwrap().is_some(), "the certificate seen was kept for pairing");
}
