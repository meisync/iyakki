//! The real network of the channels (`RealNet`) against real loopback sockets. Nothing is ever sent to a real server: what is proven is
//! the part before the first byte, that a refused destination never opens a connection. A listener on the loopback address watches for
//! one (a connection that arrives is the failure). The TLS and SMTP talk itself is in `tests.rs` on scripted streams.

use super::transport::{public_ip, MailJob, Net, RealNet};
use super::smtp::TlsMode;
use super::webhook::HttpReq;
use crate::tenantconfig::store::Store;
use crate::tenantconfig::Item;
use std::net::{IpAddr, TcpListener};
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-nhtrans-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn watch() -> (TcpListener, u16) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let p = l.local_addr().unwrap().port();
    (l, p)
}

/// True when a connection is waiting on the listener.
fn connected(l: &TcpListener) -> bool {
    match l.accept() {
        Ok(_) => true,
        Err(e) => {
            assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock, "{e}");
            false
        }
    }
}

fn policy(dir: &PathBuf, domains: &[&str]) {
    Store::new(dir)
        .commit("test", "egress policy", |items, _| {
            items.push(Item {
                kind: "egress.policy".into(),
                name: "default".into(),
                namespace: None,
                enabled: true,
                managed: false,
                values: [("allowed_domains".to_string(), serde_json::json!(domains))].into_iter().collect(),
            });
            Ok(())
        })
        .unwrap();
}

fn req(port: u16) -> HttpReq {
    HttpReq { url: format!("https://localhost:{port}/hook"), headers: vec![], body: b"{}".to_vec(), timeout_secs: 3 }
}

fn mail(port: u16, mode: TlsMode) -> MailJob {
    MailJob { host: "localhost".into(), port, mode, user: None, pass: None, from: "a@x.example".into(), to: "b@y.example".into(), subject: "s".into(), body: "b".into(), now: 1_700_000_000, id: "n1".into() }
}

#[test]
fn a_tenant_with_no_egress_policy_sends_nothing_and_opens_no_connection() {
    let d = dir("nopolicy");
    let (l, port) = watch();
    let net = RealNet { dir: d.clone(), ca_files: vec![] };
    let e = net.post(None, &req(port)).unwrap_err();
    assert!(e.contains("no egress policy"), "{e}");
    for mode in [TlsMode::Implicit, TlsMode::Starttls] {
        let e = net.send_mail(None, &mail(port, mode)).unwrap_err();
        assert!(e.contains("no egress policy"), "{e}");
    }
    assert!(!connected(&l), "a refused destination must not be connected to");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_host_outside_the_allow_list_is_refused_before_any_connection() {
    let d = dir("denied");
    policy(&d, &["hooks.example.org"]);
    let (l, port) = watch();
    let net = RealNet { dir: d.clone(), ca_files: vec![] };
    let e = net.post(None, &req(port)).unwrap_err();
    assert!(e.contains("does not allow localhost"), "{e}");
    let e = net.send_mail(None, &mail(port, TlsMode::Starttls)).unwrap_err();
    assert!(e.contains("does not allow localhost"), "{e}");
    assert!(!connected(&l));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_allowed_name_that_points_at_this_machine_is_refused_as_not_public_and_never_connected_to() {
    let d = dir("loopback");
    policy(&d, &["localhost"]);
    let (l, port) = watch();
    let net = RealNet { dir: d.clone(), ca_files: vec![] };
    // the policy allows the name, so the refusal below is the address check
    assert_eq!(crate::tenantconfig::enforce::egress_allows(&d, None, "localhost"), Some(true));
    let e = net.post(None, &req(port)).unwrap_err();
    assert!(e.contains("not on a public address"), "{e}");
    for mode in [TlsMode::Implicit, TlsMode::Starttls] {
        let e = net.send_mail(None, &mail(port, mode)).unwrap_err();
        assert!(e.contains("not on a public address"), "{e}");
    }
    assert!(!connected(&l), "a name pointed at the cluster or the machine must never be connected to");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_webhook_with_a_user_name_in_the_address_or_plain_http_is_refused_before_the_network() {
    let d = dir("shape");
    policy(&d, &["localhost"]);
    let (l, port) = watch();
    let net = RealNet { dir: d.clone(), ca_files: vec![] };
    let mut r = req(port);
    r.url = format!("https://bob:pw@localhost:{port}/hook");
    assert!(net.post(None, &r).unwrap_err().contains("no user name or password"));
    r.url = format!("http://localhost:{port}/hook");
    assert!(net.post(None, &r).unwrap_err().contains("https://"));
    assert!(!connected(&l));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn only_public_addresses_pass_the_address_check() {
    for no in ["127.0.0.1", "10.1.2.3", "172.16.0.9", "192.168.68.100", "169.254.1.1", "100.64.0.1", "100.127.255.254", "0.0.0.0", "0.1.2.3", "224.0.0.1", "255.255.255.255", "::1", "::", "fc00::1", "fd12:3456::1", "fe80::1", "ff02::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1"] {
        assert!(!public_ip(no.parse::<IpAddr>().unwrap()), "{no} must not count as public");
    }
    for yes in ["8.8.8.8", "93.184.216.34", "100.63.255.255", "100.128.0.1", "172.32.0.1", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
        assert!(public_ip(yes.parse::<IpAddr>().unwrap()), "{yes} is public");
    }
}
