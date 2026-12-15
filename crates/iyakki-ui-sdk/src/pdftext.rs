//! The text of a PDF page as the reader's pointer sees it (F-SDK-998): every character with its box on the page, and the pure rules that turn a press, a drag
//! and a double or triple click into a selection, the selection into the text to copy and the boxes to light, and a search word into the boxes of its matches.
//! The boxes are in points from the page's top left corner (y grows downwards, 1 point = 1 pixel at scale 1.0), so the app turns a pointer position into a
//! place on the page with one division by the scale it drew the picture at, whatever the zoom or the page's own rotation. The core's port does the geometry
//! of the document (the page matrix, a scanned page read from its picture); nothing here reads a file.

/// One character of a page with its box (`[x0, y0, x1, y1]` in points from the top left) and the line it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfChar {
    pub ch: char,
    pub rect: [f32; 4],
    pub line: usize,
}

/// The most characters of a page the reader keeps for selecting.
pub const MAX_CHARS: usize = 200_000;
/// Two presses this close in time (milliseconds) and place (pixels) are a double click, and three a triple click.
pub const CLICK_MS: u64 = 450;
pub const CLICK_PX: f32 = 8.0;

/// The character nearest to a point: the closest line vertically, then the closest box along it. `None` for an empty page.
pub fn char_at(chars: &[PdfChar], x: f32, y: f32) -> Option<usize> {
    let dist = |r: &[f32; 4]| {
        let dy = if y < r[1] { r[1] - y } else if y > r[3] { y - r[3] } else { 0.0 };
        let dx = if x < r[0] { r[0] - x } else if x > r[2] { x - r[2] } else { 0.0 };
        (dy, dx)
    };
    let mut best: Option<(usize, f32, f32)> = None;
    for (i, b) in chars.iter().enumerate() {
        let (dy, dx) = dist(&b.rect);
        if best.is_none_or(|(_, by, bx)| dy < by - f32::EPSILON || ((dy - by).abs() <= f32::EPSILON && dx < bx)) {
            best = Some((i, dy, dx));
        }
    }
    best.map(|b| b.0)
}

/// The word around character `i` (letters and digits), as an inclusive range.
pub fn word_range(chars: &[PdfChar], i: usize) -> (usize, usize) {
    let w = |k: usize| chars[k].ch.is_alphanumeric();
    if i >= chars.len() || !w(i) {
        return (i, i);
    }
    let (mut a, mut b) = (i, i);
    while a > 0 && w(a - 1) && chars[a - 1].line == chars[i].line {
        a -= 1;
    }
    while b + 1 < chars.len() && w(b + 1) && chars[b + 1].line == chars[i].line {
        b += 1;
    }
    (a, b)
}

/// The whole line character `i` is on, as an inclusive range.
pub fn line_range(chars: &[PdfChar], i: usize) -> (usize, usize) {
    if i >= chars.len() {
        return (i, i);
    }
    let l = chars[i].line;
    let a = chars.iter().position(|b| b.line == l).unwrap_or(i);
    let b = chars.iter().rposition(|b| b.line == l).unwrap_or(i);
    (a, b)
}

/// The text between two characters (either order, both included); a new line where the line changes.
pub fn selection_text(chars: &[PdfChar], a: usize, b: usize) -> String {
    if chars.is_empty() {
        return String::new();
    }
    let (a, b) = (a.min(b), a.max(b).min(chars.len() - 1));
    let mut out = String::new();
    for k in a..=b {
        if k > a && chars[k].line != chars[k - 1].line {
            out.push('\n');
        }
        out.push(chars[k].ch);
    }
    out.trim_end().to_string()
}

/// One box per line the range touches.
pub fn selection_rects(chars: &[PdfChar], a: usize, b: usize) -> Vec<[f32; 4]> {
    if chars.is_empty() {
        return Vec::new();
    }
    let (a, b) = (a.min(b), a.max(b).min(chars.len() - 1));
    let mut out: Vec<[f32; 4]> = Vec::new();
    let mut line = usize::MAX;
    for k in a..=b {
        let r = chars[k].rect;
        if chars[k].line == line {
            if let Some(last) = out.last_mut() {
                last[0] = last[0].min(r[0]);
                last[1] = last[1].min(r[1]);
                last[2] = last[2].max(r[2]);
                last[3] = last[3].max(r[3]);
            }
        } else {
            line = chars[k].line;
            out.push(r);
        }
    }
    out
}

/// The matches of `query` on the page as character ranges `(first, last)`, in reading order, not overlapping; letters match in either case and a space in the
/// words matches any run of white space of the page or a line break.
pub fn find_ranges(chars: &[PdfChar], query: &str) -> Vec<(usize, usize)> {
    let q: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() || chars.is_empty() {
        return Vec::new();
    }
    let hay: Vec<char> = chars.iter().map(|c| c.ch.to_lowercase().next().unwrap_or(c.ch)).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < hay.len() {
        let mut k = i;
        let mut j = 0;
        while j < q.len() && k < hay.len() {
            if q[j].is_whitespace() {
                // a line break of the page is a space too: the page has no space character at a line's end
                let at_break = k > i && chars[k].line != chars[k - 1].line;
                if !hay[k].is_whitespace() && !at_break {
                    break;
                }
                while k < hay.len() && hay[k].is_whitespace() {
                    k += 1;
                }
                while j < q.len() && q[j].is_whitespace() {
                    j += 1;
                }
            } else if hay[k] == q[j] {
                k += 1;
                j += 1;
            } else {
                break;
            }
        }
        if j == q.len() && k > i {
            out.push((i, k - 1));
            i = k;
        } else {
            i += 1;
        }
    }
    out
}

/// The boxes of every match of `query` (one per line a match touches).
pub fn find_rects(chars: &[PdfChar], query: &str) -> Vec<[f32; 4]> {
    find_ranges(chars, query).into_iter().flat_map(|(a, b)| selection_rects(chars, a, b)).collect()
}

/// What the pointer has selected on the shown page, and the click count.
#[derive(Clone, Debug, Default)]
pub struct PageSelect {
    sel: Option<(usize, usize)>,
    anchor: Option<usize>,
    last: Option<(u64, f32, f32, u8)>,
}

impl PageSelect {
    pub fn new() -> PageSelect {
        PageSelect::default()
    }

    /// A press at (`x`, `y`) pixels at time `t_ms`: how many presses in a row it is (1, 2 or 3).
    pub fn count_click(&mut self, t_ms: u64, x: f32, y: f32) -> u8 {
        let n = match self.last {
            Some((t, lx, ly, n)) if t_ms.saturating_sub(t) <= CLICK_MS && (x - lx).abs() <= CLICK_PX && (y - ly).abs() <= CLICK_PX => (n + 1).min(3),
            _ => 1,
        };
        self.last = Some((t_ms, x, y, n));
        n
    }

    /// A press on the page at a point of the page: one click starts a selection, two select the word, three the line.
    pub fn press(&mut self, chars: &[PdfChar], at: (f32, f32), clicks: u8) {
        let Some(i) = char_at(chars, at.0, at.1) else {
            self.sel = None;
            return;
        };
        match clicks {
            2 => {
                let (a, b) = word_range(chars, i);
                self.sel = Some((a, b));
                self.anchor = Some(a);
            }
            3.. => {
                let (a, b) = line_range(chars, i);
                self.sel = Some((a, b));
                self.anchor = Some(a);
            }
            _ => {
                self.sel = None;
                self.anchor = Some(i);
            }
        }
    }

    /// The pointer moved on with the button held.
    pub fn drag(&mut self, chars: &[PdfChar], at: (f32, f32)) {
        let (Some(a), Some(i)) = (self.anchor, char_at(chars, at.0, at.1)) else { return };
        self.sel = if a == i { None } else { Some((a, i)) };
    }

    /// A long press (a finger): the word under it.
    pub fn word_at(&mut self, chars: &[PdfChar], at: (f32, f32)) -> bool {
        let Some(i) = char_at(chars, at.0, at.1) else { return false };
        if !chars[i].ch.is_alphanumeric() {
            return false;
        }
        let (a, b) = word_range(chars, i);
        self.sel = Some((a, b));
        self.anchor = Some(a);
        true
    }

    /// Every character of the page; `false` for a page with none.
    pub fn select_all(&mut self, chars: &[PdfChar]) -> bool {
        if chars.is_empty() {
            return false;
        }
        self.sel = Some((0, chars.len() - 1));
        self.anchor = Some(0);
        true
    }

    /// Select match number `from` (0-based, counted round) of `words`: the number chosen, or `None` when there is no match.
    pub fn select_match(&mut self, chars: &[PdfChar], words: &str, from: usize) -> Option<usize> {
        let r = find_ranges(chars, words);
        if r.is_empty() {
            return None;
        }
        let n = from % r.len();
        self.sel = Some(r[n]);
        self.anchor = Some(r[n].0);
        Some(n)
    }

    pub fn clear(&mut self) {
        self.sel = None;
        self.anchor = None;
    }

    pub fn is_empty(&self) -> bool {
        self.sel.is_none()
    }

    /// The selected text, when anything is selected.
    pub fn text(&self, chars: &[PdfChar]) -> Option<String> {
        let (a, b) = self.sel?;
        let t = selection_text(chars, a, b);
        (!t.is_empty()).then_some(t)
    }

    /// The boxes to light.
    pub fn rects(&self, chars: &[PdfChar]) -> Vec<[f32; 4]> {
        self.sel.map(|(a, b)| selection_rects(chars, a, b)).unwrap_or_default()
    }

    /// How many characters are selected.
    pub fn len(&self) -> usize {
        self.sel.map_or(0, |(a, b)| a.abs_diff(b) + 1)
    }
}

/// The made-up characters of a page of words (for `MemPdf` and tests): the words wrapped at `wrap` characters, a line every 28 points from a margin of 72
/// points, each box 14 points high and 6 points wide per character.
pub fn lay_out(text: &str, wrap: usize) -> Vec<PdfChar> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > wrap {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let (margin, cw, lh) = (72.0_f32, 6.0_f32, 14.0_f32);
    let mut out = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        let y = margin + li as f32 * lh * 2.0;
        for (k, ch) in l.chars().enumerate() {
            let x = margin + k as f32 * cw;
            out.push(PdfChar { ch, rect: [x, y, x + cw, y + lh], line: li });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Vec<PdfChar> {
        lay_out("The quick brown fox jumps over the lazy dog and the fox again", 20)
    }

    #[test]
    fn the_words_wrap_into_lines_with_boxes_that_do_not_overlap() {
        let c = page();
        assert!(c.iter().map(|x| x.line).max().unwrap() >= 2);
        for w in c.windows(2) {
            if w[0].line == w[1].line {
                assert!(w[0].rect[2] <= w[1].rect[0] + 0.001);
            }
        }
    }

    #[test]
    fn a_point_picks_the_nearest_character_and_an_empty_page_none() {
        let c = page();
        let r = c[4].rect;
        assert_eq!(char_at(&c, (r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0), Some(4));
        assert_eq!(char_at(&[], 1.0, 1.0), None);
        // far below the page the last line's nearest box is chosen
        assert!(char_at(&c, 100.0, 9000.0).is_some());
    }

    #[test]
    fn a_double_click_selects_a_word_a_triple_click_a_line_and_a_drag_a_stretch() {
        let c = page();
        let mut s = PageSelect::new();
        let r = c[4].rect; // "quick"
        let at = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        s.press(&c, at, 2);
        assert_eq!(s.text(&c).as_deref(), Some("quick"));
        s.press(&c, at, 3);
        assert_eq!(s.text(&c).as_deref(), Some("The quick brown fox"));
        s.press(&c, at, 1);
        assert!(s.text(&c).is_none(), "a single press only starts");
        let end = c[8].rect;
        s.drag(&c, ((end[0] + end[2]) / 2.0, (end[1] + end[3]) / 2.0));
        assert_eq!(s.text(&c).as_deref(), Some("quick"));
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn a_selection_over_two_lines_breaks_the_line_and_lights_one_box_per_line() {
        let c = page();
        let mut s = PageSelect::new();
        assert!(s.select_all(&c));
        let t = s.text(&c).unwrap();
        assert!(t.contains('\n') && t.starts_with("The quick"));
        let rects = s.rects(&c);
        assert_eq!(rects.len(), c.iter().map(|x| x.line).max().unwrap() + 1);
        assert!(!PageSelect::new().select_all(&[]));
    }

    #[test]
    fn find_ranges_match_in_either_case_across_a_space_and_never_overlap() {
        let c = page();
        let f = find_ranges(&c, "FOX");
        assert_eq!(f.len(), 2);
        assert_eq!(selection_text(&c, f[0].0, f[0].1), "fox");
        assert_eq!(find_ranges(&c, "quick brown").len(), 1);
        assert!(find_ranges(&c, "").is_empty() && find_ranges(&c, "   ").is_empty());
        assert!(find_ranges(&c, "zebra").is_empty());
        assert_eq!(find_rects(&c, "the").len(), 3);
        let mut s = PageSelect::new();
        assert_eq!(s.select_match(&c, "fox", 1), Some(1));
        assert_eq!(s.select_match(&c, "fox", 2), Some(0), "counted round");
        assert_eq!(s.select_match(&c, "zebra", 0), None);
    }

    #[test]
    fn a_search_finds_words_that_run_over_a_line_break() {
        let c = page(); // "The quick brown fox" ends line 0, "jumps over the lazy" is line 1: a page has no space character at a line's end
        let f = find_ranges(&c, "fox jumps");
        assert_eq!(f.len(), 1, "the line break counts as the space between the words");
        assert_eq!(selection_text(&c, f[0].0, f[0].1), "fox\njumps");
        assert_eq!(find_rects(&c, "fox jumps").len(), 2, "one box on each line");
        assert_eq!(find_ranges(&c, "the").len(), 3, "single words are found as before");
    }

    #[test]
    fn clicks_are_counted_by_time_and_place_up_to_three() {
        let mut s = PageSelect::new();
        assert_eq!(s.count_click(0, 10.0, 10.0), 1);
        assert_eq!(s.count_click(200, 12.0, 11.0), 2);
        assert_eq!(s.count_click(400, 12.0, 11.0), 3);
        assert_eq!(s.count_click(500, 12.0, 11.0), 3, "never past three");
        assert_eq!(s.count_click(2000, 12.0, 11.0), 1, "too late");
        assert_eq!(s.count_click(2100, 200.0, 11.0), 1, "too far");
    }

    #[test]
    fn a_long_press_picks_a_word_but_not_a_space() {
        let c = page();
        let mut s = PageSelect::new();
        let r = c[10].rect; // "brown"
        assert!(s.word_at(&c, ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)));
        assert_eq!(s.text(&c).as_deref(), Some("brown"));
        let sp = c[3].rect; // the space
        s.clear();
        assert!(!s.word_at(&c, ((sp[0] + sp[2]) / 2.0, (sp[1] + sp[3]) / 2.0)));
        assert!(s.is_empty());
    }
}
