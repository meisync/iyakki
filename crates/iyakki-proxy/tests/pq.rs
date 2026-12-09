//! The proxy's ureq agents (the data-source transport and the browser fetch) offer the post-quantum hybrid (F-PQ-01): a GET to a local HTTPS server on
//! the shared provider ends on X25519MLKEM768. A FAKE server on the loopback: it proves the offer and the negotiation, not a real site.
#![cfg(feature = "https")]

use iyakki_proxy::https::{HttpOptions, UreqUpstream};
use iyakki_proxy::Upstream;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

fn fake_site() -> (u16, std::thread::JoinHandle<String>) {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    let cfg = std::sync::Arc::new(iyakki_tlsprov::server_config_builder("proxy-pq-site").with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let t = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg).unwrap(), s);
        let mut buf = [0u8; 2048];
        let _ = tls.read(&mut buf);
        let g = format!("{:?}", tls.conn.negotiated_key_exchange_group().map(|g| g.name()));
        let _ = tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi");
        let _ = tls.flush();
        g
    });
    (port, t)
}

#[test]
fn a_data_source_request_ends_on_the_hybrid() {
    let (port, t) = fake_site();
    let up = UreqUpstream::with_options(&HttpOptions { timeout: Duration::from_secs(5), insecure: true, ..Default::default() }).unwrap();
    let r = up.request("GET", &format!("https://127.0.0.1:{port}/"), &[], &[]).expect("the fake site answered");
    assert_eq!(r.status, 200);
    assert_eq!(t.join().unwrap(), "Some(X25519MLKEM768)");
}

#[test]
fn the_default_agent_ends_on_the_hybrid_too() {
    let (port, t) = fake_site();
    // the default agent checks certificates: the self-signed one is refused, but the hello (and so the offer) is what the server saw
    let _ = UreqUpstream::with_timeout(Duration::from_secs(5)).request("GET", &format!("https://127.0.0.1:{port}/"), &[], &[]);
    assert_eq!(t.join().unwrap(), "Some(X25519MLKEM768)");
}
