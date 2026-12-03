//! F-SDK-1300 / F-SDK-1301 (lane S10): the ports of SDK apps and native pages in the UI program do not touch Linux themselves. The program asks the core
//! (`Core::port_files()`, `Core::host()`, `Core::files()`, `Core::app_data()`), and the core asks permission and logs.
//!
//! This is a ratchet over the non-test code of the port files named in [`PORTS`]: a line that names `std::fs`, `std::process`, `Command::new(`,
//! a `/proc` or `/sys` path, or takes the kernel's folders from the host facts (`proc_root()`, `sys_root()`) is a violation. The numbers allowed per
//! file are in `data/port_fs_access.allow` and may only shrink; a file that reaches zero loses its line. A file that is not listed has none allowed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ALLOW: &str = include_str!("data/port_fs_access.allow");

/// The port files of F-SDK-1300 and F-SDK-1301.
const PORTS: [&str; 12] = [
    "devtools_sdk.rs",
    "pdf_sdk.rs",
    "hostfiles_sdk.rs",
    "mesh_port.rs",
    "chat_port.rs",
    "rag_port.rs",
    "skills_port.rs",
    "doctor_port.rs",
    "lab_sdk.rs",
    "store_port.rs",
    "linuxwin_port.rs",
    "voice_port.rs",
];

const TOKENS: [&str; 9] = ["std::fs", "std::process", "std::os::unix::fs", "Command::new(", "\"/proc", "\"/sys", ".proc_root(", ".sys_root(", "iyakki_devctl"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A line without its string and char literals (so a brace or a path inside a text is not read as code).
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
                // a char literal ('{', '\n') but not a lifetime ('a)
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

/// The lines of a file that are not test code: every item behind `#[cfg(test)]` (a module, an impl or a function) is skipped by counting braces.
fn non_test_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        // test-only items: `#[cfg(test)]`, and the seams the run engine opens to the apps' tests (`any(test, feature = "testing")`, e.g. the fake chat port)
        if l.trim() == "#[cfg(test)]" || l.trim().starts_with("#[cfg(all(test") || l.trim() == "#[cfg(any(test, feature = \"testing\"))]" {
            let (mut depth, mut opened) = (0i32, false);
            for item in lines.by_ref() {
                let code = without_literals(item);
                if code.trim_start().starts_with("//") {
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

fn violations(text: &str) -> usize {
    non_test_lines(text).into_iter().filter(|l| !l.trim_start().starts_with("//") && TOKENS.iter().any(|t| l.contains(t))).count()
}

fn allowed() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for (i, l) in ALLOW.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (name, n) = l.rsplit_once(' ').unwrap_or_else(|| panic!("allow list line {}: expected `file count`", i + 1));
        assert!(PORTS.contains(&name.trim()), "allow list line {}: {name} is not one of the port files", i + 1);
        assert!(m.insert(name.trim().to_string(), n.trim().parse().unwrap_or_else(|_| panic!("allow list line {}: bad count", i + 1))).is_none(), "{name} listed twice");
    }
    m
}

/// A port file of the apps, or of the run engine below them (`chat_port.rs` moved to `iyakki-chatrun` with F-SDK-1483).
fn port_path(apps: &std::path::Path, f: &str) -> std::path::PathBuf {
    let p = apps.join(f);
    if p.is_file() {
        return p;
    }
    root().join("crates/iyakki-chatrun/src/apps").join(f)
}

#[test]
fn port_files_do_not_gain_file_system_or_proc_access_and_the_list_only_shrinks() {
    let dir = root().join("crates/iyakki-apps/src/apps");
    let allow = allowed();
    let (mut grew, mut shrank) = (Vec::new(), Vec::new());
    for f in PORTS {
        let text = std::fs::read_to_string(port_path(&dir, f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        let n = violations(&text);
        match allow.get(f) {
            None if n > 0 => grew.push(format!("{f}: {n} direct access(es), none allowed")),
            Some(a) if n > *a => grew.push(format!("{f}: {n} now, {a} allowed")),
            Some(a) if n < *a => shrank.push(format!("{f}: {n} now, {a} in the list")),
            _ => {}
        }
    }
    assert!(grew.is_empty(), "WHAT: a port of an SDK app reads or writes the file system, spawns a process or reads /proc itself.\nWHERE: {grew:?}\nFIX: ask the core (`cx.core.port_files()`, `cx.core.host()`, `cx.core.files()`, `cx.core.app_data()`); a new call goes on a served facet (docs/development/UI-BOUNDARY.md).");
    assert!(shrank.is_empty(), "Good: fewer direct accesses than the list says. Lower crates/iyakki-core/tests/data/port_fs_access.allow so they cannot grow back: {shrank:?}");
}

#[test]
fn every_listed_port_file_exists_and_the_list_names_only_ports() {
    let dir = root().join("crates/iyakki-apps/src/apps");
    for f in PORTS {
        assert!(port_path(&dir, f).is_file(), "{f} is gone: take it out of PORTS");
    }
    for name in allowed().keys() {
        assert!(PORTS.contains(&name.as_str()));
    }
}

#[test]
fn the_scanner_counts_what_it_says_and_skips_tests_comments_and_test_impls() {
    assert_eq!(violations("fn a() { std::fs::read(\"x\"); }"), 1);
    assert_eq!(violations("// std::fs::read\nfn a() {}"), 0);
    assert_eq!(violations("fn a(h: &H) { h.proc_root(); }\nfn b() { Command::new(\"x\"); }"), 2);
    assert_eq!(violations("let p = \"/proc/self\";"), 1);
    assert_eq!(violations("#[cfg(test)]\nmod t {\n    fn a() { std::fs::read(\"x\"); }\n}\nfn b() { std::fs::read(\"y\"); }"), 1);
    assert_eq!(violations("#[cfg(test)]\nimpl Port for Fake {\n    fn a(&self) { std::fs::create_dir_all(\"{\"); }\n    fn b(&self) {}\n}\nfn c() {}"), 0, "a test-only impl is skipped, a brace in a text does not end it");
    assert_eq!(violations("#[cfg(test)]\nfn only_test() { std::fs::read(\"x\"); }\nfn real() { std::fs::read(\"y\"); }"), 1, "a test-only function does not hide what follows");
    assert_eq!(violations("fn a() { let c = '{'; std::fs::read(\"x\"); }\n#[cfg(test)]\nmod t { fn x() { std::fs::read(\"z\"); } }"), 1);
}

// ---------------------------------------------------------------------------------------------------------------- F-SDK-1461, F-SDK-1820

const HANDOUTS: &str = include_str!("data/host_root_handouts.allow");

/// The calls that take the kernel's folders (`/proc`, `/sys`) from the core or the agent and hand them to a page: `host().sys_root()`,
/// `host().proc_root()`, `voicedesk_proc_root()`, `browserdev_sys_root()`.
const HANDOUT_TOKENS: [&str; 4] = [".sys_root(", ".proc_root(", "_sys_root(", "_proc_root("];

fn handouts(text: &str) -> usize {
    non_test_lines(text).into_iter().filter(|l| !l.trim_start().starts_with("//") && HANDOUT_TOKENS.iter().any(|t| l.contains(t))).count()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_tests.rs")) {
            out.push(p);
        }
    }
}

fn handout_allow() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for (i, l) in HANDOUTS.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (name, n) = l.rsplit_once(' ').unwrap_or_else(|| panic!("handout list line {}: expected `file count`", i + 1));
        assert!(m.insert(name.trim().to_string(), n.trim().parse().unwrap_or_else(|_| panic!("handout list line {}: bad count", i + 1))).is_none(), "{name} listed twice");
    }
    m
}

#[test]
fn no_page_gains_the_kernels_folders_from_the_host_facts_and_the_list_only_shrinks() {
    // the apps and the run engine below them (F-SDK-1483): a file is named by its path under its crate's `src`
    let allow = handout_allow();
    let (mut grew, mut shrank, mut seen) = (Vec::new(), Vec::new(), BTreeMap::new());
    for base in [root().join("crates/iyakki-apps/src"), root().join("crates/iyakki-chatrun/src")] {
        let mut files = Vec::new();
        rust_files(&base, &mut files);
        for f in files {
            let n = handouts(&std::fs::read_to_string(&f).unwrap());
            if n > 0 {
                seen.insert(f.strip_prefix(&base).unwrap().display().to_string(), n);
            }
        }
    }
    for (f, n) in &seen {
        match allow.get(f) {
            None => grew.push(format!("{f}: {n} hand-out(s), none allowed")),
            Some(a) if n > a => grew.push(format!("{f}: {n} now, {a} allowed")),
            Some(a) if n < a => shrank.push(format!("{f}: {n} now, {a} in the list")),
            _ => {}
        }
    }
    for (f, a) in &allow {
        if !seen.contains_key(f) {
            shrank.push(format!("{f}: none now, {a} in the list"));
        }
    }
    assert!(grew.is_empty(), "WHAT: a page of the program is handed the folder of the kernel's facts (/proc, /sys) and reads it itself.\nWHERE: {grew:?}\nFIX: ask the core a question (`cx.core.host()`: a served answer such as `camera_firmware_hardware`); do not hand the folder out.");
    assert!(shrank.is_empty(), "Good: fewer hand-outs than the list says. Lower crates/iyakki-core/tests/data/host_root_handouts.allow: {shrank:?}");
}

#[test]
fn the_handout_scanner_counts_calls_and_skips_tests_and_comments() {
    assert_eq!(handouts("fn a(c: &C) { c.host().sys_root(); }"), 1);
    assert_eq!(handouts("fn a(p: &P) { p.agent().voicedesk_proc_root(); }"), 1);
    assert_eq!(handouts("// c.host().sys_root()\nfn a() {}"), 0);
    assert_eq!(handouts("#[cfg(test)]\nmod t { fn a(c: &C) { c.host().proc_root(); } }"), 0);
    assert_eq!(handouts("fn a(c: &C) { c.family_usage(1); c.camera_firmware_hardware(); }"), 0, "the served answers are not hand-outs");
}

/// The host facet has no call that names a kernel folder, in the trait, the served object or the program's side of the wire (F-SDK-1820).
#[test]
fn the_host_facet_names_no_kernel_folder_and_the_list_of_hand_outs_is_empty() {
    assert!(handout_allow().is_empty(), "the list of hand-outs is empty and stays empty");
    for f in ["crates/iyakki-core-api/src/uicore.rs", "crates/iyakki-ui-rpc/src/served_ui_host.rs", "crates/iyakki-core-fake/src/fakecore.rs"] {
        let text = std::fs::read_to_string(root().join(f)).unwrap();
        for bad in ["fn proc_root(", "fn sys_root(", "\"proc_root\"", "\"sys_root\""] {
            assert!(!text.contains(bad), "{f} still has `{bad}`: a program must not be handed or ask for the kernel's folders");
        }
    }
}
