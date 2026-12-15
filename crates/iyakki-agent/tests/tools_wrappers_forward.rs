//! Every set of tools that wraps another (a struct with an `Arc<dyn Tools>` field and an `impl Tools`) must implement `inner_tools`, so that
//! what the tools underneath decide (an approval card, a refusal, a grant rule, open work, notes, running jobs) is never hidden by a wrapper
//! that forgot one of the trait's methods (the screen-capture approval was lost that way once). The behaviour of the forwarding is tested
//! in `tools_forward_tests.rs`; this reads the sources, so a new wrapper that forgets is caught the day it is written.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if !matches!(p.file_name().and_then(|n| n.to_str()), Some("target" | "testdata")) {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The text of `impl ... Tools for <name> { ... }` (up to the closing brace at the start of a line), for each such impl in the file.
fn tools_impls(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = text[at..].find(" Tools for ") {
        let start = at + i;
        let after = &text[start + " Tools for ".len()..];
        let name: String = after.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
        let header = &text[line_start..start];
        let body_start = text[start..].find('{').map_or(text.len(), |b| start + b);
        let end = text[body_start..].find("\n}\n").map_or(text.len(), |e| body_start + e);
        if header.trim_start().starts_with("impl") && !name.is_empty() {
            out.push((name, text[body_start..end].to_string()));
        }
        at = start + 1;
    }
    out
}

fn wraps_tools(text: &str, name: &str) -> bool {
    let Some(i) = text.find(&format!("struct {name}")) else { return false };
    let rest = &text[i..];
    let Some(open) = rest.find('{') else { return false };
    let semi = rest.find(';').unwrap_or(usize::MAX);
    if semi < open {
        return false; // a unit or tuple struct
    }
    let close = rest[open..].find("\n}").map_or(rest.len(), |c| open + c);
    let body = &rest[open..close];
    body.contains("Arc<dyn Tools") || body.contains("Arc<dyn crate::agent::Tools") || body.contains("Arc<dyn agent::Tools") || body.contains("Arc<dyn iyakki_agent::agent::Tools") || body.contains("Box<dyn Tools")
}

#[test]
fn every_set_of_tools_that_wraps_another_forwards_what_it_does_not_decide() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut wrappers = 0;
    let mut missing = Vec::new();
    for f in files {
        if !f.to_string_lossy().contains("/src/") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        if !text.contains(" Tools for ") {
            continue;
        }
        for (name, body) in tools_impls(&text) {
            if wraps_tools(&text, &name) {
                wrappers += 1;
                if !body.contains("fn inner_tools") {
                    missing.push(format!("{}: {name}", f.strip_prefix(&root).unwrap_or(&f).display()));
                }
            }
        }
    }
    assert!(wrappers > 40, "the scan should find the wrappers of the chat chain, found {wrappers}");
    assert!(missing.is_empty(), "these wrap other tools and do not implement `inner_tools` (add `fn inner_tools(&self) -> Option<&dyn Tools> {{ Some(&*self.inner) }}`):\n  {}", missing.join("\n  "));
}

#[test]
fn the_scan_itself_sees_a_wrapper_that_forgets_and_one_that_does_not() {
    let forgetful = "pub struct W {\n    inner: Arc<dyn Tools>,\n}\n\nimpl Tools for W {\n    fn defs(&self) -> Vec<ToolDef> {\n        vec![]\n    }\n}\n";
    let good = "pub struct G {\n    inner: Arc<dyn Tools>,\n}\n\nimpl Tools for G {\n    fn inner_tools(&self) -> Option<&dyn Tools> {\n        Some(&*self.inner)\n    }\n}\n";
    let plain = "pub struct P;\n\nimpl Tools for P {\n    fn defs(&self) -> Vec<ToolDef> {\n        vec![]\n    }\n}\n";
    let found = |t: &str| tools_impls(t).into_iter().filter(|(n, _)| wraps_tools(t, n)).map(|(_, b)| b.contains("fn inner_tools")).collect::<Vec<_>>();
    assert_eq!(found(forgetful), [false]);
    assert_eq!(found(good), [true]);
    assert!(found(plain).is_empty(), "a tool set that wraps nothing needs no inner_tools");
}

/// The text of `fn <name>(...) { ... }` inside an impl body (brace matched), or none when the impl does not override it.
fn fn_body(impl_body: &str, name: &str) -> Option<String> {
    let at = impl_body.find(&format!("fn {name}("))?;
    let open = at + impl_body[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in impl_body[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(impl_body[open..open + i + 1].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

/// The approval hooks. A wrapper that overrides one for its own tools must still ask the tools underneath for every other tool: an override
/// that answers for all names (`!is_mine(name) || name == X`) hides the screen and camera "Allow for 5 minutes" grants kept at the bottom
/// (the remote-modes wrapper did exactly that on 2026-11-29: the second screenshot asked again).
const APPROVAL_HOOKS: [&str; 3] = ["pre_approved", "approved_always", "grant_blocker"];

fn forgetting_overrides(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, body) in tools_impls(text) {
        if !wraps_tools(text, &name) {
            continue;
        }
        for hook in APPROVAL_HOOKS {
            if let Some(f) = fn_body(&body, hook) {
                // a wrapper may refuse the hook on purpose, and says why in a `// no-forward: why` comment inside it
                if !f.contains("inner.") && !f.contains("inner_tools()") && !f.contains("// no-forward:") {
                    out.push(format!("{name}::{hook}"));
                }
            }
        }
    }
    out
}

#[test]
fn a_wrapper_that_overrides_an_approval_hook_still_asks_the_tools_underneath() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut bad = Vec::new();
    for f in files {
        if !f.to_string_lossy().contains("/src/") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        if !text.contains(" Tools for ") {
            continue;
        }
        for b in forgetting_overrides(&text) {
            bad.push(format!("{}: {b}", f.strip_prefix(&root).unwrap_or(&f).display()));
        }
    }
    assert!(bad.is_empty(), "these wrappers override an approval hook without asking `self.inner` (use `if is_mine(name) {{ ..own answer.. }} else {{ self.inner.<hook>(name) }}`):\n  {}", bad.join("\n  "));
}

#[test]
fn the_approval_scan_sees_the_remote_modes_mistake_and_its_fix() {
    let wrong = "pub struct W {\n    inner: Arc<dyn Tools>,\n}\n\nimpl Tools for W {\n    fn approved_always(&self, name: &str) -> bool {\n        !is_mine(name) || name == STATUS\n    }\n}\n";
    let right = "pub struct W {\n    inner: Arc<dyn Tools>,\n}\n\nimpl Tools for W {\n    fn approved_always(&self, name: &str) -> bool {\n        if is_mine(name) { name == STATUS } else { self.inner.approved_always(name) }\n    }\n}\n";
    assert_eq!(forgetting_overrides(wrong), ["W::approved_always"]);
    assert!(forgetting_overrides(right).is_empty());
}
