//! `TabStrip`: a row of tabs, or a segmented control (the same thing drawn as one pill with the chosen part filled), F-SDK-363. One of the labels is
//! always chosen. Tabs that do not fit on one line go on the next line (a strip is never cut short or scrolled), and a label is shortened with an
//! ellipsis only when it alone is wider than the strip.
//!
//! ```text
//! let mut t = TabStrip::tabs(300, &["Overview", "Network", "Sound"]);          // or TabStrip::segmented(300, &["Day", "Week", "Month"])
//! event(Action): if t.owns(a) { t.action(a) }     event(Key): if t.key(k) { return }     // Left and Right change the tab
//! view:          let used = t.draw(c, th, &metrics, rect);                       // the height used: put the page under it
//! app:           if let Some(i) = t.take_changed() { .. }
//! ```
//!
//! Each tab is a named hit region of role `Tab` with the `SELECTED` state on the chosen one, at least the smallest target high. Left and Right
//! (Shift+Tab and Tab are left to the app) go to the previous and next label without wrapping, and a key that cannot move says it was not used.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::skin::ControlStyle;
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// The most labels, and how many action numbers a strip uses from its base (one per label).
pub const MAX_TABS: usize = 24;
pub const ACTIONS: u32 = MAX_TABS as u32;
/// The narrowest a tab is, in text sizes.
const EM_MIN: f32 = 4.0;

/// How the strip is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Labels side by side with a line under the chosen one.
    Tabs,
    /// One pill cut into equal parts, the chosen part filled.
    Segmented,
}

#[derive(Clone, Debug)]
pub struct TabStrip {
    base: u32,
    labels: Vec<String>,
    selected: usize,
    style: Style,
    changed: Option<usize>,
    /// An icon name (see `icons::NAMES`) per label, drawn before it; a tab with no room for both is its icon alone (lane labcam).
    icons: Vec<Option<String>>,
}

impl TabStrip {
    fn make(base: u32, labels: &[&str], style: Style) -> TabStrip {
        TabStrip { base, labels: labels.iter().take(MAX_TABS).map(|s| s.to_string()).collect(), selected: 0, style, changed: None, icons: Vec::new() }
    }

    /// Icons for the tabs in order ("" for a tab without one). A tab too narrow for the picture and the words shows the picture alone and keeps its
    /// name for the screen reader and for `input click`.
    pub fn with_icons(mut self, icons: &[&str]) -> TabStrip {
        self.icons = icons.iter().map(|n| if n.is_empty() { None } else { Some(n.to_string()) }).collect();
        self
    }

    fn icon_of(&self, i: usize) -> Option<&str> {
        self.icons.get(i).and_then(|n| n.as_deref())
    }

    /// A strip of tabs (the first one chosen).
    pub fn tabs(action_base: u32, labels: &[&str]) -> TabStrip {
        TabStrip::make(action_base, labels, Style::Tabs)
    }

    /// A segmented control (the first one chosen).
    pub fn segmented(action_base: u32, labels: &[&str]) -> TabStrip {
        TabStrip::make(action_base, labels, Style::Segmented)
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    pub fn len(&self) -> usize {
        self.labels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn selected_label(&self) -> Option<&str> {
        self.labels.get(self.selected).map(String::as_str)
    }

    /// Choose label `i` from the app (not a change by the person: nothing is queued). Out of range does nothing.
    pub fn set_selected(&mut self, i: usize) {
        if i < self.labels.len() {
            self.selected = i;
        }
    }

    /// Replace the labels; the choice stays on the same number, or the last one if there are fewer.
    pub fn set_labels(&mut self, labels: &[&str]) {
        self.labels = labels.iter().take(MAX_TABS).map(|s| s.to_string()).collect();
        self.selected = self.selected.min(self.labels.len().saturating_sub(1));
    }

    /// The label the person chose since the last call (the number), once.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    fn choose(&mut self, i: usize) {
        if i < self.labels.len() && i != self.selected {
            self.selected = i;
            self.changed = Some(i);
        }
    }

    /// A tap on a tab. Returns whether it was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        self.choose((a - self.base) as usize);
        true
    }

    /// Left and Right choose the previous and next label. Returns whether the key was used (at an end it is not).
    pub fn key(&mut self, k: UiKey) -> bool {
        match k {
            UiKey::Left if self.selected > 0 => self.choose(self.selected - 1),
            UiKey::Right if self.selected + 1 < self.labels.len() => self.choose(self.selected + 1),
            _ => return false,
        }
        true
    }

    /// The height a strip `w` wide takes (so a screen can leave the strip out when it would not fit).
    pub fn height(&self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> f32 {
        self.layout(c, m, w).1
    }

    /// Where each label goes in a strip `w` wide: its rectangle relative to the strip's corner, and the height of the whole strip.
    fn layout(&self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> (Vec<Rect>, f32) {
        let sl = m.size(TypeRole::Label);
        let h = m.control_h().max(sl + 2.0 * m.gap(Space::Sm));
        let g = if self.style == Style::Segmented { 0.0 } else { m.gap(Space::Xs) };
        let side = m.font(m.tokens.glyph());
        // a tab with a picture is wider by the picture and a gap; when that is more than the strip, the tab is the picture alone (square)
        let natural: Vec<f32> = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let text = (c.measure(sl, l, TextStyle::Bold) + 2.0 * m.gap(Space::Lg)).max(m.em(EM_MIN));
                if self.icon_of(i).is_none() {
                    return text.min(w);
                }
                let both = text + side + m.gap(Space::Xs);
                if both <= w { both } else { h.max(side + 2.0 * m.gap(Space::Sm)).min(w) }
            })
            .collect();
        // greedy lines
        let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
        let mut used = 0.0;
        for (i, nw) in natural.iter().enumerate() {
            let need = if lines.last().is_some_and(|l| l.is_empty()) { *nw } else { used + g + nw };
            if lines.last().is_some_and(|l| !l.is_empty()) && need > w {
                lines.push(Vec::new());
                used = 0.0;
            }
            let line = lines.last_mut().expect("a line");
            used = if line.is_empty() { *nw } else { used + g + nw };
            line.push(i);
        }
        let mut rects = vec![Rect::default(); self.labels.len()];
        for (li, line) in lines.iter().enumerate() {
            let y = li as f32 * (h + m.gap(Space::Xxs));
            // a segmented control fills its line in equal parts; tabs keep their own widths
            let mut x = 0.0;
            for &i in line {
                let bw = if self.style == Style::Segmented { (w - g * line.len().saturating_sub(1) as f32) / line.len() as f32 } else { natural[i] };
                rects[i] = Rect::new(x, y, bw, h);
                x += bw + g;
            }
        }
        let rows = lines.len() as f32;
        (rects, rows * h + (rows - 1.0).max(0.0) * m.gap(Space::Xxs))
    }

    /// Draw the strip at the top of `area`; returns the height used (0 for no labels).
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> f32 {
        if self.labels.is_empty() {
            return 0.0;
        }
        let sl = m.size(TypeRole::Label);
        let (rects, used) = self.layout(c, m, area.w);
        if self.style == Style::Segmented {
            // the pill behind each line of parts
            let mut rows: Vec<(f32, f32, f32, f32)> = Vec::new();
            for r in &rects {
                match rows.iter_mut().find(|row| (row.1 - r.y).abs() < 0.5) {
                    Some(row) => row.2 = row.2.max(r.right()),
                    None => rows.push((r.x, r.y, r.right(), r.h)),
                }
            }
            for (x0, y0, x1, h) in rows {
                let bar = Rect::new(area.x + x0, area.y + y0, x1 - x0, h);
                if m.skin.controls == ControlStyle::Material {
                    // the Material segmented bar: one round outline, the chosen segment filled with the tonal colour
                    c.outline(bar, h / 2.0, m.line(Line::Normal), th.muted);
                } else {
                    widgets::surface_class(c, th, m, bar, th.card, Radius::Md, false, crate::skin::Class::Tab);
                }
            }
        }
        for (i, label) in self.labels.iter().enumerate() {
            let r = Rect::new(area.x + rects[i].x, area.y + rects[i].y, rects[i].w, rects[i].h);
            let on = i == self.selected;
            let side = m.font(m.tokens.glyph());
            let icon = self.icon_of(i);
            let full = c.measure(sl, label, TextStyle::Bold);
            // the picture alone when the words and the picture do not both fit
            let alone = icon.is_some() && full + side + m.gap(Space::Xs) + 2.0 * m.gap(Space::Sm) > r.w;
            let t = if alone { String::new() } else { fit(c, sl, label, TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Sm) - if icon.is_some() { side + m.gap(Space::Xs) } else { 0.0 }).max(0.0)) };
            let tw = c.measure(sl, &t, TextStyle::Bold);
            let material = m.skin.controls == ControlStyle::Material;
            let rad = if material { r.h / 2.0 } else { m.tokens.radius_for(Radius::Md, r.h) };
            let ink = match (self.style, on) {
                (Style::Segmented, true) if material => {
                    c.rrect(r.inset(m.line(Line::Normal)), (r.h / 2.0 - m.line(Line::Normal)).max(0.0), th.card_sel);
                    th.text
                }
                (Style::Tabs, true) if material => th.accent,
                (Style::Segmented, true) => {
                    let rad = m.tokens.radius_for(Radius::Md, r.h);
                    c.rrect(r, rad, th.accent);
                    iyakki_uikit::skins::label_on(th, th.accent)
                }
                (_, true) => th.text,
                _ => th.muted,
            };
            widgets::state_layer(c, th, m, r, rad, self.base + i as u32, if on && self.style == Style::Tabs { th.accent } else { th.text }, false);
            if self.style == Style::Tabs {
                // a rule under every tab, thicker and in the accent under the chosen one
                c.rect(Rect::new(r.x, r.bottom() - m.line(Line::Hair), r.w, m.line(Line::Hair)), th.border);
                if on && material {
                    // the Material indicator: a short round bar as wide as the label, not the whole tab
                    let (h, w) = (m.line(Line::Thick) * 1.5, tw + 2.0 * m.gap(Space::Md));
                    c.rrect(Rect::new(r.x + ((r.w - w) / 2.0).max(0.0), r.bottom() - h, w.min(r.w), h), h / 2.0, th.accent);
                } else if on {
                    c.rect(Rect::new(r.x, r.bottom() - m.line(Line::Thick), r.w, m.line(Line::Thick)), th.accent);
                }
            }
            let lead = if icon.is_some() { side + if alone { 0.0 } else { m.gap(Space::Xs) } } else { 0.0 };
            let x0 = r.x + ((r.w - tw - lead) / 2.0).max(0.0);
            if let Some(n) = icon {
                c.icon_weighted(n, Rect::new(x0, r.y + (r.h - side) / 2.0, side, side), ink, m.skin.icon_weight);
            }
            if !alone {
                c.text(x0 + lead, r.y + ((r.h - sl) / 2.0).max(0.0), sl, ink, &t, TextStyle::Bold);
            }
            c.hit(r, Hit::new(self.base + i as u32, label.clone(), Role::Tab).with_state(if on { Hit::SELECTED } else { 0 }));
        }
        used
    }
}
