//! Google Drive sign-in, the OAuth part (F-SDK-9910): Authorization Code with PKCE (RFC 7636, S256) against a LOOPBACK redirect (RFC 8252): `http://127.0.0.1:PORT/callback`. WHY this flow:
//! Google's device flow cannot carry the Drive scopes, and a Desktop-app client has no safe place for a secret anyway, so PKCE and a one-use listener are what protects the code. WHAT is here:
//! the PKCE pair, the random `state`, the address of Google's consent page, the form encoding of a token request, and [`Loopback`]: a listener on 127.0.0.1 that exists ONLY for one sign-in.
//! It answers a callback whose `state` is not the one issued with 400 (and keeps waiting), takes the first callback with the right state (a code or an `error`), answers a short page, and
//! closes. It gives up after its time to live. Nothing here touches the network beyond that listener, a token, or the vault: the exchange and the storage are in `gdrive.rs`.
//! HOW to remove: delete this file, `gdrive.rs` and their `pub mod` lines in `lib.rs`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 with the URL-safe alphabet and no padding (RFC 4648, section 5), as PKCE writes it.
pub fn b64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 3);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..=c.len() {
            out.push(URL_SAFE[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// `BASE64URL(SHA256(verifier))`.
pub fn pkce_challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// A fresh verifier (64 characters from 48 random bytes) and its challenge.
pub fn pkce() -> Pkce {
    let verifier = random_token(48);
    let challenge = pkce_challenge(&verifier);
    Pkce { verifier, challenge }
}

/// `n` random bytes written URL-safe (a `state`, a call id, a verifier). The bytes come from the system; when the system gives none the result is empty and the caller refuses to go on.
pub fn random_token(n: usize) -> String {
    let mut b = vec![0u8; n];
    if iyakki_sec::random_fill(&mut b).is_err() {
        return String::new();
    }
    b64url(&b)
}

/// Percent-encode a query or form value (RFC 3986 unreserved characters stay).
pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if b.get(i + 1).is_some_and(u8::is_ascii_hexdigit) && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit) => {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?'));
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `a=1&b=2` with every value encoded.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// The address of Google's own consent page for this sign-in. `prompt=consent` and `access_type=offline` make Google hand out a refresh token.
pub fn auth_url(auth: &str, client_id: &str, redirect: &str, challenge: &str, state: &str, scope: &str) -> String {
    let q = form(&[
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", scope),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    format!("{auth}?{q}")
}

/// A listener on the loopback address that lives for one sign-in. The core chooses the port (the system picks a free one).
pub struct Loopback {
    pub port: u16,
    rx: Mutex<Receiver<Result<String, String>>>,
    stop: Arc<AtomicBool>,
}

impl Loopback {
    /// `None` while nothing came; then the code (`Ok`) or a sentence (`Err`) exactly once.
    pub fn poll(&self) -> Option<Result<String, String>> {
        match self.rx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The sign-in ended before Google answered. Connect Google Drive again.".into())),
        }
    }

    /// Close the listener now (the person said no on the card, or closed it).
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Start the listener for the sign-in whose `state` is given. It stops at the first callback with that state, at `cancel`, at drop, or after `ttl`.
pub fn start_loopback(state: &str, ttl: Duration) -> Result<Arc<Loopback>, String> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("The sign-in could not listen on this computer: {e}"))?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (state, stop2) = (state.to_string(), stop.clone());
    std::thread::spawn(move || {
        let t0 = Instant::now();
        while !stop2.load(Ordering::SeqCst) {
            if t0.elapsed() > ttl {
                let _ = tx.send(Err("The sign-in took too long and was closed. Connect Google Drive again.".into()));
                return;
            }
            match l.accept() {
                Ok((s, _)) => {
                    if let Some(r) = handle(s, &state) {
                        // the port is closed BEFORE the answer is announced: the sign-in is one use
                        drop(l);
                        let _ = tx.send(r);
                        return;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    });
    Ok(Arc::new(Loopback { port, rx: Mutex::new(rx), stop }))
}

fn reply(mut s: TcpStream, status: &str, body: &str) {
    let page = format!("<!doctype html><meta charset=utf-8><title>IYAKKI</title><body style=\"font-family:sans-serif;margin:3em\"><p>{body}</p>");
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{page}", page.len());
}

/// One connection: `Some(result)` ends the sign-in; `None` (a wrong path or state) keeps waiting.
fn handle(mut s: TcpStream, state: &str) -> Option<Result<String, String>> {
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 4096];
    let mut n = 0;
    while n < buf.len() {
        match s.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
    let line = head.lines().next().unwrap_or("");
    let mut it = line.split(' ');
    let (method, target) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method != "GET" || path != "/callback" {
        reply(s, "404 Not Found", "Nothing here.");
        return None;
    }
    let get = |k: &str| query.split('&').filter_map(|kv| kv.split_once('=')).find(|(a, _)| *a == k).map(|(_, v)| dec(v));
    // the state must be the one issued for THIS sign-in; compared without stopping at the first difference
    let got = get("state").unwrap_or_default();
    let same = !state.is_empty() && got.len() == state.len() && got.bytes().zip(state.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0;
    if !same {
        reply(s, "400 Bad Request", "This is not the sign-in IYAKKI started. Nothing was changed.");
        return None;
    }
    if let Some(e) = get("error") {
        reply(s, "200 OK", "Google Drive was not connected. You can close this tab.");
        let words = if e == "access_denied" { "IYAKKI was not allowed on Google's page, so Google Drive was not connected." } else { "Google did not finish the sign-in, so Google Drive was not connected." };
        return Some(Err(words.to_string()));
    }
    match get("code") {
        Some(code) if !code.is_empty() && code.len() < 2048 => {
            reply(s, "200 OK", "Google Drive is connected to IYAKKI. You can close this tab and go back to Files.");
            Some(Ok(code))
        }
        _ => {
            reply(s, "400 Bad Request", "Google sent no code. Nothing was changed.");
            None
        }
    }
}
