//! The file door of the connector (F-SDK-9900), connector side: ONE folder of this computer, granted by the person (the picker or `--door DIR`), answered ONLY to the core's requests.
//!
//! * One folder at a time: a new grant lets the old one go at once; the grant ends on `revoke`, when the page closes or when the program stops. Each start begins with no folder.
//! * No background reading: the door never lists, indexes or opens anything by itself. Every file operation is the answer to one request of the core (counted in [`Door::opens`], which
//!   stays 0 for a session with no requests).
//! * The path rules are the `--share` engine's (`share.rs`): every access walks from the granted folder's descriptor with no-follow opens, so a link anywhere in the path is refused and a
//!   `..` is a plain refusal. Links are never listed to the core, and the secret kinds (names starting `id_`, `.key`, `.pem`, `.p12`, `.kdbx`, the folders `.ssh` and `.gnupg`) are skipped
//!   and refused here as well (the core refuses them too: two doors, one list).
//! * The wire is JSON lines: `{"op":"list","dir":""}`, `{"op":"read","path":"a"}`, `{"op":"exists",..}`, `{"op":"write","path":"a","b64":"..","replace":false}`, `{"op":"mkdir",..}`; every
//!   reply is `{"ok":true,...}` or `{"ok":false,"error":"a sentence"}`. The real transport (the pinned-TLS link to the core) is the next slice; this module is the part that decides what
//!   a request may do.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::share::{Share, ShareError, MAX_FILE};

/// The most files in one listing the door sends (as `--share`).
pub use crate::share::MAX_ENTRIES;

/// What the connector tells the core when it offers the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub computer: String,
    /// The folder's own name, never the full path.
    pub folder: String,
    /// One-time handle (32 hex digits) that names this grant to the core.
    pub handle: String,
}

#[derive(Default)]
pub struct Door {
    grant: Mutex<Option<(Share, Offer)>>,
    opens: AtomicUsize,
}

/// A name that is never sent (the design's fixed list).
pub fn secret_kind(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("id_") || [".key", ".pem", ".p12", ".kdbx"].iter().any(|e| n.ends_with(e)) || n == ".ssh" || n == ".gnupg"
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { B64[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        acc = (acc << 6) | B64.iter().position(|b| *b == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn fail(e: impl AsRef<str>) -> Value {
    json!({"ok": false, "error": e.as_ref()})
}

fn share_fail(e: ShareError) -> Value {
    fail(e.text())
}

fn path_has_secret(p: &str) -> bool {
    p.split('/').any(secret_kind)
}

impl Door {
    pub fn new() -> Door {
        Door::default()
    }

    /// The person picked `dir`. The old grant is let go first (at once); the new one starts with no reading. Returns what the core is told.
    pub fn grant(&self, dir: &Path, computer: &str) -> Result<Offer, String> {
        let share = Share::new(dir, true)?;
        let folder = share.root().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "folder".into());
        let mut rnd = [0u8; 16];
        iyakki_sec::random_fill(&mut rnd).map_err(|_| "no random numbers".to_string())?;
        let offer = Offer { computer: computer.to_string(), folder, handle: iyakki_link::sigscheme::hex(&rnd) };
        let mut g = self.grant.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *g = None;
        *g = Some((share, offer.clone()));
        Ok(offer)
    }

    /// "Let go of this folder": nothing more is answered.
    pub fn revoke(&self) {
        *self.grant.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    pub fn offer(&self) -> Option<Offer> {
        self.grant.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|(_, o)| o.clone())
    }

    /// How many file operations were made for the core's requests (a session with no requests: 0).
    pub fn opens(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }

    /// Answer one request of the core for the grant named by `handle`. A wrong or let-go handle is refused without touching the disk.
    pub fn handle(&self, handle: &str, req: &Value) -> Value {
        let g = self.grant.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((share, offer)) = g.as_ref() else { return fail("No folder is offered.") };
        if offer.handle != handle {
            return fail("That grant was let go.");
        }
        let op = req.get("op").and_then(Value::as_str).unwrap_or("");
        let s = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("");
        if matches!(op, "read" | "write" | "mkdir" | "exists") && path_has_secret(s("path")) {
            return fail("Some files are never sent: keys and the ssh folder.");
        }
        match op {
            "list" => {
                self.opens.fetch_add(1, Ordering::SeqCst);
                match share.list(s("dir")) {
                    Ok(v) => {
                        let (mut skipped, mut entries) = (0, Vec::new());
                        for e in v {
                            if e.kind == "link" || secret_kind(&e.name) {
                                skipped += 1;
                            } else {
                                entries.push(json!({"name": e.name, "is_dir": e.kind == "dir", "size": e.size}));
                            }
                        }
                        json!({"ok": true, "entries": entries, "skipped": skipped})
                    }
                    Err(e) => share_fail(e),
                }
            }
            "read" => {
                self.opens.fetch_add(1, Ordering::SeqCst);
                match share.read(s("path")) {
                    Ok(b) => json!({"ok": true, "b64": b64_encode(&b)}),
                    Err(e) => share_fail(e),
                }
            }
            "exists" => {
                self.opens.fetch_add(1, Ordering::SeqCst);
                match share.exists(s("path")) {
                    Ok(b) => json!({"ok": true, "exists": b}),
                    Err(e) => share_fail(e),
                }
            }
            "write" => {
                self.opens.fetch_add(1, Ordering::SeqCst);
                let Some(bytes) = b64_decode(s("b64")) else { return fail("The bytes are not valid base64.") };
                if bytes.len() as u64 > MAX_FILE {
                    return share_fail(ShareError::TooLarge);
                }
                match share.write(s("path"), &bytes, req.get("replace").and_then(Value::as_bool).unwrap_or(false)) {
                    Ok(()) => json!({"ok": true}),
                    Err(e) => share_fail(e),
                }
            }
            "mkdir" => {
                self.opens.fetch_add(1, Ordering::SeqCst);
                match share.mkdir(s("path")) {
                    Ok(()) => json!({"ok": true}),
                    Err(e) => share_fail(e),
                }
            }
            _ => fail("Unknown request."),
        }
    }
}

/// The longest request line the door reads (a 128 MiB file written as base64 text, with room for the rest of the line).
pub const MAX_REQUEST_LINE: usize = 180 * 1024 * 1024;

/// Answer the core's requests on one stream: one JSON line in (`{"handle":..,"op":..,..}`), one JSON line out, until the stream ends (the person closed the page, the link dropped) or a line
/// cannot be written back. Every request is answered by [`Door::handle`] with the handle it carries, so a let-go folder or a stranger's handle touches nothing. A line that is not a request is
/// answered with a sentence, an empty line is skipped. Nothing is read on the disk without a request line. Returns how many requests were answered.
pub fn serve_lines<R: std::io::BufRead, W: std::io::Write>(door: &Door, mut reader: R, mut writer: W) -> Result<usize, String> {
    use std::io::{BufRead, Read};
    let mut answered = 0;
    loop {
        let mut buf = Vec::new();
        let n = (&mut reader).take(MAX_REQUEST_LINE as u64 + 1).read_until(b'\n', &mut buf).map_err(|e| format!("the request could not be read: {e}"))?;
        if n == 0 {
            return Ok(answered);
        }
        if buf.len() > MAX_REQUEST_LINE {
            return Err("a request line is too long: the link is closed.".into());
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let reply = match iyakki_sec::jsondepth::parse_value("connect-door", line.as_bytes()) {
            Ok(req) if req.is_object() => door.handle(req.get("handle").and_then(Value::as_str).unwrap_or(""), &req),
            Err(e) if e == iyakki_sec::jsondepth::REFUSED_SENTENCE => fail(iyakki_sec::jsondepth::REFUSED_SENTENCE),
            _ => fail("That was not a request."),
        };
        writer.write_all(reply.to_string().as_bytes()).and_then(|()| writer.write_all(b"\n")).and_then(|()| writer.flush()).map_err(|e| format!("the answer could not be sent: {e}"))?;
        answered += 1;
    }
}
