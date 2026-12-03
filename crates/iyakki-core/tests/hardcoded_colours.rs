//! Ratchet: hard-coded colours in the drawing code of the SDK widgets and the apps (owner decision 2026-11-28: every colour comes from the
//! theme, the skin or the look; an app asks `cx.colors()`, `th.text`, `th.accent`, the skin's accent pair, never writes a number).
//!
//! What is counted, in non-test code (outside `*_tests.rs`, `tests.rs`, `tests/`, `#[cfg(test)] mod` blocks and `//` comments):
//! a call `rgb(` or `rgba(`, a call `Color::new(` or `from_rgb(`, and an array of four whole numbers whose last (the alpha) is 128 or more
//! (`[12, 34, 56, 255]`). Not counted: the modules that define colours (`skin.rs`, `effects.rs`, `stylesheet.rs`, any `theme*.rs` and `look*.rs`),
//! and the bench's colour swatches (`iyakki-app-widgets`).
//!
//! Scope: `crates/iyakki-ui-sdk/src`, every `crates/iyakki-app-*/src` and `crates/iyakki-apps/src/apps`. The count per file may only shrink
//! (`docs/development/hardcoded-colours.allow`, one line `path count` per file; a file that is not listed has none). When a count falls, lower
//! the line (or regenerate: `IYAKKI_COLOURS_WRITE=1 cargo test -p iyakki-core --test hardcoded_colours`). The per-crate totals are in the
//! comments of that file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ALLOW: &str = include_str!("../../../docs/development/hardcoded-colours.allow");
const ALLOW_PATH: &str = "docs/development/hardcoded-colours.allow";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "testdata" && name != "tests" {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" && !defines_colours(&name) {
            out.push(p);
        }
    }
}

/// The modules that are allowed to write colours: they are where the theme, the skin and the look live.
fn defines_colours(name: &str) -> bool {
    matches!(name, "skin.rs" | "effects.rs" | "stylesheet.rs") || (name.starts_with("theme") || name.starts_with("look")) && name.ends_with(".rs")
}

fn non_test_code(text: &str) -> &str {
    let mut at = 0;
    while let Some(i) = text[at..].find("#[cfg(test)]") {
        let start = at + i;
        let after = &text[start + "#[cfg(test)]".len()..];
        let next = after.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("#[") && !l.starts_with("//"));
        if next.is_some_and(|l| l.starts_with("mod ") || l.starts_with("pub mod ") || l.starts_with("pub(crate) mod ")) {
            return &text[..start];
        }
        at = start + 1;
    }
    text
}

/// A line without its `//` comment and without the text of string literals (a colour named in a sentence is not a colour).
fn code_of(line: &str) -> String {
    let mut out = String::new();
    let (mut in_str, mut prev) = (false, ' ');
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        if in_str {
            if c == '"' && prev != '\\' {
                in_str = false;
            }
            prev = c;
            continue;
        }
        if c == '/' && it.peek() == Some(&'/') {
            break;
        }
        if c == '"' {
            in_str = true;
        } else {
            out.push(c);
        }
        prev = c;
    }
    out
}

/// How many colour literals one line of code holds.
fn on_line(code: &str) -> usize {
    let mut n = 0;
    for needle in ["rgb(", "rgba(", "Color::new(", "from_rgb("] {
        let mut at = 0;
        while let Some(i) = code[at..].find(needle) {
            let s = at + i;
            let before = code[..s].chars().next_back();
            // `srgb(`, `to_rgb(` and the like are other words; `.rgb(` and a bare `rgb(` are colours
            if !before.is_some_and(|c| c.is_alphanumeric() || c == '_') || needle.contains("::") {
                n += 1;
            }
            at = s + needle.len();
        }
    }
    // [r, g, b, a] with whole numbers and an alpha of 128 or more
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'[' {
            if let Some(end) = code[i..].find(']') {
                let inner = &code[i + 1..i + end];
                let nums: Vec<Option<u16>> = inner.split(',').map(|x| x.trim().parse::<u16>().ok()).collect();
                if nums.len() == 4 && nums.iter().all(|x| x.is_some_and(|v| v <= 255)) && nums[3].unwrap() >= 128 {
                    n += 1;
                }
                i += end;
            }
        }
        i += 1;
    }
    n
}

fn count(text: &str) -> usize {
    non_test_code(text).lines().map(code_of).map(|l| on_line(&l)).sum()
}

fn scope() -> Vec<PathBuf> {
    let r = root();
    let mut dirs = vec![r.join("crates/iyakki-ui-sdk/src"), r.join("crates/iyakki-apps/src/apps"), r.join("crates/iyakki-chatrun/src/apps")];
    let mut apps: Vec<_> = std::fs::read_dir(r.join("crates")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("iyakki-app-") && n != "iyakki-app-widgets")).collect();
    apps.sort();
    dirs.extend(apps.into_iter().map(|p| p.join("src")));
    let mut files = Vec::new();
    for d in dirs {
        rust_files(&d, &mut files);
    }
    files
}

fn measured() -> BTreeMap<String, usize> {
    let r = root();
    let mut m = BTreeMap::new();
    for f in scope() {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let n = count(&text);
        if n > 0 {
            m.insert(f.strip_prefix(&r).unwrap().to_string_lossy().replace('\\', "/"), n);
        }
    }
    m
}

fn crate_of(path: &str) -> String {
    path.split('/').nth(1).unwrap_or("").to_string()
}

fn allowed() -> BTreeMap<String, usize> {
    ALLOW.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| l.rsplit_once(' ').and_then(|(p, n)| n.trim().parse().ok().map(|n| (p.trim().to_string(), n)))).collect()
}

fn render(m: &BTreeMap<String, usize>) -> String {
    let mut per: BTreeMap<String, usize> = BTreeMap::new();
    for (p, n) in m {
        *per.entry(crate_of(p)).or_default() += n;
    }
    let mut s = String::from("# Hard-coded colour literals per file (tests/hardcoded_colours.rs in iyakki-core). The count may only shrink.\n# Totals per crate:\n");
    for (c, n) in &per {
        s.push_str(&format!("#   {c}: {n}\n"));
    }
    s.push_str(&format!("#   all: {}\n", per.values().sum::<usize>()));
    for (p, n) in m {
        s.push_str(&format!("{p} {n}\n"));
    }
    s
}

#[test]
fn the_count_of_hard_coded_colours_only_shrinks() {
    let now = measured();
    if std::env::var("IYAKKI_COLOURS_WRITE").is_ok() {
        std::fs::write(root().join(ALLOW_PATH), render(&now)).unwrap();
        return;
    }
    let allow = allowed();
    let mut worse = Vec::new();
    let mut better = Vec::new();
    for (p, n) in &now {
        match allow.get(p) {
            Some(a) if n > a => worse.push(format!("{p}: {n} colour literals, {a} allowed")),
            Some(a) if n < a => better.push(format!("{p}: {n}, the list says {a}")),
            None => worse.push(format!("{p}: {n} colour literals, none allowed")),
            _ => {}
        }
    }
    for (p, a) in &allow {
        if !now.contains_key(p) {
            better.push(format!("{p}: none now, the list says {a}"));
        }
    }
    assert!(worse.is_empty(), "new hard-coded colours (ask the theme or the skin instead: `th.text`, `th.accent`, `effects::accent_pair`, `cx.accent(..)`):\n{}\n--- the list as it would be (between the lines) ---\n{}--- end ---", worse.join("\n"), render(&now));
    assert!(better.is_empty(), "fewer colours than allowed: lower {ALLOW_PATH} (IYAKKI_COLOURS_WRITE=1 writes it):\n{}", better.join("\n"));
}

#[test]
fn the_counter_counts_what_it_says_and_nothing_else() {
    assert_eq!(on_line("let c = rgb(1, 2, 3);"), 1);
    assert_eq!(on_line("let c = [12, 34, 56, 255];"), 1);
    assert_eq!(on_line("let c: [u8; 4] = [1, 2, 3, 4]; // not a colour: alpha under 128"), 0);
    assert_eq!(on_line("let p = [1, 2, 5, 10].iter();"), 0);
    assert_eq!(on_line("let c = srgb(1, 2, 3) + to_rgb(1);"), 0);
    assert_eq!(on_line(&code_of("let s = \"rgb(1,2,3)\"; // rgb(4,5,6)")), 0);
    assert_eq!(count("fn f() { let a = rgb(1,2,3); }\n#[cfg(test)]\nmod tests { fn t() { let b = rgb(1,2,3); } }\n"), 1);
}
