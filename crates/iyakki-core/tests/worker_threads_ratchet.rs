//! F-SDK-2332 (KI-2180): every worker thread of the apps crate and the shell crate starts through `iyakki_apps::tab::spawn` (or `tab::spawn_named`), so a
//! tab of another account never loses its handles in a worker (a bare thread asks the program's first connection, which the core refuses for another
//! account). This is a ratchet over the non-test code of both crates: a bare `std::thread::spawn(` or `thread::Builder` is a violation, apart from the
//! few lines listed in [`ALLOWED`], each with its reason. The list may only shrink.

use std::path::{Path, PathBuf};

/// (file below `crates/`, how many bare thread lines it may have, why). A scoped thread cannot outlive the screen loop it is started in and never calls
/// an app; the test-only trimmer is not part of a program; `tab.rs` is where the wrapper itself is made.
const ALLOWED: [(&str, usize, &str); 5] = [
    ("iyakki-apps/src/tab.rs", 2, "the wrapper itself: spawn and spawn_named make the thread the others call"),
    ("iyakki-apps/src/testmem.rs", 1, "test-binary memory trimmer, compiled for tests only"),
    ("iyakki-shell/src/testmem.rs", 1, "test-binary memory trimmer, compiled for tests only"),
    ("iyakki-shell/src/backend.rs", 1, "the scoped input thread of the screen loop (spawn_scoped): ends with the loop, calls no app"),
    ("iyakki-shell/src/backend_kms.rs", 1, "the scoped input thread of the screen loop (spawn_scoped): ends with the loop, calls no app"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !(name.ends_with("_tests.rs") || name == "tests.rs") {
                out.push(p);
            }
        }
    }
}

/// A line without its string and char literals (so a brace inside a text is not read as code).
fn without_literals(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                while let Some(d) = chars.next() {
                    if d == '\\' {
                        chars.next();
                    } else if d == '"' {
                        break;
                    }
                }
                out.push_str("\"\"");
            }
            '\'' => {
                // a char literal ('{') but not a lifetime ('a)
                let rest: String = chars.clone().take(3).collect();
                if rest.starts_with('\\') || rest.chars().nth(1) == Some('\'') {
                    for d in chars.by_ref() {
                        if d == '\'' {
                            break;
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The lines that are not test code: every item behind `#[cfg(test)]` (a module, an impl, a function or a use) is skipped by counting braces, so code
/// that comes AFTER a test module in the same file is still read.
fn non_test_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if l.trim() == "#[cfg(test)]" {
            let (mut depth, mut opened) = (0i32, false);
            for item in lines.by_ref() {
                let code = without_literals(item);
                let t = code.trim_start();
                if t.starts_with("//") || t.starts_with("#[") || t.is_empty() {
                    continue;
                }
                for ch in code.chars() {
                    match ch {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                if (opened && depth <= 0) || (!opened && code.trim_end().ends_with(';')) {
                    break;
                }
            }
            continue;
        }
        out.push(l);
    }
    out
}

fn is_bare_thread(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("//") {
        return false;
    }
    line.contains("thread::spawn(") || line.contains("thread::Builder")
}

fn bare_threads(text: &str) -> usize {
    non_test_lines(text).into_iter().filter(|l| is_bare_thread(l)).count()
}

#[test]
fn every_worker_thread_of_the_apps_and_the_shell_starts_through_the_tab_wrapper() {
    let r = root();
    let mut files = Vec::new();
    rust_files(&r.join("crates/iyakki-apps/src"), &mut files);
    rust_files(&r.join("crates/iyakki-shell/src"), &mut files);
    let mut bad = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(r.join("crates")).unwrap().to_string_lossy().into_owned();
        let n = bare_threads(&std::fs::read_to_string(f).unwrap_or_default());
        let allowed = ALLOWED.iter().find(|(p, _, _)| *p == rel).map_or(0, |(_, n, _)| *n);
        if n > allowed {
            bad.push(format!("{rel}: {n} bare thread start(s), {allowed} allowed"));
        }
    }
    assert!(
        bad.is_empty(),
        "WHAT: a worker thread was started without the tab wrapper.\nWHERE: {bad:#?}\nFIX: use `iyakki_apps::tab::spawn(|| ..)` or `tab::spawn_named(\"name\", None, || ..)` (in the apps crate: `crate::tab::..`). Before: `std::thread::Builder::new().name(\"x\".into()).spawn(f)`. After: `crate::tab::spawn_named(\"x\", None, f)`. A bare thread loses the tab's handles in a browser tab of another account (KI-2180)."
    );
}

#[test]
fn the_allow_list_has_no_line_that_is_not_needed_any_more() {
    let r = root();
    for (rel, n, why) in ALLOWED {
        let text = std::fs::read_to_string(r.join("crates").join(rel)).unwrap_or_else(|e| panic!("{rel} is listed but unreadable: {e}"));
        assert_eq!(bare_threads(&text), n, "{rel} ({why}): the allowed number is not the real one; lower it");
    }
}

#[test]
fn the_scanner_counts_what_it_says_and_skips_tests_and_comments() {
    assert_eq!(bare_threads("fn a() { std::thread::spawn(|| ()); }"), 1);
    assert_eq!(bare_threads("fn a() { let b = std::thread::Builder::new(); }"), 1);
    assert_eq!(bare_threads("// std::thread::spawn(x)\nfn a() { crate::tab::spawn(|| ()); }"), 0);
    assert_eq!(bare_threads("fn a() { std::thread::spawn(|| ()); }\n#[cfg(test)]\nmod t { fn b() { std::thread::spawn(|| ()); } }"), 1);
    assert_eq!(bare_threads("#[cfg(test)]\nmod t {\n    fn b() { std::thread::spawn(|| ()); }\n}\nfn after() { std::thread::spawn(|| ()); }"), 1, "code after a test module is still read");
    assert_eq!(bare_threads("#[cfg(test)]\nmod tests;\nfn a() { std::thread::spawn(|| ()); }"), 1, "a test module in its own file is one line");
    assert_eq!(bare_threads("#[cfg(test)]\nuse std::thread;\nfn a() { thread::spawn(|| ()); }"), 1, "a test-only import does not end the scan");
}
