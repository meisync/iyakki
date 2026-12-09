//! A thin border line around every dialog box (owner request 2026-12-08): a stroke op in the theme's border colour that follows the corners, in the
//! light, dark and high-contrast looks, thicker in high contrast, drawn inside the box, and part of the open and close motion.
use crate::canvas::Canvas;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::tokens::Tokens;
use iyakki_uikit::theme::{ThemeId, DARK, HIGH_CONTRAST, LIGHT};
use crate::geom::Color;

const SIZES: [(f32, f32); 3] = [(1280.0, 800.0), (800.0, 480.0), (360.0, 640.0)];

fn looks() -> Vec<(ThemeId, Look)> {
    [(ThemeId::Dark, DARK), (ThemeId::Light, LIGHT), (ThemeId::HighContrast, HIGH_CONTRAST)]
        .into_iter()
        .map(|(id, th)| {
            let mut l = Look::default();
            l.theme = th;
            (id, l)
        })
        .collect()
}

fn metrics(look: &Look, w: f32, h: f32) -> Metrics {
    Metrics::new(w, h, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

fn form() -> ModalForm {
    ModalForm::new(90, "Rename").text("Name", "Docs", "")
}

fn ask() -> Dialog {
    Dialog::ask(40, "Delete the share?", "Other computers lose it at once.", "Delete", true)
}

fn frame(look: &Look, w: f32, h: f32, draw: &dyn Fn(&mut dyn Canvas, &Look, &Metrics, Rect)) -> DisplayList {
    let m = metrics(look, w, h);
    let mut c = ListCanvas::new(w, h);
    draw(&mut c, look, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

/// The strokes in the border colour that are big enough to be the box of a dialog (not a field or a button).
fn box_strokes(d: &DisplayList, border: Color) -> Vec<(Rect, f32, f32)> {
    d.ops.iter().filter_map(|o| if let Op::Outline(r, rad, wd, c) = o { (*c == border && r.w > 200.0 && r.h > 100.0).then_some((*r, *rad, *wd)) } else { None }).collect()
}

fn check(d: &DisplayList, id: ThemeId, th_border: Color, w: f32, h: f32, what: &str) {
    let s = box_strokes(d, th_border);
    assert_eq!(s.len(), 1, "{what} {id:?} {w}x{h}: one border line around the box, got {s:?}");
    let (r, rad, wd) = s[0];
    assert!(rad > 0.0, "{what} {id:?}: it follows the rounded corners");
    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w && r.bottom() <= h, "{what}: inside the screen");
    if id == ThemeId::HighContrast {
        assert!(wd >= 2.0, "{what}: high contrast draws it thick, got {wd}");
    } else {
        assert!(wd > 0.0 && wd <= 1.0, "{what} {id:?}: a thin line, got {wd}");
    }
    // nothing inside moves: every control is inside the box
    for o in &d.ops {
        if let Op::Hit(hr, _) = o.clone() {
            if hr.w >= w {
                continue;
            }
            let hr = &hr;
            assert!(hr.x >= r.x - 0.5 && hr.right() <= r.right() + 0.5, "{what}: control {hr:?} inside {r:?}");
        }
    }
}

#[test]
fn a_form_has_a_border_line_in_the_border_colour_in_every_look_at_three_sizes() {
    for (id, look) in looks() {
        for (w, h) in SIZES {
            let d = frame(&look, w, h, &|c, l, m, a| form().draw(c, &l.theme, m, a));
            check(&d, id, look.theme.border, w, h, "form");
        }
    }
}

#[test]
fn a_question_has_a_border_line_in_every_look_at_three_sizes() {
    for (id, look) in looks() {
        for (w, h) in SIZES {
            let d = frame(&look, w, h, &|c, l, m, a| ask().draw(c, &l.theme, m, a));
            check(&d, id, look.theme.border, w, h, "question");
        }
    }
}

#[test]
fn the_border_is_drawn_inside_the_box_so_the_box_and_its_controls_do_not_move() {
    let look = Look::default();
    let d = frame(&look, 800.0, 480.0, &|c, l, m, a| ask().draw(c, &l.theme, m, a));
    let s = box_strokes(&d, look.theme.border);
    let fill = d.ops.iter().filter_map(|o| if let Op::RoundRect(r, ..) = o { Some(*r) } else { None }).find(|r| r.w > 200.0 && r.h > 100.0 && *r == s[0].0);
    assert!(fill.is_some(), "the stroke has the very rectangle of the panel fill, so it is inside the box: {s:?}");
}

#[test]
fn the_border_goes_with_the_surface_through_the_open_motion() {
    let look = Look::default();
    let m = metrics(&look, 800.0, 480.0);
    let f = form();
    f.tick(1000);
    f.tick(1100);
    let mut c = ListCanvas::new(800.0, 480.0);
    f.draw(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    let d = c.finish();
    let (mut inside, mut depth, mut found) = (false, 0, false);
    for o in &d.ops {
        match o {
            Op::PushLayer(_) => {
                depth += 1;
                inside = true;
            }
            Op::PopLayer => {
                depth -= 1;
                inside = depth > 0;
            }
            Op::Outline(r, _, _, c) if inside && *c == look.theme.border && r.w > 100.0 => found = true,
            _ => {}
        }
    }
    assert!(found, "the stroke is inside the fading layer with the panel");
}
