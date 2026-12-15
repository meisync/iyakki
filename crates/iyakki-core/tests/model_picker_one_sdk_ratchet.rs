//! D-MODEL-PICKER-ONE-SDK-1211 (lane model-picker-close): the model chooser is ONE SDK widget (`iyakki_ui_sdk::modelpicker`). A ratchet over the non-test code of
//! every crate except `iyakki-ui-sdk`: a file that builds the chooser's tree itself (`model_nodes`, `modeltree::`, its own `fn group_heading(`, a private
//! `MRow` list) is a violation unless it is in `data/model_picker_copies.allow`, which may only shrink. An app gives the widget the core's choices and takes
//! the pick; it does not draw its own model list.

use std::path::{Path, PathBuf};

const ALLOW: &str = include_str!("data/model_picker_copies.allow");
const TOKENS: [&str; 4] = ["model_nodes", "modeltree::", "fn group_heading(", "enum MRow"];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if name != "tests" && name != "target" {
                files(&p, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" {
            out.push(p);
        }
    }
}

/// The non-test part of a file: from the top to the first `#[cfg(test)]`.
fn code(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap_or(text)
}

#[test]
fn no_app_crate_draws_its_own_model_list_outside_the_allow_list() {
    let allowed: Vec<&str> = ALLOW.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let mut bad = Vec::new();
    let mut seen_allowed = Vec::new();
    let mut all = Vec::new();
    for rd in std::fs::read_dir(crates()).unwrap().flatten() {
        if rd.file_name() == "iyakki-ui-sdk" {
            continue;
        }
        files(&rd.path().join("src"), &mut all);
    }
    for f in all {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        if !TOKENS.iter().any(|t| code(&text).contains(t)) {
            continue;
        }
        let rel = f.strip_prefix(crates()).unwrap().to_string_lossy().replace('\\', "/");
        if allowed.contains(&rel.as_str()) {
            seen_allowed.push(rel);
        } else {
            bad.push(rel);
        }
    }
    assert!(bad.is_empty(), "these files build their own model list; use iyakki_ui_sdk::modelpicker::ModelPicker: {bad:?}");
    for a in &allowed {
        assert!(seen_allowed.iter().any(|s| s == a), "{a} no longer has its own model list: delete its line from data/model_picker_copies.allow");
    }
}
