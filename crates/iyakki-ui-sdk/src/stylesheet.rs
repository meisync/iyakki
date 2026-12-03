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
//!   primary header footer glow panel-alpha icon-weight transitions pair scrim-alpha fullscreen-below scale-from scroll-divider`. Widget names: `glow shadow radius fill` (and `line button` on a
//!   plain class). `base` comes first in a skin: it starts from a preset and everything after changes one thing.
//! * A colour is a theme colour (`accent card panel ...`) with a shade (`accent+12`, `card-8`) or `#rrggbb`. `fill` is `linear(top, bottom)`.
//! * **Variables** (F-SDK-807): `:root { --brand: #b79cff; }` names a value and `var(--brand)` stands for it in every later value (a name is two dashes, then letters,
//!   digits, `-` or `_`; at most 32 variables of at most 64 characters; one that is not defined yet is an error). They are put in place when the text is read:
//!   `to_css` writes the values, never the names.
//! * **`@media`** (F-SDK-807): `@media (max-width: 480) { skin { glow: 0.2; } button { radius: 4; } }` holds blocks that apply only when the pane is at most (or, with
//!   `min-width`, at least) that many logical pixels wide: read with [`parse_for`]`(text, Some(width))`; [`parse`] reads for a wide screen. Put in place on
//!   reading, so `to_css` never writes one. A `fill` may run across: `linear(to right, left, right)` (`to bottom` is the default), or radial: `radial(centre, edge)` (lane W6-1).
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
/// Variables (`:root { --name: value; }`, F-SDK-807): how many a text may define and how long a value may be.
pub const MAX_VARS: usize = 32;
pub const MAX_VAR_LEN: usize = 64;

/// Put the value of each `var(--name)` in `value`. A name that is not defined (yet), a call that is not closed or a name that is not one is an error in
/// words. One pass: a value already holds its own variables in place when it is defined, so nothing is read twice and nothing can loop.
fn resolve(value: &str, vars: &[(String, String)]) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("var(") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 4..];
        let end = after.find(')').ok_or("`var(` is never closed: write var(--name)")?;
        let name = after[..end].trim();
        if !name.starts_with("--") {
            return Err(format!("`{name}` is not a variable name: write var(--name)"));
        }
        let v = vars.iter().find(|(n, _)| n == name).ok_or_else(|| format!("the variable `{name}` is not defined (define it in a :root block before it is used)"))?;
        out.push_str(&v.1);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Whether `n` is a variable name: two dashes, then letters, digits, `-` or `_`.
fn var_name(n: &str) -> bool {
    n.len() > 2 && n.starts_with("--") && n[2..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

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

/// Whether the pane `width` matches the condition of an `@media` rule: `(max-width: 480)` or `(min-width: 900)` (a number of logical pixels, `px` allowed).
/// No width means a wide screen: a `min-width` block matches and a `max-width` block does not. A condition that is not one is an error in words.
fn media_matches(cond: &str, width: Option<f32>) -> Result<bool, String> {
    let inner = cond.trim().strip_prefix('(').and_then(|r| r.strip_suffix(')')).ok_or("write @media (max-width: 480) or @media (min-width: 900)")?;
    let (name, value) = inner.split_once(':').ok_or("write @media (max-width: 480) or @media (min-width: 900)")?;
    let n: f32 = value.trim().trim_end_matches("px").trim().parse().map_err(|_| format!("`{}` is not a width: write a number such as 480", value.trim()))?;
    if !n.is_finite() || n < 0.0 {
        return Err(format!("`{}` is not a width: write a number such as 480", value.trim()));
    }
    match name.trim() {
        "max-width" => Ok(width.is_some_and(|w| w <= n)),
        "min-width" => Ok(width.is_none_or(|w| w >= n)),
        other => Err(format!("`{other}` is not known: an @media rule has max-width or min-width")),
    }
}

/// Read a text for a wide screen (an `@media (min-width: ..)` block applies, a `max-width` one does not). Every problem is returned together with its
/// line and column.
pub fn parse(text: &str) -> Result<Sheet, Vec<CssError>> {
    parse_for(text, None)
}

/// Read a text for a pane `width` logical pixels wide (F-SDK-807, lane S3): `@media (max-width: N) { ... }` and `@media (min-width: N) { ... }` blocks
/// apply when the width matches and are put in place on reading, like variables, so `to_css` writes the chosen values and never an `@media` rule. A block
/// that does not match is still read and checked strictly (a mistake in it is an error with its line and column). One level only: no `@media` inside
/// `@media`, and no `theme` block inside one.
pub fn parse_for(text: &str, width: Option<f32>) -> Result<Sheet, Vec<CssError>> {
    if text.len() > MAX_BYTES {
        return Err(vec![CssError { line: 1, col: 1, msg: format!("the text is bigger than {MAX_BYTES} bytes") }]);
    }
    let mut errs = Vec::new();
    let mut sc = Scan { ch: text.chars().collect(), at: 0, line: 1, col: 1 };
    let mut skin = Skin::classic();
    let mut theme_text = String::new();
    let mut theme_at = (1, 1);
    let mut seen: Vec<(String, usize, usize)> = Vec::new();
    let mut vars: Vec<(String, String)> = Vec::new();
    // inside an @media block: whether it matches, and where it began; `scratch` takes what a block that does not match says, so it is still checked
    let mut media: Option<(bool, usize, usize)> = None;
    let mut scratch = Skin::classic();
    loop {
        sc.skip(&mut errs);
        if sc.peek().is_none() {
            if let Some((_, l, c)) = media {
                errs.push(CssError { line: l, col: c, msg: "the @media rule is never closed: add }".into() });
            }
            break;
        }
        if sc.peek() == Some('}') && media.is_some() {
            sc.bump();
            media = None;
            continue;
        }
        let (sel, sl, scol) = sc.until(&['{', '}', ';']);
        if sel.trim_start().starts_with("@media") && sc.peek() == Some('{') {
            sc.bump();
            if media.is_some() {
                errs.push(CssError { line: sl, col: scol, msg: "an @media rule cannot hold another @media rule".into() });
            }
            let on = match media_matches(sel.trim_start().trim_start_matches("@media"), width) {
                Ok(b) => b,
                Err(m) => {
                    errs.push(CssError { line: sl, col: scol, msg: m });
                    false
                }
            };
            media = Some((on, sl, scol));
            continue;
        }
        if sc.peek() != Some('{') {
            errs.push(CssError { line: sl, col: scol, msg: format!("`{}` is not followed by {{: write `selector {{ name: value; }}`", sel.trim()) });
            sc.bump(); // recover: skip the stray character
            continue;
        }
        sc.bump();
        let sel = sel.trim().to_string();
        if sel == "theme" && media.is_some() {
            errs.push(CssError { line: sl, col: scol, msg: "a theme block cannot be inside an @media rule".into() });
        }
        let known = match if sel == ":root" { Ok(()) } else { probe(&sel) } {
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
                    let raw_name = name.trim().to_string();
                    let (name, value) = (name.trim().replace('-', "_"), value.trim().to_string());
                    if value.is_empty() {
                        errs.push(CssError { line: vl, col: vc, msg: format!("`{name}` has no value") });
                        continue;
                    }
                    // F-SDK-807 (lane M1): a `:root` block defines variables; every other value has its `var(--name)` put in place
                    if sel == ":root" {
                        if !var_name(&raw_name) {
                            errs.push(CssError { line: nl, col: nc, msg: format!("`{raw_name}` is not a variable name: it starts with two dashes (--brand) and holds letters, digits, - and _") });
                        } else if vars.len() >= MAX_VARS && !vars.iter().any(|(n, _)| *n == raw_name) {
                            errs.push(CssError { line: nl, col: nc, msg: format!("more than {MAX_VARS} variables") });
                        } else {
                            match resolve(&value, &vars) {
                                Ok(v) if v.len() > MAX_VAR_LEN => errs.push(CssError { line: vl, col: vc, msg: format!("the value of `{raw_name}` is longer than {MAX_VAR_LEN} characters") }),
                                Ok(v) => {
                                    vars.retain(|(n, _)| *n != raw_name);
                                    vars.push((raw_name, v));
                                }
                                Err(m) => errs.push(CssError { line: vl, col: vc, msg: m }),
                            }
                        }
                        continue;
                    }
                    let value = match resolve(&value, &vars) {
                        Ok(v) => v,
                        Err(m) => {
                            errs.push(CssError { line: vl, col: vc, msg: format!("`{name}`: {m}") });
                            continue;
                        }
                    };
                    if !known {
                        continue; // already reported at the selector
                    }
                    if sel == "theme" {
                        theme_text.push_str(&format!("{name} = {value}\n"));
                    } else {
                        let key = if sel == "skin" { name.clone() } else { format!("{sel}.{name}") };
                        let target = if media.is_none_or(|(on, _, _)| on) { &mut skin } else { &mut scratch };
                        if let Err(m) = target.set(&key, &value) {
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
