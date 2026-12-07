//! F-SDK-1425 (lane N3): the ratchet of the remote client modes, read from the manifest and the sources so it needs no `cargo tree` and runs in a second. The browser front end
//! of the core (`iyakki-remote`) may name only the crates the modes of docs/development/REMOTE-CLIENT-MODES-PLAN.md allow:
//!
//! * its normal dependencies name no `iyakki-apps`, `iyakki-compose`, `iyakki-gui`, `iyakki-ui-bin`, `iyakki-connect` and no `iyakki-core` (the core builds on it, never the other way);
//! * `iyakki-shell` is there only as an optional dependency that the cargo feature `inprocess-shell` (and nothing else) turns on;
//! * the sources of the crate (outside `*_tests.rs`, `tests/` and `#[cfg(test)]` modules at the end of a file) name none of those crates and `iyakki_shell::` only in `shellscreen.rs`;
//! * every `[[test]]` that builds a person's shell in the process says `required-features = ["inprocess-shell"]`, so a plain `cargo test -p iyakki-remote` links no shell.
//!
//! The `cargo tree` half of the ratchet is in `crates/iyakki-core/tests/ui_split_dependencies.rs` (F-SDK-1440); this half lives in the crate itself so it also runs on a Mac (iyakki-core does not build there). To remove this file: delete it; nothing else refers to it.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The lines of one `[section]` of a manifest (up to the next section header).
fn section(toml: &str, name: &str) -> Vec<String> {
    let mut on = false;
    let mut out = Vec::new();
    for l in toml.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            on = t == format!("[{name}]");
            continue;
        }
        if on && !t.is_empty() && !t.starts_with('#') {
            out.push(t.to_string());
        }
    }
    out
}

/// The crates the remote front end must not name.
const BANNED: [&str; 6] = ["iyakki-apps", "iyakki-compose", "iyakki-gui", "iyakki-ui-bin", "iyakki-connect", "iyakki-core"];

/// The dependency names of a section: the word before ` =`, with `iyakki-core-api`-like names kept whole.
fn names(lines: &[String]) -> Vec<String> {
    lines.iter().filter_map(|l| l.split(['=', '.']).next()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect()
}

#[test]
fn the_remote_front_end_manifest_names_no_crate_it_must_not_and_holds_the_shell_only_behind_its_feature() {
    let toml = read("crates/iyakki-remote/Cargo.toml");
    let deps = section(&toml, "dependencies");
    let dep_names = names(&deps);
    for banned in BANNED {
        assert!(!dep_names.iter().any(|n| n == banned), "iyakki-remote names {banned} in [dependencies]: {dep_names:?}");
    }
    // the shell: optional, and the feature `inprocess-shell` is the only one that turns it on
    let shell = deps.iter().find(|l| l.starts_with("iyakki-shell")).expect("iyakki-shell stays an optional dependency (the in-process screen)");
    assert!(shell.contains("optional = true"), "iyakki-shell must be optional: {shell}");
    let features = section(&toml, "features");
    let turning_on: Vec<&String> = features.iter().filter(|l| l.contains("dep:iyakki-shell") || l.contains("\"iyakki-shell")).collect();
    assert_eq!(turning_on.len(), 1, "one feature turns the shell on: {turning_on:?}");
    assert!(turning_on[0].starts_with("inprocess-shell"), "only `inprocess-shell` may turn the shell on: {turning_on:?}");
    assert!(features.iter().any(|l| l.starts_with("default") && l.replace(' ', "") == "default=[]"), "`default` must stay empty: {features:?}");
    // a test that builds a person's shell in the process is behind the feature
    let mut in_test = false;
    let mut current = String::new();
    let mut needs_feature = Vec::new();
    for l in toml.lines().map(str::trim) {
        if l == "[[test]]" {
            in_test = true;
            current.clear();
        } else if l.starts_with('[') {
            in_test = false;
        } else if in_test && l.starts_with("name") {
            current = l.split('"').nth(1).unwrap_or("").to_string();
        } else if in_test && l.starts_with("required-features") && l.contains("inprocess-shell") {
            needs_feature.push(current.clone());
        }
    }
    // every integration test file that names the shell must be listed above with the feature
    let tests_dir = root().join("crates/iyakki-remote/tests");
    for e in std::fs::read_dir(&tests_dir).expect("tests dir").flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "rs") {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            if name == "client_modes_ratchet" {
                continue; // this file names the strings it looks for
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let names_shell = text.lines().any(|l| !l.trim_start().starts_with("//") && (l.contains("iyakki_shell::") || l.contains("Shell::")));
            if names_shell {
                assert!(needs_feature.contains(&name), "tests/{name}.rs names the shell but is not behind `required-features = [\"inprocess-shell\"]`");
            }
        }
    }
}

/// The text of a source file without its `#[cfg(test)]` tail and without comment lines.
fn code_of(text: &str) -> String {
    let cut = text.find("#[cfg(test)]").unwrap_or(text.len());
    text[..cut].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_remote_front_end_sources_name_none_of_the_banned_crates_and_the_shell_only_in_its_screen_file() {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).expect("remote src").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root().join("crates/iyakki-remote/src"), &mut files);
    assert!(files.len() > 10, "the walk found the sources of the crate: {}", files.len());
    for p in files {
        let rel = p.strip_prefix(root().join("crates/iyakki-remote/src")).unwrap().display().to_string();
        if rel.ends_with("_tests.rs") {
            continue;
        }
        let code = code_of(&std::fs::read_to_string(&p).unwrap());
        for banned in BANNED {
            let ident = banned.replace('-', "_");
            // `iyakki_core` is a prefix of `iyakki_core_api` and `iyakki_core_local`: only the crate itself is banned
            let hit = code.match_indices(&format!("{ident}::")).next().is_some() || code.contains(&format!("extern crate {ident};"));
            assert!(!hit, "src/{rel} names the crate {banned}");
        }
        if rel != "shellscreen.rs" {
            assert!(!code.contains("iyakki_shell::"), "src/{rel} names the shell outside shellscreen.rs");
        }
    }
}

#[test]
fn the_ratchet_reads_what_it_says() {
    // a manifest that names a banned crate in [dependencies] is seen, and a dev-dependency is not
    let toml = "[dependencies]\niyakki-apps = { path = \"../x\" }\nserde_json = \"1\"\n[dev-dependencies]\niyakki-compose = { path = \"../c\" }\n";
    let n = names(&section(toml, "dependencies"));
    assert_eq!(n, ["iyakki-apps", "serde_json"]);
    assert!(!names(&section(toml, "dev-dependencies")).is_empty());
    assert!(code_of("fn a() {}\n// iyakki_apps::x\n#[cfg(test)]\nmod t { use iyakki_apps::y; }").find("iyakki_apps").is_none(), "comments and the test tail are not code");
}
