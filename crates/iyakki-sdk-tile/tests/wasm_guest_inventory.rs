//! The ratchet behind dist/scripts/check-wasm-guests.sh (F-SDK-2200, KI-2060): the list `dist/scripts/wasm-guests.txt` of crates whose WASM tile guest is
//! built for wasm32 and run in the sandbox is exactly the set of crates that have a `src/guest.rs`. A new tile that is not listed fails here, a listed
//! crate that lost its guest or its sandbox test fails here, and a crate that exports its guest must say so in its manifest (`crate-type` has `cdylib`).
//! It reads files only: it needs no wasm32 target, so it runs everywhere; the script is what builds.
use std::collections::BTreeSet;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn listed() -> BTreeSet<String> {
    let text = std::fs::read_to_string(root().join("dist/scripts/wasm-guests.txt")).expect("dist/scripts/wasm-guests.txt");
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect()
}

fn with_guest() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(root().join("crates")).expect("crates folder").flatten() {
        if e.path().join("src/guest.rs").is_file() {
            out.insert(e.file_name().to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
fn wasm_guest_list_is_complete() {
    let (listed, found) = (listed(), with_guest());
    let missing: Vec<_> = found.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&found).collect();
    assert!(missing.is_empty(), "these crates have a src/guest.rs but are not in dist/scripts/wasm-guests.txt (so nothing builds them for wasm32): {missing:?}");
    assert!(stale.is_empty(), "these are listed in dist/scripts/wasm-guests.txt but have no src/guest.rs: {stale:?}");
}

#[test]
fn every_listed_guest_has_a_sandbox_test_and_exports_a_module() {
    for c in listed() {
        let dir = root().join("crates").join(&c);
        assert!(dir.join("tests/wasm32_guest.rs").is_file(), "{c}: no tests/wasm32_guest.rs, so its tile is never run in the sandbox");
        let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(toml.contains("cdylib"), "{c}: Cargo.toml has no cdylib crate type, so no .wasm module comes out of the build");
    }
}

#[test]
fn the_script_reads_the_same_list_and_does_not_let_a_skip_pass() {
    let script = std::fs::read_to_string(root().join("dist/scripts/check-wasm-guests.sh")).unwrap();
    assert!(script.contains("dist/scripts/wasm-guests.txt"), "the script reads the list");
    assert!(script.contains("skipped: the wasm32"), "a skipped sandbox test must fail the script");
}
