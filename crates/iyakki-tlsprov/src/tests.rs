//! Tests of the shared provider: the hybrid is first, a switched-off endpoint offers only classical groups, a handshake in memory names its group,
//! the record is names only, and a client that offered the hybrid to a server that chose another group is a downgrade.
use super::*;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, ClientConnection, NamedGroup, ServerConfig, ServerConnection};
use std::sync::Arc;

/// The audit sink is one per process: the tests that set one take this lock.
static SINK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn self_signed() -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (ck.cert.der().clone(), PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap())
}

fn server_cfg(endpoint: &str, cert: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> Arc<ServerConfig> {
    server_config_builder(endpoint).with_no_client_auth().with_single_cert(vec![cert], key).map(|mut c| {
        let inner = c.cert_resolver.clone();
        c.cert_resolver = probed_resolver(inner);
        Arc::new(c)
    }).unwrap()
}

fn client_cfg(p: Arc<rustls::crypto::CryptoProvider>, cert: CertificateDer<'static>) -> Arc<ClientConfig> {
    testing::pinned_client(p, cert)
}

fn run(server: Arc<ServerConfig>, client: Arc<ClientConfig>) -> (ClientConnection, ServerConnection) {
    testing::handshake(server, client, "localhost")
}

#[test]
fn the_hybrid_group_is_first_and_a_classical_group_stays() {
    let p = provider();
    assert_eq!(p.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
    assert!(p.kx_groups.iter().any(|g| g.name() == NamedGroup::X25519));
}

#[test]
fn an_endpoint_is_on_by_default_and_the_switch_removes_only_the_hybrid() {
    let ep = "t-switch";
    assert!(hybrid_on(ep));
    assert_eq!(provider_for(ep).kx_groups[0].name(), NamedGroup::X25519MLKEM768);
    set_hybrid(ep, false);
    assert!(!hybrid_on(ep));
    let p = provider_for(ep);
    assert!(p.kx_groups.iter().all(|g| g.name() != NamedGroup::X25519MLKEM768), "no hybrid offered");
    assert!(p.kx_groups.iter().any(|g| g.name() == NamedGroup::X25519), "classical groups stay");
    set_hybrid(ep, true);
    assert!(hybrid_on(ep));
}

#[test]
fn a_handshake_in_memory_negotiates_the_hybrid_and_the_record_counts_it() {
    let ep = "t-hybrid";
    let (cert, key) = self_signed();
    let (c, s) = run(server_cfg(ep, cert.clone(), key), client_cfg(provider(), cert));
    assert_eq!(c.negotiated_key_exchange_group().unwrap().name(), NamedGroup::X25519MLKEM768);
    let line = note_server(ep, &s);
    assert_eq!(line, "tls.group endpoint=t-hybrid group=X25519MLKEM768 hybrid=yes");
    let st = stat(ep).unwrap();
    assert_eq!((st.accepted, st.hybrid, st.classical, st.downgrades), (1, 1, 0, 0));
    assert_eq!(st.last_group.as_deref(), Some("X25519MLKEM768"));
    assert!(st.hybrid_offer);
}

#[test]
fn a_client_without_the_hybrid_is_classical_not_a_downgrade() {
    let ep = "t-classical-client";
    let (cert, key) = self_signed();
    let (_c, s) = run(server_cfg(ep, cert.clone(), key), client_cfg(classical_provider(), cert));
    let line = note_server(ep, &s);
    assert_eq!(line, "tls.group endpoint=t-classical-client group=X25519 hybrid=no");
    let st = stat(ep).unwrap();
    assert_eq!((st.accepted, st.hybrid, st.classical, st.downgrades), (1, 0, 1, 0));
}

#[test]
fn an_offer_of_the_hybrid_that_ends_classical_is_a_downgrade_line() {
    let ep = "t-downgrade";
    let (cert, key) = self_signed();
    set_hybrid(ep, false);
    let (c, s) = run(server_cfg(ep, cert.clone(), key), client_cfg(provider(), cert));
    assert_eq!(c.negotiated_key_exchange_group().unwrap().name(), NamedGroup::X25519);
    let line = note_server(ep, &s);
    assert_eq!(line, "tls.group endpoint=t-downgrade group=X25519 hybrid=no downgrade=yes");
    assert_eq!(stat(ep).unwrap().downgrades, 1);
    set_hybrid(ep, true);
}

#[test]
fn the_record_is_names_only() {
    let ep = "t-names";
    let (cert, key) = self_signed();
    let (_c, s) = run(server_cfg(ep, cert.clone(), key), client_cfg(provider(), cert));
    let line = note_server(ep, &s);
    for bad in ["127.0.0.1", "localhost", "BEGIN", ":"] {
        assert!(!line.contains(bad), "the line must not hold {bad}: {line}");
    }
}

#[test]
fn the_audit_sink_gets_each_line_and_status_lists_endpoints_in_order() {
    let _l = SINK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let got = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let g2 = got.clone();
    set_audit_sink(Box::new(move |l| g2.lock().unwrap().push(l.to_string())));
    let ep = "t-sink";
    let (cert, key) = self_signed();
    let (_c, s) = run(server_cfg(ep, cert.clone(), key), client_cfg(provider(), cert));
    note_server(ep, &s);
    assert!(got.lock().unwrap().iter().any(|l| l.contains("endpoint=t-sink")));
    let names: Vec<String> = stats().into_iter().map(|s| s.endpoint).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
    clear_audit_sink();
}

#[test]
fn a_client_connection_is_recorded_too() {
    let _l = SINK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ep = "t-client-side";
    let (cert, key) = self_signed();
    let (c, _s) = run(server_cfg("t-peer", cert.clone(), key), client_cfg(provider(), cert));
    let got = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let g2 = got.clone();
    set_audit_sink(Box::new(move |l| g2.lock().unwrap().push(l.to_string())));
    assert_eq!(note_client(ep, &c), "tls.group endpoint=t-client-side group=X25519MLKEM768 hybrid=yes");
    // a client connection is counted but writes no audit line (a poll every few seconds would flood the log); only accepted connections do
    assert!(!got.lock().unwrap().iter().any(|l| l.contains("endpoint=t-client-side")));
    assert_eq!(stat(ep).unwrap().hybrid, 1);
    clear_audit_sink();
}

#[test]
fn install_default_makes_the_hybrid_provider_the_process_default_and_is_safe_to_repeat() {
    install_default();
    install_default();
    let d = rustls::crypto::CryptoProvider::get_default().expect("a default is installed");
    assert_eq!(d.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
}

/// One real TLS connection over a loopback TCP socket: the server side runs on its own thread, echoes what it reads and returns the audit line of
/// its connection; the client returns the group it ended on and the echo.
fn over_a_real_socket(endpoint: &'static str, server: Arc<ServerConfig>, client: Arc<ClientConfig>) -> (NamedGroup, String, Vec<u8>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let t = std::thread::spawn(move || {
        let (mut tcp, _) = listener.accept().unwrap();
        let mut conn = ServerConnection::new(server).unwrap();
        let mut got = [0u8; 5];
        {
            let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
            tls.read_exact(&mut got).unwrap();
            tls.write_all(&got).unwrap();
            tls.flush().unwrap();
        }
        note_server(endpoint, &conn)
    });
    let mut tcp = std::net::TcpStream::connect(addr).unwrap();
    let mut conn = ClientConnection::new(client, "localhost".try_into().unwrap()).unwrap();
    let mut echo = vec![0u8; 5];
    {
        let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
        tls.write_all(b"hello").unwrap();
        tls.read_exact(&mut echo).unwrap();
    }
    let group = conn.negotiated_key_exchange_group().unwrap().name();
    (group, t.join().unwrap(), echo)
}

#[test]
fn a_real_loopback_connection_ends_on_the_hybrid_and_a_switched_off_server_is_a_downgrade_line() {
    let (cert, key) = self_signed();
    // the hybrid on both sides: the bytes cross a real socket and the group is the hybrid
    let (g, line, echo) = over_a_real_socket("t-real-on", server_cfg("t-real-on", cert.clone(), key.clone_key()), client_cfg(provider(), cert.clone()));
    assert_eq!(echo, b"hello");
    assert_eq!(g, NamedGroup::X25519MLKEM768);
    assert_eq!(line, "tls.group endpoint=t-real-on group=X25519MLKEM768 hybrid=yes");
    // the server switched the hybrid off, the client still offers it: classical group, one downgrade line with names only
    set_hybrid("t-real-off", false);
    let (g, line, echo) = over_a_real_socket("t-real-off", server_cfg("t-real-off", cert.clone(), key), client_cfg(provider(), cert));
    assert_eq!(echo, b"hello");
    assert_eq!(g, NamedGroup::X25519);
    assert!(line.ends_with("hybrid=no downgrade=yes") && line.contains("endpoint=t-real-off") && !line.contains("127.0.0.1"), "{line}");
    set_hybrid("t-real-off", true);
}
