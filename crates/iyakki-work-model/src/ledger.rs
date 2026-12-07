//! The ledger on disk: an append-only text file.
//!
//! ```text
//! {"ledger":"iyakki-work","v":1}
//! 0 5d0c4f1e {"rec":"master_started","term":1,...}
//! 1 a81b2c33 {"rec":"host_seen",...}
//! ```
//!
//! * Line 1 is the header. A reader refuses a `v` larger than it knows.
//! * Every other line is one record: its index (0, 1, 2 ... with no gap), the CRC-32 (IEEE, 8 hex digits) of `<index> <json>`, and the
//!   record as one JSON object. A line ends with `\n`.
//! * **Writing**: append the line, then `fsync`, then (and only then) send what the record promises (a lease, an answer). A record that is
//!   not on disk has not happened.
//! * **Reading**: a last line that is cut or fails its checksum is a write the power interrupted: it is dropped and reported
//!   (`torn_tail`), and the writer truncates the file to the end of the last good line before it appends again. The same damage anywhere
//!   else, or an index out of step, is corruption and is refused with the line number: a master never guesses its way past a hole.
//! * **Compaction**: a new file whose record 0 is a `snapshot` (the whole state), written beside the old one, fsynced, then renamed over it.

use crate::ids::*;
use crate::state::Record;

pub const NAME: &str = "iyakki-work";
pub const LEDGER_VERSION: u32 = 1;

#[derive(Debug)]
pub struct Decoded {
    pub records: Vec<Record>,
    /// The last line was a torn write and was dropped.
    pub torn_tail: bool,
    /// The index the next record gets.
    pub next_index: u64,
    /// How many bytes of the text are good (truncate the file to this before appending).
    pub good_bytes: usize,
    /// The last good record has no line break after it: write one before the next record.
    pub needs_break: bool,
}

pub fn header() -> String {
    format!("{{\"ledger\":\"{NAME}\",\"v\":{LEDGER_VERSION}}}\n")
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// One record as its line (with the line break).
pub fn encode_record(index: u64, r: &Record) -> String {
    // a record is plain data: it always has a JSON form
    let json = serde_json::to_string(r).unwrap_or_else(|e| format!("{{\"rec\":\"unwritable\",\"why\":\"{}\"}}", e.to_string().replace(['"', '\\'], " ")));
    let body = format!("{index} {json}");
    format!("{index} {:08x} {json}\n", crc32(body.as_bytes()))
}

/// A whole ledger as text: the header and every record.
pub fn encode(records: &[Record]) -> String {
    let mut out = header();
    for (i, r) in records.iter().enumerate() {
        out.push_str(&encode_record(i as u64, r));
    }
    out
}

fn parse_line(line: &str) -> Result<(u64, Record), String> {
    let mut parts = line.splitn(3, ' ');
    let (Some(i), Some(c), Some(json)) = (parts.next(), parts.next(), parts.next()) else { return Err("not index, checksum, record".into()) };
    let index: u64 = i.parse().map_err(|_| "the index is not a number".to_string())?;
    // the checksum is exactly what the writer wrote: eight lower-case hex digits (a parser for numbers would also take upper case and a plus sign)
    let strict = c.len() == 8 && c.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !strict || u32::from_str_radix(c, 16).ok() != Some(crc32(format!("{index} {json}").as_bytes())) {
        return Err("the checksum does not match".into());
    }
    let rec: Record = serde_json::from_str(json).map_err(|e| format!("not a record this version knows: {e}"))?;
    Ok((index, rec))
}

/// Read a ledger. See the module text for what is dropped and what is refused.
pub fn decode(text: &str) -> WorkResult<Decoded> {
    let corrupt = |line: usize, why: &str| WorkError::new(ErrorCode::Corrupt, format!("the work ledger is damaged at line {line}: {why}"));
    if text.is_empty() {
        return Ok(Decoded { records: vec![], torn_tail: false, next_index: 0, good_bytes: 0, needs_break: false });
    }
    let Some(head_end) = text.find('\n') else {
        // a header that was being written when the power went
        return if header().starts_with(text) { Ok(Decoded { records: vec![], torn_tail: true, next_index: 0, good_bytes: 0, needs_break: false }) } else { Err(corrupt(1, "not a work ledger")) };
    };
    let head: serde_json::Value = serde_json::from_str(&text[..head_end]).map_err(|_| corrupt(1, "not a work ledger"))?;
    if head["ledger"] != NAME {
        return Err(corrupt(1, "not a work ledger"));
    }
    match head["v"].as_u64() {
        Some(v) if v == LEDGER_VERSION as u64 => {}
        Some(v) if v > LEDGER_VERSION as u64 => return Err(WorkError::new(ErrorCode::NewerSchema, format!("the work ledger is version {v}; this program reads up to {LEDGER_VERSION}"))),
        _ => return Err(corrupt(1, "no version")),
    }
    let mut records = vec![];
    let mut good = head_end + 1;
    let mut at = good;
    let mut line_no = 1;
    let mut torn = false;
    let mut needs_break = false;
    while at < text.len() {
        line_no += 1;
        let (line, next, whole) = match text[at..].find('\n') {
            Some(n) => (&text[at..at + n], at + n + 1, true),
            None => (&text[at..], text.len(), false),
        };
        let last = next >= text.len();
        match parse_line(line) {
            Ok((index, rec)) => {
                if index != records.len() as u64 {
                    return Err(corrupt(line_no, &format!("record {index} where record {} belongs", records.len())));
                }
                records.push(rec);
                // a whole record whose line break did not make it is still a whole record (its checksum proves it); the writer adds the break
                good = next;
                needs_break = !whole;
            }
            Err(_) if last => torn = true,
            Err(why) => return Err(corrupt(line_no, &why)),
        }
        at = next;
    }
    Ok(Decoded { next_index: records.len() as u64, records, torn_tail: torn, good_bytes: good, needs_break })
}
