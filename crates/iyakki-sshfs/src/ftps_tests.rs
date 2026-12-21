//! F-SDK-9986 (written first): the in-house FTPS server of ONE shared folder, driven over loopback sockets by the in-house FTP client (F-FILE-09) and by a raw client that sends the commands
//! a hostile peer would. Nothing here proves a real network, a firewall or somebody else's FTP client: those stay manual.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::testdir::wait_for_state;

use crate::ftps_server::{FtpGate, FtpsConfig, FtpsServer};
use crate::remotefs::RemoteFs;
use crate::rf_ftp;
use crate::sftp_fs::{folder_jail, Jail};

const LOOP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct TestGate {
    folder: PathBuf,
    writable: bool,
    logins: AtomicUsize,
    audit: Arc<Mutex<Vec<String>>>,
}

impl FtpGate for TestGate {
    fn login(&self, user: &str, password: &str, _peer: IpAddr) -> Option<Jail> {
        self.logins.fetch_add(1, Ordering::SeqCst);
        if user == "amy" && password == "hunter2" {
            folder_jail(&self.folder, self.writable).ok()
        } else {
            None
        }
    }
    fn audit(&self, event: &str, detail: &str) {
        self.audit.lock().unwrap().push(format!("{event} {detail}"));
    }
}

struct Rig {
    server: FtpsServer,
    gate: Arc<TestGate>,
    /// The home above the shared folder: `top.txt` lies in it, `Music` is the share.
    home: PathBuf,
    fp: String,
    port: u16,
    range: u16,
}

fn tls() -> (Arc<rustls::ServerConfig>, String) {
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    let c = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(c.cert.pem().as_bytes()).collect::<Result<_, _>>().unwrap();
    let fp = rf_ftp::cert_fingerprint(certs[0].as_ref());
    let key = PrivateKeyDer::from_pem_slice(c.key_pair.serialize_pem().as_bytes()).unwrap();
    let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider())).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(certs, key).unwrap();
    (Arc::new(cfg), fp)
}

fn rig(tag: &str, writable: bool) -> Rig {
    rig_with(tag, writable, Duration::from_secs(30), 100)
}

fn rig_with(tag: &str, writable: bool, login_deadline: Duration, max_per_address: usize) -> Rig {
    let root = std::fs::canonicalize(crate::testdir::unique("ftps", tag)).unwrap();
    let home = root.join("home");
    let music = home.join("Music");
    std::fs::create_dir_all(music.join("album")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(music.join("song.mp3"), "la la").unwrap();
    std::fs::write(music.join("album/track.mp3"), "track").unwrap();
    std::fs::write(music.join(".hidden"), "do not show").unwrap();
    std::fs::write(home.join("Documents/tax.txt"), "TOP SECRET").unwrap();
    std::fs::write(home.join("top.txt"), "above the share").unwrap();
    symlink(home.join("Documents"), music.join("link_out")).unwrap();
    symlink(home.join("top.txt"), music.join("file_link")).unwrap();
    let (cfg, fp) = tls();
    let gate = Arc::new(TestGate { folder: music, writable, logins: AtomicUsize::new(0), audit: Arc::new(Mutex::new(Vec::new())) });
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let range = crate::testdir::free_port();
    let server = FtpsServer::start(listener, FtpsConfig { tls: cfg, passive: (range, range), bind: LOOP, advertise: Ipv4Addr::LOCALHOST, writable, max_connections: 3, login_deadline, max_per_address, keep_going: None, on_end: None }, gate.clone()).unwrap();
    Rig { server, gate, home, fp, port, range }
}

fn client(r: &Rig) -> rf_ftp::FtpFs {
    let fp = r.fp.clone();
    rf_ftp::connect("localhost", r.port, "amy", "hunter2", true, &move |f| f == fp, Arc::new(AtomicBool::new(false))).unwrap_or_else(|e| panic!("{e}"))
}

// ---------------------------------------------------------------- a raw client

#[derive(Debug)]
struct AcceptAny(Arc<rustls::crypto::CryptoProvider>);
impl rustls::client::danger::ServerCertVerifier for AcceptAny {
    fn verify_server_cert(&self, _: &rustls::pki_types::CertificateDer<'_>, _: &[rustls::pki_types::CertificateDer<'_>], _: &rustls::pki_types::ServerName<'_>, _: &[u8], _: rustls::pki_types::UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn tls_client() -> Arc<rustls::ClientConfig> {
    let p = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Arc::new(rustls::ClientConfig::builder_with_provider(p.clone()).with_safe_default_protocol_versions().unwrap().dangerous().with_custom_certificate_verifier(Arc::new(AcceptAny(p))).with_no_client_auth())
}

enum Chan {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}
impl Read for Chan {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Chan::Plain(s) => s.read(b),
            Chan::Tls(s) => s.read(b),
        }
    }
}
impl Write for Chan {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Chan::Plain(s) => s.write(b),
            Chan::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Chan::Plain(s) => s.flush(),
            Chan::Tls(s) => s.flush(),
        }
    }
}

struct Raw {
    chan: Chan,
    buf: Vec<u8>,
}

fn open_tcp(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    s
}

impl Raw {
    fn connect(port: u16) -> Raw {
        let mut r = Raw { chan: Chan::Plain(open_tcp(port)), buf: Vec::new() };
        let (code, _) = r.reply();
        assert_eq!(code, 220);
        r
    }
    fn line(&mut self) -> Option<String> {
        loop {
            if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                let l: Vec<u8> = self.buf.drain(..=i).collect();
                return Some(String::from_utf8_lossy(&l).trim_end().to_string());
            }
            let mut c = [0u8; 512];
            match self.chan.read(&mut c) {
                Ok(0) | Err(_) => return None,
                Ok(n) => self.buf.extend_from_slice(&c[..n]),
            }
        }
    }
    /// The reply code and all its lines; 0 when the server closed the connection.
    fn reply(&mut self) -> (u16, String) {
        let mut all = String::new();
        loop {
            let Some(l) = self.line() else { return (0, all) };
            all.push_str(&l);
            all.push('\n');
            if l.len() >= 4 && l.as_bytes()[3] == b' ' {
                return (l[..3].parse().unwrap_or(0), all);
            }
        }
    }
    fn cmd(&mut self, c: &str) -> (u16, String) {
        let _ = self.chan.write_all(format!("{c}\r\n").as_bytes());
        let _ = self.chan.flush();
        self.reply()
    }
    fn upgrade(&mut self, port: u16) {
        let (code, _) = self.cmd("AUTH TLS");
        assert_eq!(code, 234);
        let Chan::Plain(tcp) = std::mem::replace(&mut self.chan, Chan::Plain(open_tcp(port))) else { panic!("already secured") };
        let conn = rustls::ClientConnection::new(tls_client(), rustls::pki_types::ServerName::try_from("localhost").unwrap()).unwrap();
        self.chan = Chan::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)));
    }
    fn login(&mut self, port: u16) {
        self.upgrade(port);
        assert_eq!(self.cmd("PBSZ 0").0, 200);
        assert_eq!(self.cmd("PROT P").0, 200);
        assert_eq!(self.cmd("USER amy").0, 331);
        assert_eq!(self.cmd("PASS hunter2").0, 230);
    }
    /// PASV: the port the server offers.
    fn pasv(&mut self) -> (u16, u16) {
        // The server answers 425 "try again" when no passive port can be bound at that moment: on a loaded machine another process can hold the number for an instant
        // (the gate 2026-12-16 saw it once in a long loop of PASV commands, and the next RETR then said 425 instead of 550). A bounded poll asks again; a port that stays
        // taken is still seen as the refusal, which the test of the full range asserts through `pasv_once`.
        let (code, text) = wait_for_state(Duration::from_secs(10), || match self.cmd("PASV") {
            (425, t) if t.contains("try again") => Err(t),
            other => Ok(other),
        });
        Self::offered(code, text)
    }
    /// One PASV, no asking again: for the test that the range IS full.
    fn pasv_once(&mut self) -> (u16, u16) {
        let (code, text) = self.cmd("PASV");
        Self::offered(code, text)
    }
    fn offered(code: u16, text: String) -> (u16, u16) {
        if code != 227 {
            return (code, 0);
        }
        let nums: Vec<u16> = text.split(['(', ')', ',']).skip(1).take(6).map(|n| n.trim().parse().unwrap()).collect();
        assert_eq!(&nums[..4], &[127, 0, 0, 1]);
        (code, nums[4] * 256 + nums[5])
    }
    /// STOR `path` with `bytes` over a passive data connection; returns the two control codes (150 and 226) or the refusal.
    fn store(&mut self, path: &str, bytes: &[u8]) -> (u16, u16) {
        let (_, dport) = self.pasv();
        let tcp = open_tcp(dport);
        let (first, _) = self.cmd(&format!("STOR {path}"));
        if first != 150 {
            return (first, 0);
        }
        let conn = rustls::ClientConnection::new(tls_client(), rustls::pki_types::ServerName::try_from("localhost").unwrap()).unwrap();
        let mut d = rustls::StreamOwned::new(conn, tcp);
        d.write_all(bytes).unwrap();
        d.conn.send_close_notify();
        d.flush().unwrap();
        drop(d);
        (first, self.reply().0)
    }
    /// Run a transfer command over a passive data connection; returns the control codes and the bytes the server sent.
    fn data(&mut self, command: &str) -> (u16, u16, Vec<u8>) {
        let (_, dport) = self.pasv();
        let tcp = open_tcp(dport);
        let (first, _) = self.cmd(command);
        if first != 150 {
            return (first, 0, Vec::new());
        }
        let conn = rustls::ClientConnection::new(tls_client(), rustls::pki_types::ServerName::try_from("localhost").unwrap()).unwrap();
        let mut d = rustls::StreamOwned::new(conn, tcp);
        let mut got = Vec::new();
        let _ = d.read_to_end(&mut got);
        drop(d);
        let (last, _) = self.reply();
        (first, last, got)
    }
}

// ---------------------------------------------------------------- the tests

#[test]
fn the_in_house_ftp_client_lists_reads_and_changes_files_in_the_one_folder() {
    let r = rig("client", true);
    let mut fs = client(&r);
    let (_, entries) = fs.list("/").unwrap();
    let mut names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["album", "song.mp3"], "no hidden file, no link that leads out");
    let mut got = Vec::new();
    fs.download("/song.mp3", 0, &mut got, &mut |_| true).unwrap();
    assert_eq!(got, b"la la");
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    fs.upload("/album/new.bin", 0, &mut &big[..], &mut |_| true).unwrap();
    assert_eq!(std::fs::read(r.home.join("Music/album/new.bin")).unwrap(), big);
    // resume: the rest of a file from an offset
    let mut tail = Vec::new();
    fs.download("/album/new.bin", 100_000, &mut tail, &mut |_| true).unwrap();
    assert_eq!(tail, big[100_000..]);
    fs.mkdir("/made").unwrap();
    fs.rename("/made", "/renamed").unwrap();
    assert!(r.home.join("Music/renamed").is_dir());
    fs.remove_dir("/renamed").unwrap();
    fs.remove_file("/album/new.bin").unwrap();
    assert!(!r.home.join("Music/album/new.bin").exists());
    assert!(r.gate.audit.lock().unwrap().iter().any(|l| l.starts_with("ftps.login") && l.contains("amy")), "{:?}", r.gate.audit.lock().unwrap());
}

#[test]
fn a_read_only_share_refuses_every_change_and_touches_nothing() {
    let r = rig("ro", false);
    let mut fs = client(&r);
    assert!(fs.upload("/up.txt", 0, &mut &b"x"[..], &mut |_| true).is_err());
    assert!(fs.mkdir("/dir").is_err());
    assert!(fs.remove_file("/song.mp3").is_err());
    assert!(fs.rename("/song.mp3", "/other.mp3").is_err());
    assert!(fs.remove_dir("/album").is_err());
    assert!(!r.home.join("Music/up.txt").exists() && !r.home.join("Music/dir").exists() && !r.home.join("Music/other.mp3").exists());
    assert!(r.home.join("Music/song.mp3").exists() && r.home.join("Music/album").is_dir());
    // reading still works
    let mut got = Vec::new();
    fs.download("/song.mp3", 0, &mut got, &mut |_| true).unwrap();
    assert_eq!(got, b"la la");
}

#[test]
fn nothing_is_taken_in_clear_before_tls_and_the_login_needs_the_right_password() {
    let r = rig("clear", true);
    let mut c = Raw::connect(r.port);
    for cmd in ["USER amy", "PASS hunter2", "LIST", "PWD", "RETR song.mp3", "PASV"] {
        let (code, _) = c.cmd(cmd);
        assert!(code == 530 || code == 503 || code == 522, "{cmd} before TLS must be refused, got {code}");
    }
    assert_eq!(r.gate.logins.load(Ordering::SeqCst), 0, "no password was looked at in clear");
    c.upgrade(r.port);
    // data in clear is refused: PROT C
    assert_eq!(c.cmd("PROT C").0, 534);
    assert_eq!(c.cmd("PBSZ 0").0, 200);
    assert_eq!(c.cmd("PROT P").0, 200);
    // no login yet: nothing works
    assert_eq!(c.cmd("PWD").0, 530);
    assert_eq!(c.cmd("USER amy").0, 331);
    assert_eq!(c.cmd("PASS wrong").0, 530);
    assert_eq!(c.cmd("PWD").0, 530);
    assert_eq!(c.cmd("USER amy").0, 331);
    assert_eq!(c.cmd("PASS hunter2").0, 230);
    assert_eq!(c.cmd("PWD").0, 257);
    assert!(r.gate.audit.lock().unwrap().iter().any(|l| l.starts_with("ftps.login_failed")), "{:?}", r.gate.audit.lock().unwrap());
    // another account never gets in
    let mut d = Raw::connect(r.port);
    d.upgrade(r.port);
    assert_eq!(d.cmd("USER bob").0, 331);
    assert_eq!(d.cmd("PASS hunter2").0, 530);
}

#[test]
fn too_many_wrong_passwords_close_the_connection() {
    let r = rig("brute", true);
    let mut c = Raw::connect(r.port);
    c.upgrade(r.port);
    let mut closed = false;
    for _ in 0..6 {
        c.cmd("USER amy");
        let (code, _) = c.cmd("PASS nope");
        if code != 530 {
            closed = code == 421 || code == 0;
            break;
        }
    }
    assert!(closed, "the server must hang up after a few wrong passwords");
}

#[test]
fn active_mode_is_refused_so_the_server_cannot_be_made_to_connect_out() {
    let r = rig("active", true);
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    assert_eq!(c.cmd("PORT 10,0,0,5,4,1").0, 502);
    assert_eq!(c.cmd("EPRT |1|10.0.0.5|1025|").0, 502);
}

#[test]
fn paths_cannot_leave_the_folder_by_dots_slashes_links_or_hidden_names() {
    let r = rig("jail", true);
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    // the root is the folder and `..` stays in it
    assert!(c.cmd("PWD").1.contains("\"/\""));
    assert_eq!(c.cmd("CWD ..").0, 250);
    assert!(c.cmd("PWD").1.contains("\"/\""));
    assert_eq!(c.cmd("CDUP").0, 250);
    assert!(c.cmd("PWD").1.contains("\"/\""));
    for bad in ["../top.txt", "/../top.txt", "album/../../top.txt", "//../../Documents/tax.txt", "/etc/passwd", "../../../../etc/passwd", "link_out/tax.txt", "file_link", ".hidden", "/Documents/tax.txt"] {
        assert_eq!(c.pasv().0, 227, "a passive port for {bad}");
        assert_eq!(c.cmd(&format!("RETR {bad}")).0, 550, "{bad} must not be readable");
        assert_eq!(c.cmd(&format!("SIZE {bad}")).0, 550, "{bad} must not be sized");
    }
    for bad in ["link_out", "../Documents", "/etc", ".hidden"] {
        assert_eq!(c.cmd(&format!("CWD {bad}")).0, 550, "CWD {bad}");
        assert_eq!(c.cmd(&format!("MKD {bad}/x")).0, 550, "MKD {bad}/x");
    }
    // `..` at the top stays at the top: the file lands IN the folder, never above it
    assert_eq!(c.store("../escaped.txt", b"x"), (150, 226));
    assert!(r.home.join("Music/escaped.txt").exists() && !r.home.join("escaped.txt").exists());
    c.pasv();
    assert_eq!(c.cmd("STOR link_out/escaped.txt").0, 550);
    assert_eq!(c.cmd("DELE ../top.txt").0, 550);
    assert_eq!(c.cmd("RNFR ../top.txt").0, 550);
    assert_eq!(c.cmd("DELE link_out/tax.txt").0, 550);
    assert!(r.home.join("top.txt").exists() && r.home.join("Documents/tax.txt").exists());
    assert!(!r.home.join("escaped.txt").exists() && !r.home.join("Documents/escaped.txt").exists());
    // the listing shows neither the hidden file nor the links that lead out
    let (first, last, bytes) = c.data("NLST");
    assert_eq!((first, last), (150, 226));
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("song.mp3") && !text.contains(".hidden") && !text.contains("link_out") && !text.contains("file_link"), "{text}");
    // a folder inside is reached by a relative name and left by `..`
    assert_eq!(c.cmd("CWD album").0, 250);
    assert!(c.cmd("PWD").1.contains("\"/album\""));
    assert_eq!(c.cmd("CWD ../..").0, 250);
    assert!(c.cmd("PWD").1.contains("\"/\""));
}

#[test]
fn a_line_with_a_nul_or_a_too_long_command_is_refused_and_a_line_break_cannot_carry_a_second_command() {
    let r = rig("lines", true);
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    assert_eq!(c.cmd("RETR a\0b").0, 501);
    assert_eq!(c.cmd("NOOP").0, 200);
    let long = format!("CWD {}", "a".repeat(10_000));
    assert!(matches!(c.cmd(&long).0, 500 | 501 | 421 | 0));
}

#[test]
fn data_connections_come_only_from_the_ports_of_the_range_and_only_while_a_transfer_waits() {
    let r = rig("passive", true);
    // before any PASV nothing listens on the range
    assert!(TcpStream::connect(("127.0.0.1", r.range)).is_err(), "the passive port must be closed until it is asked for");
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    let (code, port) = c.pasv();
    assert_eq!((code, port), (227, r.range), "the port is the one of the range");
    // a second PASV on a range of one port replaces the first (the first listener is dropped), still the same port
    let (code, port) = c.pasv();
    assert_eq!((code, port), (227, r.range));
    let (code, text) = c.cmd("EPSV");
    assert_eq!(code, 229, "{text}");
    assert!(text.contains(&format!("|||{}|", r.range)), "{text}");
    // a second person asking while the port is taken gets a refusal, not another port
    let mut d = Raw::connect(r.port);
    d.login(r.port);
    let (code, _) = d.pasv_once();
    assert_eq!(code, 425, "the range is full");
    // a whole transfer over the range works and frees the port again
    let (a, b, bytes) = c.data("RETR song.mp3");
    assert_eq!((a, b, bytes.as_slice()), (150, 226, &b"la la"[..]));
    let (code, port) = d.pasv();
    assert_eq!((code, port), (227, r.range), "freed after the transfer");
}

#[test]
fn the_listing_formats_give_name_size_and_type() {
    let r = rig("lists", true);
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    let (_, _, bytes) = c.data("MLSD");
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.lines().any(|l| l.starts_with("type=file;size=5;modify=") && l.ends_with(" song.mp3")), "{text}");
    assert!(text.lines().any(|l| l.starts_with("type=dir;") && l.ends_with(" album")), "{text}");
    let (_, _, bytes) = c.data("LIST");
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.lines().any(|l| l.starts_with('-') && l.ends_with(" song.mp3") && l.contains(" 5 ")), "{text}");
    assert!(text.lines().any(|l| l.starts_with('d') && l.ends_with(" album")), "{text}");
}

#[test]
fn stor_and_appe_write_inside_the_folder_only_when_changes_are_allowed() {
    let r = rig("stor", true);
    let mut c = Raw::connect(r.port);
    c.login(r.port);
    let (_, dport) = c.pasv();
    let tcp = open_tcp(dport);
    assert_eq!(c.cmd("STOR hello.txt").0, 150);
    let conn = rustls::ClientConnection::new(tls_client(), rustls::pki_types::ServerName::try_from("localhost").unwrap()).unwrap();
    let mut d = rustls::StreamOwned::new(conn, tcp);
    d.write_all(b"hello ").unwrap();
    d.conn.send_close_notify();
    d.flush().unwrap();
    drop(d);
    assert_eq!(c.reply().0, 226);
    assert_eq!(std::fs::read(r.home.join("Music/hello.txt")).unwrap(), b"hello ");
    assert_eq!(c.cmd("SIZE hello.txt").1.trim(), "213 6");
    assert_eq!(c.cmd("DELE hello.txt").0, 250);
    // a read only share says so in words
    let ro = rig("stor-ro", false);
    let mut c = Raw::connect(ro.port);
    c.login(ro.port);
    for cmd in ["STOR a.txt", "APPE a.txt", "DELE song.mp3", "MKD d", "RMD album", "RNFR song.mp3"] {
        let (code, text) = c.cmd(cmd);
        assert_eq!(code, 550, "{cmd}");
        assert!(text.to_lowercase().contains("read only"), "{cmd}: {text}");
    }
}

#[test]
fn the_server_lists_who_is_connected_limits_connections_and_stops_cleanly() {
    let mut r = rig("life", true);
    let mut a = Raw::connect(r.port);
    a.login(r.port);
    let who = wait_for_state(Duration::from_secs(10), || {
        let c = r.server.connected();
        if c.len() == 1 { Ok(c) } else { Err(format!("{c:?}")) }
    });
    assert!(who[0].contains("amy") && who[0].contains("127.0.0.1"), "{who:?}");
    // the limit of connections: the fourth gets a 421 and is closed
    let _b = Raw::connect(r.port);
    let _c = Raw::connect(r.port);
    let mut over = Raw { chan: Chan::Plain(open_tcp(r.port)), buf: Vec::new() };
    assert_eq!(over.reply().0, 421);
    assert_eq!(a.cmd("QUIT").0, 221);
    wait_for_state(Duration::from_secs(10), || if r.server.connected().is_empty() { Ok(()) } else { Err(format!("{:?}", r.server.connected())) });
    let port = r.port;
    assert!(r.server.alive());
    r.server.stop();
    assert!(!r.server.alive());
    wait_for_state(Duration::from_secs(10), || if TcpStream::connect(("127.0.0.1", port)).is_err() { Ok(()) } else { Err("the control port still accepts".to_string()) });
    r.server.stop(); // twice is fine
}

#[test]
fn stopping_ends_a_session_that_is_in_the_middle_of_nothing_and_closes_the_passive_port() {
    let mut r = rig("stop", true);
    let mut a = Raw::connect(r.port);
    a.login(r.port);
    assert_eq!(a.pasv().0, 227);
    let range = r.range;
    r.server.stop();
    assert!(TcpStream::connect(("127.0.0.1", range)).is_err(), "the passive port is closed with the share");
    assert_eq!(a.cmd("NOOP").0, 0, "the session was ended");
}

#[test]
fn the_server_ends_by_itself_when_its_folder_is_gone_and_says_so_once() {
    let root = std::fs::canonicalize(crate::testdir::unique("ftps", "gone")).unwrap();
    let music = root.join("Music");
    std::fs::create_dir_all(&music).unwrap();
    let (cfg, _fp) = tls();
    let gate = Arc::new(TestGate { folder: music.clone(), writable: false, logins: AtomicUsize::new(0), audit: Arc::new(Mutex::new(Vec::new())) });
    let ended = Arc::new(AtomicUsize::new(0));
    let (m2, e2) = (music.clone(), ended.clone());
    let range = crate::testdir::free_port();
    let server = FtpsServer::start(
        TcpListener::bind("127.0.0.1:0").unwrap(),
        FtpsConfig { tls: cfg, passive: (range, range), bind: LOOP, advertise: Ipv4Addr::LOCALHOST, writable: false, max_connections: 2, login_deadline: Duration::from_secs(30), max_per_address: 100, keep_going: Some(Arc::new(move || m2.is_dir())), on_end: Some(Box::new(move || { e2.fetch_add(1, Ordering::SeqCst); })) },
        gate.clone(),
    )
    .unwrap();
    assert!(server.alive());
    std::fs::remove_dir_all(&music).unwrap();
    wait_for_state(Duration::from_secs(10), || if server.alive() { Err("still serving".to_string()) } else { Ok(()) });
    wait_for_state(Duration::from_secs(10), || if ended.load(Ordering::SeqCst) == 1 { Ok(()) } else { Err(format!("on_end ran {} times", ended.load(Ordering::SeqCst))) });
    assert!(gate.audit.lock().unwrap().iter().any(|l| l.starts_with("ftps.folder_gone")));
}

// ---------------------------------------------------------------- M2: a hostile peer before the login (security review 2026-12-09)

#[test]
fn before_the_login_no_keep_alive_or_probe_command_is_answered() {
    let r = rig("nokeepalive", true);
    let mut c = Raw::connect(r.port);
    for cmd in ["NOOP", "FEAT", "SYST", "OPTS UTF8 ON"] {
        assert_eq!(c.cmd(cmd).0, 530, "{cmd} in clear before the login");
    }
    c.upgrade(r.port);
    for cmd in ["NOOP", "FEAT", "SYST", "OPTS UTF8 ON"] {
        assert_eq!(c.cmd(cmd).0, 530, "{cmd} after TLS but before the login");
    }
    assert_eq!(c.cmd("PBSZ 0").0, 200);
    assert_eq!(c.cmd("PROT P").0, 200);
    assert_eq!(c.cmd("USER amy").0, 331);
    assert_eq!(c.cmd("PASS hunter2").0, 230);
    assert_eq!(c.cmd("NOOP").0, 200, "a person who is in may keep the line open");
    assert_eq!(c.cmd("SYST").0, 215);
    assert_eq!(c.cmd("FEAT").0, 211);
    assert_eq!(c.cmd("QUIT").0, 221);
}

#[test]
fn a_connection_that_does_not_finish_the_tls_and_the_login_in_time_is_closed() {
    // a short deadline for the test; the server's own is 30 seconds
    let r = rig_with("deadline", true, Duration::from_millis(300), 100);
    let mut c = Raw::connect(r.port);
    // say nothing: the server must hang up with 421 by itself (the read below waits for it, bounded by the socket timeout)
    let (code, text) = c.reply();
    assert!(code == 421 || code == 0, "{code} {text}");
    assert!(r.gate.audit.lock().unwrap().iter().any(|l| l.starts_with("ftps.login_timeout")), "{:?}", r.gate.audit.lock().unwrap());
    // a person who logged in in time is not cut off by the deadline
    let mut d = Raw::connect(r.port);
    d.login(r.port);
    assert_eq!(d.cmd("PWD").0, 257);
}

#[test]
fn one_address_may_hold_two_connections_and_the_third_is_refused_until_one_ends() {
    let r = rig_with("peraddr", true, Duration::from_secs(30), 2);
    let a = Raw::connect(r.port);
    let b = Raw::connect(r.port);
    let mut third = Raw { chan: Chan::Plain(open_tcp(r.port)), buf: Vec::new() };
    assert_eq!(third.reply().0, 421, "the third connection of one address");
    assert!(r.gate.audit.lock().unwrap().iter().any(|l| l.starts_with("ftps.address_limit")), "{:?}", r.gate.audit.lock().unwrap());
    drop(a);
    let again = wait_for_state(Duration::from_secs(10), || {
        let mut t = Raw { chan: Chan::Plain(open_tcp(r.port)), buf: Vec::new() };
        match t.reply().0 {
            220 => Ok(t),
            c => Err(format!("{c}")),
        }
    });
    drop(again);
    drop(b);
}

// ---------------------------------------------------------------- a real FTP program (F-SDK-9986, lane test-i)

/// `curl` is not our client: it is the usual FTP program of a person's other computer. It runs as a real process with its own
/// time limit (it cannot outlive the test) and the server is the real FTPS server on a loopback socket.
fn curl(r: &Rig, user_pass: &str, path: &str, extra: &[&str]) -> (bool, Vec<u8>, String) {
    let url = format!("ftp://127.0.0.1:{}{}", r.port, path);
    let o = std::process::Command::new("curl").args(["-sS", "-k", "--ssl-reqd", "--max-time", "30", "--user", user_pass, "--path-as-is"]).args(extra).arg(&url).output().expect("curl starts");
    (o.status.success(), o.stdout, String::from_utf8_lossy(&o.stderr).to_string())
}

#[test]
fn a_real_curl_lists_reads_uploads_and_is_kept_inside_the_one_folder() {
    let have = std::process::Command::new("curl").arg("--version").output().is_ok_and(|o| o.status.success());
    if !iyakki_testkit::require_or_skip("curl", have) {
        return;
    }
    let r = rig("curl", true);
    // the listing: names of the folder only, no hidden file, no link that leads out
    let (ok, out, err) = curl(&r, "amy:hunter2", "/", &["--list-only"]);
    assert!(ok, "curl list failed: {err}");
    let names: Vec<String> = String::from_utf8_lossy(&out).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    assert!(names.iter().any(|n| n.ends_with("song.mp3")) && names.iter().any(|n| n.ends_with("album")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("hidden") || n.contains("link_out") || n.contains("file_link")), "{names:?}");
    // a download, byte for byte
    let (ok, out, err) = curl(&r, "amy:hunter2", "/song.mp3", &[]);
    assert!(ok, "curl get failed: {err}");
    assert_eq!(out, b"la la");
    // an upload of 300 kB, byte for byte on the disk
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let src = r.home.join("curl-source.bin");
    std::fs::write(&src, &big).unwrap();
    let (ok, _, err) = curl(&r, "amy:hunter2", "/album/curl-new.bin", &["-T", src.to_str().unwrap()]);
    assert!(ok, "curl put failed: {err}");
    assert_eq!(std::fs::read(r.home.join("Music/album/curl-new.bin")).unwrap(), big);
    // the wrong password is refused and nothing is given
    let (ok, out, err) = curl(&r, "amy:wrong", "/song.mp3", &[]);
    assert!(!ok && out.is_empty(), "a wrong password must give nothing: {err}");
    // the file above the share and the one behind a link out are not reachable
    for p in ["/../top.txt", "/link_out/tax.txt", "/file_link"] {
        let (ok, out, _) = curl(&r, "amy:hunter2", p, &[]);
        let text = String::from_utf8_lossy(&out).to_string();
        assert!(!ok || (!text.contains("above the share") && !text.contains("TOP SECRET")), "{p} led out of the folder");
    }
    // a read-only share refuses curl's upload and writes nothing
    let ro = rig("curlro", false);
    let (ok, _, _) = curl(&ro, "amy:hunter2", "/refused.txt", &["-T", src.to_str().unwrap()]);
    assert!(!ok && !ro.home.join("Music/refused.txt").exists());
}
