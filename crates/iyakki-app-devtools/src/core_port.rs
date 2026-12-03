//! The core-backed DEV TOOLS port of the WASM tile (row F-SDK-2364): the app's [`DevToolsPort`] over the tile's one door. The thirteen tools are pure and run inside
//! the sandbox; what needs the machine is asked of the core: `call("devtools", method, json)` for a file the person's rules let the account read (`@/path`), the time stamp,
//! the audit line, and ping and the port checker (started with one call and asked for with another, so no call waits); `call("clipboard", ...)` for Copy and Paste;
//! and the person's own `home` domain for a saved QR picture, which the host asks the person about in their page before anything is written (the first try says so and
//! the same Save asked again after the yes writes it). A host that does not know a domain refuses the call and the port says so in words, never silence.
//!
//! The wire of the `devtools` domain, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown):
//!
//! * `read_text` `{"path", "max"}` → `{"text"}`; `stamp` → `{"text": "20261105-143012"}`; `audit` `{"action", "subject"}`;
//! * `net_ping` `{"host", "count"}` and `net_ports` `{"host", "spec"}` → `{}`; `net_poll` → `{"state": null | {"text", "finished"}}`; `net_stop` → `{}`.
//!
//! A PNG picture is not made in the sandbox (the picture writer is the machine's): it answers a sentence and the SVG picture is saved through `home`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::devtools::{b64, DevToolsPort, NetState};
use serde_json::{json, Value};

/// What a call that no core answered says.
pub const NEEDS_CORE: &str = "This needs the core's files and network, which this host does not serve to a browser tile.";

/// What a PNG save says: the picture writer is the machine's.
pub const NO_PNG: &str = "A PNG picture is made by the machine itself and cannot be saved from a browser tab yet; save the SVG picture instead.";

pub struct CoreDevTools<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreDevTools<S> {
    pub fn new(door: Shared<S>) -> CoreDevTools<S> {
        CoreDevTools { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("devtools", method, &args).map_err(|e| if e.trim().is_empty() { NEEDS_CORE.to_string() } else { format!("{NEEDS_CORE} ({})", e.trim()) })?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

impl<S: Source> DevToolsPort for CoreDevTools<S> {
    fn read_text_file(&mut self, path: &str, max: u64) -> Result<String, String> {
        let v = self.call("read_text", json!({ "path": path, "max": max }))?;
        v.get("text").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "the core's answer had no text".to_string())
    }

    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        // the person's Pictures folder through their own files, which asks them in their page first
        let path = format!("Pictures/{name}");
        let args = json!({ "kind": "save_bytes", "path": path, "b64": b64::encode(bytes, false, true) });
        match self.door.call("home", "change", &args) {
            Ok(v) => match v.get("error").and_then(Value::as_str) {
                Some(e) => Err(e.to_string()),
                None => Ok(path),
            },
            Err(e) if e.trim().is_empty() => Err(NEEDS_CORE.into()),
            // the host asked the person in their page: its words say so, and the same Save after the yes writes the file
            Err(e) => Err(e),
        }
    }

    fn png_with_dpi(&mut self, _w: u32, _h: u32, _rgba: &[u8], _dpi: f32) -> Result<Vec<u8>, String> {
        Err(NO_PNG.into())
    }

    fn stamp(&mut self) -> String {
        self.call("stamp", json!({})).ok().and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_string)).unwrap_or_default()
    }

    fn audit(&mut self, action: &str, detail: &str) {
        let _ = self.call("audit", json!({ "action": action, "subject": detail }));
    }

    fn net_ping(&mut self, host: &str, count: usize) -> Result<(), String> {
        self.call("net_ping", json!({ "host": host, "count": count })).map(|_| ())
    }

    fn net_ports(&mut self, host: &str, spec: &str) -> Result<(), String> {
        self.call("net_ports", json!({ "host": host, "spec": spec })).map(|_| ())
    }

    fn net_poll(&mut self) -> Option<NetState> {
        let v = self.call("net_poll", json!({})).ok()?;
        let s = v.get("state")?;
        if s.is_null() {
            return None;
        }
        Some(NetState { text: s.get("text").and_then(Value::as_str).unwrap_or("").to_string(), finished: s.get("finished").and_then(Value::as_bool).unwrap_or(true) })
    }

    fn net_stop(&mut self) {
        let _ = self.call("net_stop", json!({}));
    }

    fn clipboard_paste(&mut self) -> Option<String> {
        let v = self.door.call("clipboard", "paste", &json!({})).ok()?;
        v.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string)
    }

    fn clipboard_copy(&mut self, text: &str) {
        let _ = self.door.call("clipboard", "copy", &json!({ "text": text }));
    }
}
