//! The STEP-FILE runner (F-SDK-9999k): test an SDK app with no Rust per app. A step file is JSON, `{"name": "...", "steps": [ ... ]}` or the bare array;
//! each step is an object with one key, the step, and its argument as the value:
//!
//! | step | argument | does |
//! |---|---|---|
//! | `tap` | control name | a real tap (down and up through the gesture recogniser) on the centre of the named control |
//! | `type` | text | `UiEvent::Text` to the focused field |
//! | `key` | `enter`, `esc`, `down`, `f5`, `a`, `ctrl+c` ... | one key through `Host::key` |
//! | `wait` | milliseconds | move the clock on, with heartbeats every 50 ms |
//! | `resize` | `[w, h]` | the pane size |
//! | `text-scale` | number | the person's text size factor (1 to 3) |
//! | `expect-text` / `expect-no-text` | text | some drawn text contains it / none does |
//! | `expect-control` | control name | a named control is on the screen |
//! | `expect-region` | `[name, x, y, w, h]` | the named control lies inside that rectangle |
//! | `screenshot` | `file.png` | the frame drawn by the reference renderer, written through the output |
//! | `dump-tree` | `file.json` | size, focus, drawn texts and every named control with role and rectangle |
//! | `golden` | name | compare the same dump with `golden/NAME.json`; a missing one is written; `IYAKKI_GOLDEN_WRITE=1` updates |
//!
//! [`run_steps`] drives a [`Host`] through the steps and returns a [`Report`]: every step PASS or FAIL in a short numbered list
//! (`Report::render`), `passed()` false after one failure. Files (screenshots, dumps, goldens) go through a [`StepOut`]: [`MemOut`] keeps
//! them in memory, a test keeps its own small folder writer (the SDK has no disk access: see the Step files section of docs/sdk/testing.md). A test calls [`assert_steps`], which panics with the list.
//! The device and the emulator run of the same file are not here (F-SDK-9999n).

use std::collections::BTreeMap;

use crate::app::UiApp;
use crate::event::{Mods, Phase, UiEvent, UiKey};
use crate::host::Host;
use crate::list::DisplayList;

/// Where the files of a run go (screenshots, tree dumps, goldens) and where the goldens are read from.
pub trait StepOut {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), String>;
    fn get(&self, name: &str) -> Option<Vec<u8>>;
    /// Whether a golden that differs is replaced instead of failing (`IYAKKI_GOLDEN_WRITE=1` for a folder).
    fn wants_update(&self) -> bool;
}

/// Files in memory, for a test of the runner or of a step file that needs no disk.
#[derive(Default)]
pub struct MemOut {
    pub files: BTreeMap<String, Vec<u8>>,
    pub update_golden: bool,
}

impl StepOut for MemOut {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.files.insert(name.to_string(), bytes.to_vec());
        Ok(())
    }
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.files.get(name).cloned()
    }
    fn wants_update(&self) -> bool {
        self.update_golden
    }
}

/// One step and what came of it.
#[derive(Clone, Debug, PartialEq)]
pub struct StepResult {
    pub step: String,
    pub ok: bool,
    /// Why it failed, or a note (`written`, `updated`) on a pass; empty otherwise.
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub name: String,
    pub results: Vec<StepResult>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.results.iter().all(|r| r.ok)
    }

    /// The short numbered list: `N. PASS step`, `N. FAIL step` with a `why:` line, and a last line with the count.
    pub fn render(&self) -> String {
        let mut s = String::new();
        if !self.name.is_empty() {
            s.push_str(&format!("steps: {}\n", self.name));
        }
        for (i, r) in self.results.iter().enumerate() {
            s.push_str(&format!("{}. {} {}", i + 1, if r.ok { "PASS" } else { "FAIL" }, r.step));
            if r.ok && !r.note.is_empty() {
                s.push_str(&format!(" ({})", r.note));
            }
            s.push('\n');
            if !r.ok {
                s.push_str(&format!("   why: {}\n", r.note));
            }
        }
        let bad = self.results.iter().filter(|r| !r.ok).count();
        if bad == 0 {
            s.push_str(&format!("PASS: {} steps\n", self.results.len()));
        } else {
            s.push_str(&format!("FAIL: {} of {} steps failed\n", bad, self.results.len()));
        }
        s
    }
}

/// Run a step file against a host and panic with the numbered list when a step fails (for a test).
pub fn assert_steps<A: UiApp>(h: &mut Host<A>, steps: &str, out: &mut dyn StepOut) {
    let r = run_steps(h, steps, out);
    assert!(r.passed(), "\n{}", r.render());
}

/// Run every step, in order, even after a failure (a later step may still say something useful), and report them all.
pub fn run_steps<A: UiApp>(h: &mut Host<A>, steps: &str, out: &mut dyn StepOut) -> Report {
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
    let mut clock = 0u64;
    for st in &list {
        rep.results.push(one(h, st, out, &mut clock));
    }
    rep
}

pub(crate) fn text_of(a: &J) -> String {
    match a {
        J::Str(s) => s.clone(),
        J::Num(n) => num(*n),
        J::Arr(v) => v.iter().map(text_of).collect::<Vec<_>>().join(" "),
        J::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn num(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

pub(crate) fn safe_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('/') && !n.contains("..") && !n.contains('\\')
}

fn one<A: UiApp>(h: &mut Host<A>, st: &J, out: &mut dyn StepOut, clock: &mut u64) -> StepResult {
    let (verb, arg) = match st {
        J::Obj(o) if o.len() == 1 => (o[0].0.clone(), o[0].1.clone()),
        _ => return StepResult { step: "step".into(), ok: false, note: "a step is an object with exactly one key, such as {\"tap\": \"More\"}".into() },
    };
    let desc = format!("{verb} {}", text_of(&arg)).trim().to_string();
    let r: Result<String, String> = (|| {
        match verb.as_str() {
            "tap" => {
                let want = text_of(&arg);
                let l = h.record();
                let nodes = l.a11y();
                let Some(n) = nodes.iter().find(|n| n.name == want) else {
                    let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
                    return Err(format!("no control named `{want}`; the screen has: {}", names.join(", ")));
                };
                let (x, y) = (n.rect.x + n.rect.w / 2.0, n.rect.y + n.rect.h / 2.0);
                h.mouse(x, y, Phase::Down, *clock);
                h.mouse(x, y, Phase::Up, *clock + 60);
                *clock += 120;
                h.tick(*clock);
                Ok(String::new())
            }
            "type" => {
                h.event(&UiEvent::Text(text_of(&arg)));
                Ok(String::new())
            }
            "key" => {
                let (k, m) = parse_key(&text_of(&arg))?;
                h.key(k, m);
                Ok(String::new())
            }
            "wait" => {
                let J::Num(ms) = arg else { return Err("wait needs a number of milliseconds".into()) };
                let end = *clock + ms.max(0.0) as u64;
                while *clock < end {
                    *clock = (*clock + 50).min(end);
                    h.tick(*clock);
                }
                Ok(String::new())
            }
            "resize" => match &arg {
                J::Arr(v) if v.len() == 2 => match (&v[0], &v[1]) {
                    (J::Num(w), J::Num(hh)) if *w >= 1.0 && *hh >= 1.0 => {
                        h.resize(*w as f32, *hh as f32);
                        Ok(String::new())
                    }
                    _ => Err("resize needs two positive numbers, [width, height]".into()),
                },
                _ => Err("resize needs [width, height]".into()),
            },
            "text-scale" => match arg {
                J::Num(n) if (0.5..=4.0).contains(&n) => {
                    h.text_scale = n as f32;
                    Ok(String::new())
                }
                _ => Err("text-scale needs a number from 0.5 to 4".into()),
            },
            "touch" => {
                h.touch = !matches!(arg, J::Bool(false));
                Ok(String::new())
            }
            "expect-text" => {
                let want = text_of(&arg);
                let l = h.record();
                if l.texts().iter().any(|t| t.contains(want.as_str())) {
                    Ok(String::new())
                } else {
                    Err(format!("no drawn text contains `{want}`; the screen shows: {}", shown(&l)))
                }
            }
            "expect-no-text" => {
                let want = text_of(&arg);
                let l = h.record();
                match l.texts().iter().find(|t| t.contains(want.as_str())) {
                    None => Ok(String::new()),
                    Some(t) => Err(format!("`{t}` is drawn and contains `{want}`")),
                }
            }
            "expect-control" => {
                let want = text_of(&arg);
                let l = h.record();
                let nodes = l.a11y();
                if nodes.iter().any(|n| n.name == want) {
                    Ok(String::new())
                } else {
                    let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
                    Err(format!("no control named `{want}`; the screen has: {}", names.join(", ")))
                }
            }
            "expect-region" => match &arg {
                J::Arr(v) if v.len() == 5 && v[1..].iter().all(|n| matches!(n, J::Num(_))) => {
                    let want = text_of(&v[0]);
                    let n = |i: usize| if let J::Num(n) = v[i] { n as f32 } else { 0.0 };
                    let (rx, ry, rw, rh) = (n(1), n(2), n(3), n(4));
                    let l = h.record();
                    let nodes = l.a11y();
                    let Some(c) = nodes.iter().find(|c| c.name == want) else {
                        let names: Vec<&str> = nodes.iter().map(|c| c.name.as_str()).collect();
                        return Err(format!("no control named `{want}`; the screen has: {}", names.join(", ")));
                    };
                    let r = c.rect;
                    if r.x >= rx - 0.5 && r.y >= ry - 0.5 && r.x + r.w <= rx + rw + 0.5 && r.y + r.h <= ry + rh + 0.5 {
                        Ok(String::new())
                    } else {
                        Err(format!("`{want}` is at x {:.0}, y {:.0}, {:.0} wide, {:.0} high: not inside x {rx:.0}, y {ry:.0}, {rw:.0} wide, {rh:.0} high", r.x, r.y, r.w, r.h))
                    }
                }
                _ => Err("expect-region needs [name, x, y, width, height]".into()),
            },
            "screenshot" => {
                let f = text_of(&arg);
                if !safe_name(&f) || !f.ends_with(".png") {
                    return Err("screenshot needs a relative file name ending in .png".into());
                }
                let l = h.record();
                let bytes = png_of(&l, h.look.theme.bg_top);
                out.put(&f, &bytes)?;
                Ok(String::new())
            }
            "dump-tree" => {
                let f = text_of(&arg);
                if !safe_name(&f) || !f.ends_with(".json") {
                    return Err("dump-tree needs a relative file name ending in .json".into());
                }
                let d = dump(h);
                out.put(&f, d.as_bytes())?;
                Ok(String::new())
            }
            "golden" => {
                let n = text_of(&arg);
                if !safe_name(&n) || n.contains('/') {
                    return Err("golden needs a plain name".into());
                }
                let file = format!("golden/{n}.json");
                let now = dump(h);
                match out.get(&file) {
                    None => {
                        out.put(&file, now.as_bytes())?;
                        Ok("written".into())
                    }
                    Some(old) if old == now.as_bytes() => Ok(String::new()),
                    Some(old) => {
                        if out.wants_update() {
                            out.put(&file, now.as_bytes())?;
                            Ok("updated".into())
                        } else {
                            Err(format!("the frame differs from {file}: {}; if you meant it, run again with IYAKKI_GOLDEN_WRITE=1", first_difference(&String::from_utf8_lossy(&old), &now)))
                        }
                    }
                }
            }
            other => Err(format!("unknown step `{other}`; the steps are tap, type, key, wait, resize, text-scale, touch, expect-text, expect-no-text, expect-control, expect-region, screenshot, dump-tree, golden")),
        }
    })();
    match r {
        Ok(note) => StepResult { step: desc, ok: true, note },
        Err(e) => StepResult { step: desc, ok: false, note: e },
    }
}

fn shown(l: &DisplayList) -> String {
    let t: Vec<String> = l.texts().iter().take(12).map(|s| format!("`{s}`")).collect();
    if t.is_empty() { "nothing".into() } else { t.join(", ") }
}

fn first_difference(old: &str, new: &str) -> String {
    for (i, (a, b)) in old.lines().zip(new.lines()).enumerate() {
        if a != b {
            return format!("line {}: was `{}`, is `{}`", i + 1, a.trim(), b.trim());
        }
    }
    format!("was {} lines, is {} lines", old.lines().count(), new.lines().count())
}

fn parse_key(s: &str) -> Result<(UiKey, Mods), String> {
    let mut m = Mods::NONE;
    let mut rest = s;
    loop {
        let low = rest.to_ascii_lowercase();
        if low.starts_with("ctrl+") && rest.len() > 5 {
            m.ctrl = true;
            rest = &rest[5..];
        } else if low.starts_with("shift+") && rest.len() > 6 {
            m.shift = true;
            rest = &rest[6..];
        } else if low.starts_with("alt+") && rest.len() > 4 {
            m.alt = true;
            rest = &rest[4..];
        } else {
            break;
        }
    }
    let low = rest.to_ascii_lowercase();
    let k = match low.as_str() {
        "enter" | "return" => UiKey::Enter,
        "backspace" => UiKey::Backspace,
        "delete" => UiKey::Delete,
        "esc" | "escape" => UiKey::Esc,
        "tab" => UiKey::Tab,
        "up" => UiKey::Up,
        "down" => UiKey::Down,
        "left" => UiKey::Left,
        "right" => UiKey::Right,
        "home" => UiKey::Home,
        "end" => UiKey::End,
        "pageup" => UiKey::PageUp,
        "pagedown" => UiKey::PageDown,
        "space" => UiKey::Char(' '),
        f if f.len() >= 2 && f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => UiKey::F(f[1..].parse().unwrap_or(1)),
        _ => {
            let mut cs = rest.chars();
            match (cs.next(), cs.next()) {
                (Some(c), None) => UiKey::Char(c),
                _ => return Err(format!("unknown key `{s}`; use enter, esc, tab, backspace, delete, up, down, left, right, home, end, pageup, pagedown, space, f1 to f12, one character, with ctrl+ shift+ alt+")),
            }
        }
    };
    Ok((k, m))
}

/// The frame as a PNG, drawn by the same raster canvas the device uses (the reference renderer, F-WASM-10).
fn png_of(l: &DisplayList, bg: [u8; 4]) -> Vec<u8> {
    use iyakki_uikit::gfx::Gfx;
    use iyakki_uikit::ui::R;
    let (w, h) = (l.width.max(1.0), l.height.max(1.0));
    let mut g = Gfx::new(w as u32, h as u32);
    g.clear(bg);
    {
        let mut c = crate::raster::RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w, h }, 1.0);
        l.replay(&mut c);
    }
    iyakki_uikit::lookbg::to_png(g.width(), g.height(), g.pm_ref().data())
}

fn jstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The tree of the current frame as JSON: size, text scale, the control the keyboard walk is on, the drawn texts, the named controls.
fn dump<A: UiApp>(h: &mut Host<A>) -> String {
    let l = h.record();
    let focus = h.walk_name();
    let mut s = String::from("{\n");
    s.push_str(&format!("  \"size\": [{}, {}],\n  \"text_scale\": {},\n", num(l.width as f64), num(l.height as f64), num(h.text_scale as f64)));
    s.push_str(&format!("  \"focus\": {},\n", focus.map(|f| jstr(&f)).unwrap_or_else(|| "null".into())));
    let texts: Vec<String> = l.texts().iter().map(|t| format!("    {}", jstr(t))).collect();
    s.push_str(&format!("  \"texts\": [{}],\n", if texts.is_empty() { String::new() } else { format!("\n{}\n  ", texts.join(",\n")) }));
    let ctl: Vec<String> = l
        .a11y()
        .iter()
        .map(|n| format!("    {{\"name\": {}, \"role\": {}, \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}}}", jstr(&n.name), jstr(&format!("{:?}", n.role).to_lowercase()), num(n.rect.x.round() as f64), num(n.rect.y.round() as f64), num(n.rect.w.round() as f64), num(n.rect.h.round() as f64)))
        .collect();
    s.push_str(&format!("  \"controls\": [{}]\n}}\n", if ctl.is_empty() { String::new() } else { format!("\n{}\n  ", ctl.join(",\n")) }));
    s
}

// ---- a small JSON reader (no dependency): values of a step file

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

pub(crate) fn parse_json(t: &str) -> Result<J, String> {
    let mut p = Jp { b: t.as_bytes(), i: 0, depth: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("not JSON: text after the end of the value at byte {}", p.i));
    }
    Ok(v)
}

struct Jp<'a> {
    b: &'a [u8],
    i: usize,
    depth: u32,
}

impl Jp<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("not JSON: {what} at byte {}", self.i))
    }
    fn lit(&mut self, w: &str, v: J) -> Result<J, String> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            self.err("unexpected word")
        }
    }
    fn value(&mut self) -> Result<J, String> {
        self.ws();
        self.depth += 1;
        if self.depth > 16 {
            return self.err("nested too deep");
        }
        let r = match self.b.get(self.i) {
            None => self.err("the file ends early"),
            Some(b'{') => {
                self.i += 1;
                let mut o = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let k = self.string()?;
                        self.ws();
                        if self.b.get(self.i) != Some(&b':') {
                            return self.err("expected `:`");
                        }
                        self.i += 1;
                        o.push((k, self.value()?));
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                break;
                            }
                            _ => return self.err("expected `,` or `}`"),
                        }
                    }
                }
                Ok(J::Obj(o))
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                } else {
                    loop {
                        a.push(self.value()?);
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                break;
                            }
                            _ => return self.err("expected `,` or `]`"),
                        }
                    }
                }
                Ok(J::Arr(a))
            }
            Some(b'"') => Ok(J::Str(self.string()?)),
            Some(b't') => self.lit("true", J::Bool(true)),
            Some(b'f') => self.lit("false", J::Bool(false)),
            Some(b'n') => self.lit("null", J::Null),
            Some(c) if c.is_ascii_digit() || *c == b'-' => {
                let s = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[s..self.i]).ok().and_then(|x| x.parse().ok()).map(J::Num).ok_or_else(|| format!("not JSON: bad number at byte {s}"))
            }
            Some(_) => self.err("unexpected character"),
        };
        self.depth -= 1;
        r
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return self.err("expected a string");
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.b.get(self.i) else { return self.err("the string is not closed") };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { return self.err("bad escape") };
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let hex = self.b.get(self.i..self.i + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u32::from_str_radix(h, 16).ok());
                            self.i += 4;
                            match hex.and_then(char::from_u32) {
                                Some(c) => c,
                                None => return self.err("bad \\u escape"),
                            }
                        }
                        _ => return self.err("bad escape"),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| "not JSON: the string is not UTF-8".to_string())
    }
}
