//! Lane talesui (owner, 2026-12-16, Lenovo): the controls of a story are ONE toolbar of square icon buttons in groups with thin separators:
//! [play/pause, previous, next, replay, stop] [voice, speed] [save, favourite, PDF, change...] [back, delete]. Every button keeps its words as its name for the screen reader,
//! `input click` and the chat tools (a tooltip shows them on hover and on keyboard focus); the voice and speed buttons show their short value beside the icon. The
//! toolbar wraps to more rows instead of leaving the pane, and it reserves the height of the FULL set of buttons, so nothing below it moves when buttons come and go
//! (reading starts, the story is saved...) and Pause and Resume are the same square.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::talesicons::icon_for;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use super::*;

/// One control of the toolbar.
pub(crate) struct Tool {
    pub label: String,
    /// The accessible name when the drawn words are only the value ("Voice: x" drawn as "x").
    pub name: Option<String>,
    pub action: u32,
    pub group: u8,
    pub enabled: bool,
    pub primary: bool,
    pub danger: bool,
    pub filled: bool,
    /// The drawn words are the short value (voice, speed); the others are the icon alone.
    pub value: bool,
    pub key: Option<&'static str>,
}

impl Tool {
    fn new(label: &str, action: u32, group: u8) -> Tool {
        Tool { label: label.to_string(), name: None, action, group, enabled: true, primary: false, danger: false, filled: false, value: false, key: None }
    }
    fn key(mut self, k: &'static str) -> Tool {
        self.key = Some(k);
        self
    }
    fn enabled(mut self, on: bool) -> Tool {
        self.enabled = on;
        self
    }
}

/// Where the buttons and the separators go: the row height is the finger target, a value button is as wide as its icon and words (or the icon alone when it would not fit).
pub(crate) struct Laid {
    pub rects: Vec<Rect>,
    pub compact: Vec<bool>,
    pub seps: Vec<Rect>,
    pub height: f32,
}

impl TalesApp {
    /// The controls to show now, or (with `all`) every control there can be, which is what the height is reserved for.
    pub(crate) fn tools(&self, all: bool) -> Vec<Tool> {
        let (writing, saved) = (self.is_writing(), self.open.as_ref().and_then(|o| o.saved.clone()));
        let has_story = self.open.as_ref().is_some_and(|o| !o.story.blocks.is_empty());
        let active = self.state.active();
        let paused = self.state.status == Reading::Paused;
        let mut v = Vec::new();
        let play = if active { if paused { "Resume" } else { "Pause" } } else { "Read" };
        v.push(Tool { primary: true, enabled: active || has_story, ..Tool::new(play, if active { A_PAUSE } else { A_READ }, 0).key("Space") });
        if active || all {
            v.push(Tool::new("Previous sentence", A_PREV_SENTENCE, 0).key("b"));
            v.push(Tool::new("Next sentence", A_NEXT_SENTENCE, 0).key("n"));
            v.push(Tool::new("Replay", A_REPLAY, 0).key("r"));
            v.push(Tool::new("Stop reading", A_STOP_READ, 0).key("s"));
        }
        if all {
            v.push(Tool { name: Some("Voice: x".into()), value: true, ..Tool::new("Voice", A_VOICE, 1) });
            v.push(Tool { name: Some("Speed: x".into()), value: true, ..Tool::new("1.0x", A_SPEED, 1) });
        } else {
            for (label, action, key) in self.chips() {
                let (head, value) = label.split_once(": ").unwrap_or((&label, ""));
                v.push(Tool { name: Some(label.clone()), value: true, ..Tool::new(if value.is_empty() { head } else { value }, action, 1).key(key) });
            }
        }
        if writing || all {
            v.push(Tool::new("Stop writing", A_STOP_WRITE, 2).key("w"));
        }
        v.push(Tool::new("Save story", A_SAVE, 2).key("v").enabled(has_story && !writing && saved.is_none()));
        if saved.is_some() || all {
            let fav = saved.as_ref().is_some_and(|e| e.favourite);
            v.push(Tool { filled: fav, ..Tool::new(if fav { "Remove from favourites" } else { "Add to favourites" }, A_FAV, 2).key("f") });
            v.push(Tool::new("Make PDF", A_PDF, 2).key("p"));
        }
        if all {
            for (l, a) in [("Change it", A_REVISE), ("Versions", A_VERSIONS), ("Make pictures", A_PICS), ("Play saved sound", A_AUDIO)] {
                v.push(Tool::new(l, a, 2));
            }
        } else {
            v.extend(self.story_extra_buttons().into_iter().map(|(l, a, on)| Tool::new(&l, a, 2).enabled(on)));
        }
        v.push(Tool::new("Back", A_BACK, 3));
        if saved.is_some() || all {
            v.push(Tool { danger: true, ..Tool::new("Delete story", A_DELETE, 3).key("x") });
        }
        v
    }

    fn tool_spec<'a>(t: &'a Tool, compact: bool) -> ButtonSpec<'a> {
        let icon_label = t.name.as_deref().unwrap_or(&t.label);
        let variant = if t.primary || t.filled { Some(ButtonVariant::Filled) } else { Some(ButtonVariant::Tonal) };
        ButtonSpec {
            icon: icon_for(icon_label),
            compact: compact && icon_for(icon_label).is_some(),
            name: t.name.as_deref(),
            enabled: t.enabled,
            danger: t.danger,
            variant: if t.danger { Some(ButtonVariant::Filled) } else { variant },
            key_hint: t.key,
            ..ButtonSpec::new(&t.label, t.action, t.primary)
        }
    }

    pub(crate) fn lay_toolbar(c: &mut dyn Canvas, m: &Metrics, w: f32, tools: &[Tool]) -> Laid {
        let side = m.control_h().max(m.min_target());
        let (gap, sep) = (m.gap(Space::Xs), m.gap(Space::Md));
        let (mut x, mut y) = (0.0f32, 0.0f32);
        let mut out = Laid { rects: Vec::new(), compact: Vec::new(), seps: Vec::new(), height: side };
        let mut prev: Option<u8> = None;
        for t in tools {
            let mut compact = true;
            let mut bw = side;
            if t.value {
                let b = Self::tool_spec(t, false);
                let full = widgets::spec_width(c, m, &b).max(side);
                if full <= w * 0.45 {
                    bw = full;
                    compact = false;
                }
            }
            let bw = bw.min(w.max(side));
            let new_group = prev.is_some_and(|g| g != t.group);
            let lead = if new_group { sep } else { 0.0 };
            if x > 0.0 && x + lead + bw > w + 0.5 {
                x = 0.0;
                y += side + gap;
            } else if new_group && x > 0.0 {
                let sx = x - gap / 2.0 + lead / 2.0;
                out.seps.push(Rect::new(sx, y + side * 0.2, 1.0, side * 0.6));
                x += lead;
            }
            out.rects.push(Rect::new(x, y, bw, side));
            out.compact.push(compact);
            x += bw + gap;
            prev = Some(t.group);
        }
        out.height = y + side;
        out
    }

    /// Draw the toolbar at `y`; the new `y` is under the height of the full set, so the story below never moves.
    pub(crate) fn draw_toolbar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let tools = self.tools(false);
        let full = Self::lay_toolbar(c, m, w, &self.tools(true)).height;
        let laid = Self::lay_toolbar(c, m, w, &tools);
        for (i, t) in tools.iter().enumerate() {
            let r = laid.rects[i];
            let spec = Self::tool_spec(t, laid.compact[i]);
            widgets::button_with(c, th, m, Rect::new(r.x, y + r.y, r.w, r.h), &spec);
            self.tip.tip(t.action, t.name.as_deref().unwrap_or(&t.label));
        }
        for s in &laid.seps {
            c.rrect(Rect::new(s.x, y + s.y, s.w, s.h), 0.0, th.dim);
        }
        y + full.max(laid.height) + m.gap(Space::Md)
    }
}
