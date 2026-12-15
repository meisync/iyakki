//! The proxy's own TLS client offers the post-quantum hybrid (F-PQ-01): the pin/peek client configuration, run in memory against a server on the shared
//! provider, ends on X25519MLKEM768; the same configuration with the offer switched off ends on X25519.
use super::*;
use iyakki_tlsprov::testing::handshake;

fn server(endpoint: &str) -> Arc<rustls::ServerConfig> {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    Arc::new(iyakki_tlsprov::server_config_builder(endpoint).with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap())
}

fn recorder() -> Arc<Recorder> {
    Arc::new(Recorder { chain: Mutex::new(Vec::new()), provider: provider() })
}

#[test]
fn the_pin_client_offers_the_hybrid_first() {
    let (c, _s) = handshake(server("proxy-pq-srv"), config(recorder()).unwrap(), "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519MLKEM768");
}

#[test]
fn the_pin_client_follows_the_switch_of_its_endpoint() {
    iyakki_tlsprov::set_hybrid(ENDPOINT, false);
    let cfg = config(recorder());
    iyakki_tlsprov::set_hybrid(ENDPOINT, true);
    let (c, _s) = handshake(server("proxy-pq-srv2"), cfg.unwrap(), "localhost");
    assert_eq!(format!("{:?}", c.negotiated_key_exchange_group().unwrap().name()), "X25519");
}
