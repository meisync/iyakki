//! The three profile clients of a phone, over a byte [`Channel`] that the layer above opens (RFCOMM; not written yet, see the rows F-NET-37 and F-NET-38):
//! [`MapClient`] (messages), [`HfpClient`] (calls) and [`PbapClient`] (names). They only build packets with [`crate::obex`], [`crate::mapmsg`],
//! [`crate::hfpat`] and [`crate::pbap`] and read the answers; they hold no policy (the limits, the approvals and the audit are in the core facet).
//!
//! NOT run against a real phone. The tests use a scripted channel.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.

use crate::hfpat::{self, CallEntry, Line};
use crate::mapmsg::{self, BMsg, MsgEntry};
use crate::obex::{self, Header, Op};
use crate::pbap::{self, Contact};

/// A byte channel to the phone. For OBEX one `recv` is one whole packet; for AT one `recv` is whatever arrived (maybe a part of a line).
pub trait Channel {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn recv(&mut self) -> Result<Vec<u8>, String>;
}

impl Channel for Box<dyn Channel + Send> {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        (**self).send(bytes)
    }
    fn recv(&mut self) -> Result<Vec<u8>, String> {
        (**self).recv()
    }
}

/// An OBEX session: connect, then GET and PUT whole objects.
struct Session<C: Channel> {
    ch: C,
    conn: Option<u32>,
    max: usize,
}

impl<C: Channel> Session<C> {
    fn new(ch: C) -> Self {
        Session { ch, conn: None, max: 255 }
    }

    fn connect(&mut self, target: &[u8]) -> Result<(), String> {
        self.ch.send(&obex::connect_request(Some(target), 0x2000))?;
        let r = obex::parse_response(&self.ch.recv()?, true)?;
        if !r.is_ok() {
            return Err(r.words().to_string());
        }
        self.conn = r.connection_id();
        self.max = r.max_packet.map(|m| m as usize).unwrap_or(255).clamp(255, 0x2000);
        Ok(())
    }

    fn headers(&self, rest: Vec<Header>) -> Vec<Header> {
        self.conn.map(Header::ConnectionId).into_iter().chain(rest).collect()
    }

    fn set_path(&mut self, name: &str) -> Result<(), String> {
        self.ch.send(&obex::set_path_request(self.conn, name))?;
        let r = obex::parse_response(&self.ch.recv()?, false)?;
        if r.is_ok() { Ok(()) } else { Err(r.words().to_string()) }
    }

    fn get(&mut self, kind: &str, name: &str, params: Vec<(u8, Vec<u8>)>) -> Result<Vec<u8>, String> {
        let mut hs = vec![Header::Type(kind.as_bytes().to_vec())];
        if !name.is_empty() {
            hs.push(Header::Name(name.to_string()));
        }
        if !params.is_empty() {
            hs.push(Header::AppParams(obex::app_params(&params)));
        }
        self.ch.send(&obex::request(Op::GetFinal, &self.headers(hs)))?;
        let mut all = Vec::new();
        for _ in 0..512 {
            let r = obex::parse_response(&self.ch.recv()?, false)?;
            all.extend(r.body());
            if all.len() > obex::MAX_OBJECT {
                return Err("the phone's answer is too big".into());
            }
            if r.is_ok() {
                return Ok(all);
            }
            if !r.is_continue() {
                return Err(r.words().to_string());
            }
            self.ch.send(&obex::request(Op::GetFinal, &self.headers(vec![])))?;
        }
        Err("the phone's answer did not end".into())
    }

    fn put(&mut self, kind: &str, name: &str, params: Vec<(u8, Vec<u8>)>, body: &[u8]) -> Result<(), String> {
        let room = self.max.saturating_sub(64).max(64);
        let mut chunks: Vec<&[u8]> = body.chunks(room).collect();
        if chunks.is_empty() {
            chunks.push(&[]);
        }
        let last = chunks.len() - 1;
        for (i, c) in chunks.iter().enumerate() {
            let mut hs = Vec::new();
            if i == 0 {
                hs.push(Header::Type(kind.as_bytes().to_vec()));
                hs.push(Header::Name(name.to_string()));
                if !params.is_empty() {
                    hs.push(Header::AppParams(obex::app_params(&params)));
                }
            }
            hs.push(if i == last { Header::EndOfBody(c.to_vec()) } else { Header::Body(c.to_vec()) });
            self.ch.send(&obex::request(if i == last { Op::PutFinal } else { Op::Put }, &self.headers(hs)))?;
            let r = obex::parse_response(&self.ch.recv()?, false)?;
            if !(r.is_ok() || (i != last && r.is_continue())) {
                return Err(r.words().to_string());
            }
        }
        Ok(())
    }
}

/// Messages (MAP, computer = client).
pub struct MapClient<C: Channel>(Session<C>);

impl<C: Channel> MapClient<C> {
    pub fn new(ch: C) -> Self {
        MapClient(Session::new(ch))
    }
    pub fn channel(&self) -> &C {
        &self.0.ch
    }
    pub fn connect(&mut self) -> Result<(), String> {
        self.0.connect(&obex::MAP_MAS_TARGET)
    }

    fn to_folder(&mut self, folder: &str) -> Result<(), String> {
        if !["inbox", "outbox", "sent", "deleted", "draft"].contains(&folder) {
            return Err("that folder does not exist".into());
        }
        self.0.set_path("")?;
        self.0.set_path("telecom")?;
        self.0.set_path("msg")?;
        self.0.set_path(folder)
    }

    pub fn list_messages(&mut self, folder: &str, max: u16) -> Result<Vec<MsgEntry>, String> {
        // the walk is root, telecom, msg, folder: four SetPath answers, then the listing
        self.to_folder(folder)?;
        let max = max.clamp(1, mapmsg::MAX_LISTING as u16);
        let b = self.0.get("x-bt/MAP-msg-listing", "", vec![(0x01, max.to_be_bytes().to_vec()), (0x02, vec![0, 0])])?;
        mapmsg::parse_messages_listing(&String::from_utf8_lossy(&b))
    }

    pub fn message(&mut self, handle: &str) -> Result<BMsg, String> {
        if handle.is_empty() || handle.len() > 32 || !handle.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("that is not a message handle".into());
        }
        let b = self.0.get("x-bt/message", handle, vec![(0x0A, vec![0]), (0x14, vec![1])])?;
        mapmsg::parse_bmessage(&String::from_utf8_lossy(&b))
    }

    pub fn push_sms(&mut self, to: &str, text: &str) -> Result<(), String> {
        let b = mapmsg::encode_bmessage_sms(to, text)?;
        self.to_folder("outbox")?;
        self.0.put("x-bt/message", "", vec![(0x14, vec![1])], b.as_bytes())
    }
}

/// Names (PBAP).
pub struct PbapClient<C: Channel>(Session<C>);

impl<C: Channel> PbapClient<C> {
    pub fn new(ch: C) -> Self {
        PbapClient(Session::new(ch))
    }
    pub fn channel(&self) -> &C {
        &self.0.ch
    }
    pub fn connect(&mut self) -> Result<(), String> {
        self.0.connect(&pbap::PBAP_TARGET)
    }
    pub fn contacts(&mut self, max: u16) -> Result<Vec<Contact>, String> {
        let b = self.0.get("x-bt/phonebook", "telecom/pb.vcf", vec![(0x04, max.clamp(1, 1000).to_be_bytes().to_vec())])?;
        Ok(pbap::parse_vcards(&String::from_utf8_lossy(&b)))
    }
}

/// Calls (HFP).
pub struct HfpClient<C: Channel> {
    ch: C,
    pending: Vec<u8>,
    /// Lines that came by themselves (a ring, the caller number, an indicator) while a command was waiting.
    pub events: Vec<Line>,
}

impl<C: Channel> HfpClient<C> {
    pub fn new(ch: C) -> Self {
        HfpClient { ch, pending: Vec::new(), events: Vec::new() }
    }
    pub fn channel(&self) -> &C {
        &self.ch
    }

    fn command(&mut self, bytes: &[u8]) -> Result<Vec<Line>, String> {
        self.ch.send(bytes)?;
        let mut got = Vec::new();
        for _ in 0..32 {
            self.pending.extend(self.ch.recv()?);
            let (lines, rest) = hfpat::split_lines(&self.pending);
            self.pending = rest;
            for l in lines {
                match hfpat::parse_line(&l) {
                    Line::Ok => return Ok(got),
                    Line::Error => return Err("the phone refused the command".into()),
                    Line::NoCarrier => return Err("the call ended".into()),
                    e @ (Line::Ring | Line::Clip { .. } | Line::Ciev { .. }) => self.events.push(e),
                    other => got.push(other),
                }
            }
        }
        Err("the phone did not answer".into())
    }

    /// The service-level handshake (features, then the caller number on). Returns the phone's feature bits.
    pub fn handshake(&mut self) -> Result<u32, String> {
        let l = self.command(&hfpat::features(0x3f))?;
        let bits = l.iter().find_map(|x| if let Line::Brsf(b) = x { Some(*b) } else { None }).unwrap_or(0);
        self.command(&hfpat::caller_id_on())?;
        Ok(bits)
    }
    pub fn dial(&mut self, number: &str) -> Result<(), String> {
        let c = hfpat::dial(number)?;
        self.command(&c).map(|_| ())
    }
    pub fn answer(&mut self) -> Result<(), String> {
        self.command(&hfpat::answer()).map(|_| ())
    }
    pub fn hangup(&mut self) -> Result<(), String> {
        self.command(&hfpat::hangup()).map(|_| ())
    }
    pub fn calls(&mut self) -> Result<Vec<CallEntry>, String> {
        Ok(self.command(&hfpat::list_calls())?.into_iter().filter_map(|l| if let Line::Clcc(c) = l { Some(c) } else { None }).collect())
    }
}

#[cfg(test)]
#[path = "phonewire_tests.rs"]
mod tests;
