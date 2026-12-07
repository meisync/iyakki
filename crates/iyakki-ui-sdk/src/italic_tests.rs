//! F-SDK-7802: `TextStyle::Italic` on the canvas contract: the list wire (old lists still read, an unknown word is read as Regular), the pixel
//! canvas (the regular face, leaning), and the rich text (emphasis is Italic).
use crate::canvas::{Canvas, TextStyle};
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

fn list_with(style: TextStyle) -> DisplayList {
    let mut c = ListCanvas::new(200.0, 40.0);
    c.text(4.0, 4.0, 16.0, [255, 255, 255, 255], "Slanted words", style);
    c.finish()
}

#[test]
fn an_italic_run_goes_over_the_wire_and_comes_back_as_italic() {
    let l = list_with(TextStyle::Italic);
    let wire = l.to_text();
    assert!(wire.contains(" italic "), "the wire names the style: {wire}");
    let back = DisplayList::parse(&wire).expect("a list with an italic run reads");
    assert_eq!(back, l);
    assert!(back.ops.iter().any(|o| matches!(o, Op::Text { style: TextStyle::Italic, .. })));
}

#[test]
fn a_list_written_before_italic_still_reads_and_a_style_this_reader_does_not_know_is_drawn_regular() {
    // the three words of version 1 read as before
    for (word, style) in [("regular", TextStyle::Regular), ("bold", TextStyle::Bold), ("mono", TextStyle::Mono)] {
        let old = format!("{} 1 100 20\ntext 1 2 12 ffffffff {word} Hi\n", crate::list::MAGIC);
        let l = DisplayList::parse(&old).unwrap_or_else(|e| panic!("{word}: {e}"));
        assert!(l.ops.iter().any(|o| matches!(o, Op::Text { style: s, .. } if *s == style)), "{word}");
    }
    // a word from a newer writer is not an error: normal text
    let newer = format!("{} 1 100 20\ntext 1 2 12 ffffffff oblique-semibold Hi\n", crate::list::MAGIC);
    let l = DisplayList::parse(&newer).expect("an unknown style is read, not refused");
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { style: TextStyle::Regular, text, .. } if text == "Hi")));
}

fn draw_on_pixels(style: TextStyle) -> Vec<u8> {
    let mut g = Gfx::new(240, 60);
    {
        let mut rc = RasterCanvas::new(&mut g, R::new(0.0, 0.0, 240.0, 60.0), 1.0);
        rc.rect(Rect::new(0.0, 0.0, 240.0, 60.0), [0, 0, 0, 255]);
        rc.text(6.0, 6.0, 28.0, [255, 255, 255, 255], "Hill|", style);
        rc.finish_frame();
    }
    g.rgba().to_vec()
}

#[test]
fn italic_pixels_differ_from_regular_pixels_lean_right_and_keep_the_advance() {
    let (reg, ita) = (draw_on_pixels(TextStyle::Regular), draw_on_pixels(TextStyle::Italic));
    assert_ne!(reg, ita, "italic must not draw as regular");
    // the top of the letters is pushed right of the bottom: compare the ink's mean column on the top and the bottom thirds
    let mean_col = |px: &[u8], y0: u32, y1: u32| {
        let (mut sum, mut n) = (0u64, 0u64);
        for y in y0..y1 {
            for x in 0..240u32 {
                let a = u64::from(px[((y * 240 + x) * 4) as usize]);
                sum += a * u64::from(x);
                n += a;
            }
        }
        sum as f64 / n.max(1) as f64
    };
    let lean = |px: &[u8]| mean_col(px, 8, 20) - mean_col(px, 26, 38);
    assert!(lean(&ita) > lean(&reg) + 1.0, "regular leans {:.2}, italic leans {:.2}", lean(&reg), lean(&ita));
    let mut g = Gfx::new(240, 60);
    let mut rc = RasterCanvas::new(&mut g, R::new(0.0, 0.0, 240.0, 60.0), 1.0);
    assert_eq!(rc.measure(20.0, "Hill|", TextStyle::Italic), rc.measure(20.0, "Hill|", TextStyle::Regular));
}

#[test]
fn rich_text_emphasis_is_drawn_in_the_italic_style_and_bold_and_code_keep_theirs() {
    use crate::richtext::RichText;
    let l = crate::widgetcheck_tests::record(600.0, 400.0, false, 1.0, &mut |c, th, m, r| {
        let mut t = RichText::new(900);
        t.set_text("plain *lean* _tilt_ **firm** `code`");
        t.draw(c, th, m, r);
    });
    let style_of = |w: &str| l.ops.iter().find_map(|o| if let Op::Text { text, style, .. } = o { (text == w).then_some(*style) } else { None }).unwrap_or_else(|| panic!("{w} not drawn"));
    assert_eq!(style_of("lean"), TextStyle::Italic);
    assert_eq!(style_of("tilt"), TextStyle::Italic);
    assert_eq!(style_of("firm"), TextStyle::Bold);
    assert_eq!(style_of("code"), TextStyle::Mono);
    assert_eq!(style_of("plain"), TextStyle::Regular);
}
