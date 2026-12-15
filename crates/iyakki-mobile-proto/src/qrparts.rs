//! A text, an address or a small file moved between a phone and an instance as a row of QR codes (EXPERIMENTAL): the sender shows the
//! parts one after the other, the receiver's camera reads them in any order, as often as it likes, until all are there.
//!
//! This is the framing only; the symbols are made and read by `iyakki-qr`. A part is at most [`PART_MAX`] bytes, which is the most the
//! in-house reader takes (version 10, level L, byte mode), so every part can be read by the instance's own scanner as well as by a phone.
//! No network is involved, which is the point: it works before pairing and with the radios off.
//!
//! Layout of a part (big-endian): `IYQ1`, kind (1), transfer id (4), part index (2), part count (2), total length (4), CRC-32 of the
//! whole content (4), then this part's bytes. Every part repeats the head, so the receiver knows the size from whichever part it sees first.
//! The CRC guards against a mix-up, not against a forger: what must be trusted is signed (see `iyakki-mobile-pair`).

use crate::bytes::crc32;

/// The most bytes of one part, head included.
pub const PART_MAX: usize = 271;
/// The bytes of the head.
pub const HEAD: usize = 4 + 1 + 4 + 2 + 2 + 4 + 4;
/// The most content bytes of one part.
pub const PART_DATA: usize = PART_MAX - HEAD;
/// The most parts of one transfer.
pub const MAX_PARTS: usize = 128;
/// The most bytes of one transfer.
pub const MAX_BYTES: usize = MAX_PARTS * PART_DATA;

const MAGIC: [u8; 4] = *b"IYQ1";

/// What the content is. The numbers are the wire values and never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text = 1,
    Url = 2,
    /// Any bytes (a small file).
    Bytes = 3,
    /// A pairing offer (`iyakki-mobile-pair`).
    Pair = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartsError {
    Empty,
    TooBig(usize),
    /// Not a part at all (another QR code): the receiver goes on looking.
    NotAPart,
    /// A part whose head is impossible (index past the count, a wrong size for its place, an unknown kind).
    BadPart,
    /// A part of another transfer while one is being collected. The collected parts are kept; [`Assembler::reset`] starts over.
    OtherTransfer,
    /// All parts came but the content does not have its checksum. The assembler is empty again.
    Corrupt,
}

/// The parts of `data`, in order. `id` names the transfer (any number that differs from the last transfer's).
pub fn split(id: u32, kind: Kind, data: &[u8]) -> Result<Vec<Vec<u8>>, PartsError> {
    if data.is_empty() {
        return Err(PartsError::Empty);
    }
    if data.len() > MAX_BYTES {
        return Err(PartsError::TooBig(data.len()));
    }
    let count = data.len().div_ceil(PART_DATA);
    let crc = crc32(data);
    Ok(data
        .chunks(PART_DATA)
        .enumerate()
        .map(|(i, chunk)| {
            let mut p = Vec::with_capacity(HEAD + chunk.len());
            p.extend_from_slice(&MAGIC);
            p.push(kind as u8);
            p.extend_from_slice(&id.to_be_bytes());
            p.extend_from_slice(&(i as u16).to_be_bytes());
            p.extend_from_slice(&(count as u16).to_be_bytes());
            p.extend_from_slice(&(data.len() as u32).to_be_bytes());
            p.extend_from_slice(&crc.to_be_bytes());
            p.extend_from_slice(chunk);
            p
        })
        .collect())
}

/// How far a transfer is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// `have` of `total` parts are there.
    Need { have: usize, total: usize },
    Done { kind: Kind, data: Vec<u8> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Head {
    kind: Kind,
    id: u32,
    count: usize,
    len: usize,
    crc: u32,
}

/// Collects the parts of one transfer.
#[derive(Debug, Default)]
pub struct Assembler {
    head: Option<Head>,
    parts: Vec<Option<Vec<u8>>>,
}

impl Assembler {
    pub fn new() -> Assembler {
        Assembler::default()
    }

    /// Forget what was collected.
    pub fn reset(&mut self) {
        *self = Assembler::default();
    }

    /// Which parts are still missing (for a screen that shows the progress), empty before the first part.
    pub fn missing(&self) -> Vec<usize> {
        self.parts.iter().enumerate().filter(|(_, p)| p.is_none()).map(|(i, _)| i).collect()
    }

    /// One scanned QR code's bytes.
    pub fn push(&mut self, part: &[u8]) -> Result<Progress, PartsError> {
        if part.len() < HEAD || part[..4] != MAGIC {
            return Err(PartsError::NotAPart);
        }
        if part.len() > PART_MAX {
            return Err(PartsError::BadPart);
        }
        let kind = match part[4] {
            1 => Kind::Text,
            2 => Kind::Url,
            3 => Kind::Bytes,
            4 => Kind::Pair,
            _ => return Err(PartsError::BadPart),
        };
        let id = u32::from_be_bytes([part[5], part[6], part[7], part[8]]);
        let index = u16::from_be_bytes([part[9], part[10]]) as usize;
        let count = u16::from_be_bytes([part[11], part[12]]) as usize;
        let len = u32::from_be_bytes([part[13], part[14], part[15], part[16]]) as usize;
        let crc = u32::from_be_bytes([part[17], part[18], part[19], part[20]]);
        let chunk = &part[HEAD..];
        // the head must describe a transfer `split` could have made, and this part must have the size of its place
        let want = if index + 1 == count { len.wrapping_sub(PART_DATA * (count.max(1) - 1)) } else { PART_DATA };
        if len == 0 || len > MAX_BYTES || count != len.div_ceil(PART_DATA) || index >= count || chunk.len() != want {
            return Err(PartsError::BadPart);
        }
        let head = Head { kind, id, count, len, crc };
        match self.head {
            None => {
                self.head = Some(head);
                self.parts = vec![None; count];
            }
            Some(h) if h != head => return Err(PartsError::OtherTransfer),
            Some(_) => {}
        }
        if self.parts[index].is_none() {
            self.parts[index] = Some(chunk.to_vec());
        }
        let have = self.parts.iter().filter(|p| p.is_some()).count();
        if have < count {
            return Ok(Progress::Need { have, total: count });
        }
        let data: Vec<u8> = self.parts.iter().flatten().flatten().copied().collect();
        self.reset();
        if data.len() != len || crc32(&data) != crc {
            return Err(PartsError::Corrupt);
        }
        Ok(Progress::Done { kind, data })
    }
}
