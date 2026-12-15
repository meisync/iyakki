//! The in-memory Bluetooth for tests and for the diagnostic's own checks: a pair of pipes ([`pipe_pair`]), a "phone" that answers every write
//! with prepared bytes ([`scripted`]), and a [`FakeTransport`] that hands out those channels by service lookup and RFCOMM channel number. No
//! socket, no thread, no clock: `recv` answers at once (data, [`Recv::Timeout`] when nothing is waiting, [`Recv::Closed`]), so a test is the
//! same every run. Not used by the real code path.
//!
//! To remove: delete this file, its line in `lib.rs`, and the tests that use it.
// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::bthid::{Channel, Recv};
use crate::btchan::{BtTransport, Chan};

type Queue = Arc<Mutex<VecDeque<Vec<u8>>>>;
type Hook = Box<dyn FnMut(&[u8]) -> Vec<Vec<u8>> + Send>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One end of a pipe pair, or a scripted phone (one end, a hook that answers every write).
pub struct PipeEnd {
    inbox: Queue,
    peer: Option<Queue>,
    hook: Option<Hook>,
    closed: Arc<AtomicBool>,
    sent: Vec<Vec<u8>>,
}

/// Lets a test cut the link from outside (the phone walking away), after the channel itself moved into the code under test.
#[derive(Clone)]
pub struct LinkHandle(Arc<AtomicBool>);

impl LinkHandle {
    pub fn cut(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Two ends: what one writes the other reads. Dropping an end closes the link for the other.
pub fn pipe_pair() -> (PipeEnd, PipeEnd) {
    let (qa, qb): (Queue, Queue) = (Arc::default(), Arc::default());
    let closed = Arc::new(AtomicBool::new(false));
    let a = PipeEnd { inbox: qa.clone(), peer: Some(qb.clone()), hook: None, closed: closed.clone(), sent: Vec::new() };
    let b = PipeEnd { inbox: qb, peer: Some(qa), hook: None, closed, sent: Vec::new() };
    (a, b)
}

/// A phone: `answer` is called with each write and returns the chunks that come back (each chunk is one read; a stream may be cut anywhere).
pub fn scripted(answer: impl FnMut(&[u8]) -> Vec<Vec<u8>> + Send + 'static) -> PipeEnd {
    PipeEnd { inbox: Arc::default(), peer: None, hook: Some(Box::new(answer)), closed: Arc::new(AtomicBool::new(false)), sent: Vec::new() }
}

impl PipeEnd {
    /// What this end has written, in order.
    pub fn sent(&self) -> &[Vec<u8>] {
        &self.sent
    }
    pub fn close(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
    pub fn handle(&self) -> LinkHandle {
        LinkHandle(self.closed.clone())
    }
}

impl Drop for PipeEnd {
    fn drop(&mut self) {
        if self.peer.is_some() {
            self.closed.store(true, Ordering::SeqCst);
        }
    }
}

impl Channel for PipeEnd {
    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"));
        }
        self.sent.push(data.to_vec());
        if let Some(h) = self.hook.as_mut() {
            let replies = h(data);
            lock(&self.inbox).extend(replies);
        } else if let Some(p) = &self.peer {
            lock(p).push_back(data.to_vec());
        }
        Ok(())
    }

    fn recv(&mut self, _wait: Duration) -> io::Result<Recv> {
        if let Some(d) = lock(&self.inbox).pop_front() {
            return Ok(Recv::Data(d));
        }
        Ok(if self.closed.load(Ordering::SeqCst) { Recv::Closed } else { Recv::Timeout })
    }
}

type Factory = Arc<dyn Fn() -> Result<Chan, String> + Send + Sync>;

/// A transport whose channels are made by closures, with a log of every open (`sdp ADDR`, `rfcomm ADDR N`).
#[derive(Default)]
pub struct FakeTransport {
    sdp: Mutex<Option<Factory>>,
    rfcomm: Mutex<HashMap<u8, Result<Factory, String>>>,
    log: Mutex<Vec<String>>,
}

impl FakeTransport {
    pub fn new() -> FakeTransport {
        FakeTransport::default()
    }
    pub fn on_sdp(&self, f: impl Fn() -> Result<Chan, String> + Send + Sync + 'static) {
        *lock(&self.sdp) = Some(Arc::new(f));
    }
    pub fn on_rfcomm(&self, channel: u8, f: impl Fn() -> Result<Chan, String> + Send + Sync + 'static) {
        lock(&self.rfcomm).insert(channel, Ok(Arc::new(f)));
    }
    pub fn fail_rfcomm(&self, channel: u8, words: &str) {
        lock(&self.rfcomm).insert(channel, Err(words.to_string()));
    }
    pub fn opens(&self) -> Vec<String> {
        lock(&self.log).clone()
    }
}

impl BtTransport for FakeTransport {
    fn open_sdp(&self, addr: &str) -> Result<Chan, String> {
        lock(&self.log).push(format!("sdp {addr}"));
        let f = lock(&self.sdp).clone().ok_or_else(|| "the phone does not answer the service lookup".to_string())?;
        f()
    }
    fn open_rfcomm(&self, addr: &str, channel: u8) -> Result<Chan, String> {
        lock(&self.log).push(format!("rfcomm {addr} {channel}"));
        let f = lock(&self.rfcomm).get(&channel).cloned();
        match f {
            Some(Ok(f)) => f(),
            Some(Err(e)) => Err(e),
            None => Err(format!("the phone has no channel {channel}")),
        }
    }
}
