//! `RichText`: a block of formatted text from a small Markdown subset, wrapped at any width, with links, selection, copy and lit words
//! (F-SDK-620, shared widget W10). It is what a chat message, a help page or a read-aloud reply is drawn with; [`crate::chatview`] draws an answer with it when the answer holds a link, a quote, a rule or a table
//! (F-SDK-624b); the other answers keep the chat's own lines.
//!
//! ```text
//! let mut t = RichText::new(500);
//! t.set_text("## Backup\n- first **bold** step\n- see [the guide](https://example.org/guide)\n```\nrun --now\n```");
//! event(ev):  match t.event(&ev) { RichEvent::Link { url, web, .. } => app decides, RichEvent::Copy(s) | RichEvent::CopyCode(s) => the person's copy slot, .. }
//! view:       t.set_hover(cx.hover.action);  let h = t.draw(c, th, &metrics, rect);               // a fixed region: whole lines that fit
//!             scroll.draw(c, th, &m, rect, &mut |cc, v| t.draw_in_scroll(cc, th, &m, v, (rect.x, rect.y - v.top)));      // inside a ScrollArea
//! ```
//!
//! What it reads (one line is one block; a blank line is a gap): `#` to `######` headings; `-`, `*` or `+` bullets and `1.` or `1)` numbered items,
//! nested by two spaces; a fence of three backticks opens a code block (an unclosed fence runs to the end of the text, and the block says so by
//! drawing as code all the same); inline `code`, `**bold**`, `*italic*` or `_italic_`, `[text](address)` and bare `http://` and `https://` addresses.
//! A line that starts with `> ` is a quote (set in from the edge with a bar at its left; its words may be bold, italic, code or links), and a line of
//! three or more `-`, `*` or `_` alone is a rule (a thin line across the text; it adds an empty line to the plain text, as a gap does).
//! Tables, pictures and right-to-left text (F-SDK-7802): lines that start with `|` are a table (cells split by `|`, a `|---|` row marks the first row
//! as a header; the columns take the width of their widest cell and, when they do not fit, the wide ones share the rest and wrap; the plain text
//! has the cells of a row joined by a tab). A line of its own `![words](address)` is a picture: a named box that is reported like a link (see
//! [`RichText::images`]), never fetched here. A block whose first letter is Hebrew, Arabic or another right-to-left script is laid out from the
//! right, with its list marker, its number and a quote's bar at the right (the words of a line keep their order, the first at the right; a mixed
//! line is not reordered word by word).
//! A marker that is never closed is shown as it was written. Nothing else is read as markup, so any text at all is safe to give it. The text is
//! cut at [`MAX_CHARS`] characters. Italic text is drawn in `TextStyle::Italic` (a leaning face, F-SDK-7802) and in the muted colour; italic that is also bold stays bold.
//!
//! Links. A link is drawn underlined in the accent colour and is one named hit region of role `Link` (its value is the address) at least the smallest
//! target high; a link that wraps has one region per line. The widget only reports it: [`RichEvent::Link`] carries the address, the words shown,
//! whether the address is a plain `http` or `https` one and whether the words look like another address than the one it goes to. It never opens
//! anything; an odd scheme (`javascript:`, `file:`, `data:`) is reported like any other and the app refuses it. Tab and Shift+Tab walk the links
//! and Enter reports the one the keyboard is on.
//!
//! Selection and copy. A mouse drag selects from the word where it began to the word it is over (whole words: a selection never cuts a word); on a
//! touch screen a long press selects the word under the finger and reports where, so the app can open a [`crate::ctxmenu::ContextMenu`] with Copy
//! (a drag there scrolls). Ctrl+C reports the selected text as [`RichEvent::Copy`] (the app puts it in the person's copy slot through its port; the
//! widget has no clipboard), Ctrl+A selects everything and Esc clears. Each code block has a Copy button that reports its text as
//! [`RichEvent::CopyCode`].
//!
//! Lit words. [`RichText::set_lit`] marks a run of words (a read-aloud reply's current word) with a background; [`RichText::word_rects`] returns the
//! rectangle of every word drawn, [`RichText::word_at`] the word at a point, [`RichText::word_text`] its text, so a click-to-read or a follow-the-voice
//! scroll can be made by the app.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiEvent, UiKey};
use crate::geom::Rect;
use crate::scrollarea::View;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// The most characters read from the text.
pub const MAX_CHARS: usize = 200_000;
/// The most links kept and the longest address kept.
pub const MAX_LINKS: usize = 1000;
pub const MAX_URL: usize = 2048;
/// How many links and code blocks can be pressed at once (the ones in view), and how many action numbers the widget uses from its base.
const MAX_SLOTS: u32 = 64;
/// F-SDK-9975: the tallest a picture is drawn, in text heights (a taller one is scaled down in proportion).
const PICTURE_MAX_EM: f32 = 24.0;
const MAX_COPY: u32 = 16;
const A_BODY: u32 = 0;
const A_COPY0: u32 = 1;
const A_LINK0: u32 = A_COPY0 + MAX_COPY;
pub const ACTIONS: u32 = A_LINK0 + MAX_SLOTS;
/// How far to look for the end of a marker or a link, in characters (so a long line of markers stays quick).
const LOOK: usize = 2000;
/// The deepest list nesting.
const MAX_DEPTH: usize = 4;
/// The strength of the selection and the lit-word backgrounds.
const SEL_ALPHA: u8 = 110;
const LIT_ALPHA: u8 = 150;
/// The width of the list marker column, in text sizes.
const EM_MARK: f32 = 1.5;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Para,
    Heading(u8),
    Bullet(usize),
    Number(usize, u64),
    Code,
    Gap,
    /// A line after `> ` (F-SDK-620, 2026-12-02): drawn set in with a bar at its left.
    Quote,
    /// A line of `---`, `***` or `___`: a thin line across the text.
    Rule,
    /// F-SDK-7802: a run of `| a | b |` lines; the cells are in [`Block::table`].
    Table,
    /// F-SDK-7802: a line of its own `![alt](address)`: a named box, reported like the link with that number, never fetched.
    Image(usize),
}

/// F-SDK-7802: one cell of a table: its words and where its text starts in the plain text.
#[derive(Clone, Debug)]
struct Cell {
    spans: Vec<Span>,
    start: usize,
}

#[derive(Clone, Debug)]
struct Block {
    kind: Kind,
    spans: Vec<Span>,
    /// The lines of a code block.
    code: Vec<String>,
    /// Where the block's text starts in the plain text (in characters).
    start: usize,
    /// F-SDK-7802: the rows of a table block (empty for any other) and whether its first row is a header.
    table: Vec<Vec<Cell>>,
    header: bool,
}

/// A link of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub text: String,
}

/// What an event on the text meant to the app.
#[derive(Clone, Debug, PartialEq)]
pub enum RichEvent {
    /// Not the text's (or nothing to tell).
    None,
    /// Something the text draws changed (a selection, the link the keyboard is on): draw again.
    Changed,
    /// A link was pressed. The widget opens nothing; the app decides (an address that is not `web` is usually refused).
    Link { url: String, text: String, web: bool, deceptive: bool },
    /// Ctrl+C with a selection: the selected text for the person's copy slot.
    Copy(String),
    /// The Copy button of a code block: its text.
    CopyCode(String),
    /// A long press selected the word under the finger; where it was (for a menu with Copy).
    Selected { x: f32, y: f32 },
}

fn host_of(u: &str) -> String {
    let rest = u.split_once("://").map_or(u, |(_, r)| r);
    let h = rest.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit('@').next().unwrap_or("");
    h.split(':').next().unwrap_or("").trim_start_matches("www.").to_lowercase()
}

/// Whether an address is a plain web one (`http://` or `https://`, any case).
pub fn is_web(url: &str) -> bool {
    let l = url.trim_start().to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// Whether the words shown look like an address that is not the one the link goes to (`example.org` shown, another host behind it).
pub fn is_deceptive(text: &str, url: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) || !(t.contains('.') || t.contains("://")) {
        return false;
    }
    let shown = host_of(t);
    !shown.is_empty() && shown.contains('.') && shown != host_of(url)
}

fn clean_url(u: &[char]) -> String {
    u.iter().filter(|c| !c.is_control() && !c.is_whitespace()).take(MAX_URL).collect()
}

fn find_from(chars: &[char], from: usize, pat: &[char]) -> Option<usize> {
    let end = chars.len().min(from.saturating_add(LOOK));
    (from..end).find(|&j| chars[j..].starts_with(pat))
}

/// Whether `ch[j]` closes an italic run: a `*` or `_` after a non-space, not half of a `**`, and a `_` not inside a word.
fn italic_closer_at(ch: &[char], j: usize) -> bool {
    let c = ch[j];
    (c == '*' || c == '_') && j > 0 && !ch[j - 1].is_whitespace() && ch[j - 1] != c && ch.get(j + 1) != Some(&c) && !(c == '_' && ch.get(j + 1).is_some_and(|n| n.is_alphanumeric()))
}

/// Where a `**` that closes a bold run is, from `from` on.
fn bold_closer(ch: &[char], from: usize) -> Option<usize> {
    (from..ch.len().min(from.saturating_add(LOOK))).find(|&j| ch[j] == '*' && ch.get(j + 1) == Some(&'*') && j > 0 && !ch[j - 1].is_whitespace())
}

/// The spans of one line of text.
fn inline(s: &str, links: &mut Vec<Link>) -> Vec<Span> {
    let ch: Vec<char> = s.chars().collect();
    let mut out: Vec<Span> = Vec::new();
    let (mut cur, mut bold, mut italic) = (String::new(), false, false);
    let flush = |out: &mut Vec<Span>, cur: &mut String, bold: bool, italic: bool| {
        if !cur.is_empty() {
            out.push(Span { text: std::mem::take(cur), bold, italic, code: false, link: None });
        }
    };
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        let prev = if i > 0 { Some(ch[i - 1]) } else { None };
        let next = ch.get(i + 1).copied();
        match c {
            '`' => {
                if let Some(j) = find_from(&ch, i + 1, &['`']).filter(|&j| j > i + 1) {
                    flush(&mut out, &mut cur, bold, italic);
                    out.push(Span { text: ch[i + 1..j].iter().collect(), bold, italic, code: true, link: None });
                    i = j + 1;
                    continue;
                }
            }
            '[' => {
                let close = (i + 1..ch.len().min(i + 1 + 512)).find(|&k| ch[k] == ']');
                if let Some(k) = close.filter(|&k| ch.get(k + 1) == Some(&'(')) {
                    if let Some(l) = (k + 2..ch.len().min(k + 2 + MAX_URL)).find(|&l| ch[l] == ')') {
                        let raw = &ch[k + 2..l];
                        let url = if raw.iter().any(|c| c.is_whitespace()) { String::new() } else { clean_url(raw) };
                        let text: String = ch[i + 1..k].iter().filter(|c| !c.is_control()).collect();
                        if !url.is_empty() && !text.trim().is_empty() && links.len() < MAX_LINKS {
                            flush(&mut out, &mut cur, bold, italic);
                            links.push(Link { url, text: text.clone() });
                            out.push(Span { text, bold, italic, code: false, link: Some(links.len() - 1) });
                            i = l + 1;
                            continue;
                        }
                    }
                }
            }
            '*' if next == Some('*') => {
                if bold && prev.is_some_and(|p| !p.is_whitespace()) {
                    flush(&mut out, &mut cur, bold, italic);
                    bold = false;
                    i += 2;
                    continue;
                }
                if !bold && ch.get(i + 2).is_some_and(|c| !c.is_whitespace()) && bold_closer(&ch, i + 2).is_some() {
                    flush(&mut out, &mut cur, bold, italic);
                    bold = true;
                    i += 2;
                    continue;
                }
                cur.push_str("**");
                i += 2;
                continue;
            }
            '*' | '_' => {
                if italic {
                    if italic_closer_at(&ch, i) {
                        flush(&mut out, &mut cur, bold, italic);
                        italic = false;
                        i += 1;
                        continue;
                    }
                } else if next.is_some_and(|n| !n.is_whitespace() && n != c) && !(c == '_' && prev.is_some_and(|p| p.is_alphanumeric())) && (i + 1..ch.len().min(i + 1 + LOOK)).any(|j| italic_closer_at(&ch, j) && ch[j] == c) {
                    flush(&mut out, &mut cur, bold, italic);
                    italic = true;
                    i += 1;
                    continue;
                }
            }
            'h' | 'H' if prev.is_none_or(|p| p.is_whitespace() || p == '(') => {
                let rest: String = ch[i..ch.len().min(i + 9)].iter().collect::<String>().to_ascii_lowercase();
                if rest.starts_with("http://") || rest.starts_with("https://") {
                    let mut end = i;
                    while end < ch.len() && !ch[end].is_whitespace() && end - i < MAX_URL {
                        end += 1;
                    }
                    while end > i + 8 && matches!(ch[end - 1], '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '\'' | '"') {
                        end -= 1;
                    }
                    let url = clean_url(&ch[i..end]);
                    if url.len() > 8 && links.len() < MAX_LINKS {
                        flush(&mut out, &mut cur, bold, italic);
                        links.push(Link { url: url.clone(), text: url.clone() });
                        out.push(Span { text: url, bold, italic, code: false, link: Some(links.len() - 1) });
                        i = end;
                        continue;
                    }
                }
            }
            _ => {}
        }
        cur.push(c);
        i += 1;
    }
    flush(&mut out, &mut cur, bold, italic);
    out
}

/// F-SDK-7802: whether the first letter of `s` is from a right-to-left script (Hebrew, Syriac, Arabic, Thaana and their presentation forms); digits,
/// marks and punctuation before it are skipped, and a text with no letter is left to right. In-house table, no dependency.
fn is_rtl_text(s: &str) -> bool {
    for c in s.chars() {
        let u = c as u32;
        if matches!(u, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF) {
            return !matches!(u, 0x0591..=0x05BD | 0x064B..=0x065F | 0x0660..=0x0669);
        }
        if c.is_alphabetic() {
            return false;
        }
    }
    false
}

/// F-SDK-7802: the cells of one `| a | b |` line (the outer bars dropped, each cell trimmed).
fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

/// F-SDK-7802: a separator row `|---|:--:|`: every cell is dashes with an optional colon at either end.
fn is_separator_row(cells: &[String]) -> bool {
    !cells.is_empty() && cells.iter().all(|c| c.trim_matches(':').len() > 0 && c.trim_matches(':').chars().all(|x| x == '-'))
}

/// The most rows and columns of a table that are read (the rest is cut, so any text is safe to give it).
const MAX_TABLE_ROWS: usize = 500;
const MAX_TABLE_COLS: usize = 12;

/// F-SDK-7802: `![alt](address)` alone on a line: the words and the address.
fn image_line(t: &str) -> Option<(String, String)> {
    let rest = t.trim().strip_prefix("![")?;
    let k = rest.find("](")?;
    let tail = rest[k + 2..].strip_suffix(')')?;
    let alt: String = rest[..k].chars().filter(|c| !c.is_control()).collect();
    if alt.trim().is_empty() || tail.is_empty() || tail.chars().any(|c| c.is_whitespace() || c == ')') {
        return None;
    }
    let url = clean_url(&tail.chars().collect::<Vec<_>>());
    (!url.is_empty()).then(|| (alt.trim().to_string(), url))
}

struct Doc {
    blocks: Vec<Block>,
    links: Vec<Link>,
    plain: Vec<char>,
    truncated: bool,
}

fn parse(src: &str) -> Doc {
    let mut truncated = false;
    let text: String = if src.chars().count() > MAX_CHARS {
        truncated = true;
        src.chars().take(MAX_CHARS).collect()
    } else {
        src.to_string()
    };
    let mut doc = Doc { blocks: Vec::new(), links: Vec::new(), plain: Vec::new(), truncated };
    let mut code: Option<Vec<String>> = None;
    let push = |doc: &mut Doc, kind: Kind, spans: Vec<Span>, lines: Vec<String>| {
        // KI-31100: a list item's marker is part of the plain text (a copy of several lines carries "1. " and the bullet), the words start after it
        match &kind {
            Kind::Bullet(_) => doc.plain.extend("\u{2022} ".chars()),
            Kind::Number(_, n) => doc.plain.extend(format!("{n}. ").chars()),
            _ => {}
        }
        let start = doc.plain.len();
        match kind {
            Kind::Gap => {}
            Kind::Code => doc.plain.extend(lines.join("\n").chars()),
            _ => spans.iter().for_each(|s| doc.plain.extend(s.text.chars())),
        }
        doc.plain.push('\n');
        doc.blocks.push(Block { kind, spans, code: lines, start, table: Vec::new(), header: false });
    };
    // F-SDK-7802: the lines of a table being read, flushed as one block at the first line that is not one
    let mut table_lines: Vec<String> = Vec::new();
    let flush_table = |doc: &mut Doc, rows: &mut Vec<String>| {
        let all: Vec<Vec<String>> = std::mem::take(rows).iter().map(|l| table_cells(l)).collect();
        let header = all.len() >= 2 && is_separator_row(&all[1]) && !is_separator_row(&all[0]);
        let kept: Vec<Vec<String>> = all.into_iter().filter(|r| !is_separator_row(r) && r.iter().any(|c| !c.is_empty())).take(MAX_TABLE_ROWS).collect();
        if kept.is_empty() {
            return;
        }
        let start = doc.plain.len();
        let mut out: Vec<Vec<Cell>> = Vec::new();
        for (ri, row) in kept.iter().enumerate() {
            if ri > 0 {
                doc.plain.push('\n');
            }
            let mut cells = Vec::new();
            for (ci, cell) in row.iter().take(MAX_TABLE_COLS).enumerate() {
                if ci > 0 {
                    doc.plain.push('\t');
                }
                let spans = inline(cell, &mut doc.links);
                let cell_start = doc.plain.len();
                spans.iter().for_each(|sp| doc.plain.extend(sp.text.chars()));
                cells.push(Cell { spans, start: cell_start });
            }
            out.push(cells);
        }
        // a row that ends in empty cells is not padded: drop the tabs that lead nowhere
        while doc.plain.last() == Some(&'\t') {
            doc.plain.pop();
        }
        doc.plain.push('\n');
        let header = header && kept.len() > 1;
        doc.blocks.push(Block { kind: Kind::Table, spans: Vec::new(), code: Vec::new(), start, table: out, header });
    };
    for raw in text.lines() {
        let line: String = raw.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        let t = line.trim_start();
        if code.is_none() {
            if t.starts_with('|') {
                table_lines.push(line.clone());
                continue;
            }
            if !table_lines.is_empty() {
                flush_table(&mut doc, &mut table_lines);
            }
        }
        if let Some(lines) = code.as_mut() {
            if t.starts_with("```") {
                let lines = code.take().unwrap_or_default();
                push(&mut doc, Kind::Code, Vec::new(), lines);
            } else {
                lines.push(line);
            }
            continue;
        }
        if t.starts_with("```") {
            code = Some(Vec::new());
            continue;
        }
        if t.trim().is_empty() {
            if doc.blocks.last().is_some_and(|b| b.kind != Kind::Gap) {
                push(&mut doc, Kind::Gap, Vec::new(), Vec::new());
            }
            continue;
        }
        let depth = ((line.len() - t.len()) / 2).min(MAX_DEPTH);
        let tt = t.trim_end();
        if tt.chars().count() >= 3 && ['-', '*', '_'].iter().any(|r| tt.chars().all(|c| c == *r)) {
            push(&mut doc, Kind::Rule, Vec::new(), Vec::new());
            continue;
        }
        if let Some((alt, url)) = image_line(t).filter(|_| doc.links.len() < MAX_LINKS) {
            doc.links.push(Link { url, text: alt.clone() });
            let k = doc.links.len() - 1;
            push(&mut doc, Kind::Image(k), vec![Span { text: alt, bold: false, italic: false, code: false, link: Some(k) }], Vec::new());
            continue;
        }
        if let Some(rest) = t.strip_prefix("> ") {
            let spans = inline(rest.trim(), &mut doc.links);
            push(&mut doc, Kind::Quote, spans, Vec::new());
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && (t.chars().nth(hashes) == Some(' ') || t.chars().count() == hashes) {
            let rest = t[hashes..].trim();
            let spans = inline(rest, &mut doc.links);
            push(&mut doc, Kind::Heading(hashes as u8), spans, Vec::new());
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|p| t.strip_prefix(p)) {
            let spans = inline(rest.trim(), &mut doc.links);
            push(&mut doc, Kind::Bullet(depth), spans, Vec::new());
        } else if let Some((n, rest)) = {
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            let tail = &t[digits..];
            (digits > 0 && digits <= 9 && (tail.starts_with(". ") || tail.starts_with(") "))).then(|| (t[..digits].parse::<u64>().unwrap_or(0), &tail[2..]))
        } {
            let spans = inline(rest.trim(), &mut doc.links);
            push(&mut doc, Kind::Number(depth, n), spans, Vec::new());
        } else {
            let spans = inline(t.trim_end(), &mut doc.links);
            push(&mut doc, Kind::Para, spans, Vec::new());
        }
    }
    if !table_lines.is_empty() {
        flush_table(&mut doc, &mut table_lines);
    }
    if let Some(lines) = code.take() {
        push(&mut doc, Kind::Code, Vec::new(), lines);
    }
    doc
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ink {
    Plain,
    Soft,
    Code,
    Link(usize),
}

#[derive(Clone, Debug)]
struct WordBox {
    /// The word's characters in the plain text.
    start: usize,
    end: usize,
    /// Relative to the left of the block, and the width.
    x: f32,
    w: f32,
    text: String,
    style: TextStyle,
    ink: Ink,
}

#[derive(Clone, Debug)]
struct LineBox {
    y: f32,
    h: f32,
    x0: f32,
    size: f32,
    first: usize,
    last: usize,
    marker: Option<String>,
    marker_x: f32,
    /// F-SDK-7802: a right-to-left line (its words were laid out from the right).
    rtl: bool,
    /// F-SDK-7802 (W6-1): the words of the line are not all of one direction, so they were put in their visual order: the word after one in the text is not
    /// always the one next to it on the screen (a selection or a lit run then fills the gap only towards a neighbour on the screen that is in it too).
    mixed: bool,
}

#[derive(Clone, Debug)]
struct BlockBox {
    y: f32,
    h: f32,
    code: bool,
    /// F-SDK-7802: a right-to-left block (a quote's bar stands at the right).
    rtl: bool,
    /// What else the box is: a quote's bar or a rule's line (drawn by `paint`).
    mark: Mark,
    /// F-SDK-9975: the picture at the top of an image line's box: its width, its height and the link number of the line.
    pic: Option<(f32, f32, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    None,
    Quote,
    Rule,
    /// F-SDK-7802: the box behind a picture's name.
    Image,
}

#[derive(Default)]
struct Layout {
    lines: Vec<LineBox>,
    words: Vec<WordBox>,
    boxes: Vec<BlockBox>,
    /// F-SDK-7802: thin lines of tables as `(y, x, width)` (under a header row).
    rules: Vec<(f32, f32, f32)>,
    height: f32,
}

/// What a layout depends on besides the text.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    rev: u64,
    w: u32,
    body: u32,
    lead: u32,
    target: u32,
    gap: u32,
}

/// The pieces of `chars` that each fit `avail` (at least one character each), without measuring more than a line's worth at a time.
fn cut(c: &mut dyn Canvas, size: f32, style: TextStyle, chars: &[char], avail: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < chars.len() {
        let probe = (chars.len() - pos).min(64);
        let sample: String = chars[pos..pos + probe].iter().collect();
        let avg = (c.measure(size, &sample, style) / probe as f32).max(0.01);
        let cap = ((avail / avg).floor() as usize).max(1);
        let hi = (chars.len() - pos).min(cap.saturating_mul(2).saturating_add(8));
        let (mut lo, mut up) = (1usize, hi);
        while lo < up {
            let mid = (lo + up).div_ceil(2);
            let s: String = chars[pos..pos + mid].iter().collect();
            if c.measure(size, &s, style) <= avail {
                lo = mid;
            } else {
                up = mid - 1;
            }
        }
        out.push((pos, pos + lo));
        pos += lo;
    }
    out
}

struct Tok {
    text: String,
    space: bool,
    style: TextStyle,
    ink: Ink,
    start: usize,
}

fn tokens(spans: &[Span], heading: bool, start: usize) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut pos = start;
    for sp in spans {
        let style = if sp.code { TextStyle::Mono } else if sp.bold || heading { TextStyle::Bold } else if sp.italic { TextStyle::Italic } else { TextStyle::Regular };
        let ink = match (sp.link, sp.code, sp.italic) {
            (Some(l), _, _) => Ink::Link(l),
            (_, true, _) => Ink::Code,
            (_, _, true) => Ink::Soft,
            _ => Ink::Plain,
        };
        let chars: Vec<char> = sp.text.chars().collect();
        let mut k = 0;
        while k < chars.len() {
            let sp_run = chars[k].is_whitespace();
            let mut e = k;
            while e < chars.len() && chars[e].is_whitespace() == sp_run {
                e += 1;
            }
            out.push(Tok { text: chars[k..e].iter().collect(), space: sp_run, style, ink, start: pos + k });
            k = e;
        }
        pos += chars.len();
    }
    out
}

/// F-SDK-7802: lay the tokens of one block out in lines of at most `avail`, the first line carrying `marker`; `rtl` lays each line out from the right
/// (the words keep their order from the first on the right). Returns the `y` under the last line. (The wrapping that `build` did inline before.)
#[allow(clippy::too_many_arguments)]
fn wrap_tokens(c: &mut dyn Canvas, lay: &mut Layout, size: f32, lead: f32, toks: &[Tok], avail: f32, x0: f32, marker: Option<String>, marker_x: f32, mut y: f32, rtl: bool) -> f32 {
    let lines_from = lay.lines.len();
    let space_w = |c: &mut dyn Canvas, t: &Tok| c.measure(size, " ", t.style) * t.text.chars().count() as f32;
    let (mut x, mut pending) = (0.0f32, 0.0f32);
    let mut first = lay.words.len();
    let mut marker = marker;
    let finish = |lay: &mut Layout, first: &mut usize, y: &mut f32, marker: &mut Option<String>| {
        lay.lines.push(LineBox { y: *y, h: lead, x0, size, first: *first, last: lay.words.len(), marker: marker.take(), marker_x, rtl, mixed: false });
        *y += lead;
        *first = lay.words.len();
    };
    for t in toks {
        if t.space {
            if lay.words.len() > first {
                pending += space_w(c, t);
            }
            continue;
        }
        let chars: Vec<char> = t.text.chars().collect();
        let ww = c.measure(size, &t.text, t.style);
        if lay.words.len() > first && x + pending + ww > avail {
            finish(lay, &mut first, &mut y, &mut marker);
            x = 0.0;
            pending = 0.0;
        }
        if ww > avail {
            let pieces = cut(c, size, t.style, &chars, avail);
            let n = pieces.len();
            for (pi, (s, e)) in pieces.into_iter().enumerate() {
                let text: String = chars[s..e].iter().collect();
                let pw = c.measure(size, &text, t.style);
                lay.words.push(WordBox { start: t.start + s, end: t.start + e, x: 0.0, w: pw, text, style: t.style, ink: t.ink });
                if pi + 1 < n {
                    finish(lay, &mut first, &mut y, &mut marker);
                } else {
                    x = pw;
                    pending = 0.0;
                }
            }
        } else {
            let px = if lay.words.len() > first { x + pending } else { 0.0 };
            lay.words.push(WordBox { start: t.start, end: t.start + chars.len(), x: px, w: ww, text: t.text.clone(), style: t.style, ink: t.ink });
            x = px + ww;
            pending = 0.0;
        }
    }
    finish(lay, &mut first, &mut y, &mut marker);
    // F-SDK-7802 (W6-1): the words of a line that mixes directions are put in their visual order; a right-to-left line has its words from the right,
    // and the line is aligned to the right edge (the first word ends at the right edge). A left-to-right line with no right-to-left word is untouched.
    for li in lines_from..lay.lines.len() {
        let (a, b) = (lay.lines[li].first, lay.lines[li].last);
        lay.lines[li].mixed = word_order(&mut lay.words[a..b], rtl, avail);
    }
    y
}

/// F-SDK-7802 (W6-1): the direction of a word, by its first strong letter: right to left (R), left to right (L), a number (digits, read left to
/// right) or none (punctuation and marks alone). In-house table, no dependency.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordDir {
    R,
    L,
    Num,
    None,
}

fn word_dir(s: &str) -> WordDir {
    for c in s.chars() {
        let u = c as u32;
        if u == 0x200F || u == 0x061C {
            return WordDir::R;
        }
        if u == 0x200E {
            return WordDir::L;
        }
        if matches!(u, 0x0660..=0x0669 | 0x06F0..=0x06F9) || c.is_ascii_digit() {
            return WordDir::Num;
        }
        if matches!(u, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF) {
            // the points and marks of Hebrew and Arabic are not letters
            if matches!(u, 0x0591..=0x05BD | 0x064B..=0x065F) {
                continue;
            }
            return WordDir::R;
        }
        if c.is_alphabetic() {
            return WordDir::L;
        }
    }
    WordDir::None
}

/// F-SDK-7802 (W6-1): put the words of one line in their visual order and give them their places; returns whether the line is mixed (its words are not
/// all of one level). `para_rtl` is the direction of the paragraph, `avail` the width of the line (a right-to-left line is aligned to its right end).
/// A neutral word (a dash, a bracket) takes the direction of the words around it when they agree, else the paragraph's; a number reads left to
/// right. Words keep the gaps they had (the gap after the earlier one in the text between two neighbours on the screen).
fn word_order(words: &mut [WordBox], para_rtl: bool, avail: f32) -> bool {
    let n = words.len();
    if n == 0 {
        return false;
    }
    let dirs: Vec<WordDir> = words.iter().map(|w| word_dir(&w.text)).collect();
    if !para_rtl && !dirs.contains(&WordDir::R) {
        return false;
    }
    let strong = |d: WordDir| match d {
        WordDir::R => Some(true),
        WordDir::L | WordDir::Num => Some(false),
        WordDir::None => None,
    };
    let base = u8::from(para_rtl);
    let level: Vec<u8> = (0..n)
        .map(|k| {
            let rtl = match dirs[k] {
                WordDir::R => true,
                WordDir::L | WordDir::Num => false,
                WordDir::None => {
                    let prev = (0..k).rev().find_map(|j| strong(dirs[j]));
                    let next = (k + 1..n).find_map(|j| strong(dirs[j]));
                    match (prev, next) {
                        (Some(a), Some(b)) if a == b => a,
                        _ => para_rtl,
                    }
                }
            };
            if rtl { 1 } else { base * 2 }
        })
        .collect();
    let mixed = level.iter().any(|&l| l != level[0]);
    let order = crate::multiline_bidi::order_of_levels(&level);
    // the gap after each word, as laid out in the order of the text
    let gap: Vec<f32> = (0..n).map(|k| if k + 1 < n { (words[k + 1].x - (words[k].x + words[k].w)).max(0.0) } else { 0.0 }).collect();
    let smallest = gap[..n.saturating_sub(1)].iter().copied().fold(f32::MAX, f32::min);
    let smallest = if smallest == f32::MAX { 0.0 } else { smallest };
    let mut x = 0.0f32;
    let mut at = vec![0.0f32; n];
    for (slot, &k) in order.iter().enumerate() {
        at[k] = x;
        x += words[k].w;
        if let Some(&nx) = order.get(slot + 1) {
            // two words that are neighbours in the text keep the gap between them; two that were not get the smallest gap of the line, so the line is never
            // longer than it was
            x += if k.abs_diff(nx) == 1 { gap[k.min(nx)] } else { smallest };
        }
    }
    let shift = if para_rtl { (avail - x).max(0.0) } else { 0.0 };
    for (k, w) in words.iter_mut().enumerate() {
        w.x = at[k] + shift;
    }
    mixed
}

pub struct RichText {
    base: u32,
    src: String,
    doc: Doc,
    rev: u64,
    layout: Layout,
    key: Option<Key>,
    /// The words selected (first and last, inclusive) and where a drag began.
    sel: Option<(usize, usize)>,
    drag: Option<(usize, f32, f32)>,
    /// KI-31100: the tap that ends a double or triple click keeps the selection it made.
    skip_tap: bool,
    lit: Option<(usize, usize)>,
    hover: Option<u32>,
    focus_link: Option<usize>,
    /// What the last drawing showed: the link behind each link action, the code block behind each Copy action, where the content's corner was and
    /// the region it drew in.
    link_slots: Vec<usize>,
    /// The place of each link of the last drawing (the union of its lines, F-SDK-3904): `(link index, rectangle)`.
    link_places: Vec<(usize, Rect)>,
    /// F-SDK-9975: the pictures the app handed over, by link number of the image line.
    pictures: Vec<(usize, crate::canvas::Image)>,
    copy_slots: Vec<usize>,
    origin: (f32, f32),
    bounds: Rect,
    touch: bool,
}

impl RichText {
    pub fn new(action_base: u32) -> RichText {
        RichText {
            base: action_base,
            src: String::new(),
            doc: parse(""),
            rev: 0,
            layout: Layout::default(),
            key: None,
            sel: None,
            drag: None,
            skip_tap: false,
            lit: None,
            hover: None,
            focus_link: None,
            link_slots: Vec::new(),
            link_places: Vec::new(),
            pictures: Vec::new(),
            copy_slots: Vec::new(),
            origin: (0.0, 0.0),
            bounds: Rect::default(),
            touch: false,
        }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// Put the keyboard's ring on link number `i` of [`RichText::links`] (or none). For an owner that draws the text afresh every frame and keeps the
    /// keyboard's place itself (a dialog's rich body, F-SDK-3904); an index past the last link means none.
    pub fn set_focus_link(&mut self, i: Option<usize>) {
        self.focus_link = i.filter(|&k| k < self.doc.links.len());
    }

    /// Replace the text. The selection, the lit words and the link the keyboard is on are dropped when the text is not the same.
    pub fn set_text(&mut self, text: &str) {
        if text == self.src {
            return;
        }
        self.src = text.to_string();
        self.doc = parse(text);
        self.pictures.clear();
        self.rev += 1;
        self.sel = None;
        self.drag = None;
        self.lit = None;
        self.focus_link = None;
    }

    /// Replace the text with a plain one that is shown exactly as written (a log, a command's output): no marker is read, so `*`, `_`, brackets and
    /// addresses stay as they are and are not links. It is drawn as one code block; a run of three backticks in it is shown as three apostrophes
    /// (the only change) so it cannot close the block. Selection, Ctrl+C and the block's Copy button work as for any text (F-SDK-1001).
    pub fn set_plain(&mut self, text: &str) {
        let safe = text.replace("```", "'''");
        self.set_text(&format!("```\n{safe}\n```"));
    }

    pub fn text(&self) -> &str {
        &self.src
    }

    /// The text without its markup, blocks and lines separated by a line break: what a selection copies from.
    pub fn plain(&self) -> String {
        self.doc.plain.iter().collect::<String>().trim_end().to_string()
    }

    /// Whether the text was longer than [`MAX_CHARS`] and was cut.
    pub fn truncated(&self) -> bool {
        self.doc.truncated
    }

    pub fn links(&self) -> &[Link] {
        &self.doc.links
    }

    /// F-SDK-7802: the number (in [`RichText::links`]) of each picture, in order. A picture is a line `![words](address)`: it is drawn as a named box
    /// and a tap reports it as a link; the widget never fetches the address (the app loads it through the core, with the person's approval).
    /// F-SDK-9975: hand over the picture of the image line with link number `link` (from `images`); it is drawn above the line's words, in proportion and never
    /// larger than itself. The app gets the pixels through the core (the widget never fetches); a number that is not an image line is ignored.
    pub fn set_picture(&mut self, link: usize, img: crate::canvas::Image) {
        if !self.images().contains(&link) {
            return;
        }
        self.pictures.retain(|(n, _)| *n != link);
        self.pictures.push((link, img));
        self.rev += 1;
    }

    /// F-SDK-9975: whether a picture was handed over for the image line with link number `link`.
    pub fn has_picture(&self, link: usize) -> bool {
        self.pictures.iter().any(|(n, _)| *n == link)
    }

    pub fn images(&self) -> Vec<usize> {
        self.doc.blocks.iter().filter_map(|b| if let Kind::Image(k) = b.kind { Some(k) } else { None }).collect()
    }

    /// The height of the whole text at the last drawing (0 before the first).
    pub fn height(&self) -> f32 {
        self.layout.height
    }

    /// The pointer's hit region (`cx.hover.action`) so the link under it is lit.
    pub fn set_hover(&mut self, action: Option<u32>) {
        self.hover = action;
    }

    /// The links in view with their action numbers (set by the last [`RichText::draw`]), so an owner that draws the text afresh every frame can
    /// answer a tap on one later: `(action, url, text, web, deceptive)`.
    pub fn link_actions(&self) -> Vec<(u32, String, String, bool, bool)> {
        self.link_slots
            .iter()
            .enumerate()
            .map(|(i, &l)| {
                let k = &self.doc.links[l];
                (self.base + A_LINK0 + i as u32, k.url.clone(), k.text.clone(), is_web(&k.url), is_deceptive(&k.text, &k.url))
            })
            .collect()
    }

    /// Where link number `i` of [`RichText::links`] was drawn by the last drawing (all its lines together, in the coordinates drawn in); `None` for a link
    /// that was not drawn. An owner that scrolls the text brings this span into view when the keyboard walks to the link (F-SDK-3904).
    pub fn link_place(&self, i: usize) -> Option<Rect> {
        self.link_places.iter().find(|(k, _)| *k == i).map(|(_, r)| *r)
    }

    /// The address of the link under the pointer (for a status line), if any.
    pub fn hovered_link(&self) -> Option<&str> {
        let a = self.hover?;
        let slot = a.checked_sub(self.base + A_LINK0)? as usize;
        self.link_slots.get(slot).map(|&l| self.doc.links[l].url.as_str())
    }

    // ---- words

    pub fn word_count(&self) -> usize {
        self.layout.words.len()
    }

    pub fn word_text(&self, i: usize) -> Option<&str> {
        self.layout.words.get(i).map(|w| w.text.as_str())
    }

    /// Where word `i` starts and ends in the plain text (characters).
    pub fn word_span(&self, i: usize) -> Option<(usize, usize)> {
        self.layout.words.get(i).map(|w| (w.start, w.end))
    }

    /// The rectangle of every word, in the pane's coordinates, as of the last drawing.
    pub fn word_rects(&self) -> Vec<(usize, Rect)> {
        let mut out = Vec::with_capacity(self.layout.words.len());
        for l in &self.layout.lines {
            for i in l.first..l.last {
                let w = &self.layout.words[i];
                out.push((i, Rect::new(self.origin.0 + l.x0 + w.x, self.origin.1 + l.y, w.w, l.h)));
            }
        }
        out
    }

    /// The word nearest a point of the pane (a point above the text is the first word, below it the last); None when there are no words.
    pub fn word_at(&self, x: f32, y: f32) -> Option<usize> {
        let lay = &self.layout;
        if lay.words.is_empty() {
            return None;
        }
        let (cx, cy) = (x - self.origin.0, y - self.origin.1);
        let with_words = |i: usize| lay.lines[i].last > lay.lines[i].first;
        // F-SDK-7802: a table has several lines at one height (one per cell): of the lines that hold the point's height, the one nearest across
        let across = |i: usize| {
            let l = &lay.lines[i];
            let (a, b) = (lay.words[l.first].x.min(lay.words[l.last - 1].x), lay.words[l.first].x.max(lay.words[l.last - 1].x + lay.words[l.last - 1].w));
            let (x0, x1) = (l.x0 + a, l.x0 + b.max(a));
            if cx < x0 { x0 - cx } else if cx > x1 { cx - x1 } else { 0.0 }
        };
        let level = (0..lay.lines.len()).filter(|&i| with_words(i) && lay.lines[i].y <= cy && cy < lay.lines[i].y + lay.lines[i].h).min_by(|&a, &b| across(a).partial_cmp(&across(b)).unwrap_or(std::cmp::Ordering::Equal));
        let at = lay.lines.partition_point(|l| l.y + l.h <= cy).min(lay.lines.len().saturating_sub(1));
        // the nearest line that has words
        let li = match level {
            Some(i) => i,
            None => (0..lay.lines.len()).filter(|&i| with_words(i)).min_by_key(|&i| (i as i64 - at as i64).abs())?,
        };
        let l = &lay.lines[li];
        (l.first..l.last).min_by(|&a, &b| {
            let d = |i: usize| {
                let w = &lay.words[i];
                let (x0, x1) = (l.x0 + w.x, l.x0 + w.x + w.w);
                if cx < x0 { x0 - cx } else if cx > x1 { cx - x1 } else { 0.0 }
            };
            d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    /// KI-31100: a double click (`n` 2) selects the word at a point, a triple click (`n` 3) the words of its block (a paragraph, a list item, a heading, a
    /// quote, a cell run). True when something was selected.
    pub fn select_click(&mut self, x: f32, y: f32, n: u8) -> bool {
        if !self.inside(x, y) {
            return false;
        }
        let Some(w) = self.word_at(x, y) else { return false };
        self.skip_tap = true;
        if n < 3 {
            self.sel = Some((w, w));
            return true;
        }
        let at = self.layout.words[w].start;
        let Some(bi) = self.doc.blocks.iter().rposition(|b| b.start <= at) else { return false };
        let (from, to) = (self.doc.blocks[bi].start, self.doc.blocks.get(bi + 1).map_or(usize::MAX, |b| b.start));
        let inside: Vec<usize> = (0..self.layout.words.len()).filter(|&i| (from..to).contains(&self.layout.words[i].start)).collect();
        match (inside.iter().min(), inside.iter().max()) {
            (Some(&a), Some(&b)) => {
                self.sel = Some((a, b));
                true
            }
            _ => false,
        }
    }

    /// Light the words `first` to `last` (inclusive), or none.
    pub fn set_lit(&mut self, words: Option<(usize, usize)>) {
        self.lit = words.map(|(a, b)| (a.min(b), a.max(b)));
    }

    pub fn lit(&self) -> Option<(usize, usize)> {
        self.lit
    }

    // ---- selection

    /// The words selected (first and last, inclusive).
    pub fn selection_words(&self) -> Option<(usize, usize)> {
        self.sel
    }

    pub fn select_all(&mut self) {
        self.sel = (!self.layout.words.is_empty()).then(|| (0, self.layout.words.len() - 1));
    }

    pub fn clear_selection(&mut self) {
        self.sel = None;
        self.drag = None;
    }

    /// The selected text, from the start of the first word to the end of the last (the plain text between them, line breaks included).
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.sel?;
        let (s, e) = (self.layout.words.get(a)?.start, self.layout.words.get(b)?.end);
        let end = e.min(self.doc.plain.len());
        Some(self.doc.plain[s.min(end)..end].iter().collect())
    }

    // ---- events

    fn link_event(&self, l: usize) -> RichEvent {
        let k = &self.doc.links[l];
        RichEvent::Link { url: k.url.clone(), text: k.text.clone(), web: is_web(&k.url), deceptive: is_deceptive(&k.text, &k.url) }
    }

    fn code_text(&self, block: usize) -> String {
        self.doc.blocks.get(block).map(|b| b.code.join("\n")).unwrap_or_default()
    }

    /// A tap on a link, a Copy button or the text.
    pub fn action(&mut self, a: u32) -> RichEvent {
        if !self.owns(a) {
            return RichEvent::None;
        }
        let r = a - self.base;
        if r == A_BODY {
            let had = self.sel.take().is_some() || self.focus_link.take().is_some();
            return if had { RichEvent::Changed } else { RichEvent::None };
        }
        if r < A_LINK0 {
            return match self.copy_slots.get((r - A_COPY0) as usize) {
                Some(&b) => RichEvent::CopyCode(self.code_text(b)),
                None => RichEvent::None,
            };
        }
        match self.link_slots.get((r - A_LINK0) as usize) {
            Some(&l) => {
                self.focus_link = Some(l);
                self.link_event(l)
            }
            None => RichEvent::None,
        }
    }

    fn inside(&self, x: f32, y: f32) -> bool {
        self.bounds.contains(x, y)
    }

    /// A finger's or a mouse's gesture: a mouse drag selects words, a long press selects the word under it.
    pub fn gesture(&mut self, g: &Gesture) -> RichEvent {
        match *g {
            Gesture::LongPress { x, y } if self.inside(x, y) => match self.word_at(x, y) {
                Some(w) => {
                    self.sel = Some((w, w));
                    RichEvent::Selected { x, y }
                }
                None => RichEvent::None,
            },
            Gesture::DragStart { x, y } if !self.touch && self.inside(x, y) => match self.word_at(x, y) {
                Some(w) => {
                    self.drag = Some((w, x, y));
                    self.sel = Some((w, w));
                    RichEvent::Changed
                }
                None => RichEvent::None,
            },
            // KI-31100: the body takes no press any more (the mouse selects there), so a click on the text that is no link is what clears the selection
            Gesture::Tap { .. } if std::mem::take(&mut self.skip_tap) => RichEvent::None,
            Gesture::Tap { x, y } if self.inside(x, y) => {
                let had = self.sel.take().is_some() || self.focus_link.take().is_some();
                if had { RichEvent::Changed } else { RichEvent::None }
            }
            Gesture::Drag { dx, dy } | Gesture::DragEnd { dx, dy } => match self.drag {
                Some((anchor, x0, y0)) => {
                    if let Some(h) = self.word_at(x0 + dx, y0 + dy) {
                        self.sel = Some((anchor.min(h), anchor.max(h)));
                    }
                    if matches!(g, Gesture::DragEnd { .. }) {
                        self.drag = None;
                    }
                    RichEvent::Changed
                }
                None => RichEvent::None,
            },
            _ => RichEvent::None,
        }
    }

    fn step_link(&mut self, back: bool) -> RichEvent {
        let n = self.doc.links.len();
        if n == 0 {
            return RichEvent::None;
        }
        let next = match (self.focus_link, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) if i + 1 < n => i + 1,
            (Some(i), true) if i > 0 => i - 1,
            // at an end the key is the app's (it moves on to the next control)
            _ => {
                self.focus_link = None;
                return RichEvent::None;
            }
        };
        self.focus_link = Some(next);
        RichEvent::Changed
    }

    /// One event of the pane: an action, a gesture or a key. `None` means it was not the text's.
    pub fn event(&mut self, ev: &UiEvent) -> RichEvent {
        match ev {
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Gesture(g) => self.gesture(g),
            UiEvent::Key(UiKey::Tab) => self.step_link(false),
            UiEvent::Key(UiKey::Enter) => match self.focus_link {
                Some(l) => self.link_event(l),
                None => RichEvent::None,
            },
            UiEvent::Key(UiKey::Esc) => {
                let had = self.sel.take().is_some() | self.focus_link.take().is_some();
                if had { RichEvent::Changed } else { RichEvent::None }
            }
            UiEvent::KeyMod(UiKey::Tab, m) if m.shift => self.step_link(true),
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'c') => match self.selected_text() {
                Some(t) if !t.is_empty() => RichEvent::Copy(t),
                _ => RichEvent::None,
            },
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'a') => {
                self.select_all();
                RichEvent::Changed
            }
            _ => RichEvent::None,
        }
    }

    // ---- layout and drawing

    fn ensure(&mut self, c: &mut dyn Canvas, m: &Metrics, w: f32) {
        let body = m.size(TypeRole::Body);
        let key = Key { rev: self.rev, w: w.to_bits(), body: body.to_bits(), lead: m.leading(body).to_bits(), target: m.min_target().to_bits(), gap: m.gap(Space::Sm).to_bits() };
        if self.key != Some(key) {
            self.layout = self.build(c, m, w);
            self.key = Some(key);
            if let Some((a, b)) = self.sel {
                let n = self.layout.words.len();
                self.sel = (n > 0).then(|| (a.min(n - 1), b.min(n - 1)));
            }
        }
    }

    /// The height the whole text needs at width `w` (a scroll area's content height).
    pub fn layout_height(&mut self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> f32 {
        self.ensure(c, m, w);
        self.layout.height
    }

    /// F-SDK-7802: lay a table block out: each column as wide as its widest cell, or, when the columns do not fit, the narrow ones keep their width and
    /// the wide ones share the rest and wrap; every cell is its own run of lines (so the words stay in the order of the plain text); a thin line runs
    /// under a header row. Returns the `y` under the table.
    fn build_table(&self, c: &mut dyn Canvas, m: &Metrics, lay: &mut Layout, b: &Block, mut y: f32, w: f32) -> f32 {
        let size = m.size(TypeRole::Body);
        let lead = m.leading(size);
        let n = b.table.iter().map(|r| r.len()).max().unwrap_or(0);
        if n == 0 {
            return y;
        }
        // the gaps between columns take at most a fifth of the width, so a narrow pane with many columns still keeps every column inside it (found by the
        // odd-text test of `richtext_table_tests`: twelve columns in 40 units put the last ones at 80)
        let gap = if n > 1 { m.gap(Space::Md).min(w.max(0.0) * 0.2 / (n - 1) as f32) } else { 0.0 };
        let style_of = |ri: usize| if b.header && ri == 0 { TextStyle::Bold } else { TextStyle::Regular };
        let mut nat = vec![0.0f32; n];
        for (ri, row) in b.table.iter().enumerate() {
            for (ci, cell) in row.iter().enumerate() {
                let t: String = cell.spans.iter().map(|s| s.text.as_str()).collect();
                nat[ci] = nat[ci].max(c.measure(size, &t, style_of(ri)));
            }
        }
        let usable = (w - gap * (n as f32 - 1.0)).max(1.0);
        let floor = size.min(usable / n as f32);
        // the narrow columns keep their width, the wide ones share what is left
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b2| nat[a].partial_cmp(&nat[b2]).unwrap_or(std::cmp::Ordering::Equal));
        let mut width = vec![0.0f32; n];
        let (mut left, mut k) = (usable, n as f32);
        for (pos, &ci) in order.iter().enumerate() {
            let fair = left / k;
            if nat[ci] <= fair {
                width[ci] = nat[ci].max(floor);
                left -= width[ci];
                k -= 1.0;
            } else {
                for &cj in &order[pos..] {
                    width[cj] = fair.max(floor);
                }
                break;
            }
        }
        let mut col_x = vec![0.0f32; n];
        for ci in 1..n {
            col_x[ci] = col_x[ci - 1] + width[ci - 1] + gap;
        }
        for (ri, row) in b.table.iter().enumerate() {
            let top = y;
            let mut bottom = y + lead;
            for (ci, cell) in row.iter().enumerate() {
                let toks = tokens(&cell.spans, b.header && ri == 0, cell.start);
                let rtl = is_rtl_text(&cell.spans.iter().map(|s| s.text.as_str()).collect::<String>());
                let end = wrap_tokens(c, lay, size, lead, &toks, width[ci], col_x[ci], None, 0.0, top, rtl);
                bottom = bottom.max(end);
            }
            if b.header && ri == 0 {
                lay.rules.push((bottom + m.gap(Space::Xxs), 0.0, (col_x[n - 1] + width[n - 1]).min(w)));
                bottom += m.gap(Space::Xs);
            }
            y = bottom + if ri + 1 < b.table.len() { m.gap(Space::Xxs) } else { 0.0 };
        }
        y
    }

    fn build(&self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> Layout {
        let mut lay = Layout::default();
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let mut y = 0.0f32;
        for (bi, b) in self.doc.blocks.iter().enumerate() {
            if bi > 0 {
                y += xs;
            }
            match &b.kind {
                Kind::Gap => y += md,
                Kind::Rule => {
                    // a thin line in a little room of its own; it has no words
                    lay.boxes.push(BlockBox { y, h: md, code: false, rtl: false, mark: Mark::Rule, pic: None });
                    y += md;
                }
                Kind::Code => {
                    let size = m.size(TypeRole::Body);
                    let lead = m.leading(size);
                    let pad = sm;
                    let header = m.min_target();
                    let cw = c.measure(size, "M", TextStyle::Mono).max(0.5);
                    let cols = (((w - 2.0 * pad) / cw).floor() as usize).max(1);
                    let top = y;
                    y += header + pad;
                    let mut pos = b.start;
                    let mut first_line = true;
                    for src in &b.code {
                        if !first_line {
                            pos += 1;
                        }
                        first_line = false;
                        let chars: Vec<char> = src.chars().collect();
                        let chunks: Vec<(usize, usize)> = if chars.is_empty() { vec![(0, 0)] } else { (0..chars.len()).step_by(cols).map(|s| (s, (s + cols).min(chars.len()))).collect() };
                        for (s, e) in chunks {
                            let first = lay.words.len();
                            let mut k = s;
                            while k < e {
                                if chars[k].is_whitespace() {
                                    k += 1;
                                    continue;
                                }
                                let mut j = k;
                                while j < e && !chars[j].is_whitespace() {
                                    j += 1;
                                }
                                lay.words.push(WordBox { start: pos + k, end: pos + j, x: (k - s) as f32 * cw, w: (j - k) as f32 * cw, text: chars[k..j].iter().collect(), style: TextStyle::Mono, ink: Ink::Plain });
                                k = j;
                            }
                            lay.lines.push(LineBox { y, h: lead, x0: pad, size, first, last: lay.words.len(), marker: None, marker_x: 0.0, rtl: false, mixed: false });
                            y += lead;
                        }
                        pos += chars.len();
                    }
                    y += pad;
                    lay.boxes.push(BlockBox { y: top, h: y - top, code: true, rtl: false, mark: Mark::None, pic: None });
                }
                Kind::Table => y = self.build_table(c, m, &mut lay, b, y, w),
                kind => {
                    let (role, heading) = match kind {
                        Kind::Heading(1) => (TypeRole::Heading, true),
                        Kind::Heading(2) => (TypeRole::Title, true),
                        Kind::Heading(_) => (TypeRole::Large, true),
                        _ => (TypeRole::Body, false),
                    };
                    let size = m.size(role);
                    let lead = m.leading(size);
                    let indent = |d: usize| d as f32 * m.em(EM_MARK);
                    // F-SDK-7802: a right-to-left block keeps its inset and its marker on the right
                    let rtl = is_rtl_text(&b.spans.iter().map(|s| s.text.as_str()).collect::<String>());
                    let (inset, marker, marker_x) = match kind {
                        Kind::Bullet(d) => {
                            let mw = c.measure(size, "\u{2022}", TextStyle::Regular);
                            (indent(*d) + m.em(EM_MARK), Some("\u{2022}".to_string()), if rtl { w - indent(*d) - mw } else { indent(*d) })
                        }
                        Kind::Quote | Kind::Image(_) => (m.em(EM_MARK), None, 0.0),
                        Kind::Number(d, n) => {
                            let label = format!("{n}.");
                            let mw = c.measure(size, &label, TextStyle::Regular);
                            let col = m.em(EM_MARK).max(mw + xs);
                            (indent(*d) + col, Some(label), if rtl { w - indent(*d) - mw } else { indent(*d) + col - xs - mw })
                        }
                        _ => (0.0, None, 0.0),
                    };
                    let x0 = if rtl { 0.0 } else { inset };
                    let avail = (w - inset).max(size);
                    let top = y;
                    // F-SDK-9975: a picture handed over for this image line stands above its words, which stay as the caption
                    let mut pic = None;
                    if let Kind::Image(k) = kind {
                        if let Some((_, img)) = self.pictures.iter().find(|(n, _)| n == k) {
                            let (iw, ih) = (img.width.max(1) as f32, img.height.max(1) as f32);
                            let room = (w - inset).max(1.0);
                            let k_fit = (room / iw).min(m.em(PICTURE_MAX_EM) / ih).min(1.0);
                            let (pw, ph) = (iw * k_fit, ih * k_fit);
                            pic = Some((pw, ph, *k));
                            y += ph + sm;
                        }
                    }
                    let toks = tokens(&b.spans, heading, b.start);
                    y = wrap_tokens(c, &mut lay, size, lead, &toks, avail, x0, marker, marker_x, y, rtl);
                    let mark = match kind {
                        Kind::Quote => Mark::Quote,
                        Kind::Image(_) => Mark::Image,
                        _ => Mark::None,
                    };
                    lay.boxes.push(BlockBox { y: top, h: y - top, code: false, rtl, mark, pic });
                }
            }
        }
        lay.height = y;
        lay
    }

    /// Draw the text at the top of `area`: the lines that fit whole, in the region. Returns the height the whole text needs, so the app can see
    /// whether it was cut (and put the text in a scroll area, or use [`RichText::draw_in_scroll`], when it was).
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> f32 {
        self.ensure(c, m, area.w);
        let vis = (0.0, area.h);
        self.paint(c, th, m, (area.x, area.y), area.w, vis, area, true);
        self.layout.height
    }

    /// Draw the part of the text that shows in a scroll area's window: call it in the closure of `ScrollArea::draw` with the `View` it gives and the
    /// pane position of the content's top left corner (`(area.x, area.y - view.top)`, for the pointer). Returns the content's height.
    pub fn draw_in_scroll(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view: View, pane_origin: (f32, f32)) -> f32 {
        self.ensure(c, m, view.w);
        let bounds = Rect::new(0.0, view.top, view.w, view.h);
        self.paint(c, th, m, (0.0, 0.0), view.w, (view.top, view.top + view.h), bounds, false);
        self.origin = pane_origin;
        self.bounds = Rect::new(pane_origin.0, pane_origin.1 + view.top, view.w, view.h);
        self.layout.height
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, org: (f32, f32), w: f32, vis: (f32, f32), bounds: Rect, whole: bool) {
        self.origin = org;
        self.bounds = bounds;
        self.touch = m.touch;
        let prev_slots = std::mem::take(&mut self.link_slots);
        self.copy_slots.clear();
        let (sm, target) = (m.gap(Space::Sm), m.min_target());
        let shows = |y: f32, h: f32| if whole { y >= vis.0 - 0.5 && y + h <= vis.1 + 0.5 } else { y + h > vis.0 && y < vis.1 };
        // the body: one region for the screen reader and for a tap that clears the selection
        let top = org.1.max(bounds.y);
        let bottom = (org.1 + self.layout.height).min(bounds.bottom());
        if bottom > top && w > 0.0 && !self.layout.words.is_empty() {
            let value: String = self.doc.plain.iter().take(400).collect();
            c.hit(Rect::new(bounds.x.max(org.0), top, w.min(bounds.w), bottom - top), Hit::new(self.base + A_BODY, "Text", Role::Text).with_value(value.trim_end()).passive());
        }
        // code block backgrounds and their Copy buttons
        let blocks: Vec<(usize, BlockBox)> = self.doc.blocks.iter().enumerate().filter(|(_, b)| b.kind == Kind::Code).map(|(i, _)| i).zip(self.layout.boxes.iter().filter(|b| b.code).cloned()).collect();
        let sl = m.size(TypeRole::Label);
        for (bi, bx) in &blocks {
            if !(bx.y + bx.h > vis.0 && bx.y < vis.1) {
                continue;
            }
            let r = Rect::new(org.0, org.1 + bx.y, w, bx.h);
            c.rrect(r, m.tokens.radius_for(Radius::Sm, r.h), th.well);
            let hy = org.1 + bx.y;
            let header_in = shows(bx.y, target);
            if header_in {
                let cs = m.size(TypeRole::Caption);
                c.text(r.x + sm, hy + ((target - cs) / 2.0).max(0.0), cs, th.dim, "Code", TextStyle::Regular);
                let bw = m.em(4.0).max(c.measure(sl, "Copy", TextStyle::Bold) + 2.0 * m.gap(Space::Lg)).min((w - 2.0 * sm).max(0.0));
                let slot = self.copy_slots.len();
                if (slot as u32) < MAX_COPY && bw > 0.0 && r.right() - sm - bw >= r.x {
                    let br = Rect::new(r.right() - sm - bw, hy, bw, target);
                    widgets::surface(c, th, m, br, th.button, Radius::Md, false);
                    let t = fit(c, sl, "Copy", TextStyle::Bold, (br.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
                    let tw = c.measure(sl, &t, TextStyle::Bold);
                    c.text(br.x + ((br.w - tw) / 2.0).max(0.0), br.y + ((br.h - sl) / 2.0).max(0.0), sl, th.text, &t, TextStyle::Bold);
                    c.hit(br, Hit::new(self.base + A_COPY0 + slot as u32, "Copy code", Role::Button));
                    self.copy_slots.push(*bi);
                }
            }
        }
        // a quote's bar and a rule's line
        for bx in self.layout.boxes.iter().filter(|b| b.mark != Mark::None) {
            if !(bx.y + bx.h > vis.0 && bx.y < vis.1) {
                continue;
            }
            match bx.mark {
                Mark::Quote => {
                    let bw = m.line(Line::Thick);
                    let bx_x = if bx.rtl { org.0 + w - sm / 2.0 - bw } else { org.0 + sm / 2.0 };
                    c.rect(Rect::new(bx_x, org.1 + bx.y, bw, bx.h), th.accent);
                }
                Mark::Image => {
                    // F-SDK-7802: the picture's place: a well behind its name (the widget never fetches the picture)
                    let mut r = Rect::new(org.0, org.1 + bx.y, w, bx.h);
                    if let Some((pw, ph, k)) = bx.pic {
                        // F-SDK-9975: the picture itself, named by its words for a screen reader; the well is behind the caption only
                        if let Some((_, img)) = self.pictures.iter().find(|(n, _)| *n == k) {
                            let pr = Rect::new(org.0 + m.em(EM_MARK), r.y, pw, ph);
                            c.image(pr, img);
                            let alt = self.doc.links.get(k).map(|l| l.text.clone()).unwrap_or_default();
                            c.hit(pr, Hit::new(0, alt, Role::Image));
                        }
                        let cut = ph + sm;
                        r = Rect::new(r.x, r.y + cut, r.w, (r.h - cut).max(0.0));
                    }
                    c.rrect(r, m.tokens.radius_for(Radius::Sm, r.h), th.well);
                }
                Mark::Rule => {
                    let lw = m.line(Line::Hair);
                    c.rect(Rect::new(org.0, org.1 + bx.y + (bx.h - lw) / 2.0, w, lw), th.dim);
                }
                Mark::None => {}
            }
        }
        // the thin lines of tables (F-SDK-7802)
        for &(ry, rx, rw) in &self.layout.rules {
            if ry > vis.0 && ry < vis.1 {
                c.rect(Rect::new(org.0 + rx, org.1 + ry, rw, m.line(Line::Hair)), th.dim);
            }
        }
        // the lines
        let lay = std::mem::take(&mut self.layout);
        let mut link_rects: Vec<(usize, Rect)> = Vec::new();
        for l in lay.lines.iter() {
            if !shows(l.y, l.h) {
                continue;
            }
            let ly = org.1 + l.y;
            let lx = org.0 + l.x0;
            if let Some(mk) = &l.marker {
                c.text(org.0 + l.marker_x, ly, l.size, th.muted, mk, TextStyle::Regular);
            }
            for i in l.first..l.last {
                let wd = &lay.words[i];
                let r = Rect::new(lx + wd.x, ly, wd.w, l.h);
                // the lit and selected rectangle runs on to the next word (to the previous one in a right-to-left line, so the gap is lit too)
                // on a mixed line the word next to this one on the screen is looked for by place, and the gap is filled only towards one that is in the run too
                let nb = if l.mixed {
                    (l.first..l.last).filter(|&j| j != i && lay.words[j].x >= wd.x + wd.w - 0.01).min_by(|&p, &q| lay.words[p].x.partial_cmp(&lay.words[q].x).unwrap_or(std::cmp::Ordering::Equal))
                } else {
                    None
                };
                let span = |run: Option<(usize, usize)>, plain: (f32, f32)| -> (f32, f32) {
                    if !l.mixed {
                        return plain;
                    }
                    match nb.filter(|&j| run.is_some_and(|(a, b)| j >= a && j <= b)) {
                        Some(j) => (r.x, lx + lay.words[j].x),
                        None => (r.x, r.right()),
                    }
                };
                let (r_left, next_x) = if l.rtl {
                    (if i + 1 < l.last { lx + lay.words[i + 1].x + lay.words[i + 1].w } else { r.x }, r.right())
                } else {
                    (r.x, if i + 1 < l.last { lx + lay.words[i + 1].x } else { r.right() })
                };
                if self.lit.is_some_and(|(a, b)| i >= a && i <= b) {
                    let a = th.amber;
                    let (x0, x1) = span(self.lit, (r_left, next_x));
                    c.rect(Rect::new(x0, r.y, x1 - x0, r.h), [a[0], a[1], a[2], LIT_ALPHA]);
                }
                if self.sel.is_some_and(|(a, b)| i >= a && i <= b) {
                    let a = th.accent;
                    let (x0, x1) = span(self.sel, (r_left, next_x));
                    c.rect(Rect::new(x0, r.y, x1 - x0, r.h), [a[0], a[1], a[2], SEL_ALPHA]);
                }
                if wd.ink == Ink::Code {
                    c.rrect(r, m.tokens.radius_for(Radius::Sm, r.h), th.well);
                }
                let ink = match wd.ink {
                    Ink::Plain | Ink::Code => th.text,
                    Ink::Soft => th.muted,
                    Ink::Link(_) => th.accent,
                };
                c.text(r.x, ly, l.size, ink, &wd.text, wd.style);
                if let Ink::Link(k) = wd.ink {
                    let hot = self.hover.is_some_and(|a| a >= self.base + A_LINK0 && prev_slots.get((a - self.base - A_LINK0) as usize) == Some(&k)) || self.focus_link == Some(k);
                    let width = if hot { m.line(Line::Thick) } else { m.line(Line::Hair) };
                    let uy = ly + l.size * 1.1;
                    c.line(r.x, uy, r.x + r.w, uy, width, th.accent);
                    match link_rects.last_mut() {
                        Some((lk, lr)) if *lk == k && (lr.y - ly).abs() < 0.5 => *lr = Rect::new(lr.x, lr.y, r.right() - lr.x, lr.h),
                        _ => link_rects.push((k, r)),
                    }
                }
            }
        }
        // the link regions, after the text so they are on top; each at least the smallest target high and inside the region drawn in
        self.link_places.clear();
        for (k, r) in &link_rects {
            match self.link_places.iter_mut().find(|(x, _)| x == k) {
                Some((_, u)) => {
                    let (x0, y0, x1, y1) = (u.x.min(r.x), u.y.min(r.y), u.right().max(r.right()), u.bottom().max(r.bottom()));
                    *u = Rect::new(x0, y0, x1 - x0, y1 - y0);
                }
                None => self.link_places.push((*k, *r)),
            }
        }
        for (k, r) in link_rects {
            if self.link_slots.len() as u32 >= MAX_SLOTS && !self.link_slots.contains(&k) {
                continue;
            }
            let h = r.h.max(target).min(bounds.h);
            if h <= 0.0 || r.w <= 0.0 {
                continue;
            }
            let y = (r.y + (r.h - h) / 2.0).clamp(bounds.y, (bounds.bottom() - h).max(bounds.y));
            let rr = Rect::new(r.x.max(bounds.x), y, (r.right().min(bounds.right()) - r.x.max(bounds.x)).max(0.0), h);
            if rr.w <= 0.0 {
                continue;
            }
            // one link is one action, however many lines it wraps over
            let slot = match self.link_slots.iter().position(|&x| x == k) {
                Some(p) => p,
                None => {
                    self.link_slots.push(k);
                    self.link_slots.len() - 1
                }
            };
            let action = self.base + A_LINK0 + slot as u32;
            if self.focus_link == Some(k) {
                c.outline(rr, m.tokens.radius_for(Radius::Sm, rr.h), m.tokens.focus_width(), th.accent);
            }
            let link = &self.doc.links[k];
            c.hit(rr, Hit::new(action, link.text.clone(), Role::Link).with_value(link.url.clone()));
        }
        self.layout = lay;
    }
}
