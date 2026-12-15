//! The SDP client for the phone feature (row F-NET-37): ask a phone which of the three services it offers (message access MAP, hands-free
//! HFP, phone book PBAP) and read each record's RFCOMM channel, profile versions and flags out of the answer. Pure bytes over a
//! [`Channel`]: the request PDUs are built here (Bluetooth Core vol 3 part B, ServiceSearchAttributeRequest 0x06) and the data element reader
//! is the one of [`crate::bthid`]. No clock: each read gets a wait to pass to the channel, and the number of parts is capped.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.
// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use crate::bthid::{self, parse_elem, Channel, Elem, Recv};

pub const UUID_L2CAP: u16 = 0x0100;
pub const UUID_RFCOMM: u16 = 0x0003;
/// Message Access Server (the phone's side of MAP).
pub const UUID_MAP_MAS: u16 = 0x1132;
/// Hands-Free Audio Gateway (the phone's side of HFP).
pub const UUID_HFP_AG: u16 = 0x111f;
/// Phone Book Access Server.
pub const UUID_PBAP_PSE: u16 = 0x112f;

/// Most parts one answer may come in, and the most bytes kept.
const MAX_PARTS: u16 = 16;
const MAX_BYTES: usize = 64 * 1024;
/// Most records read from one answer.
const MAX_RECORDS: usize = 16;

/// One service record of a phone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub handle: Option<u32>,
    pub classes: Vec<u16>,
    pub name: String,
    /// The RFCOMM channel (protocol descriptor list), if the record has one.
    pub rfcomm: Option<u8>,
    /// The L2CAP PSM of the protocol list, if it names one.
    pub l2cap_psm: Option<u16>,
    /// GOEP L2CAP PSM (attribute 0x0200): OBEX over L2CAP, PBAP and MAP of newer phones.
    pub goep_psm: Option<u16>,
    /// (profile UUID, version) of the profile descriptor list.
    pub profiles: Vec<(u16, u16)>,
    /// MAP: MAS instance id (0x0315) and message types bit field (0x0316: 1 email, 2 SMS GSM, 4 SMS CDMA, 8 MMS, 16 IM).
    pub instance: Option<u8>,
    pub message_types: Option<u8>,
    /// PBAP: supported repositories (0x0314).
    pub repositories: Option<u8>,
    /// MAP / PBAP supported features (0x0317), HFP supported features (0x0311).
    pub features: Option<u32>,
}

/// What a phone offers of the three services.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub mas: Vec<Service>,
    pub hfp: Vec<Service>,
    pub pbap: Vec<Service>,
}

impl Offer {
    /// The message service to use: one that carries text messages (SMS or MMS) before an e-mail or chat one. None: the phone shares no messages.
    pub fn map_service(&self) -> Option<&Service> {
        self.mas.iter().find(|s| s.message_types.is_some_and(|t| t & 0x0e != 0)).or_else(|| self.mas.iter().find(|s| s.message_types.is_none()))
    }
    pub fn hfp_service(&self) -> Option<&Service> {
        self.hfp.iter().find(|s| s.rfcomm.is_some())
    }
    pub fn pbap_service(&self) -> Option<&Service> {
        self.pbap.iter().find(|s| s.rfcomm.is_some())
    }
}

/// The request PDU asking for every attribute of the records of one service class.
pub fn request(class: u16, tid: u16, continuation: &[u8]) -> Vec<u8> {
    bthid::sdp_request_for(class, tid, continuation)
}

fn uint_of(e: &Elem) -> Option<u64> {
    e.uint()
}

fn service_of(attrs: &[Elem]) -> Service {
    let get = |id: u64| attrs.chunks_exact(2).find(|c| uint_of(&c[0]) == Some(id)).map(|c| &c[1]);
    let mut s = Service::default();
    s.handle = get(0x0000).and_then(uint_of).and_then(|v| u32::try_from(v).ok());
    s.classes = get(0x0001).and_then(|e| e.seq()).map(|l| l.iter().filter_map(|u| u.uuid16()).collect()).unwrap_or_default();
    if let Some(list) = get(0x0004).and_then(|e| e.seq()) {
        for proto in list.iter().filter_map(|p| p.seq()) {
            let param = proto.get(1).and_then(uint_of);
            match proto.first().and_then(|u| u.uuid16()) {
                Some(UUID_RFCOMM) => s.rfcomm = param.and_then(|v| u8::try_from(v).ok()).filter(|c| (1..=30).contains(c)),
                Some(UUID_L2CAP) => s.l2cap_psm = param.and_then(|v| u16::try_from(v).ok()),
                _ => {}
            }
        }
    }
    s.profiles = get(0x0009)
        .and_then(|e| e.seq())
        .map(|l| l.iter().filter_map(|p| p.seq()).filter_map(|p| Some((p.first()?.uuid16()?, u16::try_from(p.get(1).and_then(uint_of)?).ok()?))).collect())
        .unwrap_or_default();
    s.name = match get(0x0100) {
        Some(Elem::Str(b)) => String::from_utf8_lossy(b).chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string(),
        _ => String::new(),
    };
    s.goep_psm = get(0x0200).and_then(uint_of).and_then(|v| u16::try_from(v).ok());
    s.instance = get(0x0315).and_then(uint_of).and_then(|v| u8::try_from(v).ok());
    s.message_types = get(0x0316).and_then(uint_of).and_then(|v| u8::try_from(v).ok());
    s.repositories = get(0x0314).and_then(uint_of).and_then(|v| u8::try_from(v).ok());
    // 0x0317 is the supported-features word of MAP and of PBAP; 0x0311 the one of HFP
    s.features = get(0x0317).or_else(|| get(0x0311)).and_then(uint_of).and_then(|v| u32::try_from(v).ok());
    s
}

/// The records inside the assembled attribute lists (a sequence of records, each a sequence of attribute id and value). An empty answer is no record.
pub fn parse_services(lists: &[u8]) -> Result<Vec<Service>, String> {
    let (top, _) = parse_elem(lists)?;
    let recs = top.seq().ok_or("the service list is not a list")?;
    Ok(recs.iter().filter_map(|r| r.seq()).take(MAX_RECORDS).map(service_of).collect())
}

/// Reads the records of one service class from an SDP channel, following continuation parts. `tid` is the first transaction number.
pub fn fetch_services<C: Channel + ?Sized>(ch: &mut C, class: u16, tid: u16, wait: Duration) -> Result<Vec<Service>, String> {
    let mut all = Vec::new();
    let mut cont: Vec<u8> = Vec::new();
    for i in 0..MAX_PARTS {
        let t = tid.wrapping_add(i);
        ch.send(&request(class, t, &cont)).map_err(|_| "the Bluetooth channel to the phone was lost during the service lookup".to_string())?;
        let pdu = match ch.recv(wait) {
            Ok(Recv::Data(d)) => d,
            Ok(Recv::Timeout) => return Err("the phone did not answer the service lookup in time".into()),
            Ok(Recv::Closed) | Err(_) => return Err("the Bluetooth channel to the phone was closed during the service lookup".into()),
        };
        let (data, next) = bthid::parse_sdp_response(t, &pdu).map_err(|e| match e {
            bthid::HidError::Sdp(m) => format!("the phone refused the service lookup ({m})"),
            _ => "the phone's service lookup answer was damaged".to_string(),
        })?;
        all.extend_from_slice(&data);
        if all.len() > MAX_BYTES {
            return Err("the phone's service list is far too long".into());
        }
        if next.is_empty() {
            return parse_services(&all).map_err(|e| format!("the phone's service list was damaged ({e})"));
        }
        cont = next;
    }
    Err("the phone's service list came in too many parts".into())
}

/// Asks for the three services on one SDP channel.
pub fn browse<C: Channel + ?Sized>(ch: &mut C, wait: Duration) -> Result<Offer, String> {
    Ok(Offer {
        mas: fetch_services(ch, UUID_MAP_MAS, 1, wait)?,
        hfp: fetch_services(ch, UUID_HFP_AG, 2, wait)?,
        pbap: fetch_services(ch, UUID_PBAP_PSE, 3, wait)?,
    })
}

/// A profile UUID in words, for the diagnostic.
pub fn profile_name(uuid: u16) -> String {
    match uuid {
        0x1134 => "message access (MAP)".into(),
        0x111e | 0x111f => "hands-free (HFP)".into(),
        0x1130 | 0x112f => "phone book (PBAP)".into(),
        u => format!("a service (0x{u:04x})"),
    }
}

#[cfg(test)]
#[path = "btsdp_tests.rs"]
mod tests;
