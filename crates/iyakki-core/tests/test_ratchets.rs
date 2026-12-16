//! The ratchets of the test framework (docs/development/TEST-FRAMEWORK.md, "Ratchets"): per crate, test code may not gain a `sleep(`, an
//! unguarded `set_var`, a `Fake*`/`Mock*`/`Stub*` type, a `temp_dir()` folder of its own making, or a line in the test kit's leak list.
//! `dist/scripts/test-ratchets.py --check` compares today's counts with `docs/development/test-ratchet.txt`; the numbers only shrink, and when
//! one fell the table must be lowered (`--write`) so the gain is kept.

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn script(args: &[&str], root: &std::path::Path) -> (i32, String) {
    let out = Command::new("python3").arg(root.join("dist/scripts/test-ratchets.py")).args(args).current_dir(root).output().expect("python3 is needed for the test ratchets");
    (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn sleeps_set_vars_fakes_and_temp_folders_in_test_code_may_only_shrink() {
    let (code, text) = script(&["--check"], &root());
    assert!(code == 0, "{}", if code == 2 { format!("Good: fewer than the table allows. Lower the table: python3 dist/scripts/test-ratchets.py --write\n{text}") } else { text });
}

#[test]
fn the_scanner_counts_test_code_only_and_a_higher_count_is_refused() {
    // a made-up tree: one crate with product code, a test module and a tests/ folder
    let tree = std::env::temp_dir().join(format!("iyakki-test-ratchets-{}", std::process::id())); // counted by its own ratchet: the kit is not a dependency of this crate
    let _ = std::fs::remove_dir_all(&tree);
    std::fs::create_dir_all(tree.join("crates/demo/src")).unwrap();
    std::fs::create_dir_all(tree.join("crates/demo/tests")).unwrap();
    std::fs::create_dir_all(tree.join("dist/scripts")).unwrap();
    std::fs::create_dir_all(tree.join("docs/development")).unwrap();
    std::fs::copy(root().join("dist/scripts/test-ratchets.py"), tree.join("dist/scripts/test-ratchets.py")).unwrap();
    let product = "pub fn nap() { std::thread::sleep(std::time::Duration::from_millis(1)); }\npub struct FakeNews;\n";
    let tests = "#[cfg(test)]\nmod tests {\n    struct FakeClock;\n    // sleep( in a comment is not counted\n    #[test]\n    fn t() { std::thread::sleep(std::time::Duration::from_millis(1)); std::env::set_var(\"A\", \"1\"); }\n}\n"; // flaky-ok: fixture text for the scanner, nothing here runs
    std::fs::write(tree.join("crates/demo/src/lib.rs"), format!("{product}{tests}")).unwrap();
    std::fs::write(tree.join("crates/demo/tests/it.rs"), "enum MockNet { A }\n#[test]\nfn t() { let _d = std::env::temp_dir(); }\n").unwrap();
    let (code, counts) = script(&["--counts"], &tree);
    assert_eq!(code, 0, "{counts}");
    assert_eq!(counts.lines().collect::<Vec<_>>(), vec!["demo fake 2", "demo setvar 1", "demo sleep 1", "demo tmpdir 1"], "product code is not counted; the test module and tests/ are"); // flaky-ok: fixture counts, nothing here runs
    assert_eq!(script(&["--init"], &tree).0, 0);
    assert_eq!(script(&["--check"], &tree).0, 0);
    // one more sleep in a test: refused, and --write will not raise the table
    std::fs::write(tree.join("crates/demo/tests/more.rs"), "#[test]\nfn t() { std::thread::sleep(std::time::Duration::from_millis(1)); }\n").unwrap();
    let (code, text) = script(&["--check"], &tree);
    assert!(code == 1 && text.contains("demo sleep: 2 now, 1 allowed"), "{code} {text}");
    assert_eq!(script(&["--write"], &tree).0, 1, "a ratchet is never raised by the tool");
    // the sleep is removed again and a fake goes too: the table must be lowered, and then it holds the new number
    std::fs::remove_file(tree.join("crates/demo/tests/more.rs")).unwrap();
    std::fs::write(tree.join("crates/demo/tests/it.rs"), "#[test]\nfn t() { let _d = std::env::temp_dir(); }\n").unwrap();
    assert_eq!(script(&["--check"], &tree).0, 2, "fewer than allowed: lower the table");
    assert_eq!(script(&["--write"], &tree).0, 0);
    assert!(std::fs::read_to_string(tree.join("docs/development/test-ratchet.txt")).unwrap().contains("demo fake 1\n"));
    assert_eq!(script(&["--check"], &tree).0, 0);
    let _ = std::fs::remove_dir_all(&tree);
}
