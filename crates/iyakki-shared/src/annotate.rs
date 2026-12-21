//! Screen annotations: the assistant (or a developer's computer) points at things on the person's screen. This module is the pure part, shared by
//! the core, the chat tools and the shell: the shapes, the palette, the limits, the check of what was asked, the resolution of a control name to a
//! rectangle and the per-person store with time-to-live. It draws nothing and touches no device; the shell reads the list and draws it on top of
//! everything (click-through). See docs/development/SCREEN-ANNOTATE-AND-TUTORIALS.md.

use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_SHAPES: usize = 24;
pub const MAX_TEXT: usize = 120;
pub const DEFAULT_SECS: u32 = 10;
pub const MAX_SECS: u32 = 120;
pub const MAX_POINTS: usize = 256;
pub const MAX_ID: usize = 40;
/// Pixel values beyond this are not a screen (an 8K display is 7680 wide).
const MAX_PIXEL: i64 = 16384;
pub const KINDS: [&str; 8] = ["highlight", "arrow", "ellipse", "underline", "label", "step", "spotlight", "freehand"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}

/// One control of the accessibility tree (`iyakki dev state` lists the same): its name and where it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub name: String,
    pub rect: Rect,
}

/// Named colour tokens only; the shell maps them to the theme, so a light and a dark theme both stay readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Accent,
    Success,
    Warning,
    Danger,
    Info,
    Light,
}

impl Palette {
    pub const NAMES: [&'static str; 6] = ["accent", "success", "warning", "danger", "info", "light"];

    pub fn parse(s: &str) -> Result<Palette, String> {
        Ok(match s.trim().to_lowercase().as_str() {
            "accent" => Palette::Accent,
            "success" => Palette::Success,
            "warning" => Palette::Warning,
            "danger" => Palette::Danger,
            "info" => Palette::Info,
            "light" => Palette::Light,
            _ => return Err(format!("`{s}` is not a colour; the colours are: {} (names, not RGB values)", Self::NAMES.join(", "))),
        })
    }

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// What a shape points at: a pixel rectangle, or a control by its name (resolved when it is drawn).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Rect(Rect),
    Control(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Rounded rectangle with a pulsing colour.
    Highlight(Target),
    Arrow { from: Pt, to: Pt },
    Ellipse(Target),
    Underline(Target),
    /// Text (the caption) with a pointer to the target.
    Label(Target),
    /// A numbered badge at the target's corner.
    Step { n: u32, target: Target },
    /// Dim everything except the target.
    Spotlight(Target),
    Freehand(Vec<Pt>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub id: String,
    pub kind: Kind,
    pub color: Palette,
    pub caption: Option<String>,
    /// 0 = until cleared.
    pub ttl_secs: u32,
}

fn num(v: &Value, key: &str) -> Result<i64, String> {
    v.get(key).and_then(Value::as_i64).ok_or_else(|| format!("`{key}` must be a whole number"))
}

fn point(v: &Value, what: &str) -> Result<Pt, String> {
    let v = v.as_object().map(|_| v).ok_or_else(|| format!("`{what}` must be a point like {{\"x\": 10, \"y\": 20}}"))?;
    let (x, y) = (num(v, "x").map_err(|e| format!("{what}: {e}"))?, num(v, "y").map_err(|e| format!("{what}: {e}"))?);
    if !(-MAX_PIXEL..=MAX_PIXEL).contains(&x) || !(-MAX_PIXEL..=MAX_PIXEL).contains(&y) {
        return Err(format!("{what}: {x},{y} is not on a screen"));
    }
    Ok(Pt { x: x as i32, y: y as i32 })
}

fn target(v: &Value) -> Result<Target, String> {
    match v.get("target") {
        None | Some(Value::Null) => Err("say what to point at: a `target` (a control name or {x, y, w, h})".into()),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Target::Control(s.trim().to_string())),
        Some(t) if t.is_object() => {
            let (x, y) = (num(t, "x")?, num(t, "y")?);
            let (w, h) = (num(t, "w").map_err(|_| "a rectangle needs `w` and `h` (its size)".to_string())?, num(t, "h").map_err(|_| "a rectangle needs `w` and `h` (its size)".to_string())?);
            if w <= 0 || h <= 0 {
                return Err("a rectangle needs a width and a height above zero".into());
            }
            if x.abs() > MAX_PIXEL || y.abs() > MAX_PIXEL || w > MAX_PIXEL || h > MAX_PIXEL {
                return Err(format!("the rectangle {x},{y} {w}x{h} is not on a screen"));
            }
            Ok(Target::Rect(Rect { x: x as i32, y: y as i32, w: w as u32, h: h as u32 }))
        }
        Some(_) => Err("`target` must be a control name or a rectangle {x, y, w, h}".into()),
    }
}

impl Shape {
    /// Check one shape asked for by a tool or a developer request. `n` numbers the shape when it has no id. Every refusal says what to change.
    pub fn parse(v: &Value, n: u32) -> Result<Shape, String> {
        let kind_name = v.get("kind").and_then(Value::as_str).ok_or("each shape needs a `kind`")?.trim().to_lowercase();
        let caption = match v.get("caption").or_else(|| v.get("label")).or_else(|| v.get("text")) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                if s.chars().count() > MAX_TEXT {
                    return Err(format!("the caption has {} characters; the most is {MAX_TEXT}", s.chars().count()));
                }
                Some(s.clone()).filter(|s| !s.trim().is_empty())
            }
            Some(_) => return Err("the caption must be text".into()),
        };
        let kind = match kind_name.as_str() {
            "highlight" => Kind::Highlight(target(v)?),
            "ellipse" | "circle" => Kind::Ellipse(target(v)?),
            "underline" => Kind::Underline(target(v)?),
            "spotlight" => Kind::Spotlight(target(v)?),
            "label" => {
                if caption.is_none() {
                    return Err("a label needs its text (`caption`)".into());
                }
                Kind::Label(target(v)?)
            }
            "step" => {
                let n = v.get("n").and_then(Value::as_u64).filter(|n| (1..=99).contains(n)).ok_or("a step badge needs `n`, its number from 1 to 99")?;
                Kind::Step { n: n as u32, target: target(v)? }
            }
            "arrow" => Kind::Arrow { from: point(v.get("from").ok_or("an arrow needs `from` and `to` points")?, "from")?, to: point(v.get("to").ok_or("an arrow needs `from` and `to` points; `to` is missing")?, "to")? },
            "freehand" => {
                let pts = v.get("points").and_then(Value::as_array).ok_or("a freehand line needs `points`")?;
                if pts.len() < 2 {
                    return Err("a freehand line needs at least 2 points".into());
                }
                if pts.len() > MAX_POINTS {
                    return Err(format!("a freehand line has {} points; the most is {MAX_POINTS}", pts.len()));
                }
                Kind::Freehand(pts.iter().map(|p| point(p, "point")).collect::<Result<_, _>>()?)
            }
            other => return Err(format!("`{other}` is not a shape; the shapes are: {}", KINDS.join(", "))),
        };
        let color = match v.get("color") {
            None | Some(Value::Null) => Palette::Accent,
            Some(Value::String(s)) => Palette::parse(s)?,
            Some(_) => return Err(format!("`color` must be one of: {}", Palette::NAMES.join(", "))),
        };
        let ttl_secs = match v.get("seconds") {
            None | Some(Value::Null) => DEFAULT_SECS,
            Some(s) => {
                let s = s.as_i64().ok_or("`seconds` must be a whole number (0 keeps the shape until it is cleared)")?;
                if !(0..=MAX_SECS as i64).contains(&s) {
                    return Err(format!("{s} seconds is not allowed; use 0 (until cleared) or 1 to {MAX_SECS}"));
                }
                s as u32
            }
        };
        let id = match v.get("id") {
            None | Some(Value::Null) => format!("s{n}"),
            Some(Value::String(s)) if !s.trim().is_empty() && s.chars().count() <= MAX_ID => s.trim().to_string(),
            Some(_) => return Err(format!("`id` must be 1 to {MAX_ID} characters")),
        };
        Ok(Shape { id, kind, color, caption, ttl_secs })
    }

    /// Where the shape is now: names are looked up in `controls` at this moment, so a moved control moves the shape and a vanished one is said.
    pub fn bounds(&self, controls: &[Control]) -> Result<Rect, String> {
        match &self.kind {
            Kind::Highlight(t) | Kind::Ellipse(t) | Kind::Underline(t) | Kind::Label(t) | Kind::Spotlight(t) | Kind::Step { target: t, .. } => resolve_target(t, controls),
            Kind::Arrow { from, to } => Ok(bbox(&[*from, *to])),
            Kind::Freehand(p) => Ok(bbox(p)),
        }
    }
}

fn bbox(p: &[Pt]) -> Rect {
    let (x0, x1) = (p.iter().map(|p| p.x).min().unwrap_or(0), p.iter().map(|p| p.x).max().unwrap_or(0));
    let (y0, y1) = (p.iter().map(|p| p.y).min().unwrap_or(0), p.iter().map(|p| p.y).max().unwrap_or(0));
    Rect { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 }
}

/// A pixel rectangle as it is; a control name against the tree: exact name in any case first, then one control whose name contains the words.
pub fn resolve_target(t: &Target, controls: &[Control]) -> Result<Rect, String> {
    let name = match t {
        Target::Rect(r) => return Ok(*r),
        Target::Control(n) => n,
    };
    if controls.is_empty() {
        return Err(format!("there is no control `{name}`: the screen shows no controls the assistant can name"));
    }
    let want = name.to_lowercase();
    if let Some(c) = controls.iter().find(|c| c.name.to_lowercase() == want) {
        return Ok(c.rect);
    }
    let part: Vec<&Control> = controls.iter().filter(|c| c.name.to_lowercase().contains(&want)).collect();
    match part.len() {
        1 => Ok(part[0].rect),
        0 => Err(format!("there is no control named `{name}` on the screen; the controls are: {}", list(controls))),
        _ => Err(format!("`{name}` fits more than one control ({}); say which", part.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn list(controls: &[Control]) -> String {
    let mut s = controls.iter().take(12).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
    if controls.len() > 12 {
        s.push_str(", ...");
    }
    s
}

struct Held {
    user: String,
    shape: Shape,
    ends: Option<Instant>,
}

/// What is drawn on each person's screen now. The shell lists it every frame; Clear and Esc call `clear`.
#[derive(Default)]
pub struct Annotations {
    held: Mutex<Vec<Held>>,
}

impl Annotations {
    pub fn new() -> Annotations {
        Annotations::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Add the shapes of one request, all or none. A shape with an id already shown replaces it. Returns how many were added.
    pub fn add(&self, user: &str, shapes: Vec<Shape>, now: Instant) -> Result<usize, String> {
        let mut g = self.lock();
        g.retain(|h| h.ends.is_none_or(|e| e > now));
        let mut next: Vec<Held> = Vec::new();
        let mut mine: Vec<&Held> = g.iter().filter(|h| h.user == user).collect();
        let replaced = |id: &str| shapes.iter().any(|s| s.id == id);
        mine.retain(|h| !replaced(&h.shape.id));
        if mine.len() + shapes.len() > MAX_SHAPES {
            return Err(format!("the screen would show {} shapes; the most is {MAX_SHAPES}; clear some first (screen_clear)", mine.len() + shapes.len()));
        }
        for s in &shapes {
            let ends = (s.ttl_secs > 0).then(|| now + Duration::from_secs(s.ttl_secs as u64));
            next.push(Held { user: user.to_string(), shape: s.clone(), ends });
        }
        let n = next.len();
        g.retain(|h| !(h.user == user && replaced(&h.shape.id)));
        g.extend(next);
        Ok(n)
    }

    pub fn list(&self, user: &str, now: Instant) -> Vec<Shape> {
        let mut g = self.lock();
        g.retain(|h| h.ends.is_none_or(|e| e > now));
        g.iter().filter(|h| h.user == user).map(|h| h.shape.clone()).collect()
    }

    /// Clear everything of one person; returns how many were shown.
    pub fn clear(&self, user: &str) -> usize {
        let mut g = self.lock();
        let before = g.len();
        g.retain(|h| h.user != user);
        before - g.len()
    }

    /// One plain line for the assistant: what is on the person's screen now.
    pub fn status(&self, user: &str, now: Instant) -> String {
        let l = self.list(user, now);
        if l.is_empty() {
            return "nothing is drawn on the screen".into();
        }
        format!("{} shape(s) on the screen: {}", l.len(), l.iter().map(|s| format!("{} ({})", s.id, if s.ttl_secs == 0 { "until cleared".to_string() } else { format!("{} s", s.ttl_secs) })).collect::<Vec<_>>().join(", "))
    }
}

/// The core's one store; the chat tools and `iyakki dev annotate` write to it and the shell lists it.
pub fn global() -> std::sync::Arc<Annotations> {
    static G: std::sync::OnceLock<std::sync::Arc<Annotations>> = std::sync::OnceLock::new();
    G.get_or_init(|| std::sync::Arc::new(Annotations::new())).clone()
}

/// The shell's answer to `shell__controls`: a JSON list of `{"name", "x", "y", "w", "h"}` (the names `iyakki dev state` shows).
pub fn controls_from_json(text: &str) -> Result<Vec<Control>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the screen's list of controls could not be read: {e}"))?;
    let a = v.as_array().ok_or("the screen's list of controls is not a list")?;
    Ok(a
        .iter()
        .filter_map(|c| {
            let g = |k: &str| c.get(k).and_then(Value::as_i64);
            Some(Control { name: c.get("name")?.as_str()?.to_string(), rect: Rect { x: g("x")? as i32, y: g("y")? as i32, w: g("w")?.max(0) as u32, h: g("h")?.max(0) as u32 } })
        })
        .collect())
}
