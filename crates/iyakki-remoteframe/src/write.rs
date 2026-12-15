//! The page model as HTML the person's browser can draw safely: no script, no style attribute, no `href` or `src` that leaves this machine. Every
//! piece of text is escaped; every link and picture is a token the frame knows ([`Rewriter`]).

use iyakki_web::{Block, Doc, Span, TextBlock};

/// What the writer asks of the frame for each address on the page.
pub trait Rewriter {
    /// The address a link on the page becomes (`None`: the link cannot be followed in a frame; its words are shown without it).
    fn link(&mut self, href: &str) -> Option<String>;
    /// The address a picture becomes (`None`: the picture is not shown; its alternative words are).
    fn image(&mut self, src: &str) -> Option<String>;
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

const MAX_DEPTH: usize = 24;

struct W<'a> {
    doc: &'a Doc,
    rw: &'a mut dyn Rewriter,
    out: String,
    budget: usize,
    forms: bool,
    cut: bool,
}

impl W<'_> {
    fn room(&mut self) -> bool {
        if self.out.len() > self.budget {
            self.cut = true;
        }
        !self.cut
    }

    fn span(&mut self, s: &Span) {
        if let Some(i) = s.image {
            if let Some(img) = self.doc.images.get(i) {
                match self.rw.image(&img.src) {
                    Some(u) => {
                        let wh = match (img.width, img.height) {
                            (Some(w), Some(h)) if (1..=4000).contains(&w) && (1..=4000).contains(&h) => format!(" width=\"{w}\" height=\"{h}\""),
                            _ => String::new(),
                        };
                        self.out.push_str(&format!("<img src=\"{}\" alt=\"{}\"{wh} loading=\"lazy\">", esc(&u), esc(&img.alt)));
                    }
                    None => self.out.push_str(&format!("<span class=\"dim\">[picture{}{}]</span>", if img.alt.is_empty() { "" } else { ": " }, esc(&img.alt))),
                }
            }
            return;
        }
        if s.control.is_some() {
            self.forms = true;
            self.out.push_str("<span class=\"dim\">[form field]</span>");
            return;
        }
        if s.text.is_empty() {
            return;
        }
        let mut open = String::new();
        let mut close = String::new();
        let mut wrap = |tag: &str| {
            open.push_str(&format!("<{tag}>"));
            close.insert_str(0, &format!("</{tag}>"));
        };
        if s.style.bold {
            wrap("b");
        }
        if s.style.italic {
            wrap("i");
        }
        if s.style.code {
            wrap("code");
        }
        if s.style.strike {
            wrap("s");
        }
        let text = esc(&s.text);
        let link = s.link.and_then(|l| self.doc.links.get(l)).map(|h| h.trim());
        match link {
            Some(h) if h.starts_with('#') && h.len() < 200 && h[1..].chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c)) => {
                self.out.push_str(&format!("{open}<a href=\"{}\">{text}</a>{close}", esc(h)))
            }
            Some(h) => match self.rw.link(h) {
                Some(u) => self.out.push_str(&format!("{open}<a href=\"{}\" rel=\"noreferrer\">{text}</a>{close}", esc(&u))),
                None => self.out.push_str(&format!("{open}{text}{close}")),
            },
            None => self.out.push_str(&format!("{open}{text}{close}")),
        }
    }

    fn text(&mut self, t: &TextBlock) {
        let (open, close) = match t.level {
            1..=6 => (format!("<h{}>", t.level), format!("</h{}>", t.level)),
            _ if t.quote => ("<blockquote>".to_string(), "</blockquote>".to_string()),
            _ if !t.marker.is_empty() => (format!("<p class=\"li i{}\"><span class=\"mk\">{}</span> ", t.indent.min(6), esc(&t.marker)), "</p>".to_string()),
            _ => ("<p>".to_string(), "</p>".to_string()),
        };
        self.out.push_str(&open);
        for s in &t.spans {
            self.span(s);
        }
        self.out.push_str(&close);
        self.out.push('\n');
    }

    fn blocks(&mut self, bs: &[Block], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for b in bs {
            if !self.room() {
                return;
            }
            match b {
                Block::Text(t) => self.text(t),
                Block::Pre(p) => self.out.push_str(&format!("<pre>{}</pre>\n", esc(p))),
                Block::Rule => self.out.push_str("<hr>\n"),
                Block::Box(k) => {
                    self.out.push_str("<div>");
                    self.blocks(&k.children, depth + 1);
                    self.out.push_str("</div>\n");
                }
                Block::Row(r) => {
                    self.out.push_str("<div class=\"row\">");
                    for c in &r.cols {
                        self.out.push_str("<div class=\"col\">");
                        self.blocks(&c.blocks, depth + 1);
                        self.out.push_str("</div>");
                    }
                    self.out.push_str("</div>\n");
                }
                Block::Table(t) => {
                    self.out.push_str("<table>");
                    for row in &t.rows {
                        self.out.push_str("<tr>");
                        for c in row {
                            self.out.push_str(&format!("<td colspan=\"{}\" rowspan=\"{}\">", c.colspan.clamp(1, 50), c.rowspan.clamp(1, 50)));
                            self.blocks(&c.blocks, depth + 1);
                            self.out.push_str("</td>");
                        }
                        self.out.push_str("</tr>");
                    }
                    self.out.push_str("</table>\n");
                }
                Block::Mark { .. } => {}
            }
        }
    }
}

/// The result of writing a page.
pub struct Written {
    pub body: String,
    /// The page had form fields, which a frame does not send.
    pub forms: bool,
    /// The page was longer than the limit and was cut.
    pub cut: bool,
}

/// The `<body>` of a frame page for `doc`, at most about `budget` bytes.
pub fn body(doc: &Doc, rw: &mut dyn Rewriter, budget: usize) -> Written {
    let mut w = W { doc, rw, out: String::new(), budget, forms: false, cut: false };
    w.blocks(&doc.blocks, 0);
    Written { body: w.out, forms: w.forms, cut: w.cut || doc.truncated }
}

/// The fixed style sheet (served at `/frame/style.css`, so the page needs no inline style).
pub const STYLE: &str = "html{color-scheme:light dark}body{font:16px/1.5 system-ui,sans-serif;margin:0;padding:12px 16px;max-width:60em;overflow-wrap:anywhere}\
h1,h2,h3,h4,h5,h6{line-height:1.25}img{max-width:100%;height:auto}pre{overflow:auto;padding:8px;border:1px solid CanvasText}code{font-family:ui-monospace,monospace}\
blockquote{margin:8px 0;padding-left:12px;border-left:3px solid GrayText}table{border-collapse:collapse}td{border:1px solid GrayText;padding:2px 6px;vertical-align:top}\
.li{margin:2px 0}.i1{margin-left:1.5em}.i2{margin-left:3em}.i3{margin-left:4.5em}.i4{margin-left:6em}.i5{margin-left:7.5em}.i6{margin-left:9em}.mk{opacity:.7}\
.dim{opacity:.7}.row{display:flex;flex-wrap:wrap;gap:12px}.col{flex:1 1 12em}.note{margin:12px 0;padding:8px;border:1px solid GrayText}";
