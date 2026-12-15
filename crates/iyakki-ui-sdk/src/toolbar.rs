//! A tool bar that never takes the pane: [`button_flow_more`] lays buttons out like [`crate::widgets::button_flow`] (left to right at their own width, on
//! the next row when one does not fit) but only as far as `max_h` allows; the buttons that do not fit are left out and a last button, "More", takes
//! their place. The app opens a [`crate::modal::Dialog::choose`] with [`hidden_labels`] when "More" is pressed and does what the chosen row says. So on a
//! phone, or at the largest text size, every action stays reachable by a finger and no button is drawn outside the pane.
//!
//! ```text
//! let buttons = [ButtonSpec::new("Up", A_UP, false), ButtonSpec::new("Upload", A_UP2, false), ..];
//! let (end, shown) = button_flow_more(c, th, m, Rect::new(x, y, w, 0.0), &buttons, max_h, "More", A_MORE);
//! // shown < buttons.len(): `hidden_labels(&buttons, shown)` are the rows of the menu, `buttons[shown + i].action` what row i does
//! ```

use crate::canvas::Canvas;
use crate::geom::Rect;
use crate::size::Metrics;
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets::{button_flow, button_width, ButtonSpec, FlowEnd};

/// How many rows a flow of buttons of these widths needs in `width` (the wrap rule of `button_flow`: the gap after a button counts for the next).
fn rows_needed(widths: &[f32], width: f32, gap: f32) -> usize {
    let (mut x, mut rows) = (0.0f32, 1usize);
    for &w in widths {
        let w = w.min(width);
        if x > 0.0 && x + w > width + 0.5 {
            rows += 1;
            x = 0.0;
        }
        x += w + gap;
    }
    rows
}

/// The height of `rows` rows of buttons.
fn rows_height(m: &Metrics, rows: usize) -> f32 {
    rows as f32 * m.control_h() + rows.saturating_sub(1) as f32 * m.gap(Space::Xs)
}

/// How many of the `buttons` are drawn when their flow may be `max_h` high: all of them when they fit, else as many as fit together with the "More" button.
pub fn fit_count(c: &mut dyn Canvas, m: &Metrics, width: f32, max_h: f32, buttons: &[ButtonSpec], more: &str) -> usize {
    let gap = m.gap(Space::Xs);
    let widths: Vec<f32> = buttons.iter().map(|b| button_width(c, m, b.label)).collect();
    if rows_height(m, rows_needed(&widths, width, gap)) <= max_h + 0.5 {
        return buttons.len();
    }
    let more_w = button_width(c, m, more);
    for k in (0..buttons.len()).rev() {
        let mut w: Vec<f32> = widths[..k].to_vec();
        w.push(more_w);
        if rows_height(m, rows_needed(&w, width, gap)) <= max_h + 0.5 {
            return k;
        }
    }
    0
}

/// The first buttons that fit in `max_h` and a last "More" button for the rest (see the module text). Returns where the flow ended and how many of the
/// `buttons` were drawn. When none fits (not even one row), nothing is drawn and the end is at the top of `area`.
#[allow(clippy::too_many_arguments)]
pub fn button_flow_more(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[ButtonSpec], max_h: f32, more: &str, more_action: u32) -> (FlowEnd, usize) {
    if max_h + 0.5 < m.control_h() {
        return (FlowEnd { bottom: area.y, right: area.x, row_y: area.y }, 0);
    }
    let n = fit_count(c, m, area.w, max_h, buttons, more);
    let mut list: Vec<ButtonSpec> = buttons[..n].to_vec();
    if n < buttons.len() {
        list.push(ButtonSpec::new(more, more_action, false));
    }
    (button_flow(c, th, m, area, &list), n)
}

/// The labels of the buttons that were left out, in order: the rows of the "More" menu.
pub fn hidden_labels<'a>(buttons: &[ButtonSpec<'a>], shown: usize) -> Vec<&'a str> {
    buttons.iter().skip(shown).map(|b| b.label).collect()
}
