//! Draw on the person's screen from the chat (`screen_highlight`, `screen_annotate`, `screen_clear`, `screen_annotations_status`).
//! The tools only check what was asked, resolve control names against the screen's list of controls, and put the shapes in the core's store
//! (`iyakki_shared::annotate`); the shell draws them above everything, click-through, with a chip "Assistant is pointing" and a Clear button.
//! Drawing asks first (a change card); status and clear are free. Every draw is an audit line naming the tool and the label.
//! docs/development/SCREEN-ANNOTATE-AND-TUTORIALS.md.

use std::sync::Arc;
use std::time::Instant;

use super::chat_settings::Env;
use iyakki_shared::annotate::{controls_from_json, Annotations, Control, Shape, Target, MAX_SHAPES};
use iyakki_shared::settingstools::Entry;
use serde_json::{json, Value};

pub const TOOLS: [&str; 4] = ["screen_highlight", "screen_annotate", "screen_clear", "screen_annotations_status"];

pub const PROMPT_RULE: &str = "\nPOINT AT THINGS: to show the person where something is on their screen, call screen_highlight (one control or rectangle) or screen_annotate (several shapes: highlight, arrow, ellipse, underline, label, step, spotlight, freehand); name a control as the screen shows it. Drawing asks first; screen_clear removes everything. Never say you pointed at something unless the tool answered that it is drawn.";

/// What the tools need: the store, the person, the screen's controls now (None when no screen program answers) and whether a screen exists.
#[derive(Clone)]
pub struct Desk {
    pub store: Arc<Annotations>,
    pub user: String,
    pub controls: Arc<dyn Fn() -> Result<Vec<Control>, String> + Send + Sync>,
}

fn uses_names(shapes: &[Shape]) -> bool {
    use iyakki_shared::annotate::Kind::*;
    shapes.iter().any(|s| matches!(&s.kind, Highlight(Target::Control(_)) | Ellipse(Target::Control(_)) | Underline(Target::Control(_)) | Label(Target::Control(_)) | Spotlight(Target::Control(_)) | Step { target: Target::Control(_), .. }))
}

/// Check every shape and find every control now, so a doubtful request is refused before the person is asked.
fn check(desk: &Desk, shapes: &[Value]) -> Result<Vec<Shape>, String> {
    if shapes.is_empty() {
        return Err("no shapes were given".into());
    }
    if shapes.len() > MAX_SHAPES {
        return Err(format!("{} shapes were given; the most is {MAX_SHAPES}", shapes.len()));
    }
    let parsed = shapes.iter().enumerate().map(|(i, v)| Shape::parse(v, i as u32 + 1).map_err(|e| format!("shape {}: {e}", i + 1))).collect::<Result<Vec<_>, _>>()?;
    let controls = if uses_names(&parsed) { (desk.controls)()? } else { Vec::new() };
    for (i, s) in parsed.iter().enumerate() {
        s.bounds(&controls).map_err(|e| format!("shape {}: {e}", i + 1))?;
    }
    Ok(parsed)
}

fn shapes_of(tool: &str, a: &Value) -> Vec<Value> {
    if tool == "screen_highlight" {
        let mut v = json!({"kind": "highlight", "target": a.get("target").cloned().unwrap_or(Value::Null)});
        for (from, to) in [("label", "caption"), ("color", "color"), ("seconds", "seconds")] {
            if let Some(x) = a.get(from) {
                v[to] = x.clone();
            }
        }
        vec![v]
    } else {
        a.get("shapes").and_then(Value::as_array).cloned().unwrap_or_default()
    }
}

fn draw_entry(env: &Env, desk: &Desk, name: &'static str, description: &'static str, schema: Value) -> Entry {
    let (e, d1, d2) = (env.clone(), desk.clone(), desk.clone());
    Entry::change(
        "Screen",
        name,
        description,
        schema,
        move |a| {
            let n = shapes_of(name, a).len();
            if n == 1 { "Let the assistant point at something on your screen?".to_string() } else { format!("Let the assistant draw {n} shapes on your screen?") }
        },
        move |a| {
            let shapes = check(&d1, &shapes_of(name, a))?;
            let n = d1.store.add(&d1.user, shapes.clone(), Instant::now())?;
            let label = shapes.iter().filter_map(|s| s.caption.clone()).next().unwrap_or_default();
            e.audit("annotate.draw", &format!("{name} {n} shape(s) {label}").trim_end().to_string());
            Ok(format!("{n} shape(s) are drawn on the screen. The person sees a chip \"Assistant is pointing\" and can clear them (Clear or Esc)."))
        },
    )
    .with_refusal(move |a| check(&d2, &shapes_of(name, a)).err())
}

pub fn entries_with(env: &Env, desk: Desk) -> Vec<Entry> {
    let one = json!({"type": "object", "required": ["target"], "properties": {
        "target": {"description": "A control's name as the screen shows it (\"Save story\") or a pixel rectangle {x, y, w, h}."},
        "label": {"type": "string", "description": "A short caption, at most 120 characters."},
        "color": {"type": "string", "enum": ["accent", "success", "warning", "danger", "info", "light"]},
        "seconds": {"type": "integer", "description": "How long it stays; 10 if left out, 0 until cleared, at most 120."}}});
    let many = json!({"type": "object", "required": ["shapes"], "properties": {"shapes": {"type": "array", "maxItems": MAX_SHAPES, "description": "Shapes: {kind: highlight|arrow|ellipse|underline|label|step|spotlight|freehand, id?, target?, from?, to?, points?, n?, caption?, color?, seconds?}."}}});
    let (d1, d2, e) = (desk.clone(), desk.clone(), env.clone());
    vec![
        draw_entry(env, &desk, "screen_highlight", "Point at one control or place on the person's screen with a pulsing box and an optional caption (\"here is the Save button\"). The person approves first and can clear it any time.", one),
        draw_entry(env, &desk, "screen_annotate", "Draw several shapes on the person's screen at once: highlight boxes, arrows, circles, underlines, labels, numbered step badges, a spotlight, a freehand line. The person approves first and can clear them any time.", many),
        Entry::read("Screen", "screen_clear", "Remove everything the assistant drew on the person's screen.", json!({"type": "object", "properties": {}}), move |_| {
            let n = d1.store.clear(&d1.user);
            e.audit("annotate.clear", &format!("{n} shape(s)"));
            Ok(if n == 0 { "nothing was drawn on the screen".into() } else { format!("{n} shape(s) were cleared from the screen") })
        }),
        Entry::read("Screen", "screen_annotations_status", "Say what the assistant has drawn on the person's screen now.", json!({"type": "object", "properties": {}}), move |_| Ok(d2.store.status(&d2.user, Instant::now()))),
    ]
}

/// The real tools: the core's store, and the controls asked of the screen program through the app-tool broker.
pub fn entries(cx: &super::RunCx, env: &Env) -> Vec<Entry> {
    let user = cx.session.user.clone();
    let who = user.clone();
    let desk = Desk {
        store: iyakki_shared::annotate::global(),
        user,
        controls: Arc::new(move || match super::app_tools::host() {
            Some(h) => controls_from_json(&h.call(&who, "shell", "shell__controls", &json!({}))?),
            None => Err("no screen program is connected, so control names cannot be found; give a pixel rectangle instead".into()),
        }),
    };
    entries_with(env, desk)
}
