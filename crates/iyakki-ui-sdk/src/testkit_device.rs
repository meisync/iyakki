//! The step file run against a DEVICE (F-SDK-9999n): the JSON file of [`crate::testkit`], with a [`StepDevice`] in place of a `Host`.
//! The SDK has no network or disk of its own, so the device is a trait: the `iyakki dev steps FILE` command (in the agent) implements it over
//! the paired-device calls (`dev state`, `dev input`, `dev screenshot`), a test implements it with a fake.
//!
//! What a device can do of the steps: `tap` (the button by its name, as `dev input click`), `type`, `key`, `wait`, `expect-text`,
//! `expect-no-text`, `expect-control`, `screenshot`, `dump-tree` (the device's own state JSON). `resize`, `text-scale`, `touch` and `golden` belong
//! to the headless host and FAIL here by name, so a file never passes by skipping them. The device hides the text of secret fields, chat,
//! inbox, terminal, browser and editors: an `expect-text` there fails and says so.

use crate::testkit::{parse_json, safe_name, text_of, Report, StepOut, StepResult, J};

/// What the device shows now.
#[derive(Clone, Debug, Default)]
pub struct DeviceScreen {
    pub app: String,
    pub texts: Vec<String>,
    pub buttons: Vec<String>,
    /// The device gave no text for this screen (secret field, chat, terminal...).
    pub text_hidden: bool,
    /// The device's state as JSON, written by `dump-tree`.
    pub json: String,
}

/// A device that can be driven. Every call goes through the device's own scopes and approvals; a refusal is an `Err` with its words.
pub trait StepDevice {
    fn screen(&mut self) -> Result<DeviceScreen, String>;
    fn click(&mut self, label: &str) -> Result<(), String>;
    fn text(&mut self, text: &str) -> Result<(), String>;
    fn key(&mut self, name: &str) -> Result<(), String>;
    fn wait(&mut self, ms: u64);
    fn screenshot(&mut self) -> Result<Vec<u8>, String>;
}

/// Run every step against the device, in order, even after a failure, and report them all.
pub fn run_device_steps(d: &mut dyn StepDevice, steps: &str, out: &mut dyn StepOut) -> Report {
    let parsed = parse_json(steps).and_then(|v| match v {
        J::Arr(a) => Ok((String::new(), a)),
        J::Obj(o) => {
            let name = o.iter().find(|(k, _)| k == "name").and_then(|(_, v)| if let J::Str(s) = v { Some(s.clone()) } else { None }).unwrap_or_default();
            match o.into_iter().find(|(k, _)| k == "steps") {
                Some((_, J::Arr(a))) => Ok((name, a)),
                _ => Err("the file is an object without a `steps` array".to_string()),
            }
        }
        _ => Err("the file must be an array of steps or an object with `steps`".to_string()),
    });
    let (name, list) = match parsed {
        Ok(p) => p,
        Err(e) => return Report { name: String::new(), results: vec![StepResult { step: "step file".into(), ok: false, note: e }] },
    };
    let mut rep = Report { name, results: Vec::new() };
    for st in &list {
        rep.results.push(one(d, st, out));
    }
    rep
}

fn one(d: &mut dyn StepDevice, st: &J, out: &mut dyn StepOut) -> StepResult {
    let (verb, arg) = match st {
        J::Obj(o) if o.len() == 1 => (o[0].0.clone(), o[0].1.clone()),
        _ => return StepResult { step: "step".into(), ok: false, note: "a step is an object with exactly one key, such as {\"tap\": \"More\"}".into() },
    };
    let desc = format!("{verb} {}", text_of(&arg)).trim().to_string();
    let r: Result<String, String> = (|| {
        let want = text_of(&arg);
        match verb.as_str() {
            "tap" => d.click(&want).map(|_| String::new()),
            "type" => d.text(&want).map(|_| String::new()),
            "key" => d.key(&want).map(|_| String::new()),
            "wait" => match arg {
                J::Num(ms) => {
                    d.wait(ms.max(0.0) as u64);
                    Ok(String::new())
                }
                _ => Err("wait needs a number of milliseconds".into()),
            },
            "expect-text" => {
                let s = d.screen()?;
                if s.text_hidden && s.texts.is_empty() {
                    return Err(format!("the device does not give the text of this screen ({}): use expect-control, or look at a screenshot", s.app));
                }
                if s.texts.iter().any(|t| t.contains(want.as_str())) {
                    Ok(String::new())
                } else {
                    Err(format!("no text contains `{want}`; the device shows: {}", shown(&s.texts)))
                }
            }
            "expect-no-text" => {
                let s = d.screen()?;
                if s.text_hidden && s.texts.is_empty() {
                    return Err(format!("the device does not give the text of this screen ({}): the absence of `{want}` cannot be checked", s.app));
                }
                match s.texts.iter().find(|t| t.contains(want.as_str())) {
                    None => Ok(String::new()),
                    Some(t) => Err(format!("`{t}` is shown and contains `{want}`")),
                }
            }
            "expect-control" => {
                let s = d.screen()?;
                if s.buttons.iter().any(|b| *b == want) {
                    Ok(String::new())
                } else {
                    Err(format!("no button named `{want}`; the device has: {}", s.buttons.join(", ")))
                }
            }
            "screenshot" => {
                if !safe_name(&want) || !want.ends_with(".png") {
                    return Err("screenshot needs a relative file name ending in .png".into());
                }
                let png = d.screenshot()?;
                out.put(&want, &png)?;
                Ok(String::new())
            }
            "dump-tree" => {
                if !safe_name(&want) || !want.ends_with(".json") {
                    return Err("dump-tree needs a relative file name ending in .json".into());
                }
                let s = d.screen()?;
                out.put(&want, s.json.as_bytes())?;
                Ok(String::new())
            }
            "resize" | "text-scale" | "touch" | "golden" | "expect-region" => Err(format!("`{verb}` belongs to the headless run (a device has its own screen and settings); run this step file there")),
            other => Err(format!("unknown step `{other}`; on a device the steps are tap, type, key, wait, expect-text, expect-no-text, expect-control, screenshot, dump-tree")),
        }
    })();
    match r {
        Ok(note) => StepResult { step: desc, ok: true, note },
        Err(e) => StepResult { step: desc, ok: false, note: e },
    }
}

fn shown(t: &[String]) -> String {
    let v: Vec<String> = t.iter().take(12).map(|s| format!("`{s}`")).collect();
    if v.is_empty() { "nothing".into() } else { v.join(", ") }
}
