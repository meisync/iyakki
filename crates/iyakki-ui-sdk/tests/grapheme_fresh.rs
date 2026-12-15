//! F-SDK-9948a: the grapheme table in `src/graphemetable.rs` is what `dist/sdk/gen-grapheme-table.py` writes from the Unicode data files in `data/unicode-16.0.0`.
//! It runs `python3 -I dist/sdk/gen-grapheme-table.py --check` and fails with the name of the stale file. Fix: run the script without `--check`.

#[test]
fn the_generated_tables_are_what_the_data_files_give() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = match std::process::Command::new("python3").arg("-I").arg(root.join("dist/sdk/gen-grapheme-table.py")).arg("--check").output() {
        Ok(o) => o,
        Err(e) => panic!("python3 is needed to check the grapheme table: {e}"),
    };
    assert!(out.status.success(), "stale table: {}", String::from_utf8_lossy(&out.stdout));
}
