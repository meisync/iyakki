//! Per-test temporary folders (test builds only).
//!
//! Tests run in one process, in parallel, and `./run.sh test` points `TMPDIR` at `target/tmp` inside the build tree, which on a
//! developer machine is usually below `$HOME` and below a long path. Two things followed from that and made tests fail for reasons
//! that were not bugs: (1) tests that need a folder OUTSIDE the person's home found it inside, and (2) Unix socket paths (at most
//! 108 bytes, the code allows 100) came out too long. This module gives every call its own folder (process id plus a counter, so
//! two tests never share or delete each other's folder) and offers the two special cases. Folders left behind by a process that no
//! longer exists are removed on the next call.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// The base for ordinary test folders: `TMPDIR` (the build tree under `./run.sh test`), else the system default.
pub fn base() -> PathBuf {
    std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir())
}

fn alive(pid: u32) -> bool {
    // no /proc (macOS): cannot tell, so a folder of another process is never swept (it may belong to a test run still going)
    iyakki_core_local::procfacts::is_alive(pid).unwrap_or(true)
}

/// Removes `<prefix>-<pid>-...` folders in `dir` whose process is gone.
fn sweep(dir: &Path, prefix: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix(prefix).and_then(|r| r.strip_prefix('-')) else { continue };
        if let Some(pid) = rest.split('-').next().and_then(|p| p.parse::<u32>().ok()) {
            if pid != std::process::id() && !alive(pid) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

fn make(dir: &Path, prefix: &str, tag: &str) -> PathBuf {
    sweep(dir, prefix);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let d = dir.join(format!("{prefix}-{}-{n}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // the real path: `/tmp` and `/var` are links on macOS, and code that checks a folder against the allowed folders compares real paths
    std::fs::canonicalize(&d).unwrap_or(d)
}

/// Does nothing answer on `127.0.0.1:port`? A port that was just freed can be taken at once by another test of this process (they all
/// bind port 0), so a refusal at any try within two seconds is the proof; only a port that answers the whole time is a failure.
pub fn port_is_closed(port: u16) -> bool {
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(2) {
        if std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), std::time::Duration::from_millis(200)).is_err() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// A fresh folder of its own under [`base`].
pub fn unique(prefix: &str, tag: &str) -> PathBuf {
    make(&base(), prefix, tag)
}

/// A fresh folder that is NOT below the real `$HOME` (for tests of "outside your home folder"). Tries the test base, then `/tmp`,
/// `/var/tmp` and `/dev/shm`.
pub fn outside_home(prefix: &str, tag: &str) -> PathBuf {
    let home = std::env::var("HOME").ok().and_then(|h| std::fs::canonicalize(h).ok());
    let under_home = |p: &Path| home.as_ref().is_some_and(|h| p.starts_with(h));
    for c in [base(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp"), PathBuf::from("/dev/shm")] {
        if c.is_dir() && !under_home(&c) {
            return make(&c, prefix, tag);
        }
    }
    panic!("no writable folder outside $HOME for the test");
}

/// Whether a folder or one of its parents is a Cargo project or a git work tree (what a project lookup that walks up would find).
fn inside_a_project(p: &Path) -> bool {
    p.ancestors().any(|a| a.join("Cargo.toml").exists() || a.join(".git").exists())
}

/// A fresh folder that is NOT inside any Cargo project or git work tree (for tests of "no project here" and "not a git folder"). The
/// gate sets `TMPDIR` inside the repository's own `target/`, so the test base is below the repo's `Cargo.toml` and `.git`. Tries the
/// test base, then `/tmp`, `/var/tmp` and `/dev/shm`.
pub fn outside_project(prefix: &str, tag: &str) -> PathBuf {
    for c in [base(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp"), PathBuf::from("/dev/shm")] {
        let c = std::fs::canonicalize(&c).unwrap_or(c);
        if c.is_dir() && !inside_a_project(&c) {
            return make(&c, prefix, tag);
        }
    }
    panic!("no writable folder outside every Cargo project and git work tree for the test");
}

/// A fresh folder that is neither below the real `$HOME` nor inside any Cargo project or git work tree (tests of the file roots of a person
/// whose home is the machine's `$HOME`, with a repository to merge in: a gate's `TMPDIR` is `<repo>/target/tmp`, below both). Tries the test
/// base, then `/tmp`, `/var/tmp` and `/dev/shm`.
pub fn outside_home_and_project(prefix: &str, tag: &str) -> PathBuf {
    let home = std::env::var("HOME").ok().and_then(|h| std::fs::canonicalize(h).ok());
    let cands = [base(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp"), PathBuf::from("/dev/shm")];
    match first_outside_home_and_project(&cands, home.as_deref()) {
        Some(c) => make(&c, prefix, tag),
        None => panic!("no writable folder outside $HOME and outside every Cargo project and git work tree for the test"),
    }
}

/// The first candidate that is a folder, is not below `home` and is not inside a project (after links are followed).
fn first_outside_home_and_project(cands: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    cands.iter().map(|c| std::fs::canonicalize(c).unwrap_or_else(|_| c.clone())).find(|c| c.is_dir() && !home.is_some_and(|h| c.starts_with(h)) && !inside_a_project(c))
}

#[cfg(test)]
#[test]
fn a_gate_temp_folder_inside_the_repo_and_the_home_is_skipped_for_one_outside_both() {
    // the gate's TMPDIR: <repo>/target/tmp, with the repo below the home
    let home = PathBuf::from(format!("/tmp/iyakki-tdhome-{}", std::process::id()));
    let repo_tmp = home.join("repo").join("target").join("tmp");
    std::fs::create_dir_all(&repo_tmp).unwrap();
    std::fs::create_dir_all(home.join("repo").join(".git")).unwrap();
    let home_real = std::fs::canonicalize(&home).unwrap();
    let outside = first_outside_home_and_project(&[repo_tmp.clone(), PathBuf::from("/tmp")], Some(&home_real));
    // /tmp itself is the answer: neither below this home nor in a project (unless the machine's /tmp is, which no test machine has)
    assert_eq!(outside, std::fs::canonicalize("/tmp").ok().filter(|t| !inside_a_project(t)));
    assert_ne!(outside.as_deref(), Some(repo_tmp.as_path()));
    let _ = std::fs::remove_dir_all(&home);
    let o = outside_home_and_project("iyakki-tdtest", "oh");
    assert!(!inside_a_project(&o));
    let _ = std::fs::remove_dir_all(o);
}

/// A fresh folder whose path is short enough for Unix sockets inside it (`budget` bytes of the folder itself at most 40, so that
/// `<folder>/<a few levels>/agent.sock` stays below the 100 bytes the code allows). Uses the test base when it is short, else `/tmp`.
pub fn short(prefix: &str, tag: &str) -> PathBuf {
    let root = short_root(base(), std::env::var_os("IYAKKI_SHORT_TMP").map(PathBuf::from));
    sweep_compact(&root);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let d = root.join(compact_name(prefix, tag, std::process::id(), n));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap_or(d)
}

/// The name of a short folder: `<prefix without "iyakki-", at most 10 chars>-<pid base 36>-<counter base 36>-<tag, at most 12 chars>`.
/// Bounded (at most 10 + 7 + 7 + 12 + 3 = 39 bytes whatever the process id or the number of folders made), so a path built from it and a few
/// levels below stays inside the Unix socket budget and inside the 64-character words some services allow; still unique per process and call.
fn compact_name(prefix: &str, tag: &str, pid: u32, n: u32) -> String {
    let (p, t) = compact_words(prefix, tag);
    format!("{p}-{}-{}-{t}", base36(pid), base36(n))
}

/// The prefix word and the tag word of a compact folder name.
fn compact_words(prefix: &str, tag: &str) -> (String, String) {
    let cut = |s: &str, max: usize| -> String { s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(max).collect() };
    // A dash inside the prefix would make the name's first words look like `<word>-<pid>-<counter>` to `sweep_compact` ("keys-core-<pid>-..." read "core" as a process id,
    // found no such process and removed a live test's folder: gate sweep 2026-12-17, KI-25200 tests), so the prefix keeps none.
    (cut(prefix.strip_prefix("iyakki-").unwrap_or(prefix), 10).replace('-', "_"), cut(tag, 12))
}

#[cfg(test)]
#[test]
fn a_prefix_with_a_dash_is_never_mistaken_by_the_sweep_for_a_dead_process_and_its_folder_survives() {
    let a = short("iyakki-keys-core", "sweepdash");
    let b = short("iyakki-real-assist", "sweepdash");
    let _other = short("iyakki-sweeper", "x"); // every call sweeps the short root
    assert!(a.is_dir() && b.is_dir(), "a live test's folder was swept away: {a:?} {b:?}");
    let name = a.file_name().unwrap().to_string_lossy().to_string();
    assert_eq!(name.splitn(4, '-').count(), 4, "{name}");
    assert!(u32::from_str_radix(name.split('-').nth(1).unwrap(), 36).is_ok_and(|p| p == std::process::id()), "the second word is this process: {name}");
    let _ = std::fs::remove_dir_all(a);
    let _ = std::fs::remove_dir_all(b);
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

/// Removes compact folders (see [`compact_name`]) whose process (the second word, base 36) is gone: only names of exactly four words with a
/// base-36 process id and counter, so a folder of anything else is never touched.
fn sweep_compact(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let w: Vec<&str> = name.splitn(4, '-').collect();
        if w.len() == 4 && w[0].len() <= 10 && !w[0].is_empty() && w[3].len() <= 12 {
            if let (Ok(pid), Ok(_)) = (u32::from_str_radix(w[1], 36), u32::from_str_radix(w[2], 36)) {
                if pid != std::process::id() && w[1].len() <= 7 && !alive(pid) && e.path().is_dir() {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
    }
}

/// Where short folders go: the test base when it is short, else `IYAKKI_SHORT_TMP` when that is a short folder (a release gate sets it
/// to a folder on disk so big scratch folders do not fill `/tmp`, which is RAM), else `/tmp`.
fn short_root(base: PathBuf, env: Option<PathBuf>) -> PathBuf {
    if base.as_os_str().len() <= 20 {
        return base;
    }
    match env {
        Some(p) if p.as_os_str().len() <= 20 && std::fs::create_dir_all(&p).is_ok() => p,
        _ => PathBuf::from("/tmp"),
    }
}

#[cfg(test)]
#[test]
fn short_folders_go_to_the_short_disk_folder_when_one_is_given_and_else_to_tmp() {
    let long = PathBuf::from("/a/very/long/build/tree/target/tmp");
    assert_eq!(short_root(PathBuf::from("/tmp"), None), PathBuf::from("/tmp"));
    assert_eq!(short_root(long.clone(), None), PathBuf::from("/tmp"));
    // a short folder of its own (the process id keeps two runs apart; a fixed name under the temp folder is a flaky-test pattern)
    let ok = PathBuf::from(format!("/tmp/ist-{}", std::process::id()));
    assert_eq!(short_root(long.clone(), Some(ok.clone())), ok);
    assert_eq!(short_root(long, Some(PathBuf::from("/a/folder/that/is/much/too/long/for/sockets"))), PathBuf::from("/tmp"));
    let _ = std::fs::remove_dir_all(ok);
}

#[cfg(test)]
#[test]
fn folders_are_unique_and_the_special_ones_have_their_property() {
    let (a, b) = (unique("iyakki-tdtest", "x"), unique("iyakki-tdtest", "x"));
    assert_ne!(a, b);
    let o = outside_home("iyakki-tdtest", "o");
    if let Some(h) = std::env::var("HOME").ok().and_then(|h| std::fs::canonicalize(h).ok()) { // home-ok: read only
        assert!(!o.starts_with(h));
    }
    let s = short("iyakki-tdtest", "s");
    assert!(s.as_os_str().len() <= 50, "{}", s.display());
    assert_eq!(std::fs::canonicalize(find("iyakki-tdtest", "s")).unwrap(), s, "find knows the compact names of short folders");
    for d in [a, b, o, s] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The newest folder this process made with [`unique`], [`short`] or [`outside_home`] for `prefix` and `tag` (tests that look at a
/// file a service wrote into a folder another helper created). Panics when there is none.
pub fn find(prefix: &str, tag: &str) -> PathBuf {
    let want = format!("{prefix}-{}-", std::process::id());
    let suffix = format!("-{tag}");
    let (cp, ct) = compact_words(prefix, tag);
    let (compact_want, compact_suffix) = (format!("{cp}-{}-", base36(std::process::id())), format!("-{ct}"));
    let mut best: Option<(u32, PathBuf)> = None;
    for root in find_roots(base(), std::env::var_os("IYAKKI_SHORT_TMP").map(PathBuf::from)) {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let old = name.strip_prefix(&want).and_then(|r| r.strip_suffix(&suffix)).and_then(|mid| mid.parse::<u32>().ok());
            let new = name.strip_prefix(&compact_want).and_then(|r| r.strip_suffix(&compact_suffix)).and_then(|mid| u32::from_str_radix(mid, 36).ok());
            if let Some(n) = old.or(new) {
                if best.as_ref().map_or(true, |(b, _)| n > *b) {
                    best = Some((n, e.path()));
                }
            }
        }
    }
    best.unwrap_or_else(|| panic!("no test folder {prefix} {tag} of this process")).1
}

/// The folders [`find`] looks in: the test base, the short root ([`short`] puts its folders there: a release gate sets `IYAKKI_SHORT_TMP` to a
/// folder on disk) and the usual temp folders.
fn find_roots(base: PathBuf, short_env: Option<PathBuf>) -> Vec<PathBuf> {
    let mut v = vec![base.clone(), short_root(base, short_env)];
    v.extend(["/tmp", "/var/tmp", "/dev/shm"].map(PathBuf::from));
    v.dedup();
    v
}

#[cfg(test)]
#[test]
fn find_looks_where_short_puts_its_folders_also_when_the_gate_names_a_short_disk_folder() {
    let env = PathBuf::from(format!("/tmp/tdfind-{}", std::process::id())); // short enough to count as a short root
    let long_base = PathBuf::from("/this/base/is/far/too/long/to/be/the/short/root");
    let roots = find_roots(long_base.clone(), Some(env.clone()));
    assert!(roots.contains(&env), "the short disk folder is searched: {roots:?}");
    assert!(roots.contains(&long_base) && roots.contains(&PathBuf::from("/tmp")));
    let _ = std::fs::remove_dir_all(&env);
}

/// A TCP port that is free now, for a test that gives it to a server a moment later. Not from the kernel's ephemeral range
/// (`bind` to port 0 hands those out, and so does every outgoing connection of the other tests in this process): ports below it,
/// each handed out once per process (8000 of them), probed on all addresses for TCP and UDP (a test may give the number to a DNS server). Several test PROCESSES can run at the same time on one machine
/// (other builds, other people's runs), and two of them could be handed the same number between the probe and the use: every port is therefore
/// also claimed with a small file in a folder all test processes of this user share (a file of a process that no longer exists is taken over).
pub fn free_port() -> u16 {
    // 32-bit arithmetic: with 16 bits the product and the sum wrapped around for some process ids, and two different calls then got the same
    // port (a listener restarted on "its" port found it taken by another test). Consecutive calls give 8000 different ports.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    // KI-6270: every claim keeps one open file for the life of the process (the `flock`), and the soft limit of open files is 1024 on a
    // normal login: after about 700 ports (plus the sockets of the tests running at that moment) every `bind` of the probe failed with "too
    // many open files", every call failed, and this loop spun for ever at full CPU; each test asking for a port after that stuck here (16 at a
    // time), which stopped the iyakki-agent program for hours. So: the limit is raised to the hard limit once; when descriptors still run out
    // the oldest half of the claims is given up (the probe still sees a socket that is in use); a number that comes round again (8000 calls
    // later) is this process's own old claim and is taken anew; and a whole second lap without a result is a panic, never a spin.
    raise_open_file_limit();
    let mut tries = 0u32;
    loop {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let port = (20_000 + ((std::process::id() % 8_000) * 37 + n) % 8_000) as u16;
        if claim_port(port) || (n >= 8_000 && reclaim_own_claim(port)) {
            match probe_free(port) {
                Ok(true) => return port,
                Ok(false) => {}
                Err(()) => release_oldest_claims(),
            }
        }
        tries += 1;
        assert!(tries < 16_000, "no free test port in 20000..28000 after two laps ({})", describe_port(port));
    }
}

/// True when nothing listens or is bound on `port` (TCP and UDP, all addresses); `Err` when the process is out of descriptors.
fn probe_free(port: u16) -> Result<bool, ()> {
    let out_of_fds = |e: &std::io::Error| matches!(e.raw_os_error(), Some(23) | Some(24));
    let t = match std::net::TcpListener::bind(("0.0.0.0", port)) {
        Ok(t) => t,
        Err(e) if out_of_fds(&e) => return Err(()),
        Err(_) => return Ok(false),
    };
    let u = std::net::UdpSocket::bind(("0.0.0.0", port));
    drop(t);
    match u {
        Ok(_) => Ok(true),
        Err(e) if out_of_fds(&e) => Err(()),
        Err(_) => Ok(false),
    }
}

/// Raises the soft limit of open files to the hard limit, once (a claim holds a descriptor for as long as the process lives).
fn raise_open_file_limit() {
    static ONCE: std::sync::Once = std::sync::Once::new(); // flaky-ok: a Once raising the open-file limit; idempotent, no test depends on who ran it
    ONCE.call_once(|| {
        let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: `l` is a valid rlimit for the call to fill in and read.
        unsafe {
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) == 0 {
                let want = if l.rlim_max == libc::RLIM_INFINITY || l.rlim_max > 1 << 20 { 1 << 20 } else { l.rlim_max };
                if want > l.rlim_cur {
                    l.rlim_cur = want;
                    let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &l);
                }
            }
        }
    });
}

/// Gives up the older half of the claims this process holds (the descriptors run out): a claim only keeps two test PROCESSES apart.
fn release_oldest_claims() {
    let mut h = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let drop_ports: Vec<u16> = h.keys().copied().take(h.len() / 2 + 1).collect();
    for p in drop_ports {
        h.remove(&p);
    }
}

/// Who holds `port` right now, for the message of a test that found it taken ("Address already in use"): the sockets of /proc/net
/// (tcp, tcp6, udp, udp6) on that local port with their state, and the process (id and name) that owns each, when it can be seen.
/// Tests only look at it after a failure; nothing depends on its answer.
#[allow(dead_code)]
pub fn describe_port(port: u16) -> String {
    let uses = iyakki_core_local::procfacts::socket_uses(port);
    if uses.is_empty() {
        return format!("port {port}: no socket holds it now (it was released after the failure)");
    }
    let out: Vec<String> = uses
        .into_iter()
        .map(|u| {
            let owner = match u.owner {
                Some((pid, comm)) => format!("process {pid} ({comm}), this test process is {}", std::process::id()),
                None => String::from("owner not visible"),
            };
            format!("{} state {}: {owner}", u.table, u.state)
        })
        .collect();
    format!("port {port}: {}", out.join("; "))
}

/// Claim `port` for this process in the shared folder `/tmp/iyakki-test-ports-<uid>`: false when another running process holds it.
/// The claim is an exclusive `flock` on the port's file, kept open until the process ends: the kernel drops it when the process dies, so
/// there is no stale file to judge and no window in which two processes could both decide to take a file over (the earlier "file with the
/// process id in it" scheme removed a fresh, still empty file of another process and then both held the same port). When the folder cannot
/// be used the claim is given (the probe in `free_port` is then all there is).
fn claim_port(port: u16) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: getuid has no arguments and cannot fail.
    let dir = PathBuf::from(format!("/tmp/iyakki-test-ports-{}", unsafe { libc::getuid() }));
    let _ = std::fs::create_dir_all(&dir);
    let Ok(file) = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join(port.to_string())) else { return true };
    // SAFETY: the descriptor is open and owned by `file`; flock only reads the two integers.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return false; // held by another process (or by an earlier claim of this one)
    }
    HELD.lock().unwrap_or_else(|e| e.into_inner()).insert(port, file);
    true
}

/// The claims this process holds, by port (the descriptor keeps the `flock`; dropping it lets go).
static HELD: std::sync::Mutex<std::collections::BTreeMap<u16, std::fs::File>> = std::sync::Mutex::new(std::collections::BTreeMap::new()); // flaky-ok: the port claims of this process, behind a Mutex; this is the cure's own bookkeeping

/// Gives up this process's own claim on `port` (one it took a whole lap of the range ago) and claims it again; false when the claim was
/// not this process's own (another process holds it).
fn reclaim_own_claim(port: u16) -> bool {
    let had = HELD.lock().unwrap_or_else(|e| e.into_inner()).remove(&port).is_some();
    had && claim_port(port)
}

#[cfg(test)]
#[test]
fn a_claimed_port_is_not_handed_out_again_and_a_claim_ends_with_its_process() {
    // 29990 is outside the range free_port hands out, so no other test touches it
    let dir = PathBuf::from(format!("/tmp/iyakki-test-ports-{}", unsafe { libc::getuid() }));
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join("29990");
    let _ = std::fs::remove_file(&f);
    // a claim held by another open file (another process in real life) is refused
    let other = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&f).unwrap();
    assert_eq!(unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&other), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    assert!(!claim_port(29990), "held by a running process");
    drop(other); // the owner ends: the kernel lets go of the claim
    // (a test that starts a program in this process can hold the old descriptor for a moment between fork and exec: give it a moment)
    assert!((0..100).any(|_| claim_port(29990) || { std::thread::sleep(std::time::Duration::from_millis(20)); false }), "its owner is gone");
    assert!(!claim_port(29990), "now this process holds it");
    let _ = std::fs::remove_file(&f);
    let (a, b) = (free_port(), free_port());
    assert_ne!(a, b);
}

#[cfg(test)]
#[test]
fn a_test_program_that_asks_for_more_ports_than_it_has_descriptors_for_is_still_served_and_never_spins() {
    // KI-6270: every claim keeps a file open for the life of the process; with the usual 1024 descriptors, `free_port` failed every probe after
    // about 700 ports and looped for ever at full CPU, and every test that asked for a port after that (16 at a time) stuck there for hours.
    // Child mode asks 8100 times (more than the range holds, so numbers come round again), with the soft limit of 1024 ("soft": the call must
    // raise it) or with soft and hard both at 1024 ("hard": it cannot, and gives up old claims); parent mode waits for each child.
    if let Ok(mode) = std::env::var("IYAKKI_PORT_LAP_CHILD") {
        let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: `l` is a valid rlimit for the calls to fill in and read.
        unsafe {
            libc::getrlimit(libc::RLIMIT_NOFILE, &mut l);
            l.rlim_cur = 1024;
            if mode == "hard" {
                l.rlim_max = 1024;
            }
            assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &l), 0);
        }
        let all: Vec<u16> = (0..8100).map(|_| free_port()).collect();
        println!("LAP-DONE {}", all.len());
        return;
    }
    let exe = std::env::current_exe().unwrap();
    for mode in ["soft", "hard"] {
        let mut kid = std::process::Command::new(&exe)
            .args(["--exact", "testdir::a_test_program_that_asks_for_more_ports_than_it_has_descriptors_for_is_still_served_and_never_spins", "--nocapture", "--test-threads=1"])
            .env("IYAKKI_PORT_LAP_CHILD", mode)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let (mut out, mut err) = (kid.stdout.take().unwrap(), kid.stderr.take().unwrap());
        let reader = std::thread::spawn(move || {
            let (mut a, mut b) = (String::new(), String::new());
            let _ = std::io::Read::read_to_string(&mut out, &mut a);
            let _ = std::io::Read::read_to_string(&mut err, &mut b);
            format!("{a} {b}")
        });
        let began = std::time::Instant::now();
        let status = loop {
            if let Some(st) = kid.try_wait().unwrap() {
                break Some(st);
            }
            if began.elapsed() > std::time::Duration::from_secs(60) {
                let _ = kid.kill();
                let _ = kid.wait();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let text = reader.join().unwrap();
        let st = status.unwrap_or_else(|| panic!("[{mode}] free_port did not return within 60 s (it spins when the descriptors or the range run out): {text}"));
        assert!(st.success() && text.contains("LAP-DONE 8100"), "[{mode}] {st:?} {text}");
    }
}

#[cfg(test)]
#[test]
fn ports_are_never_handed_to_two_test_processes_at_once() {
    // child mode: hold 400 ports for a moment and print them; parent mode: start 6 copies of this test at the same time and compare
    if std::env::var("IYAKKI_PORT_CHILD").is_ok() {
        let mine: Vec<u16> = (0..400).map(|_| free_port()).collect();
        println!("PORTS {}", mine.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" "));
        std::thread::sleep(std::time::Duration::from_millis(1500)); // all copies hold their ports at the same time
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let kids: Vec<_> = (0..6)
        .map(|_| {
            std::process::Command::new(&exe)
                .args(["--exact", "testdir::ports_are_never_handed_to_two_test_processes_at_once", "--nocapture", "--test-threads=1"])
                .env("IYAKKI_PORT_CHILD", "1")
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut seen = std::collections::HashMap::new();
    for (i, k) in kids.into_iter().enumerate() {
        let out = k.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let line = text.lines().find_map(|l| l.split_once("PORTS ").map(|x| x.1)).unwrap_or_else(|| panic!("copy {i} printed no ports: {text}"));
        for p in line.split_whitespace() {
            if let Some(other) = seen.insert(p.to_string(), i) {
                panic!("port {p} was handed to copy {other} and copy {i} at the same time");
            }
        }
    }
}

#[cfg(test)]
#[test]
fn a_short_folder_name_is_bounded_whatever_the_process_id_and_the_counter_and_stays_unique() {
    // the largest process id (kernel.pid_max up to 4 194 304, 7 digits in decimal) and a huge counter: the name is still at most 39 bytes
    let big = compact_name("iyakki-a-very-long-prefix-word", "a-very-long-tag-word-indeed", 4_194_304, u32::MAX);
    assert!(big.len() <= 39, "{big}");
    // the old text (prefix-pid-counter-tag with a 7-digit pid) is longer than the bound for the same input
    assert!(format!("iyakki-hb4-ws-path-{}-{}", 4_194_304, 12345).len() > compact_name("iyakki-hb4", "ws-path", 4_194_304, 12345).len() + 5);
    // two calls never give the same name, two processes never either
    assert_ne!(compact_name("iyakki-x", "t", 1, 1), compact_name("iyakki-x", "t", 1, 2));
    assert_ne!(compact_name("iyakki-x", "t", 1, 1), compact_name("iyakki-x", "t", 2, 1));
    // the path of the helpers_b4 test: root of the gate + name + workspace folder + `/../x` stays within the 64-character word rule
    let p = format!("/mnt/iyakki-build/s/{}/ws-ann-Shop/../x", compact_name("iyakki-hb4", "ws-path", 4_194_304, 999));
    assert!(p.len() <= 64, "{} ({})", p, p.len());
    assert_eq!(base36(0), "0");
    assert_eq!(base36(35), "z");
    assert_eq!(base36(36), "10");
}
