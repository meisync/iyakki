//! A private root for every test (docs/development/TEST-FRAMEWORK.md, rule 3). No test shares a folder, a socket path or a port with
//! another one; nothing is written under the checkout; nothing has a fixed name under `/tmp`.
//!
//! [`TestRoot::new`] makes a folder that is unique (process id and a counter), short (Unix socket paths below it fit the kernel's
//! limit), canonical (code that compares real paths works), outside every Cargo project and git work tree (a project lookup that walks up
//! finds nothing), on the base the gate names (`IYAKKI_SHORT_TMP`, then `TMPDIR`, then `/tmp`), and removed when the guard is dropped, also
//! when the test panics. Roots left by a process that was killed are removed by the next test process.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The variable a gate sets to a short folder on disk for test roots.
pub const SHORT_TMP_VAR: &str = "IYAKKI_SHORT_TMP";
/// Set to 1 to keep the roots after the tests (to look at what a failed test left).
pub const KEEP_VAR: &str = "IYAKKI_KEEP_TEST_ROOTS";
/// The longest base folder a root is made in (with the root's own name the path stays within 64 bytes).
pub const MAX_BASE: usize = 44;
const MARK: &str = ".iyakki-test-root";

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Is the folder, or one above it, a Cargo project or a git work tree?
pub fn inside_a_project(p: &Path) -> bool {
    p.ancestors().any(|a| a.join("Cargo.toml").exists() || a.join(".git").exists())
}

/// The base for test roots: the first of `gate` (the folder the gate names), `tmp` (the temp folder), `/tmp` and `/var/tmp` that is a
/// short real folder outside every project. A `TMPDIR` inside the checkout (the release scripts set `target/tmp`) is never used: a git
/// or cargo lookup from a root below it would find the checkout (gate 2026-12-14, the apps layer stall).
pub fn choose_base(gate: Option<PathBuf>, tmp: Option<PathBuf>) -> PathBuf {
    let fallback = [PathBuf::from("/tmp"), PathBuf::from("/var/tmp")];
    for c in gate.into_iter().chain(tmp).chain(fallback) {
        if std::fs::create_dir_all(&c).is_err() {
            continue;
        }
        let Ok(real) = std::fs::canonicalize(&c) else { continue };
        if real.is_dir() && real.as_os_str().len() <= MAX_BASE && !inside_a_project(&real) {
            return real;
        }
    }
    panic!("testkit: no short writable folder outside every checkout for test roots (set {SHORT_TMP_VAR} to one)");
}

fn base36(mut v: u32) -> String {
    const D: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(D[(v % 36) as usize]);
        v /= 36;
        if v == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Removes the roots of processes that no longer exist (a test program that was killed could not clean up). Only folders that carry the
/// kit's marker file and the name shape `k<pid>-<n>-<tag>` are touched.
fn sweep(base: &Path) {
    let Ok(rd) = std::fs::read_dir(base) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(pid) = name.strip_prefix('k').and_then(|r| r.split('-').next()).and_then(|p| u32::from_str_radix(p, 36).ok()) else { continue };
        if pid != std::process::id() && !crate::os::alive(pid) && e.path().join(MARK).is_file() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The private folder of one test. Dropping it removes the folder.
#[derive(Debug)]
pub struct TestRoot {
    path: PathBuf,
}

impl TestRoot {
    /// A fresh root; `tag` (letters, digits, `-`; the first six are used) helps a person reading a listing.
    pub fn new(tag: &str) -> TestRoot {
        let base = choose_base(std::env::var_os(SHORT_TMP_VAR).map(PathBuf::from), Some(std::env::temp_dir()));
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(|| sweep(&base));
        let tag: String = tag.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(6).collect();
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = base.join(format!("k{}-{}-{tag}", base36(std::process::id()), base36(n)));
        // create_dir (not _all): a folder that exists already is somebody else's and is never taken over
        std::fs::create_dir(&path).unwrap_or_else(|e| panic!("testkit: the test root {} could not be made: {e}", path.display()));
        let _ = std::fs::write(path.join(MARK), b"");
        TestRoot { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A path below the root (nothing is created).
    pub fn join(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.path.join(rel)
    }

    /// A folder below the root, created.
    pub fn dir(&self, rel: impl AsRef<Path>) -> PathBuf {
        let d = self.path.join(rel);
        std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("testkit: {} could not be made: {e}", d.display()));
        d
    }

    /// The path of a Unix socket below the root: `<root>/<name>.sock`, checked against the kernel's limit (the code allows 100 bytes).
    pub fn sock(&self, name: &str) -> PathBuf {
        let p = self.path.join(format!("{name}.sock"));
        assert!(p.as_os_str().len() <= 100, "testkit: the socket path {} is longer than 100 bytes: use a shorter name", p.display());
        p
    }

    /// A TCP listener on a port of its own (the kernel picks it: bind to port 0). Hand the LISTENER to the server under test; a number
    /// that is read, freed and bound again can be taken by another test in between.
    pub fn listener(&self) -> TcpListener {
        TcpListener::bind(("127.0.0.1", 0)).expect("testkit: bind 127.0.0.1:0")
    }

    /// A `git` command that cannot see above the root (`GIT_CEILING_DIRECTORIES`), reads no machine or personal configuration, asks
    /// nothing and takes no optional locks: a folder that must not be a repository stays one whatever is above it.
    pub fn git(&self, dir: &Path) -> std::process::Command {
        let mut c = std::process::Command::new("git");
        c.current_dir(dir)
            // the ceiling is the folder ABOVE the root: git does not look into a ceiling folder or above it, and a repository made at the root
            // itself must still be found from a folder below the root
            .env("GIT_CEILING_DIRECTORIES", self.path.parent().unwrap_or(&self.path))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(["-c", "user.name=IYAKKI test", "-c", "user.email=test@localhost", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"]);
        c
    }

    /// The files below the root, relative, with sizes (at most `max` lines; for the failure report).
    pub fn listing(&self, max: usize) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<String>, max: usize) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                if out.len() >= max {
                    return;
                }
                let p = e.path();
                let rel = p.strip_prefix(root).unwrap_or(&p).display().to_string();
                if rel == MARK {
                    continue;
                }
                match e.metadata() {
                    Ok(m) if m.is_dir() => {
                        out.push(format!("{rel}/"));
                        walk(&p, root, out, max);
                    }
                    Ok(m) => out.push(format!("{rel} ({} bytes)", m.len())),
                    Err(_) => out.push(format!("{rel} (unreadable)")),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.path, &self.path, &mut out, max);
        out
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        if std::env::var(KEEP_VAR).is_ok_and(|v| v == "1") {
            eprintln!("testkit: kept {} ({KEEP_VAR}=1)", self.path.display());
            return;
        }
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_of_a_dead_process_is_swept_and_one_without_the_marker_or_of_a_living_process_is_left_alone() {
        let base = TestRoot::new("sweep");
        // process ids far above any real one (base 36 "zzzzzz" is over two thousand million)
        let dead = base.dir("kzzzzzz-0-dead");
        std::fs::write(dead.join(MARK), b"").unwrap();
        let foreign = base.dir("kzzzzzy-0-other"); // no marker: not the kit's
        let mine = base.dir(format!("k{}-0-live", base36(std::process::id())));
        std::fs::write(mine.join(MARK), b"").unwrap();
        sweep(base.path());
        assert!(!dead.exists() && foreign.exists() && mine.exists());
    }

    #[test]
    fn a_listener_has_a_port_of_its_own_and_git_does_not_look_above_the_root() {
        let r = TestRoot::new("net");
        let (a, b) = (r.listener(), r.listener());
        assert_ne!(a.local_addr().unwrap().port(), b.local_addr().unwrap().port());
        let plain = r.dir("plain");
        std::fs::write(r.join("plain/a.txt"), b"x").unwrap();
        assert_eq!(r.listing(10), vec!["plain/".to_string(), "plain/a.txt (1 bytes)".to_string()]);
        if std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success()) {
            // a repository ABOVE the root's folder must not be found from inside it
            let outer = TestRoot::new("outer");
            assert!(outer.git(outer.path()).args(["init", "-q"]).status().unwrap().success());
            let inner = outer.dir("in/side");
            let fenced = TestRoot { path: outer.join("in") };
            let o = fenced.git(&inner).args(["rev-parse", "--show-toplevel"]).output().unwrap();
            assert!(!o.status.success(), "git stopped at the ceiling: {}", String::from_utf8_lossy(&o.stdout));
            std::mem::forget(fenced); // `outer` owns the folder
        }
        let _ = plain;
    }
}
