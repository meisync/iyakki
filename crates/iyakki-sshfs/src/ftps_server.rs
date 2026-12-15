//! F-SDK-9986: the in-house explicit FTPS server of ONE shared folder (the per-folder Share switch, F-SDK-2466 and F-SDK-9966). WHAT: [`FtpsServer`] serves a folder over FTP with TLS ("explicit FTPS": the
//! client starts in clear, sends `AUTH TLS`, and everything after, login, listings and file data, is encrypted). WHY: file managers, cameras and old backup tools speak FTP and not SFTP; plain FTP sends the
//! password in clear, so only the encrypted kind is offered (owner decision D-SDK-9986). HOW: one listener, one thread per connection (a few at most), a passive port range given by the caller (the caller
//! opens it in the firewall only while the share runs; each data port is bound only while a transfer waits for it and closed after). The folder jail is the one of the SFTP share ([`crate::sftp_fs::Jail`] made
//! by `folder_jail`): `..`, absolute paths, links that lead out and hidden names cannot reach anything outside the folder, and a read only share changes nothing. Before `AUTH TLS` no login, no listing and no file
//! command is taken; data connections must be encrypted (`PROT P`) and must come from the address of the control connection; active mode (`PORT`, `EPRT`) is refused so the server can never be made to connect
//! out; only local network peers are served (the caller's firewall says the same). The password is checked by the caller's [`FtpGate`] (the person's own sign-in with its throttle); this file keeps no secret.
//! HOW to remove: delete this file, `ftps_tests.rs` and their `mod` lines in `lib.rs`.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::sftp_fs::{FsErr, Jail};
use crate::sftp_proto::{Attrs, OPEN_APPEND, OPEN_CREAT, OPEN_READ, OPEN_TRUNC, OPEN_WRITE};

/// The longest command line taken (a longer one ends the connection).
const MAX_LINE: usize = 4096;
/// A connection that sends nothing for this long is closed.
const IDLE: Duration = Duration::from_secs(300);
/// How long a transfer waits for the client to open its data connection, and for the TLS handshake.
const DATA_WAIT: Duration = Duration::from_secs(15);
/// Wrong passwords on one connection before it is closed.
const MAX_FAILS: u32 = 3;

/// What the caller decides: who may log in (the person's own sign-in) and what they see (the jail of the one folder).
pub trait FtpGate: Send + Sync {
    /// Check the password and give the jail of the shared folder, or `None` (wrong password, another account, throttled).
    fn login(&self, user: &str, password: &str, peer: IpAddr) -> Option<Jail>;
    /// An audit line by names: `event` and `detail` never hold a password.
    fn audit(&self, event: &str, detail: &str);
    /// Asked about once a second: true ends the server by itself (too many wrong passwords). Default: never.
    fn stop_wanted(&self) -> bool {
        false
    }
}

pub struct FtpsConfig {
    pub tls: Arc<rustls::ServerConfig>,
    /// The ports data connections may use, first and last (both included).
    pub passive: (u16, u16),
    /// The address the data ports are bound on.
    pub bind: IpAddr,
    /// The address named in the answer to PASV.
    pub advertise: Ipv4Addr,
    /// False: every command that changes a file is refused in words (the jail refuses them too).
    pub writable: bool,
    pub max_connections: usize,
    /// How long a connection has to finish TLS and the login (30 seconds in the real server); a longer one is closed with 421 (M2).
    pub login_deadline: Duration,
    /// Connections one address may hold at once (2 in the real server); the next gets 421 (M2).
    pub max_per_address: usize,
    /// Asked about once a second: false (the shared folder or its drive is gone) ends the server by itself.
    pub keep_going: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// Called once when the server has stopped, however it stopped (the caller closes its firewall ports there).
    pub on_end: Option<Box<dyn Fn() + Send + Sync>>,
}

struct Shared {
    cfg: FtpsConfig,
    gate: Arc<dyn FtpGate>,
    stop: AtomicBool,
    people: Mutex<Vec<(u64, String)>>,
    next: AtomicU64,
    conns: AtomicUsize,
    per_address: Mutex<std::collections::HashMap<IpAddr, usize>>,
}

pub struct FtpsServer {
    shared: Arc<Shared>,
    port: u16,
    alive: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    sessions: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FtpsServer {
    /// Serve on `listener` (bound by the caller). Returns at once; the server runs until [`FtpsServer::stop`] or drop.
    pub fn start(listener: TcpListener, cfg: FtpsConfig, gate: Arc<dyn FtpGate>) -> Result<FtpsServer, String> {
        if cfg.passive.0 == 0 || cfg.passive.0 > cfg.passive.1 {
            return Err("the passive port range is not valid".into());
        }
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared { cfg, gate, stop: AtomicBool::new(false), people: Mutex::new(Vec::new()), next: AtomicU64::new(0), conns: AtomicUsize::new(0), per_address: Mutex::new(std::collections::HashMap::new()) });
        let alive = Arc::new(AtomicBool::new(true));
        let sessions: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let (sh, al, se) = (shared.clone(), alive.clone(), sessions.clone());
        let accept = std::thread::spawn(move || {
            accept_loop(listener, &sh, &se);
            al.store(false, Ordering::SeqCst);
            if let Some(f) = &sh.cfg.on_end {
                f();
            }
        });
        Ok(FtpsServer { shared, port, alive, accept: Some(accept), sessions })
    }

    /// The control port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Who is logged in now, as `account from address`.
    pub fn connected(&self) -> Vec<String> {
        lk(&self.shared.people).iter().map(|(_, w)| w.clone()).collect()
    }

    /// False once the server has stopped.
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Stop serving: the control port and every passive port are closed and every connection ended. Safe to call twice.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        let all: Vec<JoinHandle<()>> = std::mem::take(&mut *lk(&self.sessions));
        for t in all {
            let _ = t.join();
        }
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for FtpsServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, sh: &Arc<Shared>, sessions: &Arc<Mutex<Vec<JoinHandle<()>>>>) {
    let mut last_look = Instant::now();
    while !sh.stop.load(Ordering::SeqCst) {
        if last_look.elapsed() >= Duration::from_secs(1) {
            last_look = Instant::now();
            if sh.gate.stop_wanted() {
                sh.gate.audit("ftps.share_stopped", "too many wrong passwords; the server stops");
                sh.stop.store(true, Ordering::SeqCst);
                break;
            }
            if sh.cfg.keep_going.as_ref().is_some_and(|f| !f()) {
                sh.gate.audit("ftps.folder_gone", "the shared folder is gone; the server stops");
                sh.stop.store(true, Ordering::SeqCst);
                break;
            }
        }
        match listener.accept() {
            Ok((mut s, peer)) => {
                let _ = s.set_nonblocking(false);
                if !crate::ssh_server::is_local_peer(peer.ip()) {
                    sh.gate.audit("ftps.refused_address", &peer.ip().to_string());
                    continue;
                }
                if sh.conns.load(Ordering::SeqCst) >= sh.cfg.max_connections {
                    sh.gate.audit("ftps.connection_limit", &peer.ip().to_string());
                    let _ = s.write_all(b"421 Too many connections on this share.\r\n");
                    continue;
                }
                {
                    let mut per = lk(&sh.per_address);
                    let n = per.entry(peer.ip()).or_insert(0);
                    if *n >= sh.cfg.max_per_address {
                        drop(per);
                        sh.gate.audit("ftps.address_limit", &peer.ip().to_string());
                        let _ = s.write_all(b"421 Too many connections from your address.\r\n");
                        continue;
                    }
                    *n += 1;
                }
                sh.conns.fetch_add(1, Ordering::SeqCst);
                let (sh2, id) = (sh.clone(), sh.next.fetch_add(1, Ordering::SeqCst));
                let t = std::thread::spawn(move || {
                    let mut sess = Session::new(sh2, s, peer, id);
                    sess.run();
                });
                let mut g = lk(sessions);
                g.retain(|h| !h.is_finished());
                g.push(t);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

// ---------------------------------------------------------------- channels

enum Chan {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::server::ServerConnection, TcpStream>>),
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

fn timed_out(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

/// Run the TLS handshake on `tcp` (read timeout short, so the stop flag is looked at) within [`DATA_WAIT`].
fn tls_accept(cfg: &Arc<rustls::ServerConfig>, mut tcp: TcpStream, stop: &AtomicBool) -> Result<Chan, String> {
    let mut conn = rustls::server::ServerConnection::new(cfg.clone()).map_err(|e| format!("TLS: {e}"))?;
    let deadline = Instant::now() + DATA_WAIT;
    while conn.is_handshaking() {
        if stop.load(Ordering::SeqCst) || Instant::now() > deadline {
            return Err("the TLS handshake did not finish".into());
        }
        match conn.complete_io(&mut tcp) {
            Ok(_) => {}
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(format!("the TLS handshake failed ({})", e.kind())),
        }
    }
    Ok(Chan::Tls(Box::new(rustls::StreamOwned::new(conn, tcp))))
}

/// Close a data channel the polite way (TLS close notice, then the socket).
fn close_data(mut d: Chan) {
    if let Chan::Tls(s) = &mut d {
        s.conn.send_close_notify();
        let _ = s.flush();
        let _ = s.sock.shutdown(std::net::Shutdown::Both);
    }
}

// ---------------------------------------------------------------- one connection

enum Flow {
    Go,
    Quit,
}

struct Session {
    sh: Arc<Shared>,
    ctl: Chan,
    buf: Vec<u8>,
    peer: SocketAddr,
    id: u64,
    secured: bool,
    prot_p: bool,
    pending_user: Option<String>,
    user: String,
    jail: Option<Jail>,
    cwd: String,
    rename_from: Option<String>,
    rest: u64,
    pasv: Option<TcpListener>,
    fails: u32,
    born: Instant,
}

impl Drop for Session {
    fn drop(&mut self) {
        lk(&self.sh.people).retain(|(i, _)| *i != self.id);
        self.sh.conns.fetch_sub(1, Ordering::SeqCst);
        let mut per = lk(&self.sh.per_address);
        if let Some(n) = per.get_mut(&self.peer.ip()) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                per.remove(&self.peer.ip());
            }
        }
    }
}

/// `v` made absolute against `cwd` and cleaned: `.` and empty parts dropped, `..` pops a part and never goes above `/`.
fn normalize(cwd: &str, v: &str) -> String {
    let joined = if v.starts_with('/') { v.to_string() } else { format!("{cwd}/{v}") };
    let mut out: Vec<&str> = Vec::new();
    for p in joined.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            n => out.push(n),
        }
    }
    format!("/{}", out.join("/"))
}

fn fs_words(e: &FsErr) -> String {
    match e {
        FsErr::NotFound => "550 No such file or folder.".into(),
        FsErr::Denied => "550 Not allowed.".into(),
        other => format!("550 {}.", other.text().trim_end_matches('.')),
    }
}

const IS_DIR: u32 = 0o040_000;
const KIND_MASK: u32 = 0o170_000;

impl Session {
    fn new(sh: Arc<Shared>, tcp: TcpStream, peer: SocketAddr, id: u64) -> Session {
        let _ = tcp.set_read_timeout(Some(Duration::from_millis(200)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(30)));
        let _ = tcp.set_nodelay(true);
        Session { sh, ctl: Chan::Plain(tcp), buf: Vec::new(), peer, id, secured: false, prot_p: false, pending_user: None, user: String::new(), jail: None, cwd: "/".into(), rename_from: None, rest: 0, pasv: None, fails: 0, born: Instant::now() }
    }

    fn stopped(&self) -> bool {
        self.sh.stop.load(Ordering::SeqCst)
    }

    fn say(&mut self, text: &str) -> bool {
        let line = format!("{text}\r\n");
        send(&mut self.ctl, line.as_bytes(), &self.sh.stop).is_ok()
    }

    /// The next command line, or `None` when the connection ends (closed, too long, idle, the server stopping).
    fn next_line(&mut self) -> Option<String> {
        let mut last = Instant::now();
        loop {
            if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return Some(String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string());
            }
            if self.buf.len() > MAX_LINE {
                self.say("500 That command is too long.");
                return None;
            }
            if self.stopped() {
                return None;
            }
            if last.elapsed() > IDLE {
                self.say("421 No command for too long: goodbye.");
                return None;
            }
            if self.jail.is_none() && self.born.elapsed() > self.sh.cfg.login_deadline {
                self.sh.gate.audit("ftps.login_timeout", &format!("from {}", self.peer.ip()));
                self.say("421 The login was not finished in time: goodbye.");
                return None;
            }
            let mut chunk = [0u8; 1024];
            match self.ctl.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    last = Instant::now();
                }
                Err(e) if timed_out(&e) => {}
                Err(_) => return None,
            }
        }
    }

    fn run(&mut self) {
        if !self.say("220 IYAKKI folder share. Use AUTH TLS: nothing is sent in clear.") {
            return;
        }
        while let Some(line) = self.next_line() {
            let (cmd, arg) = match line.split_once(' ') {
                Some((c, a)) => (c.to_ascii_uppercase(), a.to_string()),
                None => (line.to_ascii_uppercase(), String::new()),
            };
            if cmd.is_empty() {
                continue;
            }
            if arg.contains('\0') {
                if !self.say("501 That name is not valid.") {
                    return;
                }
                continue;
            }
            if let Flow::Quit = self.dispatch(&cmd, &arg) {
                return;
            }
        }
    }

    fn audit(&self, event: &str, detail: &str) {
        self.sh.gate.audit(event, &format!("{detail} by {}@{}", self.user, self.peer.ip()));
    }

    fn dispatch(&mut self, cmd: &str, arg: &str) -> Flow {
        // always allowed
        if self.jail.is_none() && matches!(cmd, "NOOP" | "FEAT" | "SYST" | "OPTS") {
            // M2: nothing before the login keeps a line open or tells a stranger about the server
            return self.reply("530 Log in first.");
        }
        match cmd {
            "QUIT" => {
                self.say("221 Goodbye.");
                return Flow::Quit;
            }
            "NOOP" => return self.reply("200 Still here."),
            "FEAT" => return self.reply("211-Features:\r\n AUTH TLS\r\n PBSZ\r\n PROT\r\n UTF8\r\n MLST type*;size*;modify*;\r\n SIZE\r\n MDTM\r\n REST STREAM\r\n EPSV\r\n211 End"),
            "OPTS" => return self.reply(if arg.eq_ignore_ascii_case("UTF8 ON") || arg.to_ascii_uppercase().starts_with("MLST") { "200 Done." } else { "501 Not an option here." }),
            "SYST" => return self.reply("215 UNIX Type: L8"),
            "AUTH" => return self.auth(arg),
            _ => {}
        }
        if !self.secured {
            return self.reply("530 Use AUTH TLS first: nothing is accepted in clear.");
        }
        match cmd {
            "PBSZ" => return self.reply("200 PBSZ=0"),
            "PROT" => return self.prot(arg),
            "USER" => {
                self.pending_user = Some(arg.to_string());
                return self.reply("331 Password please.");
            }
            "PASS" => return self.pass(arg),
            _ => {}
        }
        if self.jail.is_none() {
            return self.reply("530 Log in first.");
        }
        match cmd {
            "TYPE" | "MODE" | "STRU" => self.reply("200 Done."),
            "PWD" | "XPWD" => {
                let q = self.cwd.replace('"', "\"\"");
                self.reply(&format!("257 \"{q}\" is the current folder."))
            }
            "CWD" | "XCWD" => self.cwd_to(arg),
            "CDUP" | "XCUP" => self.cwd_to(".."),
            "PASV" => self.pasv_cmd(false),
            "EPSV" => self.pasv_cmd(true),
            "PORT" | "EPRT" => self.reply("502 Active mode is not offered: use passive mode."),
            "LIST" | "NLST" | "MLSD" => self.listing(cmd, arg),
            "RETR" => self.retr(arg),
            "STOR" | "APPE" => self.stor(cmd == "APPE", arg),
            "REST" => match arg.trim().parse::<u64>() {
                Ok(n) => {
                    self.rest = n;
                    self.reply("350 Restarting at that place.")
                }
                Err(_) => self.reply("501 A number is needed."),
            },
            "SIZE" => self.size(arg),
            "MDTM" => self.mdtm(arg),
            "DELE" | "RMD" | "XRMD" | "MKD" | "XMKD" | "RNFR" | "RNTO" => self.change(cmd, arg),
            "ABOR" | "STAT" | "SITE" | "ALLO" | "ACCT" | "SMNT" | "REIN" | "STOU" => self.reply("502 Not available on a folder share."),
            _ => self.reply("500 Unknown command."),
        }
    }

    fn reply(&mut self, text: &str) -> Flow {
        if self.say(text) { Flow::Go } else { Flow::Quit }
    }

    fn auth(&mut self, arg: &str) -> Flow {
        if self.secured {
            return self.reply("503 Already secured.");
        }
        if !arg.eq_ignore_ascii_case("TLS") {
            return self.reply("504 Only AUTH TLS is offered.");
        }
        // anything the client sent after AUTH before our answer would be read as part of the encrypted stream: refuse it
        if !self.buf.is_empty() {
            return Flow::Quit;
        }
        if !self.say("234 Starting TLS.") {
            return Flow::Quit;
        }
        let Chan::Plain(tcp) = &self.ctl else { return Flow::Quit };
        let Ok(copy) = tcp.try_clone() else { return Flow::Quit };
        match tls_accept(&self.sh.cfg.tls, copy, &self.sh.stop) {
            Ok(c) => {
                self.ctl = c;
                self.secured = true;
                Flow::Go
            }
            Err(e) => {
                self.sh.gate.audit("ftps.tls_failed", &format!("{e} from {}", self.peer.ip()));
                Flow::Quit
            }
        }
    }

    fn prot(&mut self, arg: &str) -> Flow {
        match arg.to_ascii_uppercase().as_str() {
            "P" => {
                self.prot_p = true;
                self.reply("200 File data will be encrypted.")
            }
            "C" | "S" | "E" => self.reply("534 File data must be encrypted: use PROT P."),
            _ => self.reply("504 Not a level."),
        }
    }

    fn pass(&mut self, password: &str) -> Flow {
        let Some(user) = self.pending_user.take() else { return self.reply("503 Say USER first.") };
        match self.sh.gate.login(&user, password, self.peer.ip()) {
            Some(jail) => {
                self.jail = Some(jail);
                self.user = user.clone();
                lk(&self.sh.people).push((self.id, format!("{user} from {}", self.peer.ip())));
                self.sh.gate.audit("ftps.login", &format!("{user} from {}", self.peer.ip()));
                self.reply("230 Logged in.")
            }
            None => {
                self.fails += 1;
                self.sh.gate.audit("ftps.login_failed", &format!("{user} from {}", self.peer.ip()));
                if self.fails >= MAX_FAILS {
                    self.say("421 Too many wrong passwords: goodbye.");
                    return Flow::Quit;
                }
                self.reply("530 Login incorrect.")
            }
        }
    }

    fn jail(&self) -> &Jail {
        self.jail.as_ref().expect("checked by the caller")
    }

    fn abs(&self, arg: &str) -> String {
        normalize(&self.cwd, arg)
    }

    fn cwd_to(&mut self, arg: &str) -> Flow {
        let p = self.abs(arg);
        match self.jail().stat(&p, true) {
            Ok(a) if a.perms.is_some_and(|m| m & KIND_MASK == IS_DIR) => {
                self.cwd = p;
                self.reply("250 Folder changed.")
            }
            Ok(_) => self.reply("550 Not a folder."),
            Err(e) => self.reply(&fs_words(&e)),
        }
    }

    fn pasv_cmd(&mut self, extended: bool) -> Flow {
        self.pasv = None;
        let (lo, hi) = self.sh.cfg.passive;
        let mut bound = None;
        for p in lo..=hi {
            if let Ok(l) = TcpListener::bind((self.sh.cfg.bind, p)) {
                bound = Some((l, p));
                break;
            }
        }
        let Some((l, port)) = bound else { return self.reply("425 No data port is free right now: try again.") };
        if l.set_nonblocking(true).is_err() {
            return self.reply("425 Could not open a data port.");
        }
        self.pasv = Some(l);
        if extended {
            self.reply(&format!("229 Entering Extended Passive Mode (|||{port}|)"))
        } else {
            let o = self.sh.cfg.advertise.octets();
            self.reply(&format!("227 Entering Passive Mode ({},{},{},{},{},{})", o[0], o[1], o[2], o[3], port / 256, port % 256))
        }
    }

    /// Wait for the client's data connection on the passive port (taken: the port is closed afterwards), from the control connection's address only, and secure it.
    fn open_data(&mut self) -> Result<Chan, ()> {
        let l = self.pasv.take().ok_or(())?;
        let deadline = Instant::now() + DATA_WAIT;
        loop {
            if self.stopped() || Instant::now() > deadline {
                return Err(());
            }
            match l.accept() {
                Ok((s, from)) => {
                    if from.ip() != self.peer.ip() {
                        self.sh.gate.audit("ftps.data_refused", &from.ip().to_string());
                        continue;
                    }
                    drop(l);
                    s.set_nonblocking(false).map_err(|_| ())?;
                    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
                    let _ = s.set_nodelay(true);
                    return tls_accept(&self.sh.cfg.tls, s, &self.sh.stop).map_err(|_| ());
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => return Err(()),
            }
        }
    }

    /// The checks every transfer shares: encrypted data and a passive port asked for.
    fn ready_for_data(&mut self) -> bool {
        if !self.prot_p {
            self.say("522 File data must be encrypted: send PBSZ 0 and PROT P first.");
            return false;
        }
        if self.pasv.is_none() {
            self.say("425 Use PASV or EPSV first.");
            return false;
        }
        true
    }

    fn listing(&mut self, cmd: &str, arg: &str) -> Flow {
        let arg = if arg.starts_with('-') { "" } else { arg };
        if !self.ready_for_data() {
            return Flow::Go;
        }
        let p = if arg.is_empty() { self.cwd.clone() } else { self.abs(arg) };
        let entries = match self.jail().list(&p) {
            Ok(e) => e,
            Err(e) => return self.reply(&fs_words(&e)),
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut text = String::new();
        for (name, _, a) in &entries {
            if name.contains(['\r', '\n']) {
                continue;
            }
            let mtime = a.times.map_or(0, |t| i64::from(t.1));
            let is_dir = a.perms.is_some_and(|m| m & KIND_MASK == IS_DIR);
            match cmd {
                "NLST" => text.push_str(&format!("{name}\r\n")),
                "MLSD" => text.push_str(&format!("type={};size={};modify={}; {name}\r\n", if is_dir { "dir" } else { "file" }, a.size.unwrap_or(0), mdtm(mtime))),
                _ => text.push_str(&format!("{} 1 ftp ftp {:>12} {} {name}\r\n", mode_string(a.perms.unwrap_or(0)), a.size.unwrap_or(0), list_date(mtime, now))),
            }
        }
        if !self.say("150 Here is the listing.") {
            return Flow::Quit;
        }
        let Ok(mut d) = self.open_data() else { return self.reply("425 Could not open the data connection.") };
        let ok = send(&mut d, text.as_bytes(), &self.sh.stop).is_ok();
        close_data(d);
        self.reply(if ok { "226 Listing sent." } else { "426 The listing was cut." })
    }

    fn retr(&mut self, arg: &str) -> Flow {
        if !self.ready_for_data() {
            return Flow::Go;
        }
        let p = self.abs(arg);
        let file = match self.jail().open(&p, OPEN_READ, &Attrs::default()) {
            Ok((f, _)) => f,
            Err(e) => return self.reply(&fs_words(&e)),
        };
        let mut off = std::mem::take(&mut self.rest);
        if !self.say("150 Sending the file.") {
            return Flow::Quit;
        }
        let Ok(mut d) = self.open_data() else { return self.reply("425 Could not open the data connection.") };
        let mut chunk = vec![0u8; 64 * 1024];
        let mut ok = true;
        loop {
            if self.stopped() {
                ok = false;
                break;
            }
            match file.read_at(&mut chunk, off) {
                Ok(0) => break,
                Ok(n) => {
                    if send(&mut d, &chunk[..n], &self.sh.stop).is_err() {
                        ok = false;
                        break;
                    }
                    off += n as u64;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        close_data(d);
        self.audit("ftps.retr", &p);
        self.reply(if ok { "226 Transfer complete." } else { "426 The transfer was cut." })
    }

    fn need_write(&mut self) -> bool {
        if self.sh.cfg.writable {
            return true;
        }
        self.say("550 This share is read only: nobody can change files.");
        false
    }

    fn stor(&mut self, append: bool, arg: &str) -> Flow {
        if !self.need_write() || !self.ready_for_data() {
            return Flow::Go;
        }
        let p = self.abs(arg);
        let rest = std::mem::take(&mut self.rest);
        let flags = if append {
            OPEN_APPEND | OPEN_CREAT
        } else if rest > 0 {
            OPEN_WRITE | OPEN_CREAT
        } else {
            OPEN_WRITE | OPEN_CREAT | OPEN_TRUNC
        };
        let file: File = match self.jail().open(&p, flags, &Attrs::default()) {
            Ok((f, _)) => f,
            Err(e) => return self.reply(&fs_words(&e)),
        };
        if !self.say("150 Ready for the file.") {
            return Flow::Quit;
        }
        let Ok(mut d) = self.open_data() else { return self.reply("425 Could not open the data connection.") };
        let mut off = rest;
        let mut chunk = vec![0u8; 64 * 1024];
        let mut last = Instant::now();
        let mut ok = true;
        loop {
            if self.stopped() || last.elapsed() > IDLE {
                ok = false;
                break;
            }
            match d.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    last = Instant::now();
                    let w = if append { (&file).write_all(&chunk[..n]) } else { file.write_all_at(&chunk[..n], off) };
                    if w.is_err() {
                        ok = false;
                        break;
                    }
                    off += n as u64;
                }
                Err(e) if timed_out(&e) => {}
                // the client went away without the TLS close notice: the file may be short, so say so
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        close_data(d);
        self.audit(if append { "ftps.appe" } else { "ftps.stor" }, &p);
        self.reply(if ok { "226 Transfer complete." } else { "426 The transfer was cut." })
    }

    fn size(&mut self, arg: &str) -> Flow {
        let p = self.abs(arg);
        match self.jail().stat(&p, true) {
            Ok(a) if a.perms.is_some_and(|m| m & KIND_MASK == IS_DIR) => self.reply("550 That is a folder."),
            Ok(a) => self.reply(&format!("213 {}", a.size.unwrap_or(0))),
            Err(e) => self.reply(&fs_words(&e)),
        }
    }

    fn mdtm(&mut self, arg: &str) -> Flow {
        let p = self.abs(arg);
        match self.jail().stat(&p, true) {
            Ok(a) => self.reply(&format!("213 {}", mdtm(a.times.map_or(0, |t| i64::from(t.1))))),
            Err(e) => self.reply(&fs_words(&e)),
        }
    }

    fn change(&mut self, cmd: &str, arg: &str) -> Flow {
        if !self.need_write() {
            return Flow::Go;
        }
        let p = self.abs(arg);
        let r: Result<String, FsErr> = match cmd {
            "DELE" => self.jail().remove(&p).map(|_| "250 Deleted.".into()),
            "RMD" | "XRMD" => self.jail().rmdir(&p).map(|_| "250 Folder removed.".into()),
            "MKD" | "XMKD" => self.jail().mkdir(&p, &Attrs::default()).map(|v| format!("257 \"{}\" created.", v.replace('"', "\"\""))),
            "RNFR" => match self.jail().find_link(&p) {
                Ok(f) if !f.is_root => {
                    self.rename_from = Some(p.clone());
                    Ok("350 Now say RNTO.".into())
                }
                Ok(_) => Err(FsErr::Denied),
                Err(e) => Err(e),
            },
            _ => match self.rename_from.take() {
                Some(from) => self.jail().rename(&from, &p).map(|_| "250 Renamed.".into()),
                None => return self.reply("503 Say RNFR first."),
            },
        };
        match r {
            Ok(t) => {
                if cmd != "RNFR" {
                    self.audit(&format!("ftps.{}", cmd.to_ascii_lowercase()), &p);
                }
                self.reply(&t)
            }
            Err(e) => self.reply(&fs_words(&e)),
        }
    }
}

/// Write all of `data`, riding out short timeouts, until `stop`.
fn send(c: &mut Chan, data: &[u8], stop: &AtomicBool) -> std::io::Result<()> {
    let mut at = 0;
    let deadline = Instant::now() + Duration::from_secs(120);
    while at < data.len() {
        if stop.load(Ordering::SeqCst) || Instant::now() > deadline {
            return Err(std::io::Error::new(ErrorKind::TimedOut, "stopped"));
        }
        match c.write(&data[at..]) {
            Ok(0) => return Err(std::io::Error::new(ErrorKind::WriteZero, "closed")),
            Ok(n) => at += n,
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(e),
        }
    }
    loop {
        match c.flush() {
            Ok(()) => return Ok(()),
            Err(e) if timed_out(&e) && !stop.load(Ordering::SeqCst) => {}
            Err(e) => return Err(e),
        }
    }
}

// ---------------------------------------------------------------- dates and modes

/// (year, month 1-12, day 1-31) of a day count since 1970-01-01.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYYMMDDHHMMSS` (UTC), as MLSD and MDTM say it.
fn mdtm(t: i64) -> String {
    let (y, m, d) = civil(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}{m:02}{d:02}{:02}{:02}{:02}", s / 3600, s % 3600 / 60, s % 60)
}

fn list_date(t: i64, now: i64) -> String {
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = civil(t.div_euclid(86_400));
    let mon = MON[(m as usize - 1).min(11)];
    if (now - t).abs() < 180 * 86_400 {
        let s = t.rem_euclid(86_400);
        format!("{mon} {d:>2} {:02}:{:02}", s / 3600, s % 3600 / 60)
    } else {
        format!("{mon} {d:>2}  {y:04}")
    }
}

fn mode_string(m: u32) -> String {
    let kind = match m & KIND_MASK {
        IS_DIR => 'd',
        0o120_000 => 'l',
        _ => '-',
    };
    let mut s = String::from(kind);
    for (bit, c) in [(0o400, 'r'), (0o200, 'w'), (0o100, 'x'), (0o040, 'r'), (0o020, 'w'), (0o010, 'x'), (0o004, 'r'), (0o002, 'w'), (0o001, 'x')] {
        s.push(if m & bit != 0 { c } else { '-' });
    }
    s
}
