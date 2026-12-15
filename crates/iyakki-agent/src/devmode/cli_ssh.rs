//! `iyakki dev ssh` (F-DEV-25): log in over ssh to the device this computer is paired with, with the developer key of this computer.
//! The key is the one the pairing used (`id.key`, a signing key in hex); here it is written as an OpenSSH identity file in the dev home
//! (0600, never printed) and handed to the system `ssh` with `IdentitiesOnly`, the device's own address and the account it paired as.
//! Strict host key checking stays on (`accept-new`: the first time the device's host key is remembered in a file of the dev home, a changed
//! one is refused). Whether ssh is open is not asked of a person: the port is tried, and the answer is said in words.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::cli::Args;
use super::client::{Device, Home};

/// How the system `ssh` is started: the program and its arguments; the answer is its exit code. Tests put a fake in.
pub type Launch<'a> = &'a dyn Fn(&str, &[String]) -> Result<i32, String>;

/// The OpenSSH private key file (`-----BEGIN OPENSSH PRIVATE KEY-----`, no passphrase) of an ed25519 key given by its 32-byte seed.
pub fn openssh_identity(seed: &[u8; 32], public: &[u8; 32], comment: &str) -> String {
    fn put(v: &mut Vec<u8>, part: &[u8]) {
        v.extend_from_slice(&(part.len() as u32).to_be_bytes());
        v.extend_from_slice(part);
    }
    let mut pubblob = Vec::new();
    put(&mut pubblob, b"ssh-ed25519");
    put(&mut pubblob, public);
    // the private part: two equal check numbers, the key type, the public key, seed + public (64 bytes), the comment, padding 1, 2, 3 ... to 8
    let check = u32::from_be_bytes([seed[0], seed[1], seed[2], seed[3]]);
    let mut private = Vec::new();
    private.extend_from_slice(&check.to_be_bytes());
    private.extend_from_slice(&check.to_be_bytes());
    put(&mut private, b"ssh-ed25519");
    put(&mut private, public);
    let mut pair = seed.to_vec();
    pair.extend_from_slice(public);
    put(&mut private, &pair);
    put(&mut private, comment.as_bytes());
    let mut pad = 1u8;
    while private.len() % 8 != 0 {
        private.push(pad);
        pad += 1;
    }
    let mut raw = b"openssh-key-v1\0".to_vec();
    put(&mut raw, b"none");
    put(&mut raw, b"none");
    put(&mut raw, b"");
    raw.extend_from_slice(&1u32.to_be_bytes());
    put(&mut raw, &pubblob);
    put(&mut raw, &private);
    let b = super::devssh::b64(&raw);
    let mut out = String::from("-----BEGIN OPENSSH PRIVATE KEY-----\n");
    for chunk in b.as_bytes().chunks(70) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str("-----END OPENSSH PRIVATE KEY-----\n");
    out
}

/// Where `iyakki dev ssh` tries to log in: the address (a saved name's last address when there is one), the account.
pub fn target(d: &Device) -> (String, String) {
    (if d.addr.is_empty() { d.host.clone() } else { d.addr.clone() }, d.account.clone())
}

/// Returns `Some(result)` when `cmd` is `ssh`.
pub(super) fn run(cmd: &str, args: &Args, home: &Home, launch: Launch, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    if cmd != "ssh" {
        return None;
    }
    Some(login(args, home, launch, out))
}

fn login(args: &Args, home: &Home, launch: Launch, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let d = home.device(args.get("--device"))?;
    let (host, account) = target(&d);
    if account.is_empty() || account == "root" || !account.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.') {
        return Err("this pairing has no account to log in as (ssh is never opened for root): pair again with `iyakki dev pair`".into());
    }
    let port: u16 = match args.get("--ssh-port") {
        Some(p) => p.parse().map_err(|_| "--ssh-port is a port number".to_string())?,
        None => 22,
    };
    if !probe(&host, port, Duration::from_secs(3)) {
        return Err(format!("ssh is not open on {host}: it is open only while developer mode is on and this computer is paired with the OS DEV preset (Settings, Developer mode, or the chat tool devmode_pairing_ssh_status on the device)"));
    }
    let key = home.key()?;
    let identity = home.dir().join("id_ssh");
    super::write_private(&identity, openssh_identity(&key.to_bytes(), &key.verifying_key().to_bytes(), "iyakki-dev").as_bytes())?;
    let known = home.dir().join("ssh_known_hosts");
    let a: Vec<String> = [
        "-i".to_string(),
        identity.display().to_string(),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
        "-o".into(),
        "StrictHostKeyChecking=accept-new".into(),
        "-o".into(),
        format!("UserKnownHostsFile={}", known.display()),
        "-p".into(),
        port.to_string(),
        format!("{account}@{host}"),
    ]
    .into_iter()
    .chain(args.after.iter().cloned())
    .collect();
    out(&format!("ssh {account}@{host} (developer key of this computer, host key remembered in {})", known.display()));
    match launch("ssh", &a)? {
        0 => Ok(()),
        n => Err(format!("ssh ended with exit code {n}")),
    }
}

/// Whether something answers on `host:port` within `wait`.
pub(super) fn probe(host: &str, port: u16, wait: Duration) -> bool {
    let Ok(mut it) = (host, port).to_socket_addrs() else { return false };
    it.any(|a: SocketAddr| TcpStream::connect_timeout(&a, wait).is_ok())
}

/// The real launch: the system `ssh`, standard input and output left to it.
pub(super) fn system_ssh(prog: &str, a: &[String]) -> Result<i32, String> {
    let st = std::process::Command::new(prog).args(a).status().map_err(|e| format!("no ssh program on this computer ({e})"))?;
    Ok(st.code().unwrap_or(1))
}
