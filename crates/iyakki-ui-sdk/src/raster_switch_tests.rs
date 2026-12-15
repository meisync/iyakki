//! KI-10603: a switch answers at the release of a short press, so a swipe that starts on it scrolls the page; the other controls answer at the press.
use crate::canvas::{Canvas, Hit, Role};
use crate::geom::Rect;
use crate::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

#[test]
fn a_switch_hit_answers_at_the_release_and_a_button_at_the_press() {
    let mut g = Gfx::new(200, 100);
    {
        let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }, 1.0);
        c.hit(Rect::new(0.0, 0.0, 100.0, 40.0), Hit::new(1, "Tabular figures", Role::Switch));
        c.hit(Rect::new(0.0, 50.0, 100.0, 40.0), Hit::new(2, "Save", Role::Button));
    }
    let sw = g.hits.iter().find(|h| h.label == "Tabular figures").expect("the switch");
    let bt = g.hits.iter().find(|h| h.label == "Save").expect("the button");
    assert!(sw.release, "a switch must wait for the release");
    assert!(!bt.release, "a button answers at the press as before");
}

#[test]
fn a_hit_that_asks_for_the_release_gets_it_whatever_its_role() {
    let mut g = Gfx::new(200, 100);
    {
        let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }, 1.0);
        c.hit(Rect::new(0.0, 0.0, 100.0, 40.0), Hit::new(1, "12/24 hour", Role::Button).on_release());
        c.hit(Rect::new(0.0, 50.0, 100.0, 40.0), Hit::new(2, "Open", Role::Button));
    }
    assert!(g.hits.iter().find(|h| h.label == "12/24 hour").expect("row").release);
    assert!(!g.hits.iter().find(|h| h.label == "Open").expect("row").release);
}
