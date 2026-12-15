//! KI-1070 to KI-1074 (UI SDK UX audit of 2026-11-28): at text 3x no row or tool bar is cut or overlapped, and a dialog owns the keys.
//! Every embedded view and list is drawn at text 1x, 2x and 3x on three pane sizes; each pressable region must be as high as its own
//! text, and no two pressable regions may cover each other.

use crate::assistant::*;
use crate::audioview::AudioView;
use crate::canvas::Role;
use crate::chatview::ChatView;
use crate::editorview::EditorView;
use crate::files::MemFiles;
use crate::filesview::FilesView;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::{Item, ListView, Select};
use crate::look::Look;
use crate::media::MemMedia;
use crate::picker::Picker;
use crate::size::{Metrics, TypeRole};
use crate::terminal::MemTerminal;
use crate::terminalview::TerminalView;
use crate::treeview::{Node, TreeView};
use crate::widgetcheck_tests::{hits, record};

/// Pane sizes: a phone, a laptop pane, a large pane.
const PANES: [(f32, f32, bool); 3] = [(360.0, 740.0, true), (1280.0, 800.0, false), (1920.0, 1080.0, false)];
const SCALES: [f32; 3] = [1.0, 2.0, 3.0];

fn pressable(role: Role) -> bool {
    matches!(role, Role::Button | Role::Tab | Role::Field | Role::ListItem | Role::Link)
}

/// No pressable region is shorter than its text (cut) and no two pressable regions cover each other (overlap).
fn assert_rows_fit(d: &DisplayList, m: &Metrics, who: &str) {
    let hs: Vec<_> = hits(d).into_iter().filter(|(_, h)| pressable(h.role)).collect();
    let label = m.size(TypeRole::Label);
    let backdrop = |r: &Rect| r.w * r.h >= 0.9 * d.width * d.height;
    for (r, h) in &hs {
        assert!(r.h + 0.5 >= label, "{who}: {:?} is {} high but its text is {label} at text {}", h.name, r.h, m.text_scale);
    }
    for (i, (a, ha)) in hs.iter().enumerate() {
        for (b, hb) in hs.iter().skip(i + 1) {
            if backdrop(a) || backdrop(b) {
                continue;
            }
            let (ox, oy) = (a.right().min(b.right()) - a.x.max(b.x), a.bottom().min(b.bottom()) - a.y.max(b.y));
            assert!(!(ox > 1.0 && oy > 1.0), "{who}: {:?} {a:?} covers {:?} {b:?} at text {}", ha.name, hb.name, m.text_scale);
        }
    }
    // a button or tab never shows a label cut to an ellipsis: the bar wraps instead
    for o in &d.ops {
        if let Op::Text { x, y, size, text, .. } | Op::TextEx { x, y, size, text, .. } = o {
            for (r, h) in &hs {
                if matches!(h.role, Role::Button | Role::Tab) && !backdrop(r) && r.contains(*x + 1.0, *y + *size / 2.0) && (text.ends_with("...") || text.ends_with('\u{2026}')) && !h.name.ends_with("...") {
                    panic!("{who}: the label of {:?} is cut to {text:?} at text {}", h.name, m.text_scale);
                }
            }
        }
    }
    // a text line that starts inside a pressable region must fit inside it
    for o in &d.ops {
        if let Op::Text { x, y, size, text, .. } | Op::TextEx { x, y, size, text, .. } = o {
            for (r, h) in &hs {
                let (cx, cy) = (*x + 1.0, *y + *size / 2.0);
                if h.role != Role::Field && *size <= m.size(TypeRole::Label) + 0.5 && r.contains(cx, cy) && !text.trim().is_empty() && h.name.contains(text.trim_end_matches('.')) {
                    assert!(*y >= r.y - 0.5 && *y + *size <= r.bottom() + 0.5, "{who}: text {text:?} ({size}) leaves {:?} {r:?} at text {}", h.name, m.text_scale);
                }
            }
        }
    }
}

fn each(who: &str, f: &mut dyn FnMut(f32, f32, bool, f32) -> (DisplayList, Metrics)) {
    for (w, h, touch) in PANES {
        for s in SCALES {
            let (d, m) = f(w, h, touch, s);
            assert_rows_fit(&d, &m, &format!("{who} {w}x{h}"));
        }
    }
}

fn draw_with(w: f32, h: f32, touch: bool, s: f32, f: &mut dyn FnMut(&mut ListCanvas, &crate::theme::Theme, &Metrics, Rect)) -> (DisplayList, Metrics) {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, s, touch);
    let mut c = ListCanvas::new(w, h);
    f(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    (c.finish(), m)
}

#[test]
fn control_height_follows_the_text_size_and_keeps_the_target_minimum() {
    let at = |s: f32, touch: bool| Metrics::new(800.0, 600.0, 1.0, s, touch);
    assert_eq!(at(1.0, false).control_h(), at(1.0, false).min_target(), "text 1x changes nothing");
    assert_eq!(at(1.0, true).control_h(), 44.0);
    assert!(at(3.0, false).control_h() >= at(3.0, false).size(TypeRole::Label) + 1.0, "a control is taller than its text at 3x");
    assert!(at(3.0, false).control_h() > at(2.0, false).control_h());
    assert!(at(0.5, false).control_h() >= 24.0, "never under the pointer minimum");
}

#[test]
fn list_view_rows_fit_their_text() {
    each("ListView", &mut |w, h, t, s| {
        let mut l = ListView::new(900, Select::Multi);
        l.set_items((0..12).map(|i| Item::new(&format!("i{i}"), &format!("Item number {i}")).with_detail("3 KB")).collect());
        draw_with(w, h, t, s, &mut |c, th, m, r| l.draw(c, th, m, r))
    });
}

#[test]
fn tree_view_rows_fit_their_text() {
    each("TreeView", &mut |w, h, t, s| {
        let mut v = TreeView::new(800, Select::Single);
        v.set_roots(vec![Node::branch("d", "Docs", vec![Node::leaf("d/a", "plan.md"), Node::leaf("d/b", "notes.txt")]), Node::leaf("r", "README")]);
        v.expand("d");
        draw_with(w, h, t, s, &mut |c, th, m, r| v.draw(c, th, m, r))
    });
}

#[test]
fn picker_field_and_options_fit_their_text() {
    each("Picker", &mut |w, h, t, s| {
        let mut p = Picker::new(700, "Model");
        p.set_options((0..8).map(|i| Item::new(&format!("m{i}"), &format!("Model {i}")).with_detail("local")).collect());
        p.key(crate::event::UiKey::Enter);
        let th = Look::default().theme;
        let m = Metrics::new(w, h, 1.0, s, t);
        let mut c = ListCanvas::new(w, h);
        let field = Rect::new(8.0, 8.0, (w - 16.0).max(0.0), m.control_h());
        let used = p.draw(&mut c, &th, &m, field, Rect::new(0.0, 0.0, w, h));
        assert!(used.h + 0.5 >= m.size(TypeRole::Label), "the box is taller than its text");
        (c.finish(), m)
    });
}

#[test]
fn files_view_tool_bar_and_rows_fit_their_text() {
    each("FilesView", &mut |w, h, t, s| {
        let mut f = MemFiles::new();
        f.put("readme.txt", "hello");
        f.put("Docs/plan.md", "# Plan");
        let mut v = FilesView::new(Box::new(f), 700);
        v.tick();
        draw_with(w, h, t, s, &mut |c, th, m, r| v.draw(c, th, m, r))
    });
}

#[test]
fn chat_view_header_input_and_send_fit_their_text() {
    each("ChatView", &mut |w, h, t, s| {
        let (port, _handle) = SharedAssistant::new(vec![]);
        let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Notes".into(), ..Default::default() }, 500);
        draw_with(w, h, t, s, &mut |c, th, m, r| v.draw(c, th, m, r))
    });
}

#[test]
fn editor_view_tool_bar_fits_its_text() {
    each("EditorView", &mut |w, h, t, s| {
        let mut e = EditorView::new(900);
        e.load("src/main.rs", "fn main() {}\n").unwrap();
        draw_with(w, h, t, s, &mut |c, th, m, r| e.draw(c, th, m, r))
    });
}

#[test]
fn terminal_view_input_and_buttons_fit_their_text() {
    each("TerminalView", &mut |w, h, t, s| {
        let mut v = TerminalView::new(Box::new(MemTerminal::new()), 800);
        v.tick();
        draw_with(w, h, t, s, &mut |c, th, m, r| v.draw(c, th, m, r))
    });
}

#[test]
fn audio_view_transport_fits_its_text() {
    each("AudioView", &mut |w, h, t, s| {
        let m = MemMedia::new();
        m.put_file("music/one.mp3", 60_000, false);
        let mut v = AudioView::new(Box::new(m), 900);
        v.tick();
        draw_with(w, h, t, s, &mut |c, th, m, r| v.draw(c, th, m, r))
    });
}

/// The colours of the filled shapes drawn exactly under the button called `name`.
fn fill_under(d: &DisplayList, name: &str) -> Vec<[u8; 4]> {
    let r = hits(d).into_iter().find(|(_, h)| h.name == name).unwrap_or_else(|| panic!("no button {name}")).0;
    d.ops
        .iter()
        .filter_map(|o| match o {
            Op::Rect(x, c) | Op::RoundRect(x, _, c) if (x.x - r.x).abs() < 0.6 && (x.y - r.y).abs() < 0.6 && (x.w - r.w).abs() < 0.6 && (x.h - r.h).abs() < 0.6 => Some(*c),
            _ => None,
        })
        .collect()
}

#[test]
fn the_danger_confirm_draws_its_main_button_in_the_error_colour_in_every_look() {
    use crate::modal::Dialog;
    for id in crate::theme::ALL {
        let th = id.theme().clone();
        let m = Metrics::new(800.0, 600.0, 1.0, 1.0, false);
        let draw = |danger: bool| {
            let d = Dialog::confirm(100, "Delete this?", "It is gone for good.", "Delete", danger);
            let mut c = ListCanvas::new(800.0, 600.0);
            d.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 600.0));
            c.finish()
        };
        let (plain, danger) = (draw(false), draw(true));
        assert!(fill_under(&danger, "Delete").contains(&th.err), "the danger button is the error colour in {}", id.name());
        assert!(!fill_under(&plain, "Delete").contains(&th.err), "an ordinary confirm is not");
        assert!(fill_under(&plain, "Delete").contains(&th.accent), "an ordinary confirm keeps the accent in {}", id.name());
        assert!(!fill_under(&danger, "Delete").contains(&th.accent), "the danger button is not the accent");
        assert!(!fill_under(&danger, "Cancel").contains(&th.err), "Cancel stays plain");
    }
}

#[test]
fn slider_and_stepper_buttons_grow_with_the_text_on_a_phone() {
    use crate::formrows::{FormRow, FormRows};
    let mut heights = Vec::new();
    for s in SCALES {
        let mut f = FormRows::new(500);
        f.set_rows(vec![FormRow::slider("vol", "Volume", 0.0, 100.0, 5.0, 40.0).with_unit("%"), FormRow::stepper("sleep", "Sleep after", 1, 30, 5, 10).with_unit("min")]);
        let d = record(360.0, 2400.0, true, s, &mut |c, th, m, r| {
            f.draw(c, th, m, r);
        });
        let m = Metrics::new(360.0, 2400.0, 1.0, s, true);
        assert_rows_fit(&d, &m, "FormRows 360");
        let small: Vec<f32> = hits(&d).into_iter().filter(|(_, h)| h.role == Role::Button).map(|(r, _)| r.h).collect();
        assert!(!small.is_empty(), "the stepper has buttons");
        assert!(small.iter().all(|h| *h + 0.5 >= m.size(TypeRole::Label)), "the buttons are as high as their text at {s}x: {small:?}");
        heights.push(small[0]);
    }
    assert!(heights[2] > heights[0], "the minus and plus buttons grow with the text: {heights:?}");
}

#[test]
fn a_row_of_badges_wraps_before_one_that_would_leave_the_pane() {
    each("badges", &mut |w, h, t, s| {
        let d = record(w, h, t, s, &mut |c, th, m, r| {
            let (mut x, mut y, gap) = (r.x, r.y, m.gap(crate::tokens::Space::Md));
            for (text, tone) in [("Neutral", crate::cards::Tone::Neutral), ("Info", crate::cards::Tone::Accent), ("Good", crate::cards::Tone::Ok), ("Warning", crate::cards::Tone::Warn), ("Error", crate::cards::Tone::Err)] {
                if x > r.x && x + crate::cards::badge_width(c, m, text) > r.right() {
                    x = r.x;
                    y += m.size(TypeRole::Small) * 3.0;
                }
                let b = crate::cards::badge(c, th, m, (x, y), r.w, text, tone);
                assert!(b.right() <= r.right() + 0.5, "the {text} badge leaves the pane at {w} text {s}");
                x += b.w + gap;
            }
        });
        (d, Metrics::new(w, h, 1.0, s, t))
    });
}

/// KI-1075: the ink of a link and of a stat value is a colour of the theme; on every ground a card, a panel or a chosen row can have it
/// is at least 4.5 to 1 in all three looks (by calculation; the picture measure of the audit read lower, which is looked at again).
#[test]
fn links_and_stat_values_keep_4_5_to_1_on_every_card_ground_in_all_looks() {
    use crate::cards::{tone_color, Tone};
    for id in crate::theme::ALL {
        let th = id.theme();
        for tone in [Tone::Neutral, Tone::Accent, Tone::Ok, Tone::Warn, Tone::Err] {
            for (ground, name) in [(th.card, "card"), (th.panel, "panel"), (th.card_sel, "chosen row"), (th.well, "well"), (th.field, "field")] {
                let r = iyakki_uikit::access::contrast_ratio(tone_color(th, tone), ground);
                assert!(r >= 4.5, "{tone:?} ink on the {name} is {r:.2} to 1 in {}", id.name());
            }
        }
    }
}

#[test]
fn the_shared_widgets_grow_with_the_text() {
    each("widgets", &mut |w, h, t, s| {
        let d = record(w, h, t, s, &mut |c, th, m, r| {
            crate::widgets::button(c, th, m, Rect::new(r.x, r.y, 300.0, m.control_h()), "Pause", 1, false);
            crate::widgets::field(c, th, m, Rect::new(r.x, r.y + 200.0, 200.0, m.control_h()), "Search", "", false, 2);
            crate::widgets::row(c, th, m, Rect::new(r.x, r.y + 400.0, 200.0, m.control_h()), "Row", false, 3);
        });
        (d, Metrics::new(w, h, 1.0, s, t))
    });
}
