//! The CSS-like text of a skin and a theme (F-SDK-807): a small, strict, in-house format that reads into the same [`Skin`] and
//! [`Theme`] data the `key = value` text does, and writes back to it without loss.
//!
//! ```text
//! /* a comment */
//! theme { name: Dusk; base: dark; accent: #b79cff; }       /* any of the 20 colours; checked by check_theme */
//! skin  { base: futuristic; glow: 1; transitions: on; pair: cyan, magenta; }
//! button.primary:hover { glow: 0.6; radius: 8; fill: linear(accent+10, accent-10); }
//! dialog { radius: lg; line: normal; }
//! bar { glow: 0.5; fill: linear(self+18, self-12); }
//! ```
//!
//! * A **selector** is a widget class (`dialog button card tab row toast picker menu bar`), optionally `.primary` or `.danger` (buttons only)
//!   and optionally `:rest :hover :press :focus :selected`. `skin` and `theme` are the two blocks that are not a widget.
//! * A **declaration** is `name: value;` (the last `;` may be left out). Names take `-` or `_` (`panel-alpha`). Skin names: `base button
//!   primary header footer glow panel-alpha icon-weight transitions pair`. Widget names: `glow shadow radius fill` (and `line button` on a
//!   plain class). `base` comes first in a skin: it starts from a preset and everything after changes one thing.
//! * A colour is a theme colour (`accent card panel ...`) with a shade (`accent+12`, `card-8`) or `#rrggbb`. `fill` is `linear(top, bottom)`.
//! * **Strict**: an unknown name, class, state, value or a missing brace is an error with its line and column; every error is reported
//!   together, and nothing is returned when there is one. A filled surface whose text would read below 4.5 to 1 (in the sheet's theme, or in
//!   Dark and Light when the sheet has none) is refused too. At most 8192 bytes. Never panics.

use iyakki_uikit::theme::{Theme, DARK, LIGHT};

use crate::effects::check_skin;
use crate::skin::{parse_theme, Skin};

/// A worked sheet (the bench shows it): the Dusk theme, the futuristic skin a little brighter and a lit main button.
pub const SAMPLE_SHEET: &str = "theme { name: Dusk; base: dark; bg-top: #17112b; bg-bottom: #100b22; card: #231a42; card-hover: #2d2254; card-sel: #382b68;\n  border: #54469a; accent: #b79cff; panel: #1e1738; field: #1a1433; well: #150f2b; button: #281e4b; button-hot: #382b68; }\n\
skin { base: futuristic; glow: 1.5; }\nbutton.primary:hover { glow: 2.5; fill: linear(accent+14, accent-4); }\nbar { glow: 1; }\n";

/// The biggest text read.
pub const MAX_BYTES: usize = 8192;

/// One reason a text was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CssError {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

impl std::fmt::Display for CssError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.col, self.msg)
    }
}

/// What a text holds: its theme (when it has a `theme` block) and its skin.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub theme: Option<Theme>,
    pub skin: Skin,
}

struct Scan {
    ch: Vec<char>,
    at: usize,
    line: usize,
    col: usize,
}

impl Scan {
    fn peek(&self) -> Option<char> {
        self.ch.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    /// Skip white space and `/* */` comments. An unterminated comment is an error.
    fn skip(&mut self, errs: &mut Vec<CssError>) {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.bump();
            }
            if self.peek() == Some('/') && self.ch.get(self.at + 1) == Some(&'*') {
                let (line, col) = (self.line, self.col);
                self.bump();
                self.bump();
                loop {
                    match self.bump() {
                        Some('*') if self.peek() == Some('/') => {
                            self.bump();
                            break;
                        }
                        Some(_) => {}
                        None => {
                            errs.push(CssError { line, col, msg: "this comment is never closed (*/)".into() });
                            return;
                        }
                    }
                }
            } else {
                return;
            }
        }
    }

    /// Read up to (not including) one of `stops`; `(text, line, col)` of its first character.
    fn until(&mut self, stops: &[char]) -> (String, usize, usize) {
        let (line, col) = (self.line, self.col);
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if stops.contains(&c) {
                break;
            }
            s.push(c);
            self.bump();
        }
        (s, line, col)
    }
}

/// Read a text. Every problem is returned together with its line and column.
pub fn parse(text: &str) -> Result<Sheet, Vec<CssError>> {
    if text.len() > MAX_BYTES {
        return Err(vec![CssError { line: 1, col: 1, msg: format!("the text is bigger than {MAX_BYTES} bytes") }]);
    }
    let mut errs = Vec::new();
    let mut sc = Scan { ch: text.chars().collect(), at: 0, line: 1, col: 1 };
    let mut skin = Skin::classic();
    let mut theme_text = String::new();
    let mut theme_at = (1, 1);
    let mut seen: Vec<(String, usize, usize)> = Vec::new();
    loop {
        sc.skip(&mut errs);
        if sc.peek().is_none() {
            break;
        }
        let (sel, sl, scol) = sc.until(&['{', '}', ';']);
        if sc.peek() != Some('{') {
            errs.push(CssError { line: sl, col: scol, msg: format!("`{}` is not followed by {{: write `selector {{ name: value; }}`", sel.trim()) });
            sc.bump(); // recover: skip the stray character
            continue;
        }
        sc.bump();
        let sel = sel.trim().to_string();
        let known = match probe(&sel) {
            Ok(()) => true,
            Err(m) => {
                errs.push(CssError { line: sl, col: scol, msg: m });
                false
            }
        };
        if sel == "theme" {
            theme_at = (sl, scol);
        }
        seen.push((sel.clone(), sl, scol));
        loop {
            sc.skip(&mut errs);
            match sc.peek() {
                None => {
                    errs.push(CssError { line: sl, col: scol, msg: format!("`{sel}` is never closed: add }}") });
                    break;
                }
                Some('}') => {
                    sc.bump();
                    break;
                }
                Some(';') => {
                    sc.bump();
                }
                Some(_) => {
                    let (name, nl, nc) = sc.until(&[':', ';', '}', '{']);
                    if sc.peek() != Some(':') {
                        errs.push(CssError { line: nl, col: nc, msg: format!("`{}` needs a value: write `name: value;`", name.trim()) });
                        if sc.peek() == Some('{') {
                            sc.bump();
                        }
                        continue;
                    }
                    sc.bump();
                    sc.skip(&mut errs);
                    let (value, vl, vc) = sc.until(&[';', '}']);
                    let (name, value) = (name.trim().replace('-', "_"), value.trim().to_string());
                    if value.is_empty() {
                        errs.push(CssError { line: vl, col: vc, msg: format!("`{name}` has no value") });
                        continue;
                    }
                    if !known {
                        continue; // already reported at the selector
                    }
                    if sel == "theme" {
                        theme_text.push_str(&format!("{name} = {value}\n"));
                    } else {
                        let key = if sel == "skin" { name.clone() } else { format!("{sel}.{name}") };
                        if let Err(m) = skin.set(&key, &value) {
                            errs.push(CssError { line: nl, col: nc, msg: format!("`{name}`: {m}") });
                        }
                    }
                }
            }
        }
    }
    let theme = if theme_text.is_empty() {
        None
    } else {
        match parse_theme(&theme_text) {
            Ok(t) => Some(t),
            Err(m) => {
                errs.extend(m.into_iter().map(|msg| CssError { line: theme_at.0, col: theme_at.1, msg: format!("theme: {msg}") }));
                None
            }
        }
    };
    if errs.is_empty() {
        let grounds: Vec<Theme> = theme.map_or_else(|| vec![DARK, LIGHT], |t| vec![t]);
        for t in &grounds {
            for p in check_skin(&skin, t) {
                let sel = p.selector();
                let (line, col) = seen.iter().find(|(s, _, _)| *s == sel).or_else(|| seen.iter().find(|(s, _, _)| *s == p.class.key())).map_or((1, 1), |(_, l, c)| (*l, *c));
                errs.push(CssError { line, col, msg: format!("`{sel}`: {}", p.what) });
            }
        }
        errs.dedup();
    }
    if errs.is_empty() { Ok(Sheet { theme, skin }) } else { Err(errs) }
}

/// Whether a selector is `skin`, `theme` or a widget (`class`, `class.variant`, `class:state`, `class.variant:state`); else what is wrong.
fn probe(sel: &str) -> Result<(), String> {
    if sel == "skin" || sel == "theme" {
        return Ok(());
    }
    if sel.is_empty() {
        return Err("write a selector before {: a widget class such as button, or skin, or theme".into());
    }
    Skin::classic().set(&format!("{sel}.glow"), "0").map_err(|m| format!("`{sel}`: {m}"))
}

/// The skin as a text: the `skin` block (every name), then a block for every selector that is set. `parse(to_css(s))` gives `s` again.
pub fn to_css(skin: &Skin) -> String {
    let mut skin_lines = String::new();
    let mut blocks: Vec<(String, String)> = Vec::new();
    for line in skin.to_text().lines() {
        let Some((k, v)) = line.split_once(" = ") else { continue };
        match k.rsplit_once('.') {
            None => skin_lines.push_str(&format!("  {}: {v};\n", k.replace('_', "-"))),
            Some((sel, prop)) => match blocks.iter_mut().find(|(s, _)| s == sel) {
                Some((_, b)) => b.push_str(&format!("  {prop}: {v};\n")),
                None => blocks.push((sel.to_string(), format!("  {prop}: {v};\n"))),
            },
        }
    }
    let mut out = format!("/* IYAKKI skin */\nskin {{\n{skin_lines}}}\n");
    for (sel, body) in blocks {
        out.push_str(&format!("{sel} {{\n{body}}}\n"));
    }
    out
}
