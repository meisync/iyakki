//! KI-9982: the page of the in-house browser was laid out with `approx_measure` (a fixed 0.55 of the size for every letter) but drawn by the
//! pixel canvas with the real font, so a run was placed and boxed (Find) at the wrong width. The page is now laid out with `font_measure`
//! (the table of the real font's advances). This test states that the layout width of a word is the width the canvas draws, and keeps the
//! old estimate's error on record. The page-level checks are in `iyakki-core-browser/tests/layout_matches_drawing.rs`.

use crate::canvas::{Canvas, TextStyle};
use crate::fontmetrics::font_measure;
use crate::list::approx_measure;
use crate::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

#[test]
fn the_page_layout_width_of_a_word_is_the_width_the_pixel_canvas_draws() {
    let mut g = Gfx::new(200, 40);
    let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 200.0, h: 40.0 }, 1.0);
    let (mut worst, mut worst_old) = (0.0f32, 0.0f32);
    for w in ["domain", "is", "documentation", "examples", "Without", "illinois", "WWWW"] {
        let r = c.measure(15.0, w, TextStyle::Regular);
        worst = worst.max(((font_measure(15.0, w, TextStyle::Regular) - r) / r).abs());
        worst_old = worst_old.max(((approx_measure(15.0, w, TextStyle::Regular) - r) / r).abs());
    }
    assert!(worst <= 0.10, "layout and drawing differ by {:.0}%", worst * 100.0);
    assert!(worst_old > 0.10, "the old fixed estimate was off by more than 10% (it is why the page used the table)");
}
