//! F-SDK-1260 (KI-1490): a dialog is modal for the whole app. Drawn from inside a nested, clipped and offset pane (as Settings draws a page next to its
//! tree), the scrim and the panel still cover the whole surface of the app: the sidebar, the header row and the corners, in every Material flavour,
//! for a form and for a question, on pixels and in a recorded list.

use crate::canvas::Canvas;
use crate::geom::Rect;
use crate::look::Look;
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::raster::RasterCanvas;
use crate::scrollarea::OffsetCanvas;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::skins::{self, MATERIAL_FLAVOURS};
use crate::tokens::Tokens;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const W: u32 = 1280;
const H: u32 = 800;
/// The sidebar of the test app and the header row of its page, in pixels.
const SIDE: f32 = 320.0;
const HEAD: f32 = 90.0;

type Draw = fn(&mut dyn Canvas, &Look, &Metrics, Rect);

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn metrics(look: &Look) -> Metrics {
    Metrics::new(W as f32, H as f32, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

/// The app: a sidebar, a header row, and the page body drawn in a clipped, offset pane, which draws the dialog over its own whole size.
fn app(c: &mut dyn Canvas, look: &Look, m: &Metrics, open: Option<Draw>) {
    let (w, h) = c.size();
    c.rect(Rect::new(0.0, 0.0, w, h), look.theme.bg_top);
    c.rect(Rect::new(0.0, 0.0, SIDE, h), look.theme.card_hover);
    c.rect(Rect::new(SIDE, 0.0, w - SIDE, HEAD), look.theme.card);
    let body = Rect::new(SIDE, HEAD, w - SIDE, h - HEAD);
    c.clipped(body, &mut |cc| {
        let mut sub = OffsetCanvas { inner: cc, dx: body.x, dy: body.y, w: body.w, h: body.h };
        if let Some(f) = open {
            f(&mut sub, look, m, Rect::new(0.0, 0.0, body.w, body.h));
        }
    });
}

fn form(c: &mut dyn Canvas, look: &Look, m: &Metrics, a: Rect) {
    ModalForm::new(90, "Matrix account").text("Name for this account", "Home", "for example Home").draw(c, &look.theme, m, a)
}

fn ask(c: &mut dyn Canvas, look: &Look, m: &Metrics, a: Rect) {
    Dialog::ask(40, "Delete the share?", "Other computers lose it at once.", "Delete", true).draw(c, &look.theme, m, a)
}

fn shot(look: &Look, what: Option<Draw>) -> Gfx {
    let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: "surface-test".into(), theme: look.theme }).expect("a theme slot is free");
    iyakki_uikit::theme::set_custom(Some(leaked));
    let mut g = Gfx::new(W, H);
    {
        let m = metrics(look);
        let mut rc = RasterCanvas::new(&mut g, R::new(0.0, 0.0, W as f32, H as f32), 1.0);
        app(&mut rc, look, &m, what);
        rc.finish_frame();
    }
    iyakki_uikit::theme::set_custom(None);
    g
}

fn lum(g: &Gfx, x: u32, y: u32) -> i32 {
    let i = ((y * g.width() + x) * 4) as usize;
    i32::from(g.rgba()[i]) + i32::from(g.rgba()[i + 1]) + i32::from(g.rgba()[i + 2])
}

#[test]
fn a_dialog_from_a_nested_pane_dims_the_sidebar_the_header_row_and_every_corner() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        let bare = shot(&look, None);
        for (name, f) in [("form", form as Draw), ("ask", ask as Draw)] {
            let with = shot(&look, Some(f));
            // the four corners, the sidebar (centre left), the header row of the page and the strip above the sidebar
            for (x, y) in [(5, 5), (W - 5, 5), (5, H - 5), (W - 5, H - 5), (SIDE as u32 / 2, H / 2), (SIDE as u32 + 200, HEAD as u32 / 2), (SIDE as u32 / 2, 20)] {
                let (a, b) = (lum(&bare, x, y), lum(&with, x, y));
                assert!(b < a - 12, "{key} {name}: ({x},{y}) is {b} with the dialog and {a} without: the scrim does not reach it");
            }
        }
    }
}

#[test]
fn a_recorded_list_draws_the_dialog_last_outside_every_clip() {
    let look = flavour("material-light");
    let m = metrics(&look);
    let mut c = crate::list::ListCanvas::new(W as f32, H as f32);
    app(&mut c, &look, &m, Some(form));
    let ops = c.finish().ops;
    let last_pop = ops.iter().position(|o| matches!(o, crate::list::Op::PopClip)).expect("the page had a clip");
    assert!(
        ops[last_pop..].iter().any(|o| matches!(o, crate::list::Op::Rect(r, _) if r.x < 1.0 && r.y < 1.0 && r.w >= W as f32 - 1.0 && r.h >= H as f32 - 1.0)),
        "no whole-surface scrim after the clips"
    );
}

#[test]
fn a_dialog_given_a_part_of_the_canvas_stays_in_it() {
    let look = flavour("material-light");
    let m = metrics(&look);
    let mut c = crate::list::ListCanvas::new(W as f32, H as f32);
    form(&mut c, &look, &m, Rect::new(SIDE, 0.0, W as f32 - SIDE, H as f32));
    let ops = c.finish().ops;
    assert!(!ops.iter().any(|o| matches!(o, crate::list::Op::Rect(r, _) if r.x < 1.0 && r.w >= W as f32 - 1.0)), "a dialog given a part of the canvas covered all of it");
}
