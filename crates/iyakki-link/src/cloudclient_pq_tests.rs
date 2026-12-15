//! The tenant client offers the post-quantum hybrid (F-PQ-01): its TLS configuration, run against a server on the same shared provider in memory,
//! ends on X25519MLKEM768; against a server without the hybrid it still connects on X25519 (D-PQ-2: offered, never required).
use super::*;
use iyakki_tlsprov::testing::handshake;
use rustls::pki_types::PrivateKeyDer;

fn server(endpoint: &str) -> Arc<rustls::ServerConfig> {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    Arc::new(iyakki_tlsprov::server_config_builder(endpoint).with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap())
}

#[test]
fn the_client_offers_the_hybrid_and_ends_on_it_against_a_server_that_has_it() {
    let (cfg, _v) = client_config(None, "link-pq-test").unwrap();
    let (c, _s) = handshake(server("link-pq-srv"), cfg, "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519MLKEM768");
}

#[test]
fn a_server_without_the_hybrid_still_connects_on_a_classical_group() {
    let (cfg, _v) = client_config(None, "link-pq-test2").unwrap();
    iyakki_tlsprov::set_hybrid("link-pq-srv-off", false);
    let (c, _s) = handshake(server("link-pq-srv-off"), cfg, "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519");
}

#[test]
fn an_endpoint_switched_off_offers_no_hybrid() {
    iyakki_tlsprov::set_hybrid("link-pq-off", false);
    let (cfg, _v) = client_config(None, "link-pq-off").unwrap();
    let (c, _s) = handshake(server("link-pq-srv"), cfg, "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519");
}
