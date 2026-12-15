//! KI-9982: the page is laid out in the core and drawn by the pixel canvas with the real font. The layout must use the width the canvas draws,
//! else gaps are uneven, a wide word runs into the next and the Find box covers part of a word. Each check here compares the page frame
//! (what the shell draws) with the width `RasterCanvas` measures for the same text.

use iyakki_core_api::browsersession::{FindState, PageDefaults, Palette};
use iyakki_core_browser::page::{find_all, frame, layout, FrameIn};
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const HTML: &str = "<p>domain is illinois WWWW documentation examples Without</p><p><b>Bold words domain</b> <code>mono code</code></p>";
const WORDS: [&str; 7] = ["domain", "is", "illinois", "WWWW", "documentation", "examples", "Without"];

fn drawn(size: f32, s: &str, style: TextStyle) -> f32 {
    let mut g = Gfx::new(200, 40);
    let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 200.0, h: 40.0 }, 1.0);
    c.measure(size, s, style)
}

fn page_list(find: &str) -> DisplayList {
    let doc = iyakki_web::doc::from_html(HTML);
    let d = PageDefaults::default();
    let l = layout(&doc, 600.0, 1.0, &d);
    let matches = find_all(&l, find);
    let f = FindState { query: find.into(), matches: matches.len(), current: usize::from(!matches.is_empty()) };
    let s = frame(&FrameIn { layout: &l, width: 600.0, height: 400.0, palette: Palette::default(), scroll: 0.0, find: &f, matches: &matches, banner: None, link_count: 0, defaults: d, text_scale: 1.0 });
    DisplayList::parse(&s).unwrap()
}

fn text_ops(l: &DisplayList) -> Vec<(f32, f32, TextStyle, String)> {
    l.ops.iter().filter_map(|o| if let Op::Text { x, size, style, text, .. } = o { Some((*x, *size, *style, text.clone())) } else { None }).collect()
}

#[test]
fn the_layout_width_of_a_word_is_the_width_the_pixel_canvas_draws() {
    let l = page_list("");
    let t = text_ops(&l);
    for w in WORDS {
        let (x, size, style, _) = t.iter().find(|(_, _, _, s)| s == w).unwrap().clone();
        let i = t.iter().position(|(_, _, _, s)| s == w).unwrap();
        // the gap to the next word on the line is the word as drawn plus one drawn space
        if let Some((nx, _, _, next)) = t.get(i + 1) {
            if *nx > x && WORDS.contains(&next.as_str()) {
                let want = drawn(size, w, style) + drawn(size, " ", TextStyle::Regular);
                let got = nx - x;
                assert!(((got - want) / want).abs() <= 0.10, "{w}: laid out {got:.1} apart, drawn {want:.1}");
            }
        }
    }
}

#[test]
fn the_find_box_equals_the_drawn_word_rectangle() {
    let l = page_list("domain");
    let t = text_ops(&l);
    let (x, size, style, _) = t.iter().find(|(_, _, _, s)| s == "domain").unwrap().clone();
    let w = drawn(size, "domain", style);
    let mark = l.ops.iter().find_map(|o| if let Op::Rect(r, c) = o { (c[0] == 255 && c[1] == 224).then_some(*r) } else { None }).expect("a find box");
    assert!((mark.x - (x - 1.0)).abs() < 0.01, "the box starts at the word");
    assert!(((mark.w - 2.0) - w).abs() <= w * 0.03, "the find box is {:.1} wide, the word is drawn {:.1} wide", mark.w - 2.0, w);
}
