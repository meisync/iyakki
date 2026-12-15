//! KI-3964 / D-RA-STOP: the front end started at boot has a way to be closed. A real server on a loopback port is registered as a boot door, Stop closes it,
//! and a new connection is refused; the sessions the server had end at their next step.
use iyakki_remote::screen::{Gate, LoginError, Screen};
use iyakki_remote::server::{Config, Server};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct NoLogin;
impl Gate for NoLogin {
    fn login(&self, _: &str, _: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Invalid)
    }
}

fn answers(addr: std::net::SocketAddr) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else { return false };
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let _ = s.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).starts_with("HTTP/1.1 ")
}

#[test]
fn a_boot_front_end_that_is_stopped_refuses_new_connections() {
    let server = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(NoLogin)).unwrap();
    let addr = server.local_addr();
    iyakki_shared::webaccess::register_boot_door(addr.port(), server.stopper());
    assert_eq!(iyakki_shared::webaccess::boot_ports(), vec![addr.port()]);
    assert!(answers(addr), "it answers before Stop");
    // the Server value is kept alive on purpose (the boot code forgets it): only Stop closes the door
    let closed = iyakki_shared::webaccess::close_boot_doors();
    assert_eq!(closed, vec![addr.port()]);
    let t = Instant::now();
    while answers(addr) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!answers(addr), "a stopped boot front end still answers");
    assert!(iyakki_shared::webaccess::boot_ports().is_empty() && iyakki_shared::webaccess::boot_port().is_none() && iyakki_shared::webaccess::boot_closed());
    std::mem::forget(server);
}
