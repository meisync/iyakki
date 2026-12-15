//! The channels of the phone feature (row F-NET-37): the [`BtTransport`] trait that opens an SDP channel and RFCOMM channels to a phone (the
//! real one is `rfcomm_sys`, the fake one is [`crate::btfake::FakeTransport`]), and the two adapters that turn a byte stream into what
//! [`crate::phonewire`] reads: [`ObexChannel`] (one `recv` is one whole OBEX packet, cut by the length in its header, whatever the stream does)
//! and [`AtChannel`] (one `recv` is whatever arrived). Every failure is one plain sentence.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.
// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use crate::bthid::{Channel, Recv};
use crate::phonewire;

/// A channel to a phone: an SDP channel (one read is one PDU) or an RFCOMM stream.
pub type Chan = Box<dyn Channel + Send>;

/// Opens channels to a phone by its Bluetooth address (`AA:BB:CC:DD:EE:FF`). Implementations check nothing about policy.
pub trait BtTransport: Send + Sync {
    fn open_sdp(&self, addr: &str) -> Result<Chan, String>;
    fn open_rfcomm(&self, addr: &str, channel: u8) -> Result<Chan, String>;
}

/// An address as six hex pairs, checked before a socket is asked for.
pub fn check_addr(a: &str) -> Result<[u8; 6], String> {
    let bad = || format!("{} is not a Bluetooth address", a.chars().filter(|c| !c.is_control()).take(40).collect::<String>());
    let parts: Vec<&str> = a.split(':').collect();
    if parts.len() != 6 {
        return Err(bad());
    }
    let mut out = [0u8; 6];
    for (i, p) in parts.iter().enumerate() {
        if p.len() != 2 {
            return Err(bad());
        }
        out[i] = u8::from_str_radix(p, 16).map_err(|_| bad())?;
    }
    Ok(out)
}

/// The errno of a failed connect, in one sentence that says what the person can do. `what` names the profile ("message access", "calls", ...).
pub fn connect_words(errno: i32, what: &str) -> String {
    match errno {
        libc::ECONNREFUSED => format!("the phone refused the connection (allow {what} for this computer in the phone's Bluetooth settings)"),
        libc::ETIMEDOUT => "the phone did not answer (is it near, with Bluetooth on?)".to_string(),
        libc::EHOSTDOWN | libc::EHOSTUNREACH => "the phone is not in range or its Bluetooth is off".to_string(),
        libc::EACCES | libc::EPERM => "this computer is not paired with the phone, or the pairing was lost (pair it again)".to_string(),
        libc::ENODEV | libc::ENETDOWN | libc::EAFNOSUPPORT | libc::EPROTONOSUPPORT => "this computer has no Bluetooth that can be used".to_string(),
        libc::ECONNRESET | libc::ECONNABORTED => "the phone closed the connection".to_string(),
        e => format!("could not connect to the phone (error {e})"),
    }
}

const SILENT: &str = "the phone did not answer in time";
const CLOSED: &str = "the Bluetooth channel to the phone was closed";

fn send_all(c: &mut Chan, bytes: &[u8]) -> Result<(), String> {
    c.send(bytes).map_err(|_| CLOSED.to_string())
}

/// OBEX packets over a stream: the length is bytes 1 and 2 of every packet.
pub struct ObexChannel {
    inner: Chan,
    wait: Duration,
    buf: Vec<u8>,
}

impl ObexChannel {
    pub fn new(inner: Chan, wait: Duration) -> ObexChannel {
        ObexChannel { inner, wait, buf: Vec::new() }
    }
}

impl phonewire::Channel for ObexChannel {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        send_all(&mut self.inner, bytes)
    }

    fn recv(&mut self) -> Result<Vec<u8>, String> {
        loop {
            if self.buf.len() >= 3 {
                let n = u16::from_be_bytes([self.buf[1], self.buf[2]]) as usize;
                if n < 3 {
                    self.buf.clear();
                    return Err("the phone sent something that is not an OBEX packet".into());
                }
                if self.buf.len() >= n {
                    let rest = self.buf.split_off(n);
                    return Ok(std::mem::replace(&mut self.buf, rest));
                }
            }
            match self.inner.recv(self.wait) {
                Ok(Recv::Data(d)) => self.buf.extend(d),
                Ok(Recv::Timeout) => return Err(SILENT.into()),
                Ok(Recv::Closed) | Err(_) => return Err(CLOSED.into()),
            }
        }
    }
}

/// AT lines over a stream: a read gives whatever arrived.
pub struct AtChannel {
    inner: Chan,
    wait: Duration,
}

impl AtChannel {
    pub fn new(inner: Chan, wait: Duration) -> AtChannel {
        AtChannel { inner, wait }
    }
}

impl phonewire::Channel for AtChannel {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        send_all(&mut self.inner, bytes)
    }

    fn recv(&mut self) -> Result<Vec<u8>, String> {
        match self.inner.recv(self.wait) {
            Ok(Recv::Data(d)) => Ok(d),
            Ok(Recv::Timeout) => Err(SILENT.into()),
            Ok(Recv::Closed) | Err(_) => Err(CLOSED.into()),
        }
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, String> {
        // what came by itself (a ring, an indicator) is handed over; a closed link shows here
        match self.inner.recv(Duration::ZERO) {
            Ok(Recv::Data(d)) => Ok(Some(d)),
            Ok(Recv::Closed) | Err(_) => Err(CLOSED.into()),
            Ok(Recv::Timeout) => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "btchan_tests.rs"]
mod tests;
