//! F-SDK-624d (D-CHATPIC-1): the pictures a model writes into a chat answer (`![words](address)`), as the core handles them. This file is the data side: what the host
//! hands back, the checks of the address, the type and the size, and the safe decode. The permission card and the fetch are `AgentAssistant::picture` (embedassist.rs).
//!
//! What comes back from the internet is UNTRUSTED data: it is never run, never written to a file, only read by the existing picture decoder after the type, the bytes and the
//! size it claims have been checked. To remove: this file, the `pics` book in `embedassist.rs` and `AssistantHost::fetch_picture`; the real core then answers `NotOffered` again.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use iyakki_core_api::assistant::AnswerPicture;
use iyakki_web::image::{sniff, Kind};

/// The most bytes of a picture file the core takes.
pub const MAX_PICTURE_BYTES: usize = 4 * 1024 * 1024;
/// The most pixels each way a picture may claim in its header, and in all.
pub const MAX_SIDE: u32 = 4096;
pub const MAX_PIXELS: u64 = 16_000_000;
/// The picture the window takes is at most this many pixels each way (one megabyte as RGBA).
pub const SHOWN_SIDE: u32 = 512;
/// The most addresses one conversation may ask a card for.
pub const MAX_ADDRESSES: usize = 16;

/// What the host fetched: the type the server said and the bytes, both untrusted.
#[derive(Clone, Debug)]
pub struct PictureBytes {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// A decoded picture: width, height, RGBA.
pub type Decoded = (u32, u32, Vec<u8>);

/// The host of an address in words (for the card and the log; never the path or the query, which may hold a secret).
pub fn host_words(url: &str) -> String {
    iyakki_web::Url::parse(url).map(|u| u.host).unwrap_or_default()
}

/// Is this an address the core may ever ask about: http or https, no user name or password, no control characters.
pub fn check_address(url: &str) -> Result<(), String> {
    iyakki_web::Url::parse(url.trim()).map(|_| ()).map_err(|e| format!("That picture address is not fetched: {e}."))
}

/// The most local pictures (paths of the chat's work folder) one conversation keeps.
pub const MAX_LOCAL: usize = 64;

/// Lane lvfix2 (KI-32003): is this an absolute path the core may be asked about: it starts at the root, has no control character and no `.` or `..` part, and does not end in a slash.
pub fn check_local_path(path: &str) -> Result<(), String> {
    let bad = !path.starts_with('/') || path.len() > 1024 || path.ends_with('/') || path.chars().any(char::is_control) || path.split('/').skip(1).any(|c| c == "." || c == ".." || c.is_empty());
    if bad {
        return Err("That picture path is not used: it must be a full path with no . or .. part.".into());
    }
    Ok(())
}

/// The size a picture file claims in its own header, without decoding it. `None`: the header is not one of the four kinds.
pub fn declared_size(b: &[u8]) -> Option<(u32, u32)> {
    let be = |i: usize| b.get(i..i + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]));
    match sniff(b) {
        Kind::Png => (b.get(12..16)? == b"IHDR").then(|| (be(16), be(20))).and_then(|(w, h)| Some((w?, h?))),
        Kind::Gif => Some((u32::from(u16::from_le_bytes([*b.get(6)?, *b.get(7)?])), u32::from(u16::from_le_bytes([*b.get(8)?, *b.get(9)?])))),
        Kind::Jpeg => {
            let mut i = 2;
            while i + 9 < b.len() {
                if b[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let m = b[i + 1];
                if m == 0xFF {
                    i += 1;
                    continue;
                }
                if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
                    return Some((u32::from(u16::from_be_bytes([b[i + 7], b[i + 8]])), u32::from(u16::from_be_bytes([b[i + 5], b[i + 6]]))));
                }
                if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
                    i += 2;
                    continue;
                }
                i += 2 + usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
            }
            None
        }
        Kind::Webp => match b.get(12..16)? {
            b"VP8X" => {
                let le24 = |i: usize| b.get(i..i + 3).map(|x| u32::from(x[0]) | u32::from(x[1]) << 8 | u32::from(x[2]) << 16);
                Some((le24(24)? + 1, le24(27)? + 1))
            }
            b"VP8 " => Some((u32::from(u16::from_le_bytes([*b.get(26)?, *b.get(27)?]) & 0x3FFF), u32::from(u16::from_le_bytes([*b.get(28)?, *b.get(29)?]) & 0x3FFF))),
            b"VP8L" => {
                let v = u32::from_le_bytes([*b.get(21)?, *b.get(22)?, *b.get(23)?, *b.get(24)?]);
                Some(((v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1))
            }
            _ => None,
        },
        _ => None,
    }
}

const NOT_A_PICTURE: &str = "That is not a picture IYAKKI will take: only PNG, JPEG, GIF and WebP files are shown.";

/// Check what the server sent and decode it with the safe decoder. Order: size of the file, the type it says, the bytes' own kind (a label is not proof), the size its header
/// claims, then the decode (which is also scaled to fit the window). A decoder that fails or panics is a refusal in words.
pub fn decode(p: &PictureBytes) -> Result<Decoded, String> {
    decode_with(p, false)
}

/// [`decode`] for a file of the person's own work folder: a drawing (SVG) is taken too. Never for anything that came from the network (a drawing can hold scripts and links).
pub fn decode_local(p: &PictureBytes) -> Result<Decoded, String> {
    decode_with(p, true)
}

fn decode_with(p: &PictureBytes, allow_svg: bool) -> Result<Decoded, String> {
    if p.bytes.len() > MAX_PICTURE_BYTES {
        return Err(format!("That picture is larger than {} MB: it is not shown.", MAX_PICTURE_BYTES >> 20));
    }
    let ty = p.content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    // lane lvfix2: a drawing the chat's own tool saved (`show_svg`) comes from the person's work folder, never from the network; the in-house renderer draws it within the same window size
    let svg = allow_svg && ty == "image/svg+xml" && sniff(&p.bytes) == Kind::Svg;
    if !svg && !matches!(ty.as_str(), "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp") {
        return Err(NOT_A_PICTURE.into());
    }
    if !svg {
        let (w, h) = declared_size(&p.bytes).ok_or(NOT_A_PICTURE)?;
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(format!("That picture claims {w} x {h} pixels: pictures are at most {MAX_SIDE} pixels each way and {} million in all.", MAX_PIXELS / 1_000_000));
        }
    }
    let bytes = p.bytes.clone();
    let flat = std::panic::catch_unwind(move || iyakki_picdecode::lesson::flat_within(&bytes, SHOWN_SIDE as f32, SHOWN_SIDE)).map_err(|_| "That picture could not be read.".to_string())?;
    let f = flat.map_err(|_| NOT_A_PICTURE.to_string())?;
    if f.width == 0 || f.height == 0 || f.rgba.len() != f.width as usize * f.height as usize * 4 {
        return Err(NOT_A_PICTURE.into());
    }
    Ok((f.width, f.height, f.rgba))
}

/// The slot a fetch thread fills.
pub type Slot = Arc<Mutex<Option<Result<Decoded, String>>>>;

/// Where one address stands in one conversation.
pub enum Entry {
    /// The card is open.
    Asking,
    /// The person said no: remembered for the session.
    Denied,
    /// The person said yes; the fetch runs.
    Fetching(Slot),
    /// The end: the picture or the sentence.
    Done(AnswerPicture),
}

/// The addresses of one conversation and the cards that ask about them (call id to address).
#[derive(Default)]
pub struct Book {
    pub entries: BTreeMap<String, Entry>,
    pub asks: BTreeMap<String, String>,
}
