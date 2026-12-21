//! The words of an assistant answer laid out as the CHAT screen draws them (F-SDK-311): headings, bullet and numbered lists, fenced code and the inline
//! marks `**bold**` and `` `code` ``, broken into lines that fit a column. This is layout only: [`parse`] reads the text into blocks, [`layout`] breaks the
//! blocks into [`DrawLine`]s measured on the canvas, and [`draw_line`] puts one line on the canvas. The text itself is never changed: what the person
//! copies is what the model wrote. Marks that are not closed are shown as written, so a half-streamed answer never loses a character.

use crate::canvas::{Canvas, TextStyle};
use crate::geom::Color;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;

/// One block of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// `#` to `###` (deeper marks count as the third level).
    Heading(u8, String),
    /// A list item: how deep it is (two spaces a level), its marker (`•` or `3.`) and its words.
    Item(usize, String, String),
    /// One line of a fenced code block, spaces kept.
    Code(String),
    /// A paragraph line.
    Para(String),
    /// An empty line.
    Gap,
}

/// A run of words in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: TextStyle,
}

/// One line ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawLine {
    /// Space above the line (a heading, the start of a code block).
    pub before: f32,
    /// From the left of the column to where the words start.
    pub x: f32,
    pub size: f32,
    pub spans: Vec<Span>,
    /// The list marker, drawn at `marker_x`.
    pub marker: Option<(String, f32)>,
    /// A line of a code block: drawn on a band across the column.
    pub band: bool,
    /// KI-24400: this line continues the one before (a wrapped line): a copy joins them with a space, not a line break.
    pub soft: bool,
}

impl DrawLine {
    /// The line's words as plain text (for tests and the screen reader).
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Read an answer into blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut fenced = false;
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        let t = line.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            out.push(Block::Code(line.to_string()));
            continue;
        }
        if t.is_empty() {
            out.push(Block::Gap);
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(Block::Heading(hashes.min(3) as u8, t[hashes..].trim().to_string()));
            continue;
        }
        let depth = (line.len() - t.len()) / 2;
        if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m)) {
            out.push(Block::Item(depth, "\u{2022}".into(), rest.trim().to_string()));
            continue;
        }
        let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
        if (1..=3).contains(&digits) && t[digits..].len() > 1 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") ")) {
            out.push(Block::Item(depth, format!("{}.", &t[..digits]), t[digits + 2..].trim().to_string()));
            continue;
        }
        out.push(Block::Para(line.to_string()));
    }
    out
}

/// The spans of a line: `**bold**` is bold and `` `code` `` is monospaced; a mark with no partner stays as written.
pub fn spans(text: &str, base: TextStyle) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    let push = |out: &mut Vec<Span>, plain: &mut String| {
        if !plain.is_empty() {
            out.push(Span { text: std::mem::take(plain), style: base });
        }
    };
    while i < cs.len() {
        if cs[i] == '*' && cs.get(i + 1) == Some(&'*') {
            if let Some(end) = (i + 2..cs.len().saturating_sub(1)).find(|j| cs[*j] == '*' && cs[j + 1] == '*') {
                if end > i + 2 {
                    push(&mut out, &mut plain);
                    out.push(Span { text: cs[i + 2..end].iter().collect(), style: TextStyle::Bold });
                    i = end + 2;
                    continue;
                }
            }
        }
        if cs[i] == '`' {
            if let Some(end) = (i + 1..cs.len()).find(|j| cs[*j] == '`') {
                if end > i + 1 {
                    push(&mut out, &mut plain);
                    out.push(Span { text: cs[i + 1..end].iter().collect(), style: TextStyle::Mono });
                    i = end + 1;
                    continue;
                }
            }
        }
        plain.push(cs[i]);
        i += 1;
    }
    push(&mut out, &mut plain);
    out
}

/// Break styled words into lines no wider than `avail`, on spaces; a word longer than a line is cut by characters.
fn wrap_spans(c: &mut dyn Canvas, size: f32, input: &[Span], avail: f32) -> Vec<Vec<Span>> {
    let avail = avail.max(size);
    let mut lines: Vec<Vec<Span>> = vec![Vec::new()];
    let mut width = 0.0f32;
    let space = c.measure(size, " ", TextStyle::Regular);
    let add = |line: &mut Vec<Span>, text: &str, style: TextStyle| match line.last_mut() {
        Some(last) if last.style == style => last.text.push_str(text),
        _ => line.push(Span { text: text.to_string(), style }),
    };
    for sp in input {
        for word in sp.text.split_whitespace() {
            let w = c.measure(size, word, sp.style);
            let lead = if lines.last().is_some_and(|l| l.is_empty()) { 0.0 } else { space };
            if width + lead + w <= avail {
                let line = lines.last_mut().expect("a line exists");
                if lead > 0.0 {
                    add(line, " ", sp.style);
                }
                add(line, word, sp.style);
                width += lead + w;
                continue;
            }
            if !lines.last().is_some_and(|l| l.is_empty()) {
                lines.push(Vec::new());
            }
            // a word longer than the line is cut by characters
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if c.measure(size, &piece, sp.style) > avail && piece.chars().count() > 1 {
                    piece.pop();
                    add(lines.last_mut().expect("a line exists"), &piece, sp.style);
                    lines.push(Vec::new());
                    piece = ch.to_string();
                }
            }
            width = c.measure(size, &piece, sp.style);
            add(lines.last_mut().expect("a line exists"), &piece, sp.style);
        }
    }
    lines
}

/// Break a line of code by characters (spaces kept).
fn wrap_code(c: &mut dyn Canvas, size: f32, line: &str, avail: f32) -> Vec<String> {
    let avail = avail.max(size);
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in line.chars() {
        cur.push(ch);
        if c.measure(size, &cur, TextStyle::Mono) > avail && cur.chars().count() > 1 {
            cur.pop();
            out.push(std::mem::take(&mut cur));
            cur.push(ch);
        }
    }
    out.push(cur);
    out
}

/// Lay `text` out in a column `avail` wide. With `markdown` false every line is a plain paragraph line (the person's own words, a tool note): nothing
/// is read as a mark.
pub fn layout(c: &mut dyn Canvas, m: &Metrics, text: &str, body: f32, avail: f32, markdown: bool) -> Vec<DrawLine> {
    let mut out: Vec<DrawLine> = Vec::new();
    let (md, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
    let code_size = m.size(TypeRole::Small).min(body);
    let blocks = if markdown { parse(text) } else { text.split('\n').map(|l| if l.trim().is_empty() { Block::Gap } else { Block::Para(l.to_string()) }).collect() };
    let mut was_code = false;
    for b in blocks {
        let is_code = matches!(b, Block::Code(_));
        let start_gap = if is_code && !was_code { sm } else { 0.0 };
        was_code = is_code;
        match b {
            Block::Gap => out.push(DrawLine { before: 0.0, x: 0.0, size: body, spans: Vec::new(), marker: None, band: false, soft: false }),
            Block::Para(t) => {
                let sp = if markdown { spans(&t, TextStyle::Regular) } else { vec![Span { text: t, style: TextStyle::Regular }] };
                let mut lines = wrap_spans(c, body, &sp, avail);
                if lines.iter().all(|l| l.is_empty()) {
                    lines = vec![Vec::new()];
                }
                for (i, l) in lines.into_iter().enumerate() {
                    out.push(DrawLine { before: 0.0, x: 0.0, size: body, spans: l, marker: None, band: false, soft: i > 0 });
                }
            }
            Block::Heading(level, t) => {
                let size = m.size(match level {
                    1 => TypeRole::Title,
                    2 => TypeRole::Large,
                    _ => TypeRole::Body,
                });
                let size = size.max(body);
                let sp: Vec<Span> = spans(&t, TextStyle::Bold).into_iter().map(|s| Span { style: if s.style == TextStyle::Regular { TextStyle::Bold } else { s.style }, ..s }).collect();
                for (i, l) in wrap_spans(c, size, &sp, avail).into_iter().enumerate() {
                    out.push(DrawLine { before: if i == 0 { sm } else { 0.0 }, x: 0.0, size, spans: l, marker: None, band: false, soft: i > 0 });
                }
            }
            Block::Item(depth, marker, t) => {
                let mx = md * depth.min(4) as f32;
                let mw = c.measure(body, &marker, TextStyle::Regular).max(c.measure(body, "99.", TextStyle::Regular)) + sm;
                let sp = spans(&t, TextStyle::Regular);
                for (i, l) in wrap_spans(c, body, &sp, (avail - mx - mw).max(body)).into_iter().enumerate() {
                    out.push(DrawLine { before: 0.0, x: mx + mw, size: body, spans: l, marker: (i == 0).then(|| (marker.clone(), mx)), band: false, soft: i > 0 });
                }
            }
            Block::Code(t) => {
                for (i, l) in wrap_code(c, code_size, &t, (avail - 2.0 * sm).max(code_size)).into_iter().enumerate() {
                    out.push(DrawLine { before: if i == 0 { start_gap } else { 0.0 }, x: sm, size: code_size, spans: vec![Span { text: l, style: TextStyle::Mono }], marker: None, band: true, soft: false });
                }
            }
        }
    }
    // no empty line at the very end (an answer that ends with a newline)
    while out.len() > 1 && out.last().is_some_and(|l| l.spans.is_empty() && l.marker.is_none()) {
        out.pop();
    }
    out
}

/// The height a laid-out answer takes.
pub fn height(m: &Metrics, lines: &[DrawLine]) -> f32 {
    lines.iter().map(|l| l.before + m.leading(l.size)).sum()
}

/// Draw one line with its top at `y`, in a column that starts at `x` and is `col_w` wide. The code band takes the column's width.
pub fn draw_line(c: &mut dyn Canvas, th: &Theme, m: &Metrics, l: &DrawLine, x: f32, y: f32, col_w: f32, ink: Color) {
    draw_band(c, th, m, l, x, y, col_w);
    draw_text(c, th, l, x, y, ink);
}

/// KI-24400: the band behind a line of code (nothing for another line); drawn before the selection's highlight so the highlight shows over it.
pub fn draw_band(c: &mut dyn Canvas, th: &Theme, m: &Metrics, l: &DrawLine, x: f32, y: f32, col_w: f32) {
    if l.band {
        c.rect(crate::geom::Rect::new(x, y + l.before, col_w, m.leading(l.size)), th.well);
    }
}

/// KI-24400: the words of a line (its marker and its runs), without the band.
pub fn draw_text(c: &mut dyn Canvas, th: &Theme, l: &DrawLine, x: f32, y: f32, ink: Color) {
    let y = y + l.before;
    if let Some((mk, mx)) = &l.marker {
        c.text(x + mx, y, l.size, th.muted, mk, TextStyle::Regular);
    }
    let mut cx = x + l.x;
    for s in &l.spans {
        let w = c.text(cx, y, l.size, ink, &s.text, s.style);
        cx += if w > 0.0 { w } else { c.measure(l.size, &s.text, s.style) };
    }
}
