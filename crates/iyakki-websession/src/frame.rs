//! The picture of one browser session: a shared file per session (`<dir>/<session>.fb`, mode 0600) the program draws into and the core reads
//! when a frame-ready message says so. The same idea as the web engine helper's frame file (`iyakki-webview`): the picture never crosses the
//! socket, only the message that it changed.
//!
//! Layout: 32 byte header (`IYWF`, version 1, width, height, `seq` twice: before and after the pixels, so a reader that caught a picture
//! half written sees the two differ and tries again) followed by `width * height * 4` bytes of RGBA, rows top to bottom.

use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 4] = b"IYWF";
pub const HEADER: u64 = 32;
/// The largest picture a session may have (the browser client's own limit).
pub const MAX_W: u32 = 3840;
pub const MAX_H: u32 = 2160;
/// Where the core keeps the files (a folder of the core's own, mode 0700).
pub const DEFAULT_DIR: &str = "/run/iyakki/web";

/// The path of a session's file; the id must be the hex the core minted (so no id can name another folder).
pub fn session_path(dir: &Path, session: &str) -> Result<PathBuf, String> {
    if !valid_id(session) {
        return Err("a session id is 16 to 64 lower-case hex digits".into());
    }
    Ok(dir.join(format!("{session}.fb")))
}

pub fn valid_id(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// What travels with a picture besides its pixels (F-FLEET-32): where the protected fields (a password box) are on it and whether one has the
/// focus. It is written between the two sequence numbers, so a reader never pairs a picture with the note of another one. At most [`MAX_NOTE_RECTS`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    /// `(x, y, w, h)` in pixels of the picture.
    pub protected: Vec<(u32, u32, u32, u32)>,
    pub protected_focus: bool,
}

pub const NOTE_MAGIC: &[u8; 4] = b"IYWN";
pub const MAX_NOTE_RECTS: usize = 64;

impl Note {
    fn encode(&self) -> Vec<u8> {
        let n = self.protected.len().min(MAX_NOTE_RECTS);
        let mut out = Vec::with_capacity(12 + n * 16);
        out.extend_from_slice(NOTE_MAGIC);
        out.extend_from_slice(&(n as u32).to_le_bytes());
        out.extend_from_slice(&[u8::from(self.protected_focus), 0, 0, 0]);
        for (x, y, w, h) in self.protected.iter().take(n) {
            for v in [x, y, w, h] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }
}

/// The program's end: creates the file (0600) and draws into it.
pub struct FrameWriter {
    file: File,
    path: PathBuf,
    seq: u64,
}

impl FrameWriter {
    pub fn create(dir: &Path, session: &str) -> io::Result<FrameWriter> {
        let path = session_path(dir, session).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        // a file that is there already is somebody else's or a leftover: never reused, never followed
        let _ = std::fs::remove_file(&path);
        let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).custom_flags(libc_o_nofollow()).open(&path)?;
        Ok(FrameWriter { file, path, seq: 0 })
    }

    /// Write one whole picture; returns its number. `rgba` must be `w * h * 4` bytes and the size within the limits.
    pub fn write(&mut self, w: u32, h: u32, rgba: &[u8]) -> io::Result<u64> {
        self.write_noted(w, h, rgba, &Note::default())
    }

    /// [`FrameWriter::write`] with the picture's [`Note`]. A plain `write` stores an empty note, so a note never outlives its picture.
    pub fn write_noted(&mut self, w: u32, h: u32, rgba: &[u8], note: &Note) -> io::Result<u64> {
        if w == 0 || h == 0 || w > MAX_W || h > MAX_H || rgba.len() as u64 != w as u64 * h as u64 * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("a picture of {w}x{h} with {} bytes", rgba.len())));
        }
        let begin = self.seq + 1;
        let mut head = [0u8; HEADER as usize];
        head[..4].copy_from_slice(MAGIC);
        head[4..8].copy_from_slice(&1u32.to_le_bytes());
        head[8..12].copy_from_slice(&w.to_le_bytes());
        head[12..16].copy_from_slice(&h.to_le_bytes());
        // first the "begin" number (the end number still the old one: a reader sees the difference), then the pixels, then the "end" number
        head[16..24].copy_from_slice(&begin.to_le_bytes());
        head[24..32].copy_from_slice(&self.seq.to_le_bytes());
        self.file.write_all_at(&head, 0)?;
        self.file.write_all_at(rgba, HEADER)?;
        self.file.write_all_at(&note.encode(), HEADER + rgba.len() as u64)?;
        self.file.write_all_at(&begin.to_le_bytes(), 24)?;
        self.seq = begin;
        Ok(begin)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Give the picture's memory back while nobody looks (F-FLEET-32): the file stays, empty, and a reader finds no picture in it until the
    /// next [`FrameWriter::write`] (whose number goes on counting, so a reader never takes a new picture for the old one).
    pub fn clear(&mut self) -> io::Result<()> {
        self.file.set_len(0)
    }
}

impl Drop for FrameWriter {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The core's end: reads what the program drew.
pub struct FrameReader {
    file: File,
}

/// What a read got: the picture's number and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub seq: u64,
    pub w: u32,
    pub h: u32,
}

impl FrameReader {
    pub fn open(dir: &Path, session: &str) -> io::Result<FrameReader> {
        let path = session_path(dir, session).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let file = std::fs::OpenOptions::new().read(true).custom_flags(libc_o_nofollow()).open(path)?;
        Ok(FrameReader { file })
    }

    /// The header, checked: the magic, the version, a size inside the limits and a file long enough for it.
    pub fn head(&self) -> io::Result<Head> {
        let mut h = [0u8; HEADER as usize];
        self.file.read_exact_at(&mut h, 0)?;
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        if &h[..4] != MAGIC || u32::from_le_bytes(h[4..8].try_into().unwrap()) != 1 {
            return Err(bad("the picture file is not one of ours"));
        }
        let (w, ht) = (u32::from_le_bytes(h[8..12].try_into().unwrap()), u32::from_le_bytes(h[12..16].try_into().unwrap()));
        if w == 0 || ht == 0 || w > MAX_W || ht > MAX_H {
            return Err(bad("the picture file names a size that is not allowed"));
        }
        let (a, b) = (u64::from_le_bytes(h[16..24].try_into().unwrap()), u64::from_le_bytes(h[24..32].try_into().unwrap()));
        if a != b {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "the picture is being written"));
        }
        if self.file.metadata()?.len() < HEADER + w as u64 * ht as u64 * 4 {
            return Err(bad("the picture file is shorter than its size says"));
        }
        Ok(Head { seq: a, w, h: ht })
    }

    /// The [`Note`] of the picture numbered `seq` (the number a read just returned): `None` when the program has drawn another picture since, so
    /// the caller reads again. A file with no note (an older program) is an empty note.
    pub fn note(&self, seq: u64) -> io::Result<Option<Note>> {
        let head = match self.head() {
            Ok(h) if h.seq == seq => h,
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(e) => return Err(e),
        };
        let at = HEADER + head.w as u64 * head.h as u64 * 4;
        let mut fixed = [0u8; 12];
        if self.file.read_exact_at(&mut fixed, at).is_err() || &fixed[..4] != NOTE_MAGIC {
            return Ok(Some(Note::default()));
        }
        let n = (u32::from_le_bytes(fixed[4..8].try_into().unwrap()) as usize).min(MAX_NOTE_RECTS);
        let mut body = vec![0u8; n * 16];
        if self.file.read_exact_at(&mut body, at + 12).is_err() {
            return Ok(Some(Note::default()));
        }
        let word = |i: usize| u32::from_le_bytes(body[i * 4..i * 4 + 4].try_into().unwrap());
        let note = Note { protected: (0..n).map(|k| (word(k * 4), word(k * 4 + 1), word(k * 4 + 2), word(k * 4 + 3))).collect(), protected_focus: fixed[8] != 0 };
        // the same picture before and after: the note is that picture's
        match self.head() {
            Ok(h) if h.seq == seq => Ok(Some(note)),
            _ => Ok(None),
        }
    }

    /// The whole picture, tried again a few times when it was being written; `Err` says why it could not be read.
    pub fn read_all(&self) -> io::Result<(Head, Vec<u8>)> {
        self.read_rect(None)
    }

    /// The pixels of one rectangle (clipped to the picture), rows top to bottom, or all of it for `None`.
    pub fn read_rect(&self, rect: Option<(u32, u32, u32, u32)>) -> io::Result<(Head, Vec<u8>)> {
        let mut last = io::Error::new(io::ErrorKind::WouldBlock, "the picture is being written");
        for _ in 0..5 {
            let head = match self.head() {
                Ok(h) => h,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    last = e;
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    continue;
                }
                Err(e) => return Err(e),
            };
            let (x, y, w, h) = match rect {
                None => (0, 0, head.w, head.h),
                Some((x, y, w, h)) => {
                    let x0 = x.min(head.w);
                    let y0 = y.min(head.h);
                    (x0, y0, x.saturating_add(w).min(head.w) - x0, y.saturating_add(h).min(head.h) - y0)
                }
            };
            let mut out = vec![0u8; w as usize * h as usize * 4];
            for row in 0..h as u64 {
                let at = HEADER + ((y as u64 + row) * head.w as u64 + x as u64) * 4;
                let from = row as usize * w as usize * 4;
                self.file.read_exact_at(&mut out[from..from + w as usize * 4], at)?;
            }
            // a writer that started the next picture meanwhile makes the numbers differ: the read is not one picture, so it is done again
            match self.head() {
                Ok(h2) if h2.seq == head.seq => return Ok((head, out)),
                _ => continue,
            }
        }
        Err(last)
    }
}

/// The smallest rectangle holding every pixel that differs, or `None` when the pictures are the same.
pub fn changed_rect(old: &[u8], new: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    if old.len() != new.len() || new.len() != w * h * 4 {
        return Some((0, 0, w, h));
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        let (a, b) = (&old[y * w * 4..(y + 1) * w * 4], &new[y * w * 4..(y + 1) * w * 4]);
        if a == b {
            continue;
        }
        let first = a.chunks(4).zip(b.chunks(4)).position(|(p, q)| p != q).unwrap_or(0);
        let last = a.chunks(4).zip(b.chunks(4)).rposition(|(p, q)| p != q).unwrap_or(first);
        x0 = x0.min(first);
        x1 = x1.max(last + 1);
        y0 = y0.min(y);
        y1 = y1.max(y + 1);
    }
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

/// `O_NOFOLLOW` on Linux, spelled out so this crate needs no libc.
#[cfg(target_os = "linux")]
fn libc_o_nofollow() -> i32 {
    0o400000
}
#[cfg(not(target_os = "linux"))]
fn libc_o_nofollow() -> i32 {
    0x0100
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00112233445566778899aabbccddeeff";

    fn dir(tag: &str) -> PathBuf {
        let d = PathBuf::from("/tmp").join(format!("iyk-wsf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn pic(w: u32, h: u32, v: u8) -> Vec<u8> {
        (0..w * h * 4).map(|i| v.wrapping_add(i as u8)).collect()
    }

    #[test]
    fn a_picture_written_is_the_picture_read_whole_and_by_rectangle() {
        let d = dir("a");
        let mut w = FrameWriter::create(&d, ID).unwrap();
        let p = pic(8, 6, 3);
        assert_eq!(w.write(8, 6, &p).unwrap(), 1);
        let r = FrameReader::open(&d, ID).unwrap();
        let (head, all) = r.read_all().unwrap();
        assert_eq!(head, Head { seq: 1, w: 8, h: 6 });
        assert_eq!(all, p);
        let (_, part) = r.read_rect(Some((2, 1, 3, 2))).unwrap();
        let mut want = Vec::new();
        for row in 1..3usize {
            want.extend_from_slice(&p[(row * 8 + 2) * 4..(row * 8 + 5) * 4]);
        }
        assert_eq!(part, want);
        // a rectangle partly outside is cut, one wholly outside is empty
        assert_eq!(r.read_rect(Some((6, 5, 9, 9))).unwrap().1.len(), 2 * 4);
        assert!(r.read_rect(Some((50, 50, 3, 3))).unwrap().1.is_empty());
        assert_eq!(w.write(8, 6, &p).unwrap(), 2);
        assert_eq!(r.head().unwrap().seq, 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_file_is_private_and_goes_when_the_writer_goes() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("b");
        let w = FrameWriter::create(&d, ID).unwrap();
        let path = w.path().to_path_buf();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        drop(w);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_id_that_is_not_the_cores_hex_names_no_file() {
        let d = dir("c");
        for bad in ["", "short", "../../etc/passwd", "00112233445566778899AABBCCDDEEFF", "0011223344556677/8899aabbccddeeff", &"a".repeat(65)] {
            assert!(session_path(&d, bad).is_err(), "{bad:?}");
            assert!(FrameWriter::create(&d, bad).is_err());
            assert!(FrameReader::open(&d, bad).is_err());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wrong_size_is_refused_and_a_damaged_file_is_not_read() {
        let d = dir("d");
        let mut w = FrameWriter::create(&d, ID).unwrap();
        assert!(w.write(0, 5, &[]).is_err());
        assert!(w.write(4, 4, &[0; 10]).is_err(), "the bytes must fit the size");
        assert!(w.write(MAX_W + 1, 1, &vec![0; (MAX_W as usize + 1) * 4]).is_err());
        w.write(2, 2, &pic(2, 2, 0)).unwrap();
        let r = FrameReader::open(&d, ID).unwrap();
        // somebody else's bytes
        std::fs::write(w.path(), b"not a picture file at all, only text of some length....").unwrap();
        assert!(r.head().is_err());
        // a size bigger than the file
        let mut h = [0u8; 32];
        h[..4].copy_from_slice(MAGIC);
        h[4..8].copy_from_slice(&1u32.to_le_bytes());
        h[8..12].copy_from_slice(&100u32.to_le_bytes());
        h[12..16].copy_from_slice(&100u32.to_le_bytes());
        std::fs::write(w.path(), h).unwrap();
        assert!(r.head().is_err(), "a file shorter than its header says is refused");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_picture_half_written_is_not_read_as_one() {
        let d = dir("e");
        let mut w = FrameWriter::create(&d, ID).unwrap();
        w.write(2, 2, &pic(2, 2, 1)).unwrap();
        let r = FrameReader::open(&d, ID).unwrap();
        // the writer began picture 2: begin number written, end number still 1
        w.file.write_all_at(&2u64.to_le_bytes(), 16).unwrap();
        let e = r.head().unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
        assert!(r.read_all().is_err(), "after its tries the reader says so instead of returning a torn picture");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_the_changed_part_of_the_picture_is_found() {
        let (w, h) = (10, 8);
        let a = vec![0u8; w * h * 4];
        assert_eq!(changed_rect(&a, &a, w, h), None);
        let mut b = a.clone();
        for (x, y) in [(2usize, 3usize), (6, 5)] {
            b[(y * w + x) * 4] = 255;
        }
        assert_eq!(changed_rect(&a, &b, w, h), Some((2, 3, 5, 3)));
        assert_eq!(changed_rect(&[], &b, w, h), Some((0, 0, w, h)), "no earlier picture means all of it");
    }

    #[test]
    fn a_file_that_is_a_link_is_not_followed() {
        let d = dir("f");
        let target = d.join("target");
        std::fs::write(&target, b"x").unwrap();
        std::os::unix::fs::symlink(&target, d.join(format!("{ID}.fb"))).unwrap();
        assert!(FrameReader::open(&d, ID).is_err());
        // the writer removes a leftover (a link too) and makes its own file
        assert!(FrameWriter::create(&d, ID).is_ok());
        assert_eq!(std::fs::read(&target).unwrap(), b"x", "the link's target was never written");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_note_of_protected_fields_travels_with_its_picture_and_never_with_another_one() {
        let d = dir("note");
        let mut w = FrameWriter::create(&d, ID).unwrap();
        let note = Note { protected: vec![(10, 20, 30, 8), (1, 2, 3, 4)], protected_focus: true };
        let seq = w.write_noted(8, 6, &pic(8, 6, 1), &note).unwrap();
        let r = FrameReader::open(&d, ID).unwrap();
        assert_eq!(r.note(seq).unwrap(), Some(note), "the reader gets the rectangles and the focus the program wrote");
        // the pixels are still the picture (the note lies after them)
        assert_eq!(r.read_all().unwrap().1, pic(8, 6, 1));
        // the next picture has no protected field: the old note is gone with the old picture, and asking for the old number says "read again"
        let seq2 = w.write(8, 6, &pic(8, 6, 2)).unwrap();
        assert_eq!(r.note(seq).unwrap(), None, "the note of a picture that was drawn over is not handed out for the new one");
        assert_eq!(r.note(seq2).unwrap(), Some(Note::default()));
        // the writer gives the memory back: no picture for the reader, and the next one has a new number
        w.clear().unwrap();
        assert!(r.head().is_err() && r.read_all().is_err(), "an emptied file is no picture");
        assert!(w.write(8, 6, &pic(8, 6, 9)).unwrap() > seq2);
        // more rectangles than the limit are cut, never a short read
        let many = Note { protected: (0..100).map(|i| (i, i, 1, 1)).collect(), protected_focus: false };
        let seq3 = w.write_noted(8, 6, &pic(8, 6, 3), &many).unwrap();
        assert_eq!(r.note(seq3).unwrap().unwrap().protected.len(), MAX_NOTE_RECTS);
        let _ = std::fs::remove_dir_all(&d);
    }
}
