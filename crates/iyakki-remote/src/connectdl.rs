//! `/connect/download` (F-SDK-1423, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 5 and owner answer 4): the IYAKKI connect program is NOT part of
//! the image. This machine serves it only when an administrator put a file at `<data>/connect-download/iyakki-connect` together with its detached
//! signature `iyakki-connect.sig` (128 hex characters, ed25519 over the exact bytes of the file, by the downloads-manifest key). A file without a
//! matching signature is never served, and the answer says which of the three cases it is. Otherwise the person gets a page that links to the
//! project's release page. Served only while client connections are on, like the rest of `/connect`.

use std::path::Path;

use ed25519_dalek::VerifyingKey;

use crate::http::Response;

pub const FILE: &str = "iyakki-connect";
pub const SIG: &str = "iyakki-connect.sig";
/// The largest file served (the program is a few megabytes).
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing was put here.
    Absent,
    /// A file is there and it is signed by the key: it is served.
    Signed(std::path::PathBuf),
    /// A file is there and it is not served, for this reason.
    Refused(String),
}

pub fn state(dir: &Path, key: Option<&VerifyingKey>) -> State {
    let base = dir.join(crate::modes::DOWNLOAD_DIR);
    let file = base.join(FILE);
    let Ok(meta) = std::fs::symlink_metadata(&file) else { return State::Absent };
    if !meta.is_file() {
        return State::Refused("the file is not a plain file".into());
    }
    if meta.len() > MAX_BYTES {
        return State::Refused("the file is larger than 64 MB".into());
    }
    let Some(key) = key else { return State::Refused("this image has no signing key to check the file against".into()) };
    let Ok(sig) = std::fs::read_to_string(base.join(SIG)) else { return State::Refused("the file has no signature next to it".into()) };
    let Ok(bytes) = std::fs::read(&file) else { return State::Refused("the file cannot be read".into()) };
    match iyakki_agent::dlmanifest::verify_signature(key, &bytes, &sig) {
        Ok(()) => State::Signed(file),
        Err(_) => State::Refused("its signature does not match the file".into()),
    }
}

fn info(text: &str) -> Response {
    let page = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>IYAKKI connect</title></head><body><h1>IYAKKI connect</h1><p>{}</p><p><a href=\"{}\" rel=\"noreferrer\">The project's release page</a> has the program for your computer.</p><p><a href=\"/\">Back to the screen picture</a></p><p>Experimental, off by default.</p></body></html>",
        text,
        iyakki_shared::remotemodes::RELEASE_PAGE
    );
    Response::html(&page).header("Content-Security-Policy", "default-src 'none'; frame-ancestors 'none'").header("Referrer-Policy", "no-referrer").header("Cache-Control", "no-store")
}

/// The answer for `GET /connect/download`.
pub fn serve(dir: &Path, key: Option<&VerifyingKey>) -> Response {
    match state(dir, key) {
        State::Signed(f) => match std::fs::read(&f) {
            Ok(b) => Response::new(200, "application/octet-stream", b)
                .header("Content-Disposition", "attachment; filename=\"iyakki-connect\"")
                .header("X-Content-Type-Options", "nosniff")
                .header("Cache-Control", "no-store"),
            Err(_) => info("The program could not be read on this machine."),
        },
        State::Absent => info("This machine does not carry the IYAKKI connect program: the image never ships it, and nobody has put a signed copy here."),
        State::Refused(why) => info(&format!("A copy of the program was put on this machine but is not offered: {why}.")),
    }
}
