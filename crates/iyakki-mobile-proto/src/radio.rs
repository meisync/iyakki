//! The sound of the instance's RADIO app on its way to a phone (EXPERIMENTAL): the frames and the buffer that puts them back in order.
//!
//! Four messages, each one binary message of the session: [`Msg::Start`] (what is coming: coding, rate, channels, station), [`Msg::Audio`]
//! (a numbered, timed piece of sound), [`Msg::Meta`] (the title changed) and [`Msg::Stop`] (why it ended). Two kinds of coding: the
//! station's own compressed stream passed on unchanged ([`Codec::Mp3`], [`Codec::AacAdts`], [`Codec::Ogg`]; the phone's own decoder plays
//! it, nothing is converted, about 16 KB/s for a usual station) and plain samples ([`Codec::PcmS16le`], for sound the instance had to
//! decode anyway). No encoder is in here and none is planned: an in-house Opus encoder is not written (CLIENT-SPLIT-DESIGN.md 7e).
//!
//! The receiver's [`Jitter`] buffer takes frames in any order, drops doubles and late ones, hands them out in order and names a hole
//! as a hole ([`Out::Gap`]) so the player can fill it with silence; it never holds more than [`MAX_BUFFERED`] frames. No clock is in
//! here: the player pulls a frame when it needs one.

use std::collections::BTreeMap;

/// The most bytes of sound in one frame.
pub const MAX_PAYLOAD: usize = 16 * 1024;
/// The longest station name or title, in bytes.
pub const MAX_TITLE: usize = 256;
/// The most frames a [`Jitter`] buffer holds.
pub const MAX_BUFFERED: usize = 64;
/// Sample rates a stream may have.
pub const RATES: [u32; 8] = [8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000];

const MAGIC: [u8; 2] = *b"IR";
const VERSION: u8 = 1;
const HEAD: usize = 2 + 1 + 1 + 4;

/// How the sound is coded. The numbers are the wire values and never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// Signed 16-bit samples, little-endian, channels interleaved.
    PcmS16le = 1,
    /// MPEG audio frames as the station sent them.
    Mp3 = 2,
    /// AAC in ADTS frames as the station sent them.
    AacAdts = 3,
    /// Ogg pages (Vorbis or Opus inside) as the station sent them.
    Ogg = 4,
}

/// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The station or the track ended.
    Ended = 0,
    /// The person stopped it (on either end).
    Stopped = 1,
    /// The phone was revoked or the switch was turned off on the instance.
    Revoked = 2,
    /// Another stream takes its place.
    Replaced = 3,
    /// The instance lost the station.
    Error = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    Start { stream: u32, codec: Codec, rate: u32, channels: u8, title: String },
    Audio { stream: u32, seq: u32, ts_ms: u32, payload: Vec<u8> },
    Meta { stream: u32, title: String },
    Stop { stream: u32, reason: StopReason },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    Short,
    BadMagic,
    BadVersion(u8),
    UnknownType(u8),
    UnknownCodec(u8),
    UnknownReason(u8),
    BadRate(u32),
    BadChannels(u8),
    /// A payload or a title over its limit (the size that was claimed).
    TooBig(usize),
    /// A frame with no sound in it.
    Empty,
    /// The lengths in the message and its size disagree.
    Length,
    /// A title that is not UTF-8 or holds a control character.
    BadText,
}

fn title_ok(t: &str) -> Result<(), FrameError> {
    if t.len() > MAX_TITLE {
        return Err(FrameError::TooBig(t.len()));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err(FrameError::BadText);
    }
    Ok(())
}

fn start_ok(rate: u32, channels: u8) -> Result<(), FrameError> {
    if !RATES.contains(&rate) {
        return Err(FrameError::BadRate(rate));
    }
    if channels != 1 && channels != 2 {
        return Err(FrameError::BadChannels(channels));
    }
    Ok(())
}

/// The bytes of a message: `IR`, version, type (1 start, 2 audio, 3 meta, 4 stop), stream id, then the fields (big-endian).
pub fn encode(msg: &Msg) -> Result<Vec<u8>, FrameError> {
    let (kind, stream) = match msg {
        Msg::Start { stream, .. } => (1u8, *stream),
        Msg::Audio { stream, .. } => (2, *stream),
        Msg::Meta { stream, .. } => (3, *stream),
        Msg::Stop { stream, .. } => (4, *stream),
    };
    let mut out = Vec::with_capacity(HEAD + 16);
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.push(kind);
    out.extend_from_slice(&stream.to_be_bytes());
    match msg {
        Msg::Start { codec, rate, channels, title, .. } => {
            start_ok(*rate, *channels)?;
            title_ok(title)?;
            out.push(*codec as u8);
            out.extend_from_slice(&rate.to_be_bytes());
            out.push(*channels);
            out.extend_from_slice(&(title.len() as u16).to_be_bytes());
            out.extend_from_slice(title.as_bytes());
        }
        Msg::Audio { seq, ts_ms, payload, .. } => {
            if payload.is_empty() {
                return Err(FrameError::Empty);
            }
            if payload.len() > MAX_PAYLOAD {
                return Err(FrameError::TooBig(payload.len()));
            }
            out.extend_from_slice(&seq.to_be_bytes());
            out.extend_from_slice(&ts_ms.to_be_bytes());
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
            out.extend_from_slice(payload);
        }
        Msg::Meta { title, .. } => {
            title_ok(title)?;
            out.extend_from_slice(&(title.len() as u16).to_be_bytes());
            out.extend_from_slice(title.as_bytes());
        }
        Msg::Stop { reason, .. } => out.push(*reason as u8),
    }
    Ok(out)
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// `len` (two bytes at the start of `b`) and exactly that many bytes after it, nothing more.
fn sized(b: &[u8], max: usize) -> Result<&[u8], FrameError> {
    if b.len() < 2 {
        return Err(FrameError::Short);
    }
    let len = u16::from_be_bytes([b[0], b[1]]) as usize;
    if len > max {
        return Err(FrameError::TooBig(len));
    }
    if b.len() - 2 != len {
        return Err(FrameError::Length);
    }
    Ok(&b[2..])
}

fn title_of(b: &[u8]) -> Result<String, FrameError> {
    let t = std::str::from_utf8(sized(b, MAX_TITLE)?).map_err(|_| FrameError::BadText)?;
    title_ok(t)?;
    Ok(t.to_string())
}

/// The message of some bytes. Every limit is checked on the claimed size before anything is copied; bytes left over are an error.
pub fn decode(bytes: &[u8]) -> Result<Msg, FrameError> {
    if bytes.len() < HEAD {
        return Err(FrameError::Short);
    }
    if bytes[..2] != MAGIC {
        return Err(FrameError::BadMagic);
    }
    if bytes[2] != VERSION {
        return Err(FrameError::BadVersion(bytes[2]));
    }
    let stream = be32(&bytes[4..8]);
    let rest = &bytes[HEAD..];
    match bytes[3] {
        1 => {
            if rest.len() < 6 {
                return Err(FrameError::Short);
            }
            let codec = match rest[0] {
                1 => Codec::PcmS16le,
                2 => Codec::Mp3,
                3 => Codec::AacAdts,
                4 => Codec::Ogg,
                c => return Err(FrameError::UnknownCodec(c)),
            };
            let (rate, channels) = (be32(&rest[1..5]), rest[5]);
            start_ok(rate, channels)?;
            Ok(Msg::Start { stream, codec, rate, channels, title: title_of(&rest[6..])? })
        }
        2 => {
            if rest.len() < 8 {
                return Err(FrameError::Short);
            }
            let payload = sized(&rest[8..], MAX_PAYLOAD)?;
            if payload.is_empty() {
                return Err(FrameError::Empty);
            }
            Ok(Msg::Audio { stream, seq: be32(&rest[..4]), ts_ms: be32(&rest[4..8]), payload: payload.to_vec() })
        }
        3 => Ok(Msg::Meta { stream, title: title_of(rest)? }),
        4 => {
            if rest.len() != 1 {
                return Err(if rest.is_empty() { FrameError::Short } else { FrameError::Length });
            }
            let reason = match rest[0] {
                0 => StopReason::Ended,
                1 => StopReason::Stopped,
                2 => StopReason::Revoked,
                3 => StopReason::Replaced,
                4 => StopReason::Error,
                r => return Err(FrameError::UnknownReason(r)),
            };
            Ok(Msg::Stop { stream, reason })
        }
        t => Err(FrameError::UnknownType(t)),
    }
}

/// Plain samples cut into audio frames of `frame_ms` (the last one may be shorter). `samples` holds whole sample frames (all channels);
/// a spare sample at the end is dropped. Numbers and times count on from `first_seq` and `first_ts_ms` and wrap.
pub fn cut_pcm(stream: u32, first_seq: u32, first_ts_ms: u32, rate: u32, channels: u8, samples: &[i16], frame_ms: u32) -> Vec<Msg> {
    let ch = channels.clamp(1, 2) as usize;
    // whole sample frames to a message, and never more bytes than a message may carry
    let per = ((rate as usize * frame_ms.max(1) as usize / 1000).max(1) * ch).min(MAX_PAYLOAD / 2 / ch * ch);
    let whole = samples.len() / ch * ch;
    let mut out = Vec::with_capacity(whole / per + 1);
    let mut done = 0usize;
    for (i, chunk) in samples[..whole].chunks(per).enumerate() {
        let ts = first_ts_ms.wrapping_add((done as u64 / ch as u64 * 1000 / rate.max(1) as u64) as u32);
        out.push(Msg::Audio { stream, seq: first_seq.wrapping_add(i as u32), ts_ms: ts, payload: chunk.iter().flat_map(|s| s.to_le_bytes()).collect() });
        done += chunk.len();
    }
    out
}

/// What the buffer did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    Kept,
    /// This number is in the buffer already.
    Duplicate,
    /// This number was handed out or given up as a hole already.
    Late,
    /// A frame of another stream.
    OtherStream,
    /// Not an audio frame.
    NotAudio,
    /// The frame is so far ahead that the buffer was emptied and starts again from it (the receiver fell behind or the sender jumped).
    Resynced,
}

/// What the player gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    Frame { seq: u32, ts_ms: u32, payload: Vec<u8> },
    /// Frame `seq` never came: play silence of one frame's length (plain samples) or go on (a compressed stream).
    Gap { seq: u32 },
}

/// The receiving side's reorder buffer for one stream.
#[derive(Debug)]
pub struct Jitter {
    stream: u32,
    depth: usize,
    /// The next number to hand out; `None` until the first frame came.
    next: Option<u32>,
    primed: bool,
    /// The waiting frames by their number (time and sound); order is decided by the wrapping distance from `next`, not by the key.
    held: BTreeMap<u32, (u32, Vec<u8>)>,
}

impl Jitter {
    /// `depth` frames are collected before the first one is handed out, and a hole is given up when that many frames wait behind it
    /// (at least 1, at most half of [`MAX_BUFFERED`]).
    pub fn new(stream: u32, depth: usize) -> Jitter {
        Jitter { stream, depth: depth.clamp(1, MAX_BUFFERED / 2), next: None, primed: false, held: BTreeMap::new() }
    }

    pub fn buffered(&self) -> usize {
        self.held.len()
    }

    pub fn push(&mut self, msg: &Msg) -> Pushed {
        let Msg::Audio { stream, seq, ts_ms, payload } = msg else { return Pushed::NotAudio };
        if *stream != self.stream {
            return Pushed::OtherStream;
        }
        let next = match self.next {
            Some(n) => n,
            None => {
                self.next = Some(*seq);
                *seq
            }
        };
        let ahead = seq.wrapping_sub(next);
        if ahead >= 1 << 31 {
            // behind `next`: before the first frame was handed out an earlier frame may still move the start back
            if !self.primed && next.wrapping_sub(*seq) as usize + self.held.len() < MAX_BUFFERED {
                self.next = Some(*seq);
                self.held.insert(*seq, (*ts_ms, payload.clone()));
                return Pushed::Kept;
            }
            return Pushed::Late;
        }
        if ahead as usize >= MAX_BUFFERED {
            self.held.clear();
            self.next = Some(*seq);
            self.primed = false;
            self.held.insert(*seq, (*ts_ms, payload.clone()));
            return Pushed::Resynced;
        }
        if self.held.contains_key(seq) {
            return Pushed::Duplicate;
        }
        self.held.insert(*seq, (*ts_ms, payload.clone()));
        Pushed::Kept
    }

    /// The next frame in order, a hole, or `None` when the player has to wait (nothing there yet, or still collecting).
    pub fn pop(&mut self) -> Option<Out> {
        let next = self.next?;
        if !self.primed {
            if self.held.len() < self.depth {
                return None;
            }
            self.primed = true;
        }
        if let Some((ts_ms, payload)) = self.held.remove(&next) {
            self.next = Some(next.wrapping_add(1));
            return Some(Out::Frame { seq: next, ts_ms, payload });
        }
        if self.held.len() >= self.depth {
            self.next = Some(next.wrapping_add(1));
            return Some(Out::Gap { seq: next });
        }
        None
    }

    /// The stream ended or was replaced: forget everything and wait for frames of `stream`.
    pub fn reset(&mut self, stream: u32) {
        *self = Jitter::new(stream, self.depth);
    }
}

/// The longest station name and stream address the phone's own player takes, in bytes.
pub const MAX_STATION_NAME: usize = 60;
pub const MAX_STATION_URL: usize = 512;

/// Why a station cannot be played by the phone's own player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StationError {
    NoName,
    NameTooLong,
    /// Plain `http`: the phone app sends nothing unprotected.
    NotHttps,
    BadAddress,
}

impl StationError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            StationError::NoName => "Give the station a name.".into(),
            StationError::NameTooLong => format!("The name is too long (at most {MAX_STATION_NAME} letters)."),
            StationError::NotHttps => "The phone plays only stations with a secure address (https://). This one can still be played on the computer.".into(),
            StationError::BadAddress => "This is not a stream address. It looks like https://stream.example.org/live.mp3.".into(),
        }
    }
}

/// The rules for a station the phone plays by itself (the phone fetches the stream from the station, not from the instance): a short
/// name without control characters, and an `https://` address with a host and nothing a player could misread. Gives the cleaned pair.
pub fn station_check(name: &str, url: &str) -> Result<(String, String), StationError> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(StationError::NoName);
    }
    if name.len() > MAX_STATION_NAME || name.chars().any(|c| c.is_control()) {
        return Err(StationError::NameTooLong);
    }
    let url = url.trim();
    if url.get(.."http://".len()).is_some_and(|p| p.eq_ignore_ascii_case("http://")) {
        return Err(StationError::NotHttps);
    }
    let rest = url.strip_prefix("https://").ok_or(StationError::BadAddress)?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_only = host.rsplit_once(':').map_or(host, |(h, p)| if p.bytes().all(|c| c.is_ascii_digit()) && !p.is_empty() { h } else { "" });
    let host_ok = !host_only.is_empty() && host_only.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-') && !host_only.starts_with(['.', '-']) && !host_only.contains("..");
    if !host_ok || url.len() > MAX_STATION_URL || url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '<' || c == '>' || c == '\\') {
        return Err(StationError::BadAddress);
    }
    Ok((name, url.to_string()))
}
