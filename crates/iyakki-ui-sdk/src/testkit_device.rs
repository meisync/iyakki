//! The step file run against a DEVICE (F-SDK-9999n): the JSON file of [`crate::testkit`], with a [`StepDevice`] in place of a `Host`.
//! The SDK has no network or disk of its own, so the device is a trait: the `iyakki dev steps FILE` command (in the agent) implements it over
//! the paired-device calls (`dev state`, `dev input`, `dev screenshot`), a test implements it with a fake.
//!
//! What a device can do of the steps: `tap` (the button by its name, as `dev input click`), `tap-nth LABEL#N` (the Nth control of that name, top
//! to bottom then left to right), `type` and `clear` (only into a focused plain text field of an app: refused on Home, over an approval or power
//! card, and in any secret, password, vault, key or token field, where the text is never printed), `key` (on Home only movement keys), `focus-next` and
//! `focus-prev` (Tab, Shift+Tab), `scroll` (`down 5 over LABEL`, `up 3 at X,Y`, the mouse wheel), `wait`, `expect-text`, `expect-no-text`,
//! `expect-control`, `expect-switch NAME=on|off` (the real value of a switch or check box), `expect-focus LABEL`, `screenshot`, `dump-tree` (the
//! device's own state JSON). `resize`, `text-scale`, `touch`, `golden` and `expect-region` belong to the headless host and FAIL here by name, so a
//! file never passes by skipping them. The device hides the text of secret fields, chat, inbox, terminal, browser and editors: an `expect-text`
//! there fails and says so. A device that cannot say its controls and focus ([`StepDevice::detail`]) refuses the words that need them: nothing is sent blind.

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

/// The step words of a device run, in the order the docs and `iyakki dev steps --words` give them.
pub const DEVICE_WORDS: [&str; 16] = ["tap", "tap-nth", "type", "clear", "key", "focus-next", "focus-prev", "scroll", "wait", "expect-text", "expect-no-text", "expect-control", "expect-switch", "expect-focus", "screenshot", "dump-tree"];

/// One control of the screen as `dev state --json` lists it (a button or a widget the app named).
#[derive(Clone, Debug, Default)]
pub struct DeviceControl {
    /// `button`, `switch`, `checkbox`, `field`, `tab`, ...
    pub role: String,
    pub name: String,
    /// What the control says it holds (`on`/`off` of a switch, the text of a field); `[hidden]` for a secret.
    pub value: String,
    /// `selected`, `checked`, `disabled`, `expanded`, `focused`.
    pub flags: Vec<String>,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The control is over a secret field (it is never tapped by a step).
    pub secret: bool,
}

/// The focused control.
#[derive(Clone, Debug, Default)]
pub struct DeviceFocus {
    pub role: String,
    pub name: String,
    pub value: String,
    /// The device says the field is secret (a password).
    pub secret: bool,
}

/// What the device shows, in the detail the words `type`, `clear`, `scroll`, `tap-nth`, `expect-switch` and `expect-focus` need.
#[derive(Clone, Debug, Default)]
pub struct DeviceDetail {
    pub app: String,
    /// An approval card or a Power menu is open (input from a paired computer never answers one).
    pub card_open: bool,
    pub focus: Option<DeviceFocus>,
    pub controls: Vec<DeviceControl>,
    pub screen: (i32, i32),
}

/// A device that can be driven. Every call goes through the device's own scopes and approvals; a refusal is an `Err` with its words.
pub trait StepDevice {
    fn screen(&mut self) -> Result<DeviceScreen, String>;
    fn click(&mut self, label: &str) -> Result<(), String>;
    fn text(&mut self, text: &str) -> Result<(), String>;
    fn key(&mut self, name: &str) -> Result<(), String>;
    fn wait(&mut self, ms: u64);
    fn screenshot(&mut self) -> Result<Vec<u8>, String>;
    /// The controls, the focus and the open cards. A device that cannot say (the default) refuses the words that need it, so nothing is sent blind.
    fn detail(&mut self) -> Result<DeviceDetail, String> {
        Err("this device cannot say its controls and focus".into())
    }
    /// A tap at a place (`dev input tap X Y`).
    fn tap_at(&mut self, _x: i32, _y: i32) -> Result<(), String> {
        Err("this device cannot tap at a place".into())
    }
    /// The wheel at a place: notches up (negative: down) and towards the start (negative: right).
    fn wheel(&mut self, _x: i32, _y: i32, _dy: i32, _dx: i32) -> Result<(), String> {
        Err("this device cannot turn the wheel".into())
    }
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
    // a refused step in a secret field never shows the text it was asked to type
    let mut masked = false;
    let r: Result<String, String> = (|| {
        let want = text_of(&arg);
        match verb.as_str() {
            "tap" => d.click(&want).map(|_| String::new()),
            "type" => {
                let det = d.detail().map_err(|e| format!("`type` is not sent blind: {e}"))?;
                if let Err((why, secret)) = text_guard(&det) {
                    masked = secret;
                    return Err(why);
                }
                d.text(&want).map(|_| String::new())
            }
            "clear" => {
                let det = d.detail().map_err(|e| format!("`clear` is not sent blind: {e}"))?;
                if let Err((why, secret)) = text_guard(&det) {
                    masked = secret;
                    return Err(why);
                }
                let held = det.focus.map(|f| f.value.chars().count()).unwrap_or(0);
                if held > 0 {
                    d.key("End")?;
                    for _ in 0..held.min(MAX_CLEAR) {
                        d.key("Backspace")?;
                    }
                    // the screen shows the last key a moment later (found on a QEMU guest 2026-12-16): look up to six times, 200 ms apart
                    let mut after = d.detail()?.focus.map(|f| f.value).unwrap_or_default();
                    for _ in 0..6 {
                        if after.is_empty() {
                            break;
                        }
                        d.wait(200);
                        after = d.detail()?.focus.map(|f| f.value).unwrap_or_default();
                    }
                    if !after.is_empty() {
                        return Err(format!("the field still holds {} character(s) after {} Backspace(s)", after.chars().count(), held.min(MAX_CLEAR)));
                    }
                }
                Ok(String::new())
            }
            "key" => {
                // on Home a letter is a one-key shortcut (o signs out, p opens the power menu, q and Esc sign out): only movement keys go there
                if let Ok(det) = d.detail() {
                    if is_home(&det.app) && !HOME_KEYS.contains(&want.trim().to_lowercase().replace(' ', "").as_str()) {
                        return Err(format!("key `{want}` on Home is a one-key shortcut (apps, sign out, power menu): tap into an app first"));
                    }
                }
                d.key(&want).map(|_| String::new())
            }
            "focus-next" | "focus-prev" => {
                let n = match want.trim() {
                    "" => 1,
                    t => t.parse::<usize>().ok().filter(|n| (1..=20).contains(n)).ok_or("focus-next and focus-prev take nothing or a count of 1 to 20")?,
                };
                for _ in 0..n {
                    d.key(if verb == "focus-next" { "Tab" } else { "BackTab" })?;
                }
                Ok(String::new())
            }
            "expect-focus" => {
                let det = d.detail().map_err(|e| format!("`expect-focus` needs the focus: {e}"))?;
                match det.focus {
                    None => Err("nothing has the focus".into()),
                    Some(f) if f.secret || secret_word(&f.name) => Err("the focus is on a secret field: its name is not checked".into()),
                    Some(f) if f.name == want => Ok(String::new()),
                    Some(f) => Err(format!("the focus is on `{}` ({}), not `{want}`", f.name, f.role)),
                }
            }
            "scroll" => {
                let sc = parse_scroll(&want)?;
                let det = d.detail().map_err(|e| format!("`scroll` needs the screen: {e}"))?;
                let (x, y) = match (&sc.over, sc.at) {
                    (_, Some(p)) => p,
                    (Some(label), None) => {
                        let c = det.controls.iter().find(|c| c.name == *label).ok_or_else(|| format!("no control named `{label}` to scroll over"))?;
                        (c.x + c.w / 2, c.y + c.h / 2)
                    }
                    (None, None) => {
                        let (w, h) = if det.screen.0 > 0 && det.screen.1 > 0 { det.screen } else { (1280, 800) };
                        (w / 2, h / 2)
                    }
                };
                d.wheel(x, y, sc.dy, sc.dx).map(|_| String::new())
            }
            "tap-nth" => {
                let (label, n) = parse_nth(&want)?;
                if dangerous(&label) {
                    return Err(format!("`{label}` looks like a power, sign-out, delete or install control: not tapped by a step"));
                }
                let det = d.detail().map_err(|e| format!("`tap-nth` needs the controls: {e}"))?;
                let mut hits: Vec<&DeviceControl> = det.controls.iter().filter(|c| c.name == label && c.w > 0 && c.h > 0).collect();
                hits.sort_by_key(|c| (c.y, c.x));
                let c = *hits.get(n - 1).ok_or_else(|| format!("{} control(s) named `{label}`, no {n}{} one", hits.len(), ordinal(n)))?;
                if c.secret {
                    return Err(format!("`{label}` is a secret field: not tapped"));
                }
                d.tap_at(c.x + c.w / 2, c.y + c.h / 2).map(|_| String::new())
            }
            "expect-switch" => {
                let (name, on) = parse_switch(&want)?;
                let det = d.detail().map_err(|e| format!("`expect-switch` needs the controls: {e}"))?;
                let sw: Vec<&DeviceControl> = det.controls.iter().filter(|c| c.name == name && (c.role == "switch" || c.role == "checkbox")).collect();
                let Some(c) = sw.first() else {
                    let all: Vec<String> = det.controls.iter().filter(|c| c.role == "switch" || c.role == "checkbox").map(|c| format!("`{}`", c.name)).collect();
                    return Err(format!("no switch named `{name}`; the switches here: {}", if all.is_empty() { "none".into() } else { all.join(", ") }));
                };
                let checked = c.flags.iter().any(|f| f == "checked");
                let said = c.value.trim().to_lowercase();
                if (said == "on" && !checked) || (said == "off" && checked) {
                    return Err(format!("the value `{said}` and the checked state of `{name}` disagree: the device's own answer is not clear"));
                }
                if checked == on {
                    Ok(String::new())
                } else {
                    Err(format!("`{name}` shows `{}`, not `{}`", if checked { "on" } else { "off" }, if on { "on" } else { "off" }))
                }
            }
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
            other => Err(format!("unknown step `{other}`; on a device the steps are {}", DEVICE_WORDS.join(", "))),
        }
    })();
    let desc = if masked { format!("{verb} [hidden]") } else { desc };
    match r {
        Ok(note) => StepResult { step: desc, ok: true, note },
        Err(e) => StepResult { step: desc, ok: false, note: e },
    }
}

/// The most Backspaces `clear` sends (a field longer than this is not emptied: the step fails and says so).
const MAX_CLEAR: usize = 400;
/// Keys that are safe on Home (movement, Settings `s`, the apps' walk): any other single letter is a shortcut there.
const HOME_KEYS: [&str; 20] = ["left", "right", "up", "down", "tab", "shift+tab", "backtab", "pgup", "pgdn", "pageup", "pagedown", "home", "end", "s", "w", "enter", "return", "ctrl+tab", "ctrl+shift+tab", "f6"];
/// Words in the name of a field that make it one a step never types into (the device says `secret` for the fields it knows).
const SECRET_WORDS: [&str; 10] = ["secret", "password", "passwd", "passphrase", "vault", "key", "token", "credential", "recovery", "pin code"];

fn is_home(app: &str) -> bool {
    matches!(app.trim().to_lowercase().as_str(), "home" | "")
}

fn secret_word(name: &str) -> bool {
    let n = name.to_lowercase();
    SECRET_WORDS.iter().any(|w| n.contains(w))
}

/// Words of a control that power off, sign out, delete or install: a step never taps one by position.
fn dangerous(label: &str) -> bool {
    let l = label.to_lowercase();
    let words: Vec<&str> = l.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let phrase = words.windows(2).any(|p| matches!((p[0], p[1]), ("sign" | "log" | "shut", "out" | "down")));
    phrase || words.iter().any(|w| ["power", "poweroff", "shutdown", "restart", "reboot", "signout", "logout", "lock", "delete", "erase", "wipe", "forget", "remove", "reset", "format", "install", "uninstall", "kill"].contains(w))
}

/// Text and `clear` go only into a focused plain field of an app, never on Home, never over an open card, never into a secret field. `Err((why, secret))`.
fn text_guard(d: &DeviceDetail) -> Result<(), (String, bool)> {
    if is_home(&d.app) {
        return Err(("the screen is Home: text there is a string of one-key shortcuts".into(), false));
    }
    if d.card_open {
        return Err(("an approval or power card is open: answer it on the device".into(), false));
    }
    let Some(f) = &d.focus else { return Err(("no text field has the focus".into(), false)) };
    if f.secret || f.role.contains("password") || secret_word(&f.name) || secret_word(&d.app) {
        return Err(("the focused field is secret (password, vault, key or token): a step never types into it".into(), true));
    }
    if !["field", "text", "edit", "search", "input", "area"].iter().any(|r| f.role.contains(r)) {
        return Err((format!("the focus is on a {}, not on a text field", f.role), false));
    }
    Ok(())
}

struct Scroll {
    dy: i32,
    dx: i32,
    over: Option<String>,
    at: Option<(i32, i32)>,
}

/// `up|down|left|right [NOTCHES] [over LABEL | at X,Y]`, 1 to 50 notches (default 3).
fn parse_scroll(a: &str) -> Result<Scroll, String> {
    let bad = || format!("scroll needs `up|down|left|right [NOTCHES] [over LABEL | at X,Y]`, not `{a}`");
    let a = a.trim();
    let (dir, rest) = a.split_once(char::is_whitespace).map(|(d, r)| (d, r.trim())).unwrap_or((a, ""));
    let (n, rest) = match rest.split_once(char::is_whitespace).map(|(n, r)| (n, r.trim())).unwrap_or((rest, "")) {
        (n, r) if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => (n.parse::<i32>().map_err(|_| bad())?, r),
        _ => (3, rest),
    };
    if !(1..=50).contains(&n) {
        return Err("scroll takes 1 to 50 notches (the client's limit)".into());
    }
    let (dy, dx) = match dir.to_lowercase().as_str() {
        "up" => (n, 0),
        "down" => (-n, 0),
        "left" => (0, n),
        "right" => (0, -n),
        _ => return Err(bad()),
    };
    let (mut over, mut at) = (None, None);
    if let Some(l) = rest.strip_prefix("over ") {
        if l.trim().is_empty() {
            return Err(bad());
        }
        over = Some(l.trim().to_string());
    } else if let Some(p) = rest.strip_prefix("at ") {
        let (x, y) = p.trim().split_once(',').ok_or_else(bad)?;
        at = Some((x.trim().parse().map_err(|_| bad())?, y.trim().parse().map_err(|_| bad())?));
    } else if !rest.is_empty() {
        return Err(bad());
    }
    Ok(Scroll { dy, dx, over, at })
}

/// `LABEL#N`, N from 1.
fn parse_nth(a: &str) -> Result<(String, usize), String> {
    let bad = || format!("tap-nth needs `LABEL#N` with N from 1, not `{a}`");
    let (l, n) = a.trim().rsplit_once('#').ok_or_else(bad)?;
    let n: usize = n.parse().map_err(|_| bad())?;
    if l.trim().is_empty() || n < 1 || n > 99 {
        return Err(bad());
    }
    Ok((l.trim().to_string(), n))
}

fn ordinal(n: usize) -> &'static str {
    match n {
        1 => "st",
        2 => "nd",
        3 => "rd",
        _ => "th",
    }
}

/// `NAME=on|off`.
fn parse_switch(a: &str) -> Result<(String, bool), String> {
    let bad = || format!("expect-switch needs `NAME=on` or `NAME=off`, not `{a}`");
    let (n, v) = a.trim().rsplit_once('=').ok_or_else(bad)?;
    match v.trim().to_lowercase().as_str() {
        "on" if !n.trim().is_empty() => Ok((n.trim().to_string(), true)),
        "off" if !n.trim().is_empty() => Ok((n.trim().to_string(), false)),
        _ => Err(bad()),
    }
}

fn shown(t: &[String]) -> String {
    let v: Vec<String> = t.iter().take(12).map(|s| format!("`{s}`")).collect();
    if v.is_empty() { "nothing".into() } else { v.join(", ") }
}
