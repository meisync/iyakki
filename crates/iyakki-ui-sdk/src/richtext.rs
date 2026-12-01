//! `RichText`: a block of formatted text from a small Markdown subset, wrapped at any width, with links, selection, copy and lit words
//! (F-SDK-620, shared widget W10). It is what a chat message, a help page or a read-aloud reply is drawn with; [`crate::chatview`] keeps its own plain
//! wrapping until it is moved onto this.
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
//! A marker that is never closed is shown as it was written. Nothing else is read as markup, so any text at all is safe to give it. The text is
//! cut at [`MAX_CHARS`] characters. Italic text is drawn in the muted colour (the canvas has no italic face).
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
}

#[derive(Clone, Debug)]
struct Block {
    kind: Kind,
    spans: Vec<Span>,
    /// The lines of a code block.
    code: Vec<String>,
    /// Where the block's text starts in the plain text (in characters).
    start: usize,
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
        let start = doc.plain.len();
        match kind {
            Kind::Gap => {}
            Kind::Code => doc.plain.extend(lines.join("\n").chars()),
            _ => spans.iter().for_each(|s| doc.plain.extend(s.text.chars())),
        }
        doc.plain.push('\n');
        doc.blocks.push(Block { kind, spans, code: lines, start });
    };
    for raw in text.lines() {
        let line: String = raw.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        let t = line.trim_start();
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
}

#[derive(Clone, Debug)]
struct BlockBox {
    y: f32,
    h: f32,
    code: bool,
}

#[derive(Default)]
struct Layout {
    lines: Vec<LineBox>,
    words: Vec<WordBox>,
    boxes: Vec<BlockBox>,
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
        let style = if sp.code { TextStyle::Mono } else if sp.bold || heading { TextStyle::Bold } else { TextStyle::Regular };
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
    lit: Option<(usize, usize)>,
    hover: Option<u32>,
    focus_link: Option<usize>,
    /// What the last drawing showed: the link behind each link action, the code block behind each Copy action, where the content's corner was and
    /// the region it drew in.
    link_slots: Vec<usize>,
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
            lit: None,
            hover: None,
            focus_link: None,
            link_slots: Vec::new(),
            copy_slots: Vec::new(),
            origin: (0.0, 0.0),
            bounds: Rect::default(),
            touch: false,
        }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// Replace the text. The selection, the lit words and the link the keyboard is on are dropped when the text is not the same.
    pub fn set_text(&mut self, text: &str) {
        if text == self.src {
            return;
        }
        self.src = text.to_string();
        self.doc = parse(text);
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

    /// The height of the whole text at the last drawing (0 before the first).
    pub fn height(&self) -> f32 {
        self.layout.height
    }

    /// The pointer's hit region (`cx.hover.action`) so the link under it is lit.
    pub fn set_hover(&mut self, action: Option<u32>) {
        self.hover = action;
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
        let at = lay.lines.partition_point(|l| l.y + l.h <= cy).min(lay.lines.len().saturating_sub(1));
        // the nearest line that has words
        let with_words = |i: usize| lay.lines[i].last > lay.lines[i].first;
        let li = (0..lay.lines.len()).filter(|&i| with_words(i)).min_by_key(|&i| (i as i64 - at as i64).abs())?;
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
                            lay.lines.push(LineBox { y, h: lead, x0: pad, size, first, last: lay.words.len(), marker: None, marker_x: 0.0 });
                            y += lead;
                        }
                        pos += chars.len();
                    }
                    y += pad;
                    lay.boxes.push(BlockBox { y: top, h: y - top, code: true });
                }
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
                    let (x0, marker, marker_x) = match kind {
                        Kind::Bullet(d) => (indent(*d) + m.em(EM_MARK), Some("\u{2022}".to_string()), indent(*d)),
                        Kind::Number(d, n) => {
                            let label = format!("{n}.");
                            let mw = c.measure(size, &label, TextStyle::Regular);
                            let col = m.em(EM_MARK).max(mw + xs);
                            (indent(*d) + col, Some(label), indent(*d) + col - xs - mw)
                        }
                        _ => (0.0, None, 0.0),
                    };
                    let avail = (w - x0).max(size);
                    let top = y;
                    let toks = tokens(&b.spans, heading, b.start);
                    let space_w = |c: &mut dyn Canvas, t: &Tok| c.measure(size, " ", t.style) * t.text.chars().count() as f32;
                    let (mut x, mut pending) = (0.0f32, 0.0f32);
                    let mut first = lay.words.len();
                    let mut marker = marker;
                    let finish = |lay: &mut Layout, first: &mut usize, y: &mut f32, marker: &mut Option<String>| {
                        lay.lines.push(LineBox { y: *y, h: lead, x0, size, first: *first, last: lay.words.len(), marker: marker.take(), marker_x });
                        *y += lead;
                        *first = lay.words.len();
                    };
                    for t in &toks {
                        if t.space {
                            if lay.words.len() > first {
                                pending += space_w(c, t);
                            }
                            continue;
                        }
                        let chars: Vec<char> = t.text.chars().collect();
                        let ww = c.measure(size, &t.text, t.style);
                        if lay.words.len() > first && x + pending + ww > avail {
                            finish(&mut lay, &mut first, &mut y, &mut marker);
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
                                    finish(&mut lay, &mut first, &mut y, &mut marker);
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
                    finish(&mut lay, &mut first, &mut y, &mut marker);
                    lay.boxes.push(BlockBox { y: top, h: y - top, code: false });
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
            c.hit(Rect::new(bounds.x.max(org.0), top, w.min(bounds.w), bottom - top), Hit::new(self.base + A_BODY, "Text", Role::Text).with_value(value.trim_end()));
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
                let next_x = if i + 1 < l.last { lx + lay.words[i + 1].x } else { r.right() };
                if self.lit.is_some_and(|(a, b)| i >= a && i <= b) {
                    let a = th.amber;
                    c.rect(Rect::new(r.x, r.y, next_x - r.x, r.h), [a[0], a[1], a[2], LIT_ALPHA]);
                }
                if self.sel.is_some_and(|(a, b)| i >= a && i <= b) {
                    let a = th.accent;
                    c.rect(Rect::new(r.x, r.y, next_x - r.x, r.h), [a[0], a[1], a[2], SEL_ALPHA]);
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
