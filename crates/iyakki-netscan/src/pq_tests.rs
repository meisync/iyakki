//! The scanner's HTTPS probe offers the post-quantum hybrid (F-PQ-01): `http_get` against a local HTTPS server on the shared provider (a real socket, a
//! real ureq agent) ends on X25519MLKEM768. A FAKE device on the loopback: it proves the offer and the negotiation, not a real printer or camera.
use super::probe::http_get;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

#[test]
fn the_probe_ends_on_the_hybrid_with_a_server_that_has_it() {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    let cfg = std::sync::Arc::new(iyakki_tlsprov::server_config_builder("netscan-pq-fake").with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let t = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg).unwrap(), s);
        let mut buf = [0u8; 1024];
        let _ = tls.read(&mut buf);
        let g = format!("{:?}", tls.conn.negotiated_key_exchange_group().map(|g| g.name()));
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi");
        let _ = tls.flush();
        g
    });
    let got = http_get(&format!("https://127.0.0.1:{port}/"), Duration::from_secs(5));
    assert_eq!(got.map(|h| h.status), Some(200), "the probe reached the fake device");
    assert_eq!(t.join().unwrap(), "Some(X25519MLKEM768)");
}

/// A device that cannot read a large hello (some old printers and cameras): the first connection, whose hello holds the hybrid key share, is dropped;
/// the probe then asks again without the hybrid and gets its answer. D-PQ-2: the hybrid is offered, never required.
#[test]
fn a_device_that_drops_the_large_hello_is_asked_again_without_the_hybrid() {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    let cfg = std::sync::Arc::new(iyakki_tlsprov::server_config_builder("netscan-pq-old").with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let t = std::thread::spawn(move || {
        // first connection: read the hello and close without a word when it is large (it holds the 1216-byte hybrid share)
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap();
        assert!(n > 1200, "the first hello carries the hybrid share ({n} bytes)");
        drop(s);
        // second connection: an ordinary TLS answer
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg).unwrap(), s);
        let _ = tls.read(&mut buf);
        let g = format!("{:?}", tls.conn.negotiated_key_exchange_group().map(|g| g.name()));
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi");
        let _ = tls.flush();
        g
    });
    let got = http_get(&format!("https://127.0.0.1:{port}/"), Duration::from_secs(5));
    assert_eq!(got.map(|h| h.status), Some(200), "the second, classical probe was answered");
    assert_eq!(t.join().unwrap(), "Some(X25519)");
}
