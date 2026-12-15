//! The three-state answer line (lane `settings-status-line`): the mapping of the old pair, the colour drawn per state, the place under the heading, and the
//! ratchet that no panel hands a progress line to the red "false".

use crate::status::*;
use iyakki_ui_sdk::list::{ListCanvas, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::size::Metrics;

fn kind(ok: bool, t: &str) -> StatusKind {
    Status::from((ok, t.to_string())).kind()
}

#[test]
fn a_progress_line_is_info_whatever_the_old_bool_says() {
    for t in ["Scanning for devices ...", "Starting the engine", "Reading the component list", "Looking for Wi-Fi networks.", "Checking for updates", "Please wait", "Loading models\u{2026}"] {
        assert_eq!(kind(false, t), StatusKind::Info, "{t}");
        assert_eq!(kind(true, t), StatusKind::Info, "{t}");
    }
}

#[test]
fn a_plain_state_or_a_first_step_is_info_not_an_error() {
    for t in [
        "The models are not read yet: choose Refresh.",
        "Another operation is still running. Wait for it to finish.",
        "Nothing to copy yet: the first check is still running.",
        "Choose a provider first.",
        "Pair a computer first.",
        "No computer is paired yet.",
        "There are no models yet. Add a provider first.",
        "Vault is locked",
        "Skills are not enabled for your account.",
        "Alexa is not set up on this computer. Nothing is sent to Amazon.",
        "Nothing is kept.",
    ] {
        assert_eq!(kind(false, t), StatusKind::Info, "{t}");
    }
}

#[test]
fn a_real_failure_or_refusal_stays_an_error() {
    for t in [
        "The core still did not answer. Try Retry again in a moment.",
        "Could not save the choice: disk full",
        "Only an administrator can change anything here.",
        "Your account may not restart the machine.",
        "The scan failed: the controller is busy",
        "Scanning failed: the controller is busy",
        "Refused: no such namespace.",
        "The roles file cannot be read.",
        "This update cannot be installed: bad signature",
    ] {
        assert_eq!(kind(false, t), StatusKind::Error, "{t}");
    }
}

#[test]
fn a_true_that_is_not_progress_is_ok() {
    assert_eq!(kind(true, "Saved."), StatusKind::Ok);
    assert_eq!(kind(true, "Bluetooth is on."), StatusKind::Ok);
}

fn draw_one(s: Option<&Status>) -> (Vec<Op>, f32) {
    let (th, m) = (Look::default().theme, Metrics::new(1920.0, 1080.0, 1.0, 1.0, false));
    let mut c = ListCanvas::new(1920.0, 1080.0);
    let y = draw(&mut c as &mut dyn iyakki_ui_sdk::canvas::Canvas, &th, &m, 10.0, 100.0, 800.0, s);
    (c.finish().ops, y)
}

fn text_colour(ops: &[Op]) -> [u8; 4] {
    ops.iter().find_map(|o| if let Op::Text { color, .. } = o { Some(*color) } else { None }).expect("a text")
}

#[test]
fn each_state_is_drawn_in_its_own_colour_and_the_words_stay_in_the_accessibility_tree() {
    let th = Look::default().theme;
    let (info, _) = draw_one(Some(&Status::Info("Scanning for devices ...".into())));
    let (ok, _) = draw_one(Some(&Status::Ok("Saved.".into())));
    let (err, _) = draw_one(Some(&Status::Error("It failed.".into())));
    assert_eq!(text_colour(&info), th.accent);
    assert_eq!(text_colour(&ok), th.ok);
    assert_eq!(text_colour(&err), th.err);
    assert_ne!(th.accent, th.err);
    assert_ne!(th.accent, th.ok);
    for (ops, words) in [(&info, "Scanning for devices ..."), (&ok, "Saved."), (&err, "It failed.")] {
        assert!(ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == words)), "{words} has no Text region");
    }
}

#[test]
fn the_line_keeps_its_height_when_there_is_no_answer_and_returns_the_y_below_it() {
    let (ops, y_none) = draw_one(None);
    assert!(ops.is_empty());
    let (_, y_some) = draw_one(Some(&Status::Info("Reading".into())));
    assert!(y_none > 100.0 && (y_none - y_some).abs() < 0.01, "{y_none} vs {y_some}: the controls must not move when an answer arrives");
}

/// Every non-test source line of an area crate that hands a literal starting with a progress word to the red "false" of the old pair.
#[test]
fn no_panel_hands_a_progress_line_to_a_false_status() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut bad = Vec::new();
    for e in std::fs::read_dir(&crates).expect("crates dir").flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.starts_with("iyakki-app-settings-") || name == "iyakki-settings-devices") {
            continue;
        }
        let mut stack = vec![e.path().join("src")];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for f in rd.flatten() {
                let p = f.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let fname = p.file_name().unwrap().to_string_lossy().to_string();
                if !fname.ends_with(".rs") || fname.ends_with("_tests.rs") || fname == "tests.rs" || fname == "conformance.rs" {
                    continue;
                }
                let src = std::fs::read_to_string(&p).unwrap_or_default();
                for (n, line) in src.lines().enumerate() {
                    for pat in ["say(false, \"", "say(false, format!(\"", "fail(\"", "fail(format!(\"", "Some((false, \"", "Some((false, format!(\""] {
                        if let Some(i) = line.find(pat) {
                            let lit = &line[i + pat.len()..];
                            if is_progress(lit) && !lit.contains("failed") {
                                bad.push(format!("{}:{}: {}", p.display(), n + 1, line.trim()));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "a progress line is not an error; use ok(...) or the Info state:\n{}", bad.join("\n"));
}

/// The ratchet above must itself be able to fail: the check it uses finds a progress word at the start of a literal.
#[test]
fn the_progress_check_reads_the_start_of_the_words() {
    assert!(is_progress("Scanning for devices ...\");"));
    assert!(!is_progress("The scan failed: x"));
    assert!(!is_progress("Choose a device"));
}

/// Every private copy of the page kit draws its answer through the shared reading and has the quiet `Info` ink, so no copy shows a progress line red.
#[test]
fn every_private_draw_copy_reads_the_pair_through_the_shared_status() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut copies = 0;
    for e in std::fs::read_dir(&crates).expect("crates dir").flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("iyakki-app-settings-") {
            continue;
        }
        let p = e.path().join("src/draw.rs");
        let Ok(src) = std::fs::read_to_string(&p) else { continue };
        if !src.contains("pub fn status(&self, c: &mut dyn Canvas") {
            continue;
        }
        copies += 1;
        assert!(src.contains("iyakki_settings_panel::status::Status::from_pair"), "{name}: the answer line must read the pair through Status::from_pair");
        assert!(src.contains("Tone::Info => self.th.accent"), "{name}: the Info tone must use the accent, never the error colour");
    }
    assert!(copies >= 12, "found only {copies} draw.rs copies");
}

/// A locked vault is a state, not a failure: the Vault page never draws it in the error tone.
#[test]
fn the_vault_page_does_not_draw_its_locked_state_as_an_error() {
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../iyakki-app-settings-account/src/vault.rs")).expect("vault.rs");
    for l in src.lines().filter(|l| l.contains("is locked") || l.contains("Not created yet")) {
        assert!(!l.contains("Tone::Bad"), "a plain state in the error tone: {l}");
    }
}
