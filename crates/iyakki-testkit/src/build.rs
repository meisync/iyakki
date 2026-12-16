//! Things that are built once and then only read (docs/development/TEST-FRAMEWORK.md, rule 3): a WASM guest module, a prepared data
//! folder. The tests of one program run in parallel threads and several test programs run at the same time; the gate of 2026-12-15 lost a
//! layer because 26 tests each built the same module into one folder and removed it under each other. Here the thing is built ONCE per
//! key, every caller gets the same result, a failed build fails every caller with the same words, and no test removes the folder.
//!
//! * [`build_once`]: once per test program, into a folder of this process (removed by a later test process when this one is gone).
//! * [`build_shared`]: into a folder several programs share (a cargo target folder); the build holds a file lock so two programs never
//!   write it together.
//! * [`wasm_guest`]: the WASM guest of a package, on top of [`build_shared`] (replaces the copy in every `tests/wasm32_guest.rs`).

use crate::root::TestRoot;
use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

type Built = Result<Arc<dyn Any + Send + Sync>, String>;

static MEMO: Mutex<Option<HashMap<String, Arc<OnceLock<Built>>>>> = Mutex::new(None);
/// The folders of [`build_once`]: kept until the process ends, so no test can outlive the thing it reads.
static KEPT: Mutex<Vec<TestRoot>> = Mutex::new(Vec::new());

/// How long a build may wait for another program's build of the same thing.
pub const BUILD_LOCK_BUDGET: Duration = Duration::from_secs(1800);

fn memo<T: Clone + Send + Sync + 'static>(key: &str, build: impl FnOnce() -> T) -> T {
    let cell = MEMO.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashMap::new).entry(key.to_string()).or_default().clone();
    // every caller but the first parks here until the first is done (a OnceLock: no polling)
    let built = cell.get_or_init(|| match std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)) {
        Ok(v) => Ok(Arc::new(v) as Arc<dyn Any + Send + Sync>),
        Err(e) => Err(crate::watchdog::panic_text(e)),
    });
    match built {
        Ok(v) => v.downcast_ref::<T>().unwrap_or_else(|| panic!("testkit build {key:?}: asked for with two different types")).clone(),
        Err(e) => panic!("testkit build {key:?} failed (built once; every test that needs it fails with these words): {e}"),
    }
}

/// Builds the thing named `key` once per test program. `build` gets an empty folder of this process to build into and returns what the
/// tests need (bytes, a path below the folder). Every later call returns a clone of that; the folder stays until the process ends.
pub fn build_once<T: Clone + Send + Sync + 'static>(key: &str, build: impl FnOnce(&Path) -> T) -> T {
    memo(&format!("once:{key}"), || {
        let root = TestRoot::new("build");
        let v = build(root.path());
        KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(root);
        v
    })
}

/// A lock between test PROGRAMS on `<dir>/.testkit-<key>.lock` (an `flock`: the kernel lets go when the holder dies). Waiting for another
/// process cannot be woken by a signal of ours, so this is one of the few real pauses in the kit; it is bounded and names the file.
struct FileLock(std::fs::File);

impl FileLock {
    fn take(dir: &Path, key: &str, budget: Duration) -> FileLock {
        use std::os::fd::AsRawFd;
        let _ = std::fs::create_dir_all(dir);
        let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let path = dir.join(format!(".testkit-{safe}.lock"));
        let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&path).unwrap_or_else(|e| panic!("testkit build lock {}: {e}", path.display()));
        let _listed = crate::reg::wait_begin(&format!("the build lock {}", path.display()), None);
        let start = Instant::now();
        // SAFETY: the descriptor is open and owned by `file`; flock only reads the two integers.
        while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            assert!(start.elapsed() < budget, "testkit build lock {} not free after {budget:?}: another test program has been building for that long", path.display());
            std::thread::sleep(Duration::from_millis(25));
        }
        FileLock(file)
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is still open; closing it would drop the lock too.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// Builds the thing named `key` once per test program into `dir`, a folder several test programs share and that outlives them (a cargo
/// target folder: the build tool decides what is fresh). While `build` runs this process holds the file lock of `key` in `dir`, so two
/// programs never build the same output together. Nothing here ever removes `dir`.
pub fn build_shared<T: Clone + Send + Sync + 'static>(dir: &Path, key: &str, build: impl FnOnce(&Path) -> T) -> T {
    memo(&format!("shared:{}:{key}", dir.display()), || {
        let _lock = FileLock::take(dir, key, BUILD_LOCK_BUDGET);
        build(dir)
    })
}

/// Is the wasm32-unknown-unknown target of the Rust in use installed?
pub fn wasm_target_installed() -> bool {
    let sysroot = std::process::Command::new("rustc").args(["--print", "sysroot"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    sysroot.is_some_and(|s| PathBuf::from(s).join("lib/rustlib/wasm32-unknown-unknown/lib").is_dir())
}

/// Where guest modules are built: the `CARGO_TARGET_DIR` of the run when there is one (the gate: the build is shared with everything
/// else), else `wasm-guests` in the target folder this test program was built into, else a folder of this process.
fn wasm_target_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(d);
    }
    // a test program is <target>/<profile>/deps/<name>-<hash>
    let exe = std::env::current_exe().ok();
    let target = exe.as_deref().and_then(Path::parent).filter(|d| d.file_name().is_some_and(|n| n == "deps")).and_then(Path::parent).and_then(Path::parent);
    match target {
        Some(t) => t.join("wasm-guests"),
        None => build_once("wasm-target-dir", |d| d.to_path_buf()),
    }
}

/// The WASM guest of `package` (built with `--release --lib --offline --target wasm32-unknown-unknown` and `features`), as bytes; `None`
/// (with one line on stderr) when the wasm32 target is not installed. Built once per test program whatever the number of tests that ask,
/// under a file lock between programs; nobody removes the build folder.
pub fn wasm_guest(package: &str, features: &[&str], manifest_dir: &str) -> Option<Vec<u8>> {
    let dir = wasm_target_dir();
    let key = format!("wasm-{package}-{}", features.join("+"));
    let (package, features, manifest_dir) = (package.to_string(), features.join(","), manifest_dir.to_string());
    let bytes: Option<Arc<Vec<u8>>> = build_shared(&dir, &key, move |dir| {
        if !wasm_target_installed() {
            eprintln!("skipped: the wasm32-unknown-unknown target is not installed");
            return None;
        }
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = std::process::Command::new(cargo);
        cmd.args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", &package]);
        if !features.is_empty() {
            cmd.args(["--features", &features]);
        }
        let out = cmd.env("CARGO_TARGET_DIR", dir).env_remove("RUSTFLAGS").current_dir(&manifest_dir).output().expect("cargo starts");
        assert!(out.status.success(), "the wasm guest of {package} did not build: {}", String::from_utf8_lossy(&out.stderr));
        let file = dir.join("wasm32-unknown-unknown/release").join(format!("{}.wasm", package.replace('-', "_")));
        Some(Arc::new(std::fs::read(&file).unwrap_or_else(|e| panic!("the wasm file {}: {e}", file.display()))))
    });
    bytes.map(|b| b.as_ref().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn twenty_six_tests_that_ask_for_one_module_build_it_once_and_nobody_loses_the_folder() {
        // the gate failure of 2026-12-15 in small: every test "builds" into the folder it is given and reads the file back
        static BUILDS: AtomicU32 = AtomicU32::new(0);
        let get = || {
            build_once("selftest-module", |dir| {
                BUILDS.fetch_add(1, Ordering::SeqCst);
                std::fs::write(dir.join("module.wasm"), b"\0asm").unwrap();
                dir.join("module.wasm")
            })
        };
        let paths: Vec<PathBuf> = std::thread::scope(|s| (0..26).map(|_| s.spawn(get)).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        assert_eq!(BUILDS.load(Ordering::SeqCst), 1, "built once");
        assert!(paths.iter().all(|p| p == &paths[0] && std::fs::read(p).unwrap() == b"\0asm"), "every test reads the same file, and it is still there");
    }

    #[test]
    fn a_failed_build_fails_every_caller_with_the_same_words_and_is_not_tried_again() {
        static TRIES: AtomicU32 = AtomicU32::new(0);
        let get = || {
            std::panic::catch_unwind(|| {
                build_once("selftest-broken", |_| -> u8 {
                    TRIES.fetch_add(1, Ordering::SeqCst);
                    panic!("the compiler said no")
                })
            })
            .map_err(crate::watchdog::panic_text)
        };
        let (a, b) = (get().unwrap_err(), get().unwrap_err());
        assert!(a.contains("the compiler said no") && a == b, "{a} / {b}");
        assert_eq!(TRIES.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn two_programs_never_build_the_same_shared_output_together() {
        // the second "program" is a second lock holder in this process: an flock is per open file, so it behaves like another process
        let shared = TestRoot::new("shared");
        let held = FileLock::take(shared.path(), "out", Duration::from_secs(5));
        let dir = shared.path().to_path_buf();
        let e = std::thread::spawn(move || std::panic::catch_unwind(|| drop(FileLock::take(&dir, "out", Duration::from_millis(80)))).map_err(crate::watchdog::panic_text)).join().unwrap().unwrap_err();
        assert!(e.contains("not free after") && e.contains(".testkit-out.lock"), "{e}");
        drop(held);
        let n = build_shared(shared.path(), "out", |d| {
            std::fs::write(d.join("out.bin"), b"1").unwrap();
            1u8
        });
        assert_eq!((n, build_shared(shared.path(), "out", |_| 2u8)), (1, 1), "the second call of this program gets the first result");
        assert!(shared.join("out.bin").exists());
    }
}
