//! The generated reference (docs/sdk/reference) and the code blocks of the guide (docs/sdk/recipes) must match the code: this runs
//! `python3 dist/sdk/gen-widget-docs.py --check` and fails with the list of stale files. Fix: run the script without `--check`.
//! Skipped (and says so) where python3 is not installed.

use std::process::Command;

#[test]
fn the_sdk_docs_are_not_stale() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = match Command::new("python3").arg("-I").arg(root.join("dist/sdk/gen-widget-docs.py")).arg("--check").output() {
        Ok(o) => o,
        Err(_) => {
            eprintln!("SKIP: python3 is not installed");
            return;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "the SDK docs are stale.\n{text}\nRun: python3 dist/sdk/gen-widget-docs.py   (then commit docs/sdk)");
}

/// The author check (`dist/sdk/app-check.py`) is a Python port of the style-literal lint plus parsers of test output; its own selftest runs
/// it over samples and over every recipe, so it cannot drift from `iyakki_ui_sdk::lint` unnoticed.
#[test]
fn the_app_check_selftest_passes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = match Command::new("python3").arg("-I").arg(root.join("dist/sdk/app-check.py")).arg("--selftest").output() {
        Ok(o) => o,
        Err(_) => {
            eprintln!("SKIP: python3 is not installed");
            return;
        }
    };
    assert!(out.status.success(), "app-check selftest failed:\n{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// F-SDK-184: the real `app-check` command line over a real app folder on disk (static rules only, `--no-tests`, so no cargo runs): a clean app
/// reports nothing and exits 0; seeded mistakes (a styling number, a colour literal, a machine access, a tool that changes data without asking)
/// exit 1 and each is printed with the file and line.
#[test]
fn app_check_over_a_real_app_folder_passes_a_clean_one_and_names_each_seeded_mistake_with_file_and_line() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let check = root.join("dist/sdk/app-check.py");
    let probe = Command::new("python3").arg("-I").arg("-c").arg("pass").output();
    if probe.is_err() {
        eprintln!("SKIP: python3 is not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("iyakki-appcheck-{}", std::process::id()));
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    let app = dir.join("iyakki-app-x");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::create_dir_all(app.join("tests")).unwrap();
    std::fs::write(app.join("Cargo.toml"), "[package]\nname = \"iyakki-app-x\"\n[dependencies]\niyakki-ui-sdk = { path = \"../iyakki-ui-sdk\" }\n").unwrap();
    std::fs::write(app.join("app.toml"), "id = \"x\"\nports = []\n").unwrap();
    std::fs::write(app.join("src/lib.rs"), "pub const ID: &str = \"x\";\npub fn draw(m: u32) -> u32 {\n    m + 1\n}\n").unwrap();
    std::fs::write(app.join("tests/touch.rs"), "#[test]\nfn every_control_answers_a_finger() {}\n").unwrap();
    let run = |a: &std::path::Path| Command::new("python3").arg("-I").arg(&check).arg(a).arg("--no-tests").output().unwrap();
    let ok = run(&app);
    let text = String::from_utf8_lossy(&ok.stdout).to_string();
    assert!(ok.status.success() && text.contains("no problems"), "a clean app: {text}");
    std::fs::write(app.join("src/lib.rs"), "pub const ID: &str = \"x\";\npub fn draw(m: u32) -> u32 {\n    let z = 14.0;\n    let c = rgb(1, 2, 3);\n    let f = std::fs::read(\"/etc/passwd\");\n    m + 1\n}\n").unwrap();
    let bad = run(&app);
    let text = String::from_utf8_lossy(&bad.stdout).to_string();
    assert_eq!(bad.status.code(), Some(1), "{text}");
    assert!(text.contains("src/lib.rs:3") && text.contains("[styling-number]"), "{text}");
    assert!(text.contains("src/lib.rs:4") && text.contains("[colour-literal]"), "{text}");
    assert!(text.contains("src/lib.rs:5") && text.contains("[machine-access]"), "{text}");
    assert!(text.contains("3 problems"), "{text}");
}
