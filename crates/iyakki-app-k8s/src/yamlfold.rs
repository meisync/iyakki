//! Folded YAML (F-SDK-2101): an object's YAML long as it is, or with every block below a depth folded into its parent line (`managedFields:` and `status:` of a
//! pod are hundreds of lines). Pure functions over the lines the port gave; the screen shows what they return and the person chooses the depth.

/// The deepest fold the screen offers (a block deeper than this many levels is folded). 0 is no fold.
pub const MAX_FOLD: u8 = 3;

/// How many spaces a level of the YAML has.
const INDENT: usize = 2;

fn depth_of(line: &str) -> usize {
    let spaces = line.chars().take_while(|c| *c == ' ').count();
    // a list item's dash sits at its parent's indent and belongs one level in
    let rest = &line[spaces..];
    let dash = usize::from(rest.starts_with("- "));
    spaces / INDENT + dash
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// The lines to show when blocks deeper than `level` levels are folded (`level` 0 returns every line as it is). A line that has folded lines under it
/// ends in ` ... (N lines)`; a folded block is never empty of words, so nothing disappears without a sign.
pub fn fold(lines: &[String], level: u8) -> Vec<String> {
    if level == 0 {
        return lines.to_vec();
    }
    let max = usize::from(level);
    let mut out: Vec<String> = Vec::new();
    // where the last shown line is in `out`, and how many lines are folded under it
    let mut hidden = 0usize;
    let flush = |out: &mut Vec<String>, hidden: &mut usize| {
        if *hidden > 0 {
            if let Some(last) = out.last_mut() {
                last.push_str(&format!(" ... ({} line{})", hidden, if *hidden == 1 { "" } else { "s" }));
            }
            *hidden = 0;
        }
    };
    for l in lines {
        if blank(l) {
            if hidden == 0 {
                out.push(l.clone());
            }
            continue;
        }
        if depth_of(l) > max {
            hidden += 1;
        } else {
            flush(&mut out, &mut hidden);
            out.push(l.clone());
        }
    }
    flush(&mut out, &mut hidden);
    out
}

/// The words on the button for a depth.
pub fn label(level: u8) -> String {
    match level {
        0 => "Fold: off".into(),
        1 => "Fold: 1 level".into(),
        n => format!("Fold: {n} levels"),
    }
}

/// The depth after this one when the person asks for more folding (off, then 1 to [`MAX_FOLD`], then off again).
pub fn next(level: u8) -> u8 {
    if level >= MAX_FOLD {
        0
    } else {
        level + 1
    }
}
