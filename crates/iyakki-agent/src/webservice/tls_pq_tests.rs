//! The web service's HTTPS identity is on the shared provider (F-PQ-01): a client that offers the hybrid ends on X25519MLKEM768; an endpoint whose offer is
//! switched off ends on X25519 and the accept is a downgrade line (F-PQ-04).
use super::*;
use iyakki_tlsprov::testing::{handshake, pinned_client};

fn kept(name: &str) -> (Vec<u8>, Vec<u8>) {
    let dir = std::env::temp_dir().join(format!("iyakki-ws-pq-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = self_signed(&dir, &["localhost".to_string()]).unwrap();
    let r = (std::fs::read(dir.join("cert.pem")).unwrap(), std::fs::read(dir.join("key.pem")).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn der(pem: &[u8]) -> CertificateDer<'static> {
    CertificateDer::pem_slice_iter(pem).next().unwrap().unwrap()
}

#[test]
fn the_identity_ends_on_the_hybrid_and_records_it_by_name() {
    let (c, k) = kept("on");
    let id = build_on(&c, &k, true, "webservice-pq-on").unwrap();
    let (cc, s) = handshake(id.config.clone(), pinned_client(iyakki_tlsprov::provider(), der(&c)), "localhost");
    assert_eq!(format!("{:?}", cc.negotiated_key_exchange_group().unwrap().name()), "X25519MLKEM768");
    assert_eq!(iyakki_tlsprov::note_server("webservice-pq-on", &s), "tls.group endpoint=webservice-pq-on group=X25519MLKEM768 hybrid=yes");
}

#[test]
fn a_switched_off_identity_ends_classical_and_the_accept_is_a_downgrade() {
    let (c, k) = kept("off");
    iyakki_tlsprov::set_hybrid("webservice-pq-off", false);
    let id = build_on(&c, &k, true, "webservice-pq-off").unwrap();
    let (cc, s) = handshake(id.config.clone(), pinned_client(iyakki_tlsprov::provider(), der(&c)), "localhost");
    assert_eq!(format!("{:?}", cc.negotiated_key_exchange_group().unwrap().name()), "X25519");
    assert!(iyakki_tlsprov::note_server("webservice-pq-off", &s).ends_with("hybrid=no downgrade=yes"));
}
