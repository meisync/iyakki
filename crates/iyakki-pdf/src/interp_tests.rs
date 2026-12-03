use super::*;
use crate::obj::parse_value;
use crate::tests_support::*;

/// Records what the interpreter tells a sink.
#[derive(Default)]
struct Rec {
    /// path, even-odd, fill colour, fill alpha
    fills: Vec<(Vec<Seg>, bool, [f32; 3], f32)>,
    /// path, stroke colour, line width, stroke alpha
    strokes: Vec<(Vec<Seg>, [f32; 3], f64, f32)>,
    clips: Vec<Vec<Seg>>,
    /// text, device matrix, advance in em
    glyphs: Vec<(String, [f64; 6], f64)>,
    breaks: usize,
    saves: usize,
    restores: usize,
    /// inline image width and raw bytes
    images: Vec<(i64, Vec<u8>)>,
}

impl Sink for Rec {
    fn save(&mut self) {
        self.saves += 1;
    }
    fn restore(&mut self) {
        self.restores += 1;
    }
    fn fill(&mut self, path: &[Seg], even_odd: bool, gs: &GState) {
        self.fills.push((path.to_vec(), even_odd, gs.fill, gs.fill_alpha));
    }
    fn stroke(&mut self, path: &[Seg], gs: &GState) {
        self.strokes.push((path.to_vec(), gs.stroke, gs.line_width, gs.stroke_alpha));
    }
    fn clip(&mut self, path: &[Seg], _even_odd: bool) {
        self.clips.push(path.to_vec());
    }
    fn glyph(&mut self, g: &Glyph, _gs: &GState) {
        self.glyphs.push((g.text.to_string(), g.trm.0, g.advance));
    }
    fn text_break(&mut self) {
        self.breaks += 1;
    }
    fn image(&mut self, _f: &File, src: ImageSrc, _res: &Dict, _gs: &GState) {
        if let ImageSrc::Inline(d, data) = src {
            self.images.push((d.get("Width").and_then(|w| w.int()).unwrap_or(-1), data.to_vec()));
        }
    }
}

fn dict(s: &str) -> Dict {
    parse_value(s.as_bytes(), 0).and_then(|o| o.dict().map(|d| (**d).clone())).expect("a dictionary")
}

/// Run `content` with resources `res` over `f`; returns what the sink saw and the interpreter's report.
fn run_on(f: &File, content: &str, res: &str) -> (Rec, Report) {
    let res = dict(res);
    let mut it = Interp::new(f);
    let mut rec = Rec::default();
    it.run(content.as_bytes(), &res, GState::new(Matrix::ID), &mut rec, 0);
    (rec, it.rep)
}

fn run(content: &str, res: &str) -> (Rec, Report) {
    let f = File::open(simple(&["BT ET"])).unwrap();
    run_on(&f, content, res)
}

const F1: &str = "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_rectangle_fill_is_the_closed_four_corner_path() {
    let (rec, _) = run("0 0 10 20 re f", "<< >>");
    assert_eq!(rec.fills.len(), 1);
    assert_eq!(rec.fills[0].0, vec![Seg::Move(0.0, 0.0), Seg::Line(10.0, 0.0), Seg::Line(10.0, 20.0), Seg::Line(0.0, 20.0), Seg::Close]);
    assert!(!rec.fills[0].1);
}

#[test]
fn f_star_asks_for_the_even_odd_rule() {
    let (rec, _) = run("0 0 1 1 re f*", "<< >>");
    assert_eq!(rec.fills.len(), 1);
    assert!(rec.fills[0].1);
}

#[test]
fn cm_maps_the_path_through_the_new_matrix() {
    let (rec, _) = run("2 0 0 2 10 20 cm 0 0 m 5 5 l S", "<< >>");
    assert_eq!(rec.strokes.len(), 1);
    assert_eq!(rec.strokes[0].0, vec![Seg::Move(10.0, 20.0), Seg::Line(20.0, 30.0)]);
}

#[test]
fn n_discards_the_path_so_the_next_fill_has_only_its_own_segments() {
    let (rec, _) = run("0 0 m 1 1 l n 0 0 m 2 2 l f", "<< >>");
    assert_eq!(rec.fills.len(), 1);
    assert_eq!(rec.fills[0].0, vec![Seg::Move(0.0, 0.0), Seg::Line(2.0, 2.0)]);
}

#[test]
fn s_closes_the_subpath_before_stroking() {
    let (rec, _) = run("0 0 m 1 0 l 1 1 l s", "<< >>");
    assert_eq!(rec.strokes.len(), 1);
    assert_eq!(rec.strokes[0].0, vec![Seg::Move(0.0, 0.0), Seg::Line(1.0, 0.0), Seg::Line(1.0, 1.0), Seg::Close]);
}

#[test]
fn w_sets_a_clip_applied_at_the_next_painting_operator() {
    let (rec, _) = run("0 0 5 5 re W n", "<< >>");
    assert!(rec.fills.is_empty());
    assert_eq!(rec.clips.len(), 1);
    assert_eq!(rec.clips[0].len(), 5);
}

#[test]
fn q_and_big_q_restore_the_colour_set_inside_them() {
    let (rec, _) = run("1 0 0 rg q 0 0 1 rg 0 0 1 1 re f Q 0 0 1 1 re f", "<< >>");
    assert_eq!(rec.fills.len(), 2);
    assert_eq!(rec.fills[0].2, [0.0, 0.0, 1.0]);
    assert_eq!(rec.fills[1].2, [1.0, 0.0, 0.0]);
    assert_eq!((rec.saves, rec.restores), (1, 1));
}

#[test]
fn gray_and_cmyk_operators_give_the_expected_rgb() {
    // CMYK black (k = 1) is black; a grey of 0.5 is mid grey
    let (rec, _) = run("0.5 g 0 0 1 1 re f 0 0 0 1 k 0 0 1 1 re f", "<< >>");
    assert_eq!(rec.fills[0].2, [0.5, 0.5, 0.5]);
    assert_eq!(rec.fills[1].2, [0.0, 0.0, 0.0]);
}

#[test]
fn big_q_without_a_matching_q_changes_nothing() {
    let (rec, _) = run("Q Q 0 0 1 1 re f", "<< >>");
    assert_eq!(rec.fills.len(), 1);
    assert_eq!(rec.restores, 0);
}

#[test]
fn a_glyph_sits_at_the_text_position_with_the_font_size() {
    let (rec, _) = run("BT /F1 10 Tf 15 25 Td (A) Tj ET", F1);
    assert_eq!(rec.glyphs.len(), 1);
    assert_eq!(rec.glyphs[0].0, "A");
    assert_eq!(rec.glyphs[0].1, [10.0, 0.0, 0.0, 10.0, 15.0, 25.0]);
}

#[test]
fn the_pen_advances_by_the_glyph_width() {
    // Helvetica A is 667 units wide: 6.67 points at 10 pt
    let (rec, _) = run("BT /F1 10 Tf 0 0 Td (AB) Tj ET", F1);
    assert_eq!(rec.glyphs.len(), 2);
    assert!(close(rec.glyphs[1].1[4], 6.67), "{:?}", rec.glyphs[1].1);
    assert!(close(rec.glyphs[0].2, 0.667));
}

#[test]
fn a_kern_in_a_tj_array_moves_the_pen_by_thousandths_of_the_size() {
    // -1000 moves right by 10 points at 10 pt
    let (rec, _) = run("BT /F1 10 Tf 0 0 Td [(A) -1000 (B)] TJ ET", F1);
    assert_eq!(rec.glyphs.len(), 2);
    assert!(close(rec.glyphs[1].1[4], 16.67), "{:?}", rec.glyphs[1].1);
}

#[test]
fn tc_adds_character_spacing_after_each_glyph() {
    let (rec, _) = run("BT /F1 10 Tf 2 Tc 0 0 Td (AB) Tj ET", F1);
    assert!(close(rec.glyphs[1].1[4], 8.67), "{:?}", rec.glyphs[1].1);
}

#[test]
fn text_without_a_font_draws_nothing() {
    let (rec, _) = run("BT (A) Tj ET", "<< >>");
    assert!(rec.glyphs.is_empty());
}

#[test]
fn td_tm_and_t_star_move_the_line_and_each_is_a_break() {
    // TL 12 makes T* move down 12; Tm sets the origin to (5, 6); the Tj then starts at (5, -6)
    let (rec, _) = run("BT /F1 10 Tf 1 0 0 1 5 6 Tm 12 TL T* (A) Tj ET", F1);
    assert_eq!(rec.glyphs.len(), 1);
    assert!(close(rec.glyphs[0].1[4], 5.0) && close(rec.glyphs[0].1[5], -6.0), "{:?}", rec.glyphs[0].1);
    // BT, Tm, T*, ET
    assert_eq!(rec.breaks, 4);
}

#[test]
fn each_text_line_operator_starts_a_new_break() {
    // BT, Td, Td, ET
    let (rec, _) = run("BT /F1 10 Tf 0 0 Td (A) Tj 0 -12 Td (B) Tj ET", F1);
    assert_eq!(rec.breaks, 4);
}

#[test]
fn a_form_is_drawn_inside_its_bounding_box_clip() {
    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()),
        (8, stream("/Type /XObject /Subtype /Form /BBox [0 0 10 10]", b"0 0 1 1 re f")),
    ];
    let f = File::open(assemble(&objs, 1, "")).unwrap();
    let (rec, _) = run_on(&f, "/X1 Do", "<< /XObject << /X1 8 0 R >> >>");
    // the bounding box is clipped, the form's own rectangle is filled, and the form is bracketed by save and restore
    assert_eq!(rec.clips.len(), 1);
    assert_eq!(rec.fills.len(), 1);
    assert_eq!(rec.fills[0].0, vec![Seg::Move(0.0, 0.0), Seg::Line(1.0, 0.0), Seg::Line(1.0, 1.0), Seg::Line(0.0, 1.0), Seg::Close]);
    assert_eq!((rec.saves, rec.restores), (1, 1));
}

#[test]
fn a_form_that_calls_itself_is_stopped_and_reported() {
    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()),
        (8, stream("/Type /XObject /Subtype /Form /BBox [0 0 10 10]", b"/X1 Do")),
    ];
    let f = File::open(assemble(&objs, 1, "")).unwrap();
    let (_, rep) = run_on(&f, "/X1 Do", "<< /XObject << /X1 8 0 R >> >>");
    assert!(rep.unsupported.contains("forms nested too deeply"));
}

#[test]
fn an_inline_image_passes_its_dictionary_and_bytes_to_the_sink() {
    let (rec, _) = run("BI /W 1 /H 1 /BPC 8 /CS /G ID \u{0}\u{0} EI", "<< >>");
    assert_eq!(rec.images.len(), 1);
    assert_eq!(rec.images[0].0, 1);
    assert_eq!(rec.images[0].1[0], 0);
}

#[test]
fn an_extgstate_sets_alpha_and_line_width_and_notes_soft_masks() {
    let res = "<< /ExtGState << /GS1 << /CA 0.5 /ca 0.25 /LW 3 /SMask << /S /Luminosity >> >> >> >>";
    let (rec, rep) = run("/GS1 gs 0 0 1 1 re S 0 0 1 1 re f", res);
    assert_eq!(rec.strokes[0].2, 3.0);
    assert_eq!(rec.strokes[0].3, 0.5);
    assert_eq!(rec.fills[0].3, 0.25);
    assert!(rep.unsupported.contains("soft masks (transparency)"));
}

#[test]
fn a_pattern_fill_is_drawn_grey_and_reported() {
    let (rec, rep) = run("/P1 scn 0 0 1 1 re f", "<< >>");
    assert_eq!(rec.fills[0].2, [0.6, 0.6, 0.6]);
    assert!(rep.unsupported.contains("pattern fills (drawn grey)"));
}
