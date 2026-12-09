//! The audio link on the shared provider (F-PQ-01): the pinned configuration pair ends on X25519MLKEM768, a switched-off endpoint ends on X25519 and
//! the accepting side writes one names-only line for it; the real receive path records the group of the connection it accepted.
use super::*;
use iyakki_tlsprov::testing::handshake;

fn group(c: &ClientConnection) -> String {
    format!("{:?}", c.negotiated_key_exchange_group().unwrap().name())
}

#[test]
fn the_pinned_pair_negotiates_the_hybrid() {
    let id = Identity::make().unwrap();
    let (c, s) = handshake(server_config_on(&id, "audiolink-pq-a").unwrap(), client_config_on(&id.cert_der, "audiolink-pq-a-client").unwrap(), NAME);
    assert_eq!(group(&c), "X25519MLKEM768");
    assert_eq!(iyakki_tlsprov::note_server("audiolink-pq-a", &s), "tls.group endpoint=audiolink-pq-a group=X25519MLKEM768 hybrid=yes");
}

#[test]
fn a_switched_off_server_ends_classical_and_is_a_downgrade_line() {
    let id = Identity::make().unwrap();
    iyakki_tlsprov::set_hybrid("audiolink-pq-b", false);
    let (c, s) = handshake(server_config_on(&id, "audiolink-pq-b").unwrap(), client_config_on(&id.cert_der, "audiolink-pq-b-client").unwrap(), NAME);
    assert_eq!(group(&c), "X25519");
    assert!(iyakki_tlsprov::note_server("audiolink-pq-b", &s).ends_with("hybrid=no downgrade=yes"));
}

#[test]
fn a_real_receive_records_the_group_of_the_connection_it_took() {
    let id = Identity::make().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let cfg = server_config(&id).unwrap();
    let t = std::thread::spawn(move || {
        let mut got = 0;
        receive_frames(&listener, cfg, &mut |_| got += 1).unwrap();
        got
    });
    send_frames(addr, client_config_on(&id.cert_der, "audiolink-pq-c-client").unwrap(), &[]).unwrap();
    assert_eq!(t.join().unwrap(), 0);
    // other tests of the crate receive on the same endpoint name at the same time: at least this one is counted
    let st = iyakki_tlsprov::stat(ENDPOINT).expect("the endpoint is recorded by its name");
    assert!(st.accepted >= 1 && st.hybrid >= 1, "{st:?}");
}
