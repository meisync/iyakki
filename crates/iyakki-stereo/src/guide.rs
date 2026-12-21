//! The guided part of a calibration (F-STEREO-03 wizard, F-STEREO-12): a printable board with its instructions, and a [`Guide`] that
//! watches live pairs of eyes, says WHY a frame is refused or what to change ("move closer", "tilt more", "hold still", "board not in both
//! eyes"), and says when a frame is worth taking: the whole board in both eyes, still, and a pose that is new enough. Pure maths over
//! pictures; the camera, the card and the saving are the core's (the guide never opens a camera).
use crate::calib::{find_board_auto, find_corners_checked, AutoError, BoardSpec, FindError, Pt};
use crate::Image;

/// Paper sizes of the printable board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A4,
    Letter,
}

impl Paper {
    /// Width and height in millimetres, upright.
    pub fn mm(self) -> (f64, f64) {
        match self {
            Paper::A4 => (210.0, 297.0),
            Paper::Letter => (215.9, 279.4),
        }
    }
}

/// The default board: 7 x 10 squares (6 x 9 inner corners), 25 mm squares, on A4.
pub fn default_board() -> BoardSpec {
    BoardSpec { cols: 9, rows: 6, square_m: 0.025 }
}

/// The words that go with the printed board (shown in the app and said by the chat).
pub fn print_instructions(spec: &BoardSpec, paper: Paper) -> String {
    format!(
        "Print the board file at 100 percent (turn OFF fit to page or scale to fit) on {}. Measure one square with a ruler: it must be {:.0} mm; if it is not, the printer scaled it, so print again. \
         Stick it FLAT on something rigid (a board or thick card); a bent sheet gives a wrong lens. Matt paper, even light, no glare. \
         Hold it so that the whole board, with a white margin, is inside BOTH eyes and looks about a third to half as wide as one eye: closer than a small board far away. \
         It has {} x {} squares ({} x {} inner corners), the number the calibration asks for.",
        match paper {
            Paper::A4 => "A4",
            Paper::Letter => "US Letter",
        },
        spec.square_m * 1000.0,
        (spec.cols + 1).min(spec.rows + 1),
        (spec.cols + 1).max(spec.rows + 1),
        spec.cols.min(spec.rows),
        spec.cols.max(spec.rows)
    )
}

/// The board as an SVG at true size (millimetres) on the paper, with a 100 mm scale bar and the printing note. `Err` is a sentence: a board
/// that looks the same after a half turn is refused (the two eyes could number the corners from opposite ends), and one that does not fit
/// the paper is refused with the biggest square that would.
pub fn printable_svg(spec: &BoardSpec, paper: Paper) -> Result<String, String> {
    if spec.cols < 3 || spec.rows < 3 || !(0.005..=0.1).contains(&spec.square_m) {
        return Err("a board needs at least 3 x 3 inner corners and squares of 5 to 100 mm".into());
    }
    if spec.is_ambiguous() {
        return Err(FindError::Ambiguous.sentence(spec));
    }
    let sq = spec.square_m * 1000.0;
    let (sx, sy) = (spec.cols + 1, spec.rows + 1);
    let (bw, bh) = (sx as f64 * sq, sy as f64 * sq);
    // upright, or turned a quarter when that fits better
    let (pw, ph) = paper.mm();
    let margin = 8.0;
    let note_h = 14.0;
    let (w, h) = if bw <= pw - 2.0 * margin && bh <= ph - 2.0 * margin - note_h { (pw, ph) } else { (ph, pw) };
    if bw > w - 2.0 * margin || bh > h - 2.0 * margin - note_h {
        let best = ((w - 2.0 * margin) / sx as f64).min((h - 2.0 * margin - note_h) / sy as f64).floor();
        return Err(format!("a board of {sx} x {sy} squares of {sq:.0} mm is {bw:.0} x {bh:.0} mm and does not fit the paper; use squares of {best:.0} mm or fewer"));
    }
    let (x0, y0) = ((w - bw) / 2.0, margin);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.1}mm\" height=\"{h:.1}mm\" viewBox=\"0 0 {w:.1} {h:.1}\">\n<rect width=\"{w:.1}\" height=\"{h:.1}\" fill=\"#fff\"/>\n");
    for j in 0..sy {
        for i in 0..sx {
            if (i + j) % 2 == 0 {
                s.push_str(&format!("<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{sq:.2}\" height=\"{sq:.2}\" fill=\"#000\"/>\n", x0 + i as f64 * sq, y0 + j as f64 * sq));
            }
        }
    }
    let ny = y0 + bh + 4.0;
    s.push_str(&format!("<line x1=\"{x0:.1}\" y1=\"{ny:.1}\" x2=\"{:.1}\" y2=\"{ny:.1}\" stroke=\"#000\" stroke-width=\"0.6\"/>\n", x0 + 100.0));
    s.push_str(&format!("<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"4\" font-family=\"sans-serif\">this bar must measure 100 mm; one square {sq:.0} mm. Print at 100% (no fit to page). Stick flat.</text>\n", x0, ny + 4.5));
    s.push_str(&format!("<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"3.5\" font-family=\"sans-serif\">IYAKKI stereo calibration board: {sx} x {sy} squares, {} x {} inner corners, {sq:.0} mm squares</text>\n</svg>\n", x0, ny + 8.5, spec.cols, spec.rows));
    Ok(s)
}

/// How many good pairs the guide asks for.
pub const TARGET_PAIRS: usize = 28;
/// The most pairs one session may ask for.
pub const MAX_PAIRS: usize = 60;
/// The result of an automatic calibration in words, and whether to offer "take more": the error is too high, or the pictures lack variety
/// (fewer than half of the pairs asked for were usable, or a tilt, distance or side was never covered).
pub fn result_words(rep: &crate::session::SessionReport, taken: usize) -> (String, bool) {
    let used = rep.pairs.iter().filter(|p| p.outcome == crate::session::PairOutcome::Used).count();
    let mut s = format!(
        "Baseline {:.1} mm between the lenses, focal length {:.0} px (left) and {:.0} px (right), error {:.2} px for the pair. {} {used} of {taken} pairs were used.",
        rep.baseline_mm, rep.calib.left.fx, rep.calib.right.fx, rep.rms_stereo, rep.quality
    );
    let mut more = rep.rms_stereo.max(rep.rms_left).max(rep.rms_right) >= 0.7;
    if used * 2 < TARGET_PAIRS {
        more = true;
        s.push_str(&format!(" Too few usable pairs ({used}): take more, with the whole board in both eyes."));
    }
    if more {
        s.push_str(" Take more pictures at other tilts, distances and places in the picture.");
    }
    (s, more)
}

/// A corner that moves less than this many pixels between two frames counts as held still.
const STILL_PX: f64 = 1.5;
/// The board must look at least this wide across the eye (the span of its inner corners, as a part of the eye's width or height).
const MIN_SPAN: f64 = 0.22;
const MAX_SPAN: f64 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    Far,
    Mid,
    Near,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tilt {
    Flat,
    Sideways,
    UpDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PoseKey {
    cell: (usize, usize),
    size: Size,
    tilt: Tilt,
}

/// What the guide says about one pair of live frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// Take this pair now (the caller saves both full frames, untouched).
    pub take: bool,
    /// Why the frame was refused, in a sentence (`None` when the board was found in both eyes).
    pub refused: Option<String>,
    /// What to change, in short sentences ("move closer", "tilt the board more", "hold still").
    pub hints: Vec<String>,
    /// How many pairs have been taken so far, and how many are asked for.
    pub taken: usize,
    pub target: usize,
    /// How wide the board looked in the eye that saw it (pixels; `None` when no eye found the whole board).
    pub board_px: Option<u32>,
    /// The squares across and down that were found (10 x 7), when the guide finds the board's size by itself and saw a board.
    pub grid: Option<(usize, usize)>,
}

impl Verdict {
    /// One live line: how wide the board was seen against the width it needs in this eye, or that no board was seen (owner 2026-12-19: the
    /// person walks closer by this line, without a preview).
    pub fn seen_words(&self, w: usize, h: usize) -> String {
        let need = format!("need {} to {} px in this {w} x {h} eye", w / 3, w / 2);
        // the squares found by itself ("board seen: 10 x 7 squares, 285 px wide, ...")
        let sq = self.grid.map(|(a, d)| format!("{a} x {d} squares, ")).unwrap_or_default();
        match self.board_px {
            None => format!("no board seen ({need}; a board too small, cut off, blurred or in poor light is not seen at all)"),
            Some(px) if (px as usize) < w / 3 => format!("board seen: {sq}{px} px wide, {need}: come closer"),
            Some(px) if (px as usize) > w * 85 / 100 => format!("board seen: {sq}{px} px wide, {need}: move back a little"),
            Some(px) => format!("board seen: {sq}{px} px wide, {need}: good"),
        }
    }
}

/// Watches live pairs and decides when to take one. Feed it the two eyes (already split, turned and ordered) of each frame, in time order.
pub struct Guide {
    spec: BoardSpec,
    /// The size of the board is found in every frame (`spec` then holds the last one seen; only its square size is fixed).
    auto: bool,
    target: usize,
    held: Vec<PoseKey>,
    last: Option<Vec<Pt>>,
    still: usize,
}

fn span(c: &[Pt]) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in c {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    (x0, y0, x1, y1)
}

/// How big the board should look in an eye of this size, in pixels.
fn size_words(w: usize, h: usize) -> String {
    format!("in this {w} x {h} eye the board should look about {} to {} px wide (a third to half of the eye)", w / 3, w / 2)
}

/// When the light is why a board cannot be found: a dark picture, or one with almost no contrast. `None` when the light looks usable.
fn light_words(img: &Image) -> Option<String> {
    if img.w == 0 || img.h == 0 {
        return None;
    }
    let mut hist = [0usize; 256];
    let step = ((img.w * img.h) / 20_000).max(1);
    let mut n = 0usize;
    let mut i = 0usize;
    while i < img.w * img.h {
        hist[img.at(i % img.w, i / img.w) as usize] += 1;
        n += 1;
        i += step;
    }
    let mean = hist.iter().enumerate().map(|(v, c)| v * c).sum::<usize>() / n.max(1);
    let pct = |p: usize| {
        let want = n * p / 100;
        let mut acc = 0;
        for (v, c) in hist.iter().enumerate() {
            acc += c;
            if acc > want {
                return v;
            }
        }
        255
    };
    let (lo, hi) = (pct(5), pct(95));
    if mean < 45 {
        return Some(format!("the picture is dark (brightness {mean} of 255): add light, or turn the board toward a lamp"));
    }
    if hi.saturating_sub(lo) < 40 {
        return Some(format!("the picture has almost no contrast (grey levels {lo} to {hi}): more light, and a black-on-white board without glare"));
    }
    None
}

fn dist(a: Pt, b: Pt) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

impl Guide {
    pub fn new(spec: BoardSpec) -> Guide {
        Guide::with_target(spec, TARGET_PAIRS)
    }

    /// A guide that asks for `n` pairs (1 to [`MAX_PAIRS`]).
    pub fn with_target(spec: BoardSpec, n: usize) -> Guide {
        Guide { spec, auto: false, target: n.clamp(1, MAX_PAIRS), held: Vec::new(), last: None, still: 0 }
    }

    /// A guide that finds the number of squares of the board by itself (owner 2026-12-20): only the square size is fixed. Asks for `n` pairs.
    pub fn auto(square_m: f64, n: usize) -> Guide {
        let mut g = Guide::with_target(BoardSpec { square_m, ..default_board() }, n);
        g.auto = true;
        g
    }

    pub fn target(&self) -> usize {
        self.target
    }

    pub fn taken(&self) -> usize {
        self.held.len()
    }

    /// Enough pairs were taken.
    pub fn enough(&self) -> bool {
        self.held.len() >= self.target
    }

    fn key_of(&self, c: &[Pt], w: usize, h: usize) -> (PoseKey, f64) {
        let (x0, y0, x1, y1) = span(c);
        let frac = ((x1 - x0) / w as f64).max((y1 - y0) / h as f64);
        let (cx, cy) = ((x0 + x1) / 2.0 / w as f64, (y0 + y1) / 2.0 / h as f64);
        let cell = ((cx * 3.0).clamp(0.0, 2.99) as usize, (cy * 3.0).clamp(0.0, 2.99) as usize);
        let size = if frac < 0.4 { Size::Far } else if frac < 0.6 { Size::Mid } else { Size::Near };
        // foreshortening: the near edge of a tilted board is longer than the far one
        let (cols, rows) = (self.spec.cols, self.spec.rows);
        let top = dist(c[0], c[cols - 1]);
        let bottom = dist(c[(rows - 1) * cols], c[rows * cols - 1]);
        let left = dist(c[0], c[(rows - 1) * cols]);
        let right = dist(c[cols - 1], c[rows * cols - 1]);
        let ud = (top / bottom.max(1e-9)).ln().abs();
        let sw = (left / right.max(1e-9)).ln().abs();
        let tilt = if ud.max(sw) < 0.06 { Tilt::Flat } else if sw >= ud { Tilt::Sideways } else { Tilt::UpDown };
        (PoseKey { cell, size, tilt }, frac)
    }

    /// What is still missing across the pictures taken, as a hint ("tilt the board more", ...); `None` when the spread is already good.
    fn missing(&self) -> Option<String> {
        let has = |f: &dyn Fn(&PoseKey) -> bool| self.held.iter().any(f);
        if !has(&|k| k.tilt == Tilt::Sideways) {
            return Some("turn the board a little left or right (tilt it sideways, up to about 30 degrees; a steeper tilt is not read)".into());
        }
        if !has(&|k| k.tilt == Tilt::UpDown) {
            return Some("tilt the board a little up or down (up to about 30 degrees; a steeper tilt is not read)".into());
        }
        if !has(&|k| k.size == Size::Far) {
            return Some("hold the board farther away".into());
        }
        if !has(&|k| k.size == Size::Near) {
            return Some("hold the board closer".into());
        }
        for (name, f) in [("left", (|k: &PoseKey| k.cell.0 == 0) as fn(&PoseKey) -> bool), ("right", |k| k.cell.0 == 2), ("upper", |k| k.cell.1 == 0), ("lower", |k| k.cell.1 == 2)] {
            if !self.held.iter().any(f) {
                return Some(format!("move the board toward the {name} part of the picture, but not to the very edge (keep a margin of about a square)"));
            }
        }
        None
    }

    /// Judge one pair of live frames. `take` is true at most once per new pose.
    pub fn feed(&mut self, left: &Image, right: &Image) -> Verdict {
        let mk = |take: bool, refused: Option<String>, hints: Vec<String>, g: &Guide| Verdict { take, refused, hints, taken: g.held.len(), target: g.target, board_px: None, grid: None };
        let (l, r) = if self.auto {
            match self.find_both_auto(left, right) {
                Ok(lr) => lr,
                Err(why) => {
                    self.last = None;
                    self.still = 0;
                    return mk(false, Some(why), vec![], self);
                }
            }
        } else {
            (find_corners_checked(left, &self.spec), find_corners_checked(right, &self.spec))
        };
        let (lc, rc) = match (l, r) {
            (Err(FindError::Ambiguous), _) | (_, Err(FindError::Ambiguous)) => {
                self.last = None;
                return mk(false, Some(FindError::Ambiguous.sentence(&self.spec)), vec![], self);
            }
            (Ok(a), Ok(b)) => (a, b),
            (l, r) => {
                self.last = None;
                self.still = 0;
                let size = size_words(left.w, left.h);
                let (mut why, hint) = match (l.is_ok(), r.is_ok()) {
                    (true, false) => ("board not in both eyes: seen in the left eye only".to_string(), "move the board toward the middle so both eyes see all of it".to_string()),
                    (false, true) => ("board not in both eyes: seen in the right eye only".to_string(), "move the board toward the middle so both eyes see all of it".to_string()),
                    _ => (
                        if self.auto {
                        "no board found: the whole board is not found in either eye (it must be fully inside both eyes, flat, sharp and big enough)".to_string()
                    } else {
                        format!("the whole board ({} x {} inner corners) is not found in either eye: it must be fully inside, flat, sharp and big enough", self.spec.cols, self.spec.rows)
                    },
                        format!("bring the whole board into view; {size}, so if it looks small, move closer"),
                    ),
                };
                // the light of the eye that missed the board (both when both missed)
                let missed: Vec<&Image> = match (l.is_ok(), r.is_ok()) {
                    (true, false) => vec![right],
                    (false, true) => vec![left],
                    _ => vec![left, right],
                };
                if let Some(light) = missed.iter().find_map(|i| light_words(i)) {
                    why.push_str("; ");
                    why.push_str(&light);
                }
                let mut v = mk(false, Some(why), vec![hint], self);
                v.board_px = l.as_ref().ok().or(r.as_ref().ok()).map(|c| self.board_width(c));
                v.grid = v.board_px.and(self.seen_grid());
                return v;
            }
        };
        let (key, frac) = self.key_of(&lc, left.w, left.h);
        let moved = self.last.as_ref().filter(|p| p.len() == lc.len()).map(|p| p.iter().zip(&lc).map(|(a, b)| dist(*a, *b)).sum::<f64>() / lc.len() as f64);
        self.last = Some(lc);
        let mut hints = Vec::new();
        let px = self.board_width(self.last.as_deref().unwrap_or(&[]));
        if frac < MIN_SPAN {
            hints.push(format!("move closer: the board is about {px} px wide; {}", size_words(left.w, left.h)));
        } else if frac > MAX_SPAN {
            hints.push("move back a little: keep a white margin around the board inside both eyes".to_string());
        }
        match moved {
            Some(m) if m <= STILL_PX => self.still += 1,
            _ => self.still = 0,
        }
        let held_still = self.still >= 1;
        if !held_still {
            hints.push("hold still".to_string());
        }
        let _ = &rc;
        let new_pose = !self.held.contains(&key);
        if hints.is_empty() && !new_pose {
            hints.push(match self.missing() {
                Some(m) => format!("same pose as one already taken: {m}"),
                None => "same pose as one already taken: change the place, the distance or the tilt".to_string(),
            });
        }
        let take = hints.is_empty() && new_pose && !self.enough();
        if take {
            self.held.push(key);
            self.still = 0;
            self.last = None;
            if let Some(m) = self.missing() {
                hints.push(m);
            }
        }
        let mut v = mk(take, None, hints, self);
        v.board_px = Some(px);
        v.grid = self.seen_grid();
        v
    }

    /// The squares across and down of the last board seen, when the size is found by itself.
    fn seen_grid(&self) -> Option<(usize, usize)> {
        self.auto.then(|| (self.spec.cols + 1, self.spec.rows + 1))
    }

    /// Looks for the board in both eyes without being told its size. `Err` is the sentence when the eyes see different grids. The grid
    /// seen is kept in `self.spec`; a half-turn board is reported as [`FindError::Ambiguous`] with its size in `self.spec`.
    fn find_both_auto(&mut self, left: &Image, right: &Image) -> Result<(Result<Vec<Pt>, FindError>, Result<Vec<Pt>, FindError>), String> {
        let sq = self.spec.square_m;
        let (a, b) = (find_board_auto(left, sq), find_board_auto(right, sq));
        let as_err = |e: &AutoError| match e {
            AutoError::NotFound => FindError::NotFound,
            AutoError::Ambiguous(_) => FindError::Ambiguous,
        };
        if let (Ok(x), Ok(y)) = (&a, &b) {
            if (x.spec.cols, x.spec.rows) != (y.spec.cols, y.spec.rows) {
                return Err(format!(
                    "the two eyes do not see the same grid: the left eye sees {} x {} squares, the right eye {} x {}. the whole board must be inside both eyes, and nothing else that looks like one",
                    x.spec.cols + 1,
                    x.spec.rows + 1,
                    y.spec.cols + 1,
                    y.spec.rows + 1
                ));
            }
        }
        for e in [&a, &b] {
            match e {
                Ok(f) => self.spec = f.spec,
                Err(AutoError::Ambiguous(spec)) => self.spec = *spec,
                Err(AutoError::NotFound) => {}
            }
        }
        let l = a.map(|f| f.corners).map_err(|e| as_err(&e));
        let r = b.map(|f| f.corners).map_err(|e| as_err(&e));
        Ok((l, r))
    }

    /// The board's width as the eye sees it: the span of the inner corners plus one square on each side.
    fn board_width(&self, c: &[Pt]) -> u32 {
        if c.is_empty() {
            return 0;
        }
        let (x0, _, x1, _) = span(c);
        ((x1 - x0) * (self.spec.cols + 1) as f64 / (self.spec.cols - 1).max(1) as f64).round().max(0.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{calibrate_session, PairInput};
    use crate::synth::*;

    const W: usize = 480;
    const H: usize = 360;
    const SCALE: f64 = 0.78;

    fn pair_at(k: usize, scale: f64) -> (Image, Image) {
        let spec = default_board();
        let pair = true_pair(W, H);
        let (r, t) = left_pose_at(k, &spec, scale);
        let (rr, tr) = right_pose(&pair, &r, &t);
        (render_board(&pair.left, &r, &t, &spec, W, H), render_board(&pair.right, &rr, &tr, &spec, W, H))
    }

    fn blank() -> Image {
        Image { w: W, h: H, channels: 1, data: vec![128; W * H] }
    }

    #[test]
    fn the_tilt_hints_ask_for_a_moderate_tilt_and_the_place_hints_keep_the_board_off_the_very_edge() {
        // the fisheye fit (2026-12-19) does not read steeply tilted boards at the edge: 10 of 28 real pairs were lost that way
        let mut g = Guide::new(default_board());
        let first = g.missing().expect("nothing taken yet");
        assert!(first.contains("about 30 degrees"), "{first}");
        g.held.push(PoseKey { cell: (1, 1), size: Size::Mid, tilt: Tilt::Sideways });
        let second = g.missing().unwrap();
        assert!(second.contains("about 30 degrees"), "{second}");
        g.held.push(PoseKey { cell: (1, 1), size: Size::Far, tilt: Tilt::UpDown });
        g.held.push(PoseKey { cell: (1, 1), size: Size::Near, tilt: Tilt::UpDown });
        let place = g.missing().unwrap();
        assert!(place.contains("left") && place.contains("not to the very edge"), "{place}");
    }

    #[test]
    fn the_printable_board_is_at_true_size_with_a_scale_bar_and_the_printing_note() {
        let svg = printable_svg(&default_board(), Paper::A4).unwrap();
        // the board is 250 mm wide: the paper is turned a quarter so it fits
        assert!(svg.contains("width=\"297.0mm\"") && svg.contains("height=\"210.0mm\""), "{}", &svg[..200]);
        assert_eq!(svg.matches("fill=\"#000\"").count(), 35, "7 x 10 squares: 35 dark ones");
        assert!(svg.contains("width=\"25.00\" height=\"25.00\""));
        assert!(svg.contains("this bar must measure 100 mm") && svg.contains("Print at 100%"));
        let letter = printable_svg(&default_board(), Paper::Letter).unwrap();
        assert!(letter.contains("279.4mm") && letter.contains("215.9mm"));
        let words = print_instructions(&default_board(), Paper::A4);
        assert!(words.contains("100 percent") && words.contains("25 mm") && words.contains("third to half") && words.contains("7 x 10 squares") && words.contains("6 x 9 inner corners"), "{words}");
    }

    #[test]
    fn a_board_that_looks_the_same_after_a_half_turn_or_does_not_fit_the_paper_is_refused_in_words() {
        let even = BoardSpec { cols: 10, rows: 6, square_m: 0.025 };
        assert!(printable_svg(&even, Paper::A4).unwrap_err().contains("half turn"));
        let big = BoardSpec { cols: 9, rows: 6, square_m: 0.04 };
        let e = printable_svg(&big, Paper::A4).unwrap_err();
        assert!(e.contains("does not fit") && e.contains("use squares of"), "{e}");
        assert!(printable_svg(&BoardSpec { cols: 2, rows: 3, square_m: 0.025 }, Paper::A4).is_err());
    }

    #[test]
    fn a_held_board_is_taken_once_when_it_holds_still_and_the_same_pose_again_is_not() {
        let mut g = Guide::new(default_board());
        let (l, r) = pair_at(0, SCALE);
        let first = g.feed(&l, &r);
        assert!(!first.take && first.refused.is_none() && first.hints.iter().any(|h| h == "hold still"), "{first:?}");
        let second = g.feed(&l, &r);
        assert!(second.take && second.taken == 1 && second.target == TARGET_PAIRS, "{second:?}");
        let again = g.feed(&l, &r);
        let again2 = g.feed(&l, &r);
        assert!(!again.take && !again2.take, "the same pose is not taken twice");
        assert!(again2.hints.iter().any(|h| h.starts_with("same pose as one already taken")), "{again2:?}");
    }

    #[test]
    fn a_moving_board_is_never_taken() {
        let mut g = Guide::new(default_board());
        let (a, ar) = pair_at(0, SCALE);
        let (b, br) = pair_at(3, SCALE);
        for _ in 0..4 {
            assert!(!g.feed(&a, &ar).take);
            assert!(!g.feed(&b, &br).take);
        }
    }

    #[test]
    fn a_frame_without_the_board_in_both_eyes_is_refused_and_says_which_eye_has_it() {
        let mut g = Guide::new(default_board());
        let (l, _) = pair_at(0, SCALE);
        let v = g.feed(&l, &blank());
        assert!(!v.take && v.refused.as_deref().is_some_and(|s| s.contains("not in both eyes") && s.contains("left eye only")), "{v:?}");
        let v = g.feed(&blank(), &blank());
        assert!(v.refused.as_deref().is_some_and(|s| s.contains("not found in either eye")) && v.hints.iter().any(|h| h.contains("move closer") && h.contains("third to half")), "{v:?}");
        let v = Guide::new(BoardSpec { cols: 10, rows: 6, square_m: 0.025 }).feed(&l, &l);
        assert!(v.refused.as_deref().is_some_and(|s| s.contains("half turn")), "{v:?}");
    }

    // The real 3D USB Camera (2026-12-19): each eye 800 x 600, the board 80 to 150 px wide, dim light; the board was found in about 4 of 28
    // frames. The guide must say how big the board should look in THIS eye, in pixels, and name the light when that is why.
    #[test]
    fn a_refused_frame_says_in_pixels_how_big_the_board_should_look_in_this_eye() {
        let mut g = Guide::new(default_board());
        let big = Image { w: 800, h: 600, channels: 1, data: vec![128; 800 * 600] };
        let v = g.feed(&big, &big);
        let all = format!("{} {}", v.refused.clone().unwrap_or_default(), v.hints.join(" "));
        assert!(all.contains("800 x 600") && all.contains("266 to 400 px"), "{all}");
        assert!(all.contains("not found in either eye"), "{all}");
    }

    #[test]
    fn a_dark_or_flat_picture_is_refused_with_the_light_named() {
        let mut g = Guide::new(default_board());
        let dark = Image { w: W, h: H, channels: 1, data: (0..W * H).map(|i| (10 + (i % 7) * 3) as u8).collect() };
        let v = g.feed(&dark, &dark);
        assert!(v.refused.as_deref().is_some_and(|s| s.contains("dark")), "{v:?}");
        let v = g.feed(&blank(), &blank());
        assert!(v.refused.as_deref().is_some_and(|s| s.contains("contrast")), "{v:?}");
        // a picture with the board in good light names no light problem
        let (l, _) = pair_at(0, SCALE);
        let v = g.feed(&l, &blank());
        assert!(v.refused.as_deref().is_some_and(|s| !s.contains("dark") && s.contains("left eye only")), "{v:?}");
    }

    /// The owner's Lenovo run (2026-12-19, written first): the board was a tenth of the eye and never found, and nobody saw why. Every verdict
    /// now says, in one live line, how wide the board was seen against the width it needs, or that no board was seen at all.
    #[test]
    fn every_verdict_says_how_wide_the_board_was_seen_against_the_width_needed_or_that_none_was_seen() {
        let blank = Image { w: 800, h: 600, channels: 1, data: vec![128; 800 * 600] };
        let v = Guide::new(default_board()).feed(&blank, &blank);
        assert_eq!(v.board_px, None);
        let s = v.seen_words(800, 600);
        assert!(s.contains("no board seen") && s.contains("266 to 400 px"), "{s}");
        // a far board that is found: its width in pixels and the width it needs
        let mut seen = None;
        for k in 0..12 {
            let (l, r) = pair_at(0, 1.4 + 0.2 * k as f64);
            let v = Guide::new(default_board()).feed(&l, &r);
            if let Some(px) = v.board_px {
                seen = Some((px, v.seen_words(l.w, l.h), l.w));
                break;
            }
        }
        let (px, s, w) = seen.expect("some far board is found");
        assert!(px > 0 && (px as usize) < w, "{px}");
        assert!(s.contains(&format!("board seen: {px} px wide")) && s.contains(&format!("{} to {} px", w / 3, w / 2)), "{s}");
    }

    #[test]
    fn a_small_board_is_told_its_width_and_the_width_it_should_have() {
        let mut said = None;
        for k in 0..12 {
            let scale = 1.4 + 0.2 * k as f64;
            let (l, r) = pair_at(0, scale);
            let v = Guide::new(default_board()).feed(&l, &r);
            if v.refused.is_none() {
                if let Some(h) = v.hints.iter().find(|h| h.starts_with("move closer")) {
                    said = Some(h.clone());
                    break;
                }
            }
        }
        let h = said.expect("some far board is found and told to come closer");
        assert!(h.contains("px wide") && h.contains("160 to 240 px") && h.contains("480 x 360"), "{h}");
    }

    #[test]
    fn the_number_of_pairs_asked_for_can_be_set() {
        let mut g = Guide::with_target(default_board(), 1);
        let (l, r) = pair_at(0, SCALE);
        g.feed(&l, &r);
        let v = g.feed(&l, &r);
        assert!(v.take && v.target == 1 && g.enough(), "{v:?}");
        assert_eq!(Guide::with_target(default_board(), 0).target(), 1, "at least one");
        assert_eq!(Guide::with_target(default_board(), 500).target(), MAX_PAIRS);
    }

    #[test]
    fn a_walk_through_many_poses_takes_new_ones_only_and_the_pairs_taken_calibrate_the_pair() {
        let mut g = Guide::new(default_board());
        let mut kept = Vec::new();
        for k in 0..14 {
            let (l, r) = pair_at(k, SCALE);
            for _ in 0..2 {
                if g.feed(&l, &r).take {
                    kept.push(PairInput { name: format!("pair{k:02}"), left: l.clone(), right: r.clone() });
                }
            }
        }
        assert!(kept.len() >= 6, "only {} poses taken of 14", kept.len());
        assert_eq!(g.taken(), kept.len());
        let rep = calibrate_session(&kept, &default_board()).expect("the taken pairs calibrate");
        let truth = 1000.0 * crate::linalg::norm(&true_pair(W, H).t);
        assert!((rep.baseline_mm - truth).abs() / truth < 0.05, "baseline {} vs {truth}", rep.baseline_mm);
        // few pairs of 28 asked for: the words say so and offer more; the numbers are in them
        let (words, more) = result_words(&rep, kept.len());
        assert!(words.contains("Baseline") && words.contains("focal length") && words.contains("error") && words.contains(" mm"), "{words}");
        assert_eq!(more, kept.len() * 2 < TARGET_PAIRS || rep.rms_stereo >= 0.7, "{words}");
    }

    // ---- the board size is found by itself (owner 2026-12-20: 25 mm squares, any grid)

    fn board_eye(nx: usize, ny: usize, angle: f64) -> Image {
        use crate::calib::board_tests::{draw, Look};
        let mut l = Look::new(650, 366, nx, ny, 26.0);
        l.angle_deg = angle;
        l.jitter = 0.04;
        draw(&l).0
    }

    #[test]
    fn an_automatic_guide_takes_a_board_of_any_size_and_says_the_squares_it_saw() {
        for (nx, ny) in [(10usize, 7usize), (8, 5), (12, 7)] {
            let mut g = Guide::auto(0.025, 10);
            let (l, r) = (board_eye(nx, ny, 3.0), board_eye(nx, ny, 4.0));
            let v = g.feed(&l, &r);
            assert!(v.refused.is_none(), "{nx}x{ny}: {:?}", v.refused);
            assert_eq!(v.grid, Some((nx, ny)), "{nx}x{ny}");
            let s = v.seen_words(l.w, l.h);
            assert!(s.starts_with(&format!("board seen: {nx} x {ny} squares, ")) && s.contains(" px wide"), "{s}");
        }
    }

    #[test]
    fn two_eyes_that_see_different_grids_are_refused_with_both_sizes() {
        let mut g = Guide::auto(0.025, 10);
        let v = g.feed(&board_eye(10, 7, 0.0), &board_eye(8, 5, 0.0));
        assert!(!v.take);
        let why = v.refused.expect("refused");
        assert!(why.contains("both eyes") && why.contains("10 x 7") && why.contains("8 x 5"), "{why}");
    }

    #[test]
    fn an_automatic_guide_refuses_a_half_turn_board_and_says_which_row_to_cover() {
        let mut g = Guide::auto(0.025, 10);
        let v = g.feed(&board_eye(11, 7, 0.0), &board_eye(11, 7, 0.0));
        let why = v.refused.expect("refused");
        assert!(why.contains("half turn") && why.contains("cover one row"), "{why}");
    }

    #[test]
    fn an_automatic_guide_without_a_board_says_so_without_a_size() {
        let mut g = Guide::auto(0.025, 10);
        let v = g.feed(&blank(), &blank());
        let why = v.refused.expect("refused");
        assert!(why.contains("no board found") && !why.contains("inner corners"), "{why}");
        assert_eq!(v.grid, None);
    }
}
