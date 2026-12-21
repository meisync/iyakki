//! F-SDK-3707 (Test 70 slice 2, 2026-12-16): the package drop chat tool over the REAL share manager, the REAL services with a real vault, and a REAL listening port. The
//! person's password is read from the vault for the one call, the drop listens, one package is put through a real TCP connection, and the tool's answer, the audit lines and
//! the data folder hold no password. Not covered: a model asking for the tool, the card on a screen, another computer on the network.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_proxy::{Upstream, UpstreamResponse};
use serde_json::json;

use crate::agent::Tools;
use crate::sharedfolder::{Scope, Shares};
use crate::sharedsite::Env;
use crate::sharetools::*;
use crate::services::Services;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

const PW: &str = "drop-pw-for-the-test-1";

fn basic(u: &str, p: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let d = format!("{u}:{p}").into_bytes();
    let mut o = String::from("Basic ");
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

fn put(port: u16, name: &str, auth: &str, body: &[u8]) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let auth_line = if auth.is_empty() { String::new() } else { format!("Authorization: {auth}\r\n") };
    let head = format!("PUT /{name} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth_line}Content-Length: {}\r\n\r\n", body.len());
    c.write_all(head.as_bytes()).unwrap();
    c.write_all(body).unwrap();
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn the_package_drop_tool_opens_a_real_port_with_the_vault_password_takes_one_package_and_leaves_no_password_in_the_answer_the_audit_or_the_data_folder() {
    let d = crate::testdir::short("sharetools-real", "drop");
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    svc.on_login("pat", "a-long-test-password", true);
    svc.user_set("pat", "svc.drop-pw", PW).unwrap();
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let a2 = audit.clone();
    let env = Env { clock: Arc::new(iyakki_clock::now_unix), audit: Arc::new(move |e, x| a2.lock().unwrap().push(format!("{e} {x}"))), deny: vec![], free_space: Arc::new(|_| Some(1 << 30)) };
    let shares = Arc::new(Shares::open(&d.join("cfg/shares.json"), "pat", env, Arc::new(|_| true), Scope::Admin, Arc::new(Vec::new)));
    let api = Arc::new(RealApi { shares: shares.clone(), svc: svc.clone(), user: "pat".into(), domains: None });
    let t = ShareTools::new(Arc::new(crate::assign::tests_support::NoTools), api);
    assert!(t.call(PACKAGE_DROP, &json!({"password_entry": "svc.nope"})).unwrap_err().contains("vault entry"));
    let out = t.call(PACKAGE_DROP, &json!({"password_entry": "svc.drop-pw"})).expect("the drop opens");
    assert!(out.contains("10 minutes") && !out.contains(PW) && !out.contains("curl"), "{out}");
    let port: u16 = out.split("port ").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("a port in: {out}"));
    let name = "ffmpeg-libs-6.1.5-linux-musl-x86_64.tar.gz";
    let packages = svc.dir().join("local").join("packages");
    // no password and a wrong one are refused over the real socket and nothing lands
    let r = put(port, name, "", b"x");
    assert!(r.starts_with("HTTP/1.1 401"), "{r}");
    let r = put(port, name, &basic("drop", "not-the-password"), b"x");
    assert!(r.starts_with("HTTP/1.1 401"), "{r}");
    assert!(!packages.join(name).exists());
    // the right one puts the package in the person's local packages folder; a name that is not an add-on package and an overwrite are refused
    let r = put(port, name, &basic("drop", PW), b"package bytes");
    assert!(r.starts_with("HTTP/1.1 201"), "{r}");
    assert_eq!(std::fs::read(packages.join(name)).unwrap(), b"package bytes");
    assert!(put(port, "evil.sh", &basic("drop", PW), b"x").starts_with("HTTP/1.1 400"));
    assert!(!put(port, name, &basic("drop", PW), b"again").starts_with("HTTP/1.1 201"), "no overwriting");
    assert_eq!(std::fs::read(packages.join(name)).unwrap(), b"package bytes");
    // stopping closes the real port
    shares.stop_all();
    assert!(crate::testdir::port_is_closed(port), "the port is closed after the stop");
    // the password is in no audit line and no file of the data folder
    assert!(audit.lock().unwrap().iter().all(|l| !l.contains(PW)), "{:?}", audit.lock().unwrap());
    fn scan(dir: &std::path::Path, pw: &str, hits: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                scan(&p, pw, hits);
            } else if std::fs::read(&p).map(|b| b.windows(pw.len()).any(|w| w == pw.as_bytes())).unwrap_or(false) {
                hits.push(p.display().to_string());
            }
        }
    }
    let mut hits = vec![];
    scan(&d, PW, &mut hits);
    assert!(hits.is_empty(), "the password is on disk in clear: {hits:?}");
}
