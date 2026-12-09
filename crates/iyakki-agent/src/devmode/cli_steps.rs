//! `iyakki dev steps FILE [-o DIR]` (F-SDK-9999n): run a step file of the SDK test interface (F-SDK-9999k) against the paired device. The
//! runner and the step words are the SDK's (`iyakki_ui_sdk::testkit_device`); this file is the device: every step is one signed request
//! (`/v1/dev/state`, `/v1/dev/click`, `/v1/dev/input`, `/v1/dev/screenshot`), so the device's scopes (debug, input), its refusals (a secret
//! field, a covered button) and its audit apply unchanged. Files of the run (screenshots, dumps) go into the folder of `-o` (default `iyakki-steps`).

use std::path::{Path, PathBuf};

use iyakki_ui_sdk::testkit::StepOut;
use iyakki_ui_sdk::testkit_device::{run_device_steps, DeviceScreen, StepDevice};
use serde_json::{json, Value};

use super::cli::Args;
use super::client::DevClient;

/// One signed request: method, path, body to the parsed answer.
pub type Call<'a> = &'a dyn Fn(&str, &str, &[u8]) -> Result<Value, String>;

/// The device as the runner sees it, over an injected caller (a test passes a fake).
pub struct ApiDevice<'a> {
    pub call: Call<'a>,
    pub shot: &'a dyn Fn() -> Result<Vec<u8>, String>,
    pub sleep: &'a dyn Fn(u64),
}

/// The screen as the runner wants it, from the answer of `GET /v1/dev/state`.
pub fn screen_from_state(v: &Value) -> DeviceScreen {
    let strs = |k: &str, f: &str| -> Vec<String> { v[k].as_array().into_iter().flatten().filter_map(|x| x[f].as_str()).map(str::to_string).collect() };
    let mut o = v.clone();
    if let Some(m) = o.as_object_mut() {
        m.remove("text");
    }
    DeviceScreen { app: v["app"].as_str().unwrap_or("").to_string(), texts: strs("lines", "text"), buttons: strs("buttons", "label"), text_hidden: v["text_hidden"].as_bool().unwrap_or(false), json: serde_json::to_string_pretty(&o).unwrap_or_default() }
}

impl StepDevice for ApiDevice<'_> {
    fn screen(&mut self) -> Result<DeviceScreen, String> {
        Ok(screen_from_state(&(self.call)("GET", "/v1/dev/state", b"")?))
    }
    fn click(&mut self, label: &str) -> Result<(), String> {
        (self.call)("POST", "/v1/dev/click", json!({ "label": label }).to_string().as_bytes()).map(|_| ())
    }
    fn text(&mut self, text: &str) -> Result<(), String> {
        (self.call)("POST", "/v1/dev/input", json!({ "kind": "text", "text": text }).to_string().as_bytes()).map(|_| ())
    }
    fn key(&mut self, name: &str) -> Result<(), String> {
        (self.call)("POST", "/v1/dev/input", json!({ "kind": "key", "name": name }).to_string().as_bytes()).map(|_| ())
    }
    fn wait(&mut self, ms: u64) {
        (self.sleep)(ms)
    }
    fn screenshot(&mut self) -> Result<Vec<u8>, String> {
        (self.shot)()
    }
}

/// Files of a run into a folder; a name that would leave the folder is refused. No goldens on a device (`get` finds nothing).
pub struct DirOut(pub PathBuf);

impl StepOut for DirOut {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if name.is_empty() || name.starts_with('/') || name.contains("..") || name.contains('\\') {
            return Err(format!("{name}: not a name inside the output folder"));
        }
        let p = self.0.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
    }
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn wants_update(&self) -> bool {
        false
    }
}

/// The report text and whether it passed; the file is read here.
pub fn run_file(file: &Path, dev: &mut dyn StepDevice, out_dir: &Path) -> Result<(String, bool), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let rep = run_device_steps(dev, &text, &mut DirOut(out_dir.to_path_buf()));
    Ok((rep.render(), rep.passed()))
}

pub(super) fn steps(args: &Args, c: &DevClient, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let file = args.pos.get(1).ok_or("usage: iyakki dev steps FILE.json [-o DIR]   (the step words are in docs/sdk/testing.md; scopes debug and input)")?;
    let dir = PathBuf::from(args.get("-o").unwrap_or("iyakki-steps"));
    let call = |m: &str, p: &str, b: &[u8]| c.call(m, p, &[], b);
    let shot = || c.screenshot();
    let sleep = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms.min(60_000)));
    let mut dev = ApiDevice { call: &call, shot: &shot, sleep: &sleep };
    let (text, passed) = run_file(Path::new(file), &mut dev, &dir)?;
    for l in text.lines() {
        out(l);
    }
    if passed { Ok(()) } else { Err("the step file did not pass".into()) }
}
