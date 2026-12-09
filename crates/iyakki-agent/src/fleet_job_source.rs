//! The source bundle of a fleet job (F-FLEET-18, 31; D-FLEET-5): the worker has the bundle checked against the digest the master wrote into the item,
//! and offers it once, under the job's own random token, to the init container of the job's pod, which clones it into an `emptyDir` at `/src`.
//!
//! * [`BundleSource`] is where the worker gets the bytes from (the work master over the fleet channel; a fake in tests).
//! * [`BundleServer::serve`] refuses bytes whose SHA-256 is not the promised one before anything listens; then it answers `GET /b/<token>` with the bundle
//!   once (any other path or token gets a 404 and does not use the offer up), and ends after that, after its time, or when stopped.
//! * [`fetch_args`] is the init container's command: a fixed script that takes the address and the digest as arguments, so no value is ever part of a script.
//!
//! [`ChannelBundles`] is the real [`BundleSource`]: it pulls the bundle from the work master over the fleet channel with the job's own lease (F-FLEET-47;
//! the master's side is `fleet_hub/work_source.rs`). [`SourceNet`] is what the person who runs the worker sets: the init container's image and the address
//! a pod reaches this computer by; nothing is invented.
//!
//! HOW TO REMOVE: delete this file, its tests, the `mod` line in `lib.rs` and the `source_sha256` fields.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::cloudkeys::{hex, random};

/// Where the worker gets the bytes of a job's source bundle from.
pub trait BundleSource: Send + Sync {
    /// The bundle for the job `job` (its id) whose item names the commit `source`; the caller checks the digest.
    fn fetch(&self, job: &str, source: &str, sha256: &str) -> Result<Vec<u8>, String>;
}

/// The real source: the work master, over the fleet channel, with the lease the job runs under.
pub struct ChannelBundles(std::sync::Weak<crate::fleet_hub::Hub>);

impl ChannelBundles {
    pub fn of(hub: &Arc<crate::fleet_hub::Hub>) -> ChannelBundles {
        ChannelBundles(Arc::downgrade(hub))
    }

    pub fn from_weak(hub: std::sync::Weak<crate::fleet_hub::Hub>) -> ChannelBundles {
        ChannelBundles(hub)
    }
}

impl BundleSource for ChannelBundles {
    fn fetch(&self, job: &str, _source: &str, sha256: &str) -> Result<Vec<u8>, String> {
        let hub = self.0.upgrade().ok_or("the fleet is not running on this computer")?;
        hub.pull_source_for_job(job, sha256)
    }
}

/// What the person who runs the worker sets for source delivery: the image of the init container, the address the one-shot server binds to (`0.0.0.0:0`
/// unless said) and the name or address a pod reaches this computer by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceNet {
    pub fetch_image: String,
    pub bind: String,
    pub advertise: String,
}

/// What the runner needs to deliver a source: where the bytes come from, the init container's image, and the address the server binds to and the host
/// name a pod reaches it by.
#[derive(Clone)]
pub struct SourceDelivery {
    pub source: Arc<dyn BundleSource>,
    /// Asked at each start, so a setting made after the runner was built is used; `Err(words)` when it is not set.
    pub net: Arc<dyn Fn() -> Result<SourceNet, String> + Send + Sync>,
}

impl SourceDelivery {
    /// A delivery with a net that does not change.
    pub fn fixed(source: Arc<dyn BundleSource>, net: SourceNet) -> SourceDelivery {
        SourceDelivery { source, net: Arc::new(move || Ok(net.clone())) }
    }
}

/// The largest bundle a worker takes (a bundle of one commit's history, not of a mirror).
pub const MAX_BUNDLE: usize = 512 * 1024 * 1024;

pub struct BundleServer {
    port: u16,
    token: String,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl BundleServer {
    /// Check the digest, then listen on `bind` (port 0: any) until the bundle has been fetched once, `ttl` has passed, or [`BundleServer::stop`].
    pub fn serve(bind: &str, bytes: Vec<u8>, sha256: &str, ttl: Duration) -> Result<BundleServer, String> {
        if bytes.is_empty() {
            return Err("the source bundle is empty".into());
        }
        if bytes.len() > MAX_BUNDLE {
            return Err("the source bundle is larger than this computer takes".into());
        }
        let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if sha256.len() != 64 || got != sha256 {
            return Err("the source bundle's digest is not the one the item names: it is refused".into());
        }
        let addr: SocketAddr = bind.parse().map_err(|_| "the address the source is offered on is not an address and a port".to_string())?;
        let l = TcpListener::bind(addr).map_err(|e| format!("could not offer the source: {e}"))?;
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        let token = hex(&random::<16>()?);
        let stop = Arc::new(AtomicBool::new(false));
        let (t2, s2) = (token.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(l, bytes, t2, s2, ttl));
        Ok(BundleServer { port, token, stop, thread: Mutex::new(Some(thread)) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// The address a pod fetches the bundle from, when this computer is reached as `host`.
    pub fn url(&self, host: &str) -> String {
        format!("http://{host}:{}/b/{}", self.port, self.token)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Has the server ended (served, timed out or stopped) within `d`? Joins its thread when it has.
    pub fn finished_within(&self, d: Duration) -> bool {
        let end = Instant::now() + d;
        loop {
            let mut g = self.thread.lock().unwrap_or_else(PoisonError::into_inner);
            match g.as_ref() {
                None => return true,
                Some(t) if t.is_finished() => {
                    if let Some(t) = g.take() {
                        let _ = t.join();
                    }
                    return true;
                }
                Some(_) => {}
            }
            drop(g);
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for BundleServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(l: TcpListener, bytes: Vec<u8>, token: String, stop: Arc<AtomicBool>, ttl: Duration) {
    let end = Instant::now() + ttl;
    let want = format!("GET /b/{token} ");
    while !stop.load(Ordering::SeqCst) && Instant::now() < end {
        match l.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                if request_is(&mut s, &want) {
                    let head = format!("HTTP/1.0 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n", bytes.len());
                    if s.write_all(head.as_bytes()).and_then(|_| s.write_all(&bytes)).is_ok() {
                        let _ = s.flush();
                        return;
                    }
                } else {
                    let _ = s.write_all(b"HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Does the request line start with `want`? Reads at most 1 KiB, and never more than the head.
fn request_is(s: &mut TcpStream, want: &str) -> bool {
    let mut buf = [0u8; 1024];
    let mut n = 0;
    while n < buf.len() {
        match s.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => {
                n += k;
                if buf[..n].windows(2).any(|w| w == b"\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    std::str::from_utf8(&buf[..n]).is_ok_and(|t| t.starts_with(want))
}

/// The init container's command: a fixed script and its two arguments (`$1` the address, `$2` the digest).
pub fn fetch_args(url: &str, sha256: &str) -> Vec<String> {
    vec![
        "sh".into(),
        "-c".into(),
        "set -eu; wget -q -O /tmp/source.bundle \"$1\"; echo \"$2  /tmp/source.bundle\" | sha256sum -c -; git clone -q /tmp/source.bundle /src".into(),
        "fetch".into(),
        url.into(),
        sha256.into(),
    ]
}

#[cfg(test)]
#[path = "fleet_job_source_tests.rs"]
mod tests;
