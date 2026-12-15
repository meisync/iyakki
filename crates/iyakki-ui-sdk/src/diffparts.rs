//! The arithmetic of the `DiffView` extras (F-SDK-2106): the pairing of lines for the side-by-side layout, the words that differ inside a changed line,
//! and the syntax pieces of a line. Plain functions over text, nothing is drawn here.

use crate::git::{DiffLine, LineKind};

/// How the lines are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DiffLayout {
    /// One column: removed lines above the added ones (the default).
    #[default]
    Unified,
    /// Two columns: the old text on the left, the new on the right; a run of removed lines sits beside the run of added lines that replaces it.
    Side,
}

/// What a piece of a line is, for the syntax colours (a line at a time: a comment or a string that goes on over several lines is not followed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Comment,
    Str,
    Num,
    Keyword,
}

/// One row of the side-by-side view: the index (into the file's lines) of the line on the left and of the line on the right. A context line sits on
/// both sides; a hunk or meta line has the same index on both (and is drawn across); a removed line has none on the right when nothing replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideRow {
    pub left: Option<usize>,
    pub right: Option<usize>,
}

/// Pair the lines of a file for the side-by-side view: each run of removed lines is set beside the run of added lines that follows it.
pub fn side_rows(lines: &[DiffLine]) -> Vec<SideRow> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match lines[i].kind {
            LineKind::Del => {
                let ds = i;
                while i < lines.len() && lines[i].kind == LineKind::Del {
                    i += 1;
                }
                let adds = i;
                while i < lines.len() && lines[i].kind == LineKind::Add {
                    i += 1;
                }
                let (nd, na) = (adds - ds, i - adds);
                for k in 0..nd.max(na) {
                    out.push(SideRow { left: (k < nd).then_some(ds + k), right: (k < na).then_some(adds + k) });
                }
            }
            LineKind::Add => {
                out.push(SideRow { left: None, right: Some(i) });
                i += 1;
            }
            LineKind::Ctx | LineKind::Hunk | LineKind::Meta => {
                out.push(SideRow { left: Some(i), right: Some(i) });
                i += 1;
            }
        }
    }
    out
}

fn word_class(c: char) -> u8 {
    if c.is_alphanumeric() || c == '_' {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}

/// The words of a line as (start, end) in characters: a run of letters and digits, a run of blanks, or one mark.
fn words(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let k = word_class(chars[i]);
        let mut j = i + 1;
        if k < 2 {
            while j < chars.len() && word_class(chars[j]) == k {
                j += 1;
            }
        }
        out.push((i, j));
        i = j;
    }
    out
}

/// The part of a changed line that differs from the line it replaces, as a range of characters on each side (`None` for a side that has nothing
/// different, for example the old side when the new line only added text). The comparison is by words: the words the two lines share at the start
/// and at the end are left out, what is between them is marked.
pub fn word_marks(old: &str, new: &str) -> (Option<(usize, usize)>, Option<(usize, usize)>) {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (wa, wb) = (words(&a), words(&b));
    let same = |x: (usize, usize), y: (usize, usize)| a[x.0..x.1] == b[y.0..y.1];
    let mut pre = 0;
    while pre < wa.len() && pre < wb.len() && same(wa[pre], wb[pre]) {
        pre += 1;
    }
    let mut suf = 0;
    while suf < wa.len() - pre && suf < wb.len() - pre && same(wa[wa.len() - 1 - suf], wb[wb.len() - 1 - suf]) {
        suf += 1;
    }
    let span = |w: &[(usize, usize)], len: usize| -> Option<(usize, usize)> {
        if pre + suf >= w.len() {
            return None;
        }
        let from = w[pre].0;
        let to = w[w.len() - 1 - suf].1;
        (to > from && to <= len).then_some((from, to))
    };
    (span(&wa, a.len()), span(&wb, b.len()))
}

/// The file kind a name belongs to for the syntax colours (`""` when it is not one the view knows).
pub fn language_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "ts" | "tsx" | "jsx" => "js",
        "c" | "h" | "cc" | "cpp" | "hpp" | "java" | "go" | "cs" => "c",
        "sh" | "bash" | "toml" | "yaml" | "yml" => "hash",
        _ => "",
    }
}

fn keywords(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" => &[
            "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "use", "mod", "match", "if", "else", "for", "while", "loop", "return", "self",
            "Self", "const", "static", "as", "in", "where", "async", "await", "move", "true", "false",
        ],
        "python" => &[
            "def", "class", "import", "from", "return", "if", "elif", "else", "for", "while", "in", "not", "and", "or", "with", "as", "try", "except",
            "raise", "None", "True", "False", "lambda", "pass",
        ],
        "js" => &[
            "function", "const", "let", "var", "return", "if", "else", "for", "while", "class", "import", "export", "from", "new", "this", "async",
            "await", "true", "false", "null", "type", "interface",
        ],
        "c" => &[
            "int", "char", "void", "return", "if", "else", "for", "while", "struct", "class", "static", "const", "func", "package", "import", "var",
            "new", "public", "private", "true", "false", "nil", "null",
        ],
        "hash" => &["if", "then", "else", "fi", "for", "do", "done", "case", "esac", "function", "true", "false", "export"],
        _ => &[],
    }
}

/// The pieces of one line that are a comment, a quoted string, a number or a keyword, as (start, end, kind) in characters, in order and not
/// overlapping. `lang` is what [`language_of`] gave; an unknown language gives none.
pub fn syntax_spans(lang: &str, line: &str) -> Vec<(usize, usize, Tok)> {
    let kws = keywords(lang);
    if kws.is_empty() {
        return Vec::new();
    }
    let c: Vec<char> = line.chars().collect();
    let marker: &str = match lang {
        "python" | "hash" => "#",
        _ => "//",
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let rest: String = c[i..c.len().min(i + marker.chars().count())].iter().collect();
        if rest == marker {
            out.push((i, c.len(), Tok::Comment));
            break;
        }
        if c[i] == '"' || (c[i] == '\'' && lang != "rust") {
            let q = c[i];
            let mut j = i + 1;
            while j < c.len() && c[j] != q {
                j += if c[j] == '\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(c.len());
            out.push((i, end, Tok::Str));
            i = end;
        } else if c[i].is_ascii_digit() && (i == 0 || word_class(c[i - 1]) != 0) {
            let mut j = i;
            while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '.' || c[j] == '_') {
                j += 1;
            }
            out.push((i, j, Tok::Num));
            i = j;
        } else if word_class(c[i]) == 0 {
            let mut j = i;
            while j < c.len() && word_class(c[j]) == 0 {
                j += 1;
            }
            let w: String = c[i..j].iter().collect();
            if kws.contains(&w.as_str()) {
                out.push((i, j, Tok::Keyword));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::parse_unified;

    fn lines(text: &str) -> Vec<DiffLine> {
        parse_unified(&format!("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,4 +1,4 @@\n{text}")).files.remove(0).lines
    }

    #[test]
    fn a_run_of_removed_lines_sits_beside_the_run_that_replaces_it() {
        let l = lines(" keep\n-a\n-b\n-c\n+x\n+y\n tail\n+more\n");
        let rows = side_rows(&l);
        let kinds: Vec<(Option<LineKind>, Option<LineKind>)> =
            rows.iter().map(|r| (r.left.map(|i| l[i].kind), r.right.map(|i| l[i].kind))).collect();
        use LineKind::*;
        assert_eq!(
            kinds[4..],
            [
                (Some(Ctx), Some(Ctx)),
                (Some(Del), Some(Add)),
                (Some(Del), Some(Add)),
                (Some(Del), None),
                (Some(Ctx), Some(Ctx)),
                (None, Some(Add)),
            ]
        );
        assert_eq!(rows.len() - 4, 6, "the three header lines and the hunk mark stay one row each");
    }

    #[test]
    fn the_words_that_differ_are_marked_and_the_shared_ends_are_not() {
        let (o, n) = word_marks("let total = count + 1;", "let total = count + step;");
        assert_eq!(o, Some((20, 21)));
        assert_eq!(n, Some((20, 24)));
        // text only added at the end: the old side has nothing marked
        let (o, n) = word_marks("call(a)", "call(a, b)");
        assert_eq!(o, None);
        assert_eq!(n.map(|(f, t)| &"call(a, b)"[f..t]), Some(", b"));
        // identical lines have nothing marked, and an empty line is safe
        assert_eq!(word_marks("same", "same"), (None, None));
        assert_eq!(word_marks("", "new"), (None, Some((0, 3))));
        assert_eq!(word_marks("old", ""), (Some((0, 3)), None));
    }

    #[test]
    fn marks_count_characters_not_bytes() {
        let (o, n) = word_marks("héllo wörld", "héllo wörld!");
        assert_eq!(o, None);
        assert_eq!(n, Some((11, 12)));
    }

    #[test]
    fn rust_comments_strings_numbers_and_keywords_are_found_in_order() {
        let sp = syntax_spans("rust", "let n = 42; // note \"x\"");
        assert_eq!(sp, vec![(0, 3, Tok::Keyword), (8, 10, Tok::Num), (12, 23, Tok::Comment)]);
        let sp = syntax_spans("rust", "pub fn a() -> &'static str { \"hi \\\" there\" }");
        assert!(sp.contains(&(0, 3, Tok::Keyword)) && sp.contains(&(4, 6, Tok::Keyword)));
        assert!(sp.iter().any(|s| s.2 == Tok::Str && s.1 - s.0 == 13), "an escaped quote does not end the string: {sp:?}");
        let ends: Vec<usize> = sp.iter().map(|s| s.1).collect();
        assert!(sp.windows(2).all(|w| w[0].1 <= w[1].0), "spans never overlap: {ends:?}");
    }

    #[test]
    fn a_name_inside_a_word_is_not_a_keyword_and_other_kinds_use_their_own_comment() {
        assert!(syntax_spans("rust", "format(letter)").is_empty());
        assert_eq!(syntax_spans("python", "x = 1  # one"), vec![(4, 5, Tok::Num), (7, 12, Tok::Comment)]);
        assert_eq!(syntax_spans("hash", "echo 'a # b'"), vec![(5, 12, Tok::Str)]);
        assert!(syntax_spans("", "let x = 1").is_empty());
        assert_eq!(language_of("src/main.rs"), "rust");
        assert_eq!(language_of("Makefile"), "");
        assert_eq!(language_of("a.YML"), "hash");
    }

    #[test]
    fn a_line_that_ends_inside_a_string_or_an_escape_does_not_panic() {
        for l in ["\"open", "'x", "a \\", "\"\\", "12345.6.7", "#"] {
            for lang in ["rust", "python", "js", "c", "hash"] {
                let sp = syntax_spans(lang, l);
                assert!(sp.iter().all(|s| s.1 <= l.chars().count()));
            }
        }
    }
}
