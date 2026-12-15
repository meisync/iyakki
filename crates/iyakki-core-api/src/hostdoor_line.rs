//! The line transport of the host door (F-SDK-9977): how the core talks to the connector once a real stream joins them. One request is one JSON line (`{"handle":..,"op":..,..}`), one
//! answer is one JSON line (`{"ok":true,..}` or `{"ok":false,"error":"a sentence"}`), exactly what `iyakki-connect::door::serve_lines` answers. The stream itself (the pinned-TLS link the
//! connector opens to the core) is the caller's: [`StreamLink`] works over any reader and writer, [`LineConnector`] over any [`DoorLink`]. A dead link, a refusal and an answer that makes no sense are
//! sentences, never silence. HOW to remove: delete this file, its tests and the two lines of `lib.rs`.

use std::io::{BufRead, Read, Write};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::clouddrive::{b64_decode, b64_encode};
use crate::hostdoor::*;

/// One line out, one line back.
pub trait DoorLink: Send + Sync {
    fn call(&self, line: &str) -> Result<String, String>;
}

const NOT_UNDERSTOOD: &str = "The answer of this computer's connector was not understood.";

/// The connector of the window's computer seen through a [`DoorLink`].
pub struct LineConnector {
    link: Box<dyn DoorLink>,
    handle: String,
}

impl LineConnector {
    pub fn new(link: Box<dyn DoorLink>, handle: &str) -> LineConnector {
        LineConnector { link, handle: handle.to_string() }
    }

    fn ask(&self, mut req: Value) -> Result<Value, String> {
        req["handle"] = Value::String(self.handle.clone());
        let line = req.to_string();
        let back = self.link.call(&line).map_err(|e| format!("This computer's connector did not answer: {e}"))?;
        let v: Value = serde_json::from_str(&back).map_err(|_| NOT_UNDERSTOOD.to_string())?;
        match v.get("ok").and_then(Value::as_bool) {
            Some(true) => Ok(v),
            Some(false) => Err(v.get("error").and_then(Value::as_str).unwrap_or("The connector refused.").to_string()),
            None => Err(NOT_UNDERSTOOD.into()),
        }
    }
}

impl DoorConnector for LineConnector {
    fn list(&self, dir: &str) -> Result<Vec<DoorEntry>, String> {
        let v = self.ask(json!({"op": "list", "dir": dir}))?;
        let entries = v.get("entries").and_then(Value::as_array).ok_or(NOT_UNDERSTOOD)?;
        entries
            .iter()
            .map(|e| Some(DoorEntry { name: e.get("name")?.as_str()?.to_string(), is_dir: e.get("is_dir")?.as_bool()?, size: e.get("size")?.as_u64()? }))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| NOT_UNDERSTOOD.to_string())
    }

    fn read(&self, path: &str, max: usize) -> Result<Vec<u8>, String> {
        let v = self.ask(json!({"op": "read", "path": path}))?;
        let bytes = v.get("b64").and_then(Value::as_str).and_then(b64_decode).ok_or(NOT_UNDERSTOOD)?;
        if bytes.len() > max {
            return Err(format!("{path} is larger than the {max} bytes asked for."));
        }
        Ok(bytes)
    }

    fn exists(&self, path: &str) -> Result<bool, String> {
        self.ask(json!({"op": "exists", "path": path}))?.get("exists").and_then(Value::as_bool).ok_or_else(|| NOT_UNDERSTOOD.to_string())
    }

    fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<(), String> {
        self.ask(json!({"op": "write", "path": path, "b64": b64_encode(bytes), "replace": replace})).map(|_| ())
    }

    fn mkdir(&self, path: &str) -> Result<(), String> {
        self.ask(json!({"op": "mkdir", "path": path})).map(|_| ())
    }
}

/// The most one answer line may hold (a 128 MiB file as base64 text, with room for the rest of the line).
pub const MAX_LINE: usize = 180 * 1024 * 1024;

/// A [`DoorLink`] over a reader and a writer (a socket's two halves, a TLS stream split in two, a pipe). One call at a time.
pub struct StreamLink {
    io: Mutex<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)>,
    cap: usize,
}

impl StreamLink {
    pub fn new<R: BufRead + Send + 'static, W: Write + Send + 'static>(r: R, w: W) -> StreamLink {
        StreamLink::with_cap(r, w, MAX_LINE)
    }

    pub fn with_cap<R: BufRead + Send + 'static, W: Write + Send + 'static>(r: R, w: W, cap: usize) -> StreamLink {
        StreamLink { io: Mutex::new((Box::new(r), Box::new(w))), cap }
    }
}

impl DoorLink for StreamLink {
    fn call(&self, line: &str) -> Result<String, String> {
        let mut g = self.io.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (r, w) = &mut *g;
        w.write_all(line.as_bytes()).and_then(|()| w.write_all(b"\n")).and_then(|()| w.flush()).map_err(|e| format!("the request could not be sent: {e}"))?;
        let mut buf = Vec::new();
        let n = r.by_ref().take(self.cap as u64 + 1).read_until(b'\n', &mut buf).map_err(|e| format!("the answer could not be read: {e}"))?;
        if n == 0 {
            return Err("the connection to the computer ended.".into());
        }
        if buf.last() != Some(&b'\n') {
            return Err(if buf.len() > self.cap { "the answer is too long.".into() } else { "the connection ended in the middle of an answer.".into() });
        }
        buf.pop();
        String::from_utf8(buf).map_err(|_| "the answer is not text.".to_string())
    }
}
