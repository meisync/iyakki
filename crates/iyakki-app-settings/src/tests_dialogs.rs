//! F-SDK-805 in the Settings areas: no area crate builds a dialog by hand. A question is `Dialog::ask` (answered by id, the footer and Esc by the one
//! convention) and a form is `ModalForm`, both made with `Dialog::with_footer`. The old `Dialog::confirm` and the four-argument `Dialog::new` stay for
//! the older screens outside the areas (row F-SDK-815) and must not come back here.

use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if !name.contains("tests") {
                out.push(p);
            }
        }
    }
}

#[test]
fn no_settings_area_builds_a_dialog_by_hand() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the crates folder");
    let mut files = Vec::new();
    let mut areas = 0;
    for e in std::fs::read_dir(crates).expect("the crates folder reads").flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("iyakki-app-settings-") {
            areas += 1;
            sources(&e.path().join("src"), &mut files);
        }
    }
    assert!(areas >= 16, "the 16 area crates were found ({areas})");
    assert!(files.len() > 50, "the area sources were read ({} files)", files.len());
    let mut bad = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if line.contains("Dialog::confirm(") || line.contains("Dialog::new(") {
                bad.push(format!("{}:{}", f.display(), n + 1));
            }
        }
    }
    assert!(bad.is_empty(), "these call the old hand-built dialog; use Dialog::ask or Dialog::with_footer: {bad:?}");
}
