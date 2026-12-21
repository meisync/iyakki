//! `iyakki dev steps FILE [-o DIR]` (F-SDK-9999n): run a step file of the SDK test interface (F-SDK-9999k) against the paired device. The
//! runner and the step words are the SDK's (`iyakki_ui_sdk::testkit_device`); this file is the device: every step is one signed request
//! (`/v1/dev/state`, `/v1/dev/click`, `/v1/dev/input`, `/v1/dev/screenshot`), so the device's scopes (debug, input), its refusals (a secret
//! field, a covered button) and its audit apply unchanged. Files of the run (screenshots, dumps) go into the folder of `-o` (default `iyakki-steps`).

use std::path::{Path, PathBuf};

use iyakki_ui_sdk::testkit::StepOut;
use iyakki_ui_sdk::testkit_device::{run_device_steps, DeviceControl, DeviceDetail, DeviceFocus, DeviceScreen, StepDevice, DEVICE_WORDS};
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

/// What the words `type`, `clear`, `scroll`, `tap-nth`, `expect-switch` and `expect-focus` need, from the answer of `GET /v1/dev/state`: the
/// controls (the widgets the app named, then the buttons no widget covers), the focus, the open cards and which buttons are over a secret field.
pub fn detail_from_state(v: &Value) -> DeviceDetail {
    let n = |x: &Value| x.as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0);
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    let buttons: Vec<&Value> = v["buttons"].as_array().into_iter().flatten().collect();
    let secret_at = |x: i32, y: i32, name: &str| buttons.iter().any(|b| b["secret"].as_bool().unwrap_or(false) && n(&b["x"]) == x && n(&b["y"]) == y && b["label"].as_str() == Some(name));
    let mut controls: Vec<DeviceControl> = Vec::new();
    for w in v["widgets"].as_array().into_iter().flatten() {
        let (x, y) = (n(&w["x"]), n(&w["y"]));
        let name = s(&w["name"]);
        controls.push(DeviceControl {
            role: s(&w["role"]),
            value: s(&w["value"]),
            flags: w["flags"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(str::to_string).collect(),
            x,
            y,
            w: n(&w["w"]),
            h: n(&w["h"]),
            secret: secret_at(x, y, &name),
            name,
        });
    }
    for b in &buttons {
        let (x, y, name) = (n(&b["x"]), n(&b["y"]), s(&b["label"]));
        if controls.iter().any(|c| c.x == x && c.y == y && c.name == name) {
            continue;
        }
        controls.push(DeviceControl { role: "button".into(), secret: b["secret"].as_bool().unwrap_or(false), w: n(&b["w"]), h: n(&b["h"]), x, y, name, ..Default::default() });
    }
    let labels: Vec<String> = buttons.iter().filter_map(|b| b["label"].as_str()).map(|l| l.trim().to_lowercase()).collect();
    let approval = |l: &str| matches!(l, "approve" | "allow" | "allow once" | "always allow" | "deny" | "decline");
    let power = labels.iter().any(|l| l.contains("shut down") || l.contains("shutdown") || l.contains("power off")) && labels.iter().any(|l| l.contains("restart") || l.contains("reboot"));
    let texts: Vec<String> = v["lines"].as_array().into_iter().flatten().filter_map(|l| l["text"].as_str()).map(|t| t.to_lowercase()).collect();
    let card_open = power || labels.iter().any(|l| approval(l)) || texts.iter().any(|t| t.contains("power menu") || t.contains("approval needed") || t.contains("approval request"));
    let focus = v["focus"].as_object().map(|f| DeviceFocus {
        role: f.get("role").and_then(Value::as_str).unwrap_or("").to_string(),
        name: f.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        value: f.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
        secret: v["focused_secret"].as_bool().unwrap_or(false) || f.get("role").and_then(Value::as_str).is_some_and(|r| r.contains("password")),
    });
    // the device says a secret field has the focus but gave no focus object: the focus is still secret
    let focus = match (focus, v["focused_secret"].as_bool().unwrap_or(false)) {
        (None, true) => Some(DeviceFocus { role: "password field".into(), secret: true, ..Default::default() }),
        (f, _) => f,
    };
    let sz = v["screen"].as_array().map(|a| (n(&a[0]), a.get(1).map(n).unwrap_or(0))).unwrap_or((0, 0));
    DeviceDetail { app: s(&v["app"]), card_open, focus, controls, screen: sz }
}

/// The step words of this client, one per line (`iyakki dev steps --words`): a runner probes it to know whether to hand a whole file to the client.
pub fn words_text() -> String {
    DEVICE_WORDS.iter().map(|w| format!("{w}\n")).collect()
}

impl StepDevice for ApiDevice<'_> {
    fn detail(&mut self) -> Result<DeviceDetail, String> {
        Ok(detail_from_state(&(self.call)("GET", "/v1/dev/state", b"")?))
    }
    fn tap_at(&mut self, x: i32, y: i32) -> Result<(), String> {
        (self.call)("POST", "/v1/dev/input", json!({ "kind": "tap", "x": x, "y": y }).to_string().as_bytes()).map(|_| ())
    }
    fn wheel(&mut self, x: i32, y: i32, dy: i32, dx: i32) -> Result<(), String> {
        (self.call)("POST", "/v1/dev/input", json!({ "kind": "wheel", "x": x, "y": y, "dy": dy, "dx": dx }).to_string().as_bytes()).map(|_| ())
    }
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

/// `iyakki dev steps --words`: no device is called.
pub(super) fn print_words(out: &mut dyn FnMut(&str)) {
    for l in words_text().lines() {
        out(l);
    }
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
