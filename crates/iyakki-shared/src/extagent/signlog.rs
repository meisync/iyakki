//! The lines the sign-in of an agent writes to the system log (`dev logs --system`), so what happened on a device can be read afterwards.
//! Every line is `key=value` words. The rules, kept by the tests: never a code, a token, a password or the contents of a login file (only the
//! NAMES, sizes and modes of the files in a config folder); never the sign-in address (it carries a one-time state), only that it was shown.
//!
//! * [`emit`] writes a line to the log and keeps the last few in memory (for the tests and for a screen that wants to show them).
//! * [`Gate`] / [`should_log`]: a status check that runs several times a second logs only when its result changes, or once a minute.
//! * [`files_summary`]: the names, sizes and modes in a folder.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an unchanged result stays quiet before it is said again.
pub const REPEAT: Duration = Duration::from_secs(60);

const KEEP: usize = 400;

fn ring() -> std::sync::MutexGuard<'static, VecDeque<String>> {
    static R: std::sync::OnceLock<Mutex<VecDeque<String>>> = std::sync::OnceLock::new();
    R.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Write one line to the system log (and keep it in the in-memory ring of the last lines).
pub fn emit(line: String) {
    log::info!("{line}");
    let mut r = ring();
    if r.len() >= KEEP {
        r.pop_front();
    }
    r.push_back(line);
}

/// The last lines written with [`emit`], oldest first.
pub fn recent() -> Vec<String> {
    ring().iter().cloned().collect()
}

/// Remembers, per key, what was said last and when: the same thing is not said again within [`REPEAT`].
#[derive(Default)]
pub struct Gate {
    seen: HashMap<String, (String, Instant)>,
}

impl Gate {
    /// True when `sig` differs from what `key` last said, or the last time was `every` ago (or more); the answer is remembered.
    pub fn check(&mut self, key: &str, sig: &str, now: Instant, every: Duration) -> bool {
        match self.seen.get(key) {
            Some((s, t)) if s == sig && now.saturating_duration_since(*t) < every => false,
            _ => {
                self.seen.insert(key.to_string(), (sig.to_string(), now));
                true
            }
        }
    }
}

/// [`Gate::check`] on the process's own gate, with the clock and [`REPEAT`].
pub fn should_log(key: &str, sig: &str) -> bool {
    static G: std::sync::OnceLock<Mutex<Gate>> = std::sync::OnceLock::new();
    G.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner).check(key, sig, Instant::now(), REPEAT)
}

/// The mode of a file as the four octal digits, `????` where the system cannot say.
fn mode_of(m: &std::fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    format!("{:04o}", m.permissions().mode() & 0o7777)
}

/// One file as `name size=N mode=0600`, or `name missing`. Never the contents.
pub fn file_summary(p: &Path) -> String {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() => format!("{} size={} mode={}", p.display(), m.len(), mode_of(&m)),
        Ok(_) => format!("{} (not a file)", p.display()),
        Err(_) => format!("{} missing", p.display()),
    }
}

/// What a folder holds: each entry as `name size=N mode=0600` (a folder as `name/`), sorted, at most 30. Names, sizes and modes only.
pub fn files_summary(dir: &Path) -> String {
    let Ok(rd) = std::fs::read_dir(dir) else { return format!("{} (cannot be read)", dir.display()) };
    let mut v: Vec<String> = rd
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            match e.metadata() {
                Ok(m) if m.is_dir() => format!("{name}/"),
                Ok(m) => format!("{name} size={} mode={}", m.len(), mode_of(&m)),
                Err(_) => format!("{name} (unreadable)"),
            }
        })
        .collect();
    v.sort();
    let more = v.len().saturating_sub(30);
    v.truncate(30);
    if more > 0 {
        v.push(format!("... {more} more"));
    }
    if v.is_empty() {
        return "(empty)".into();
    }
    v.join(", ")
}

/// The host of an address, or `-`: enough to say which service the sign-in sent the person to, nothing of its query or state.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let host: String = rest.chars().take_while(|c| !matches!(c, '/' | '?' | '#' | ':')).collect();
    if host.is_empty() { "-".into() } else { host }
}

/// What the environment of a program says about a variable, for a log line: its value, or the process's own with that said.
pub fn env_word(env: &[(String, String)], k: &str) -> String {
    env.iter().find(|(n, _)| n == k).map_or_else(|| format!("(process: {})", std::env::var(k).unwrap_or_default()), |(_, v)| v.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_says_a_result_once_until_it_changes_or_a_minute_passes() {
        let mut g = Gate::default();
        let t0 = Instant::now();
        let min = Duration::from_secs(60);
        assert!(g.check("claude-code", "signed_out", t0, min));
        for i in 1..240 {
            assert!(!g.check("claude-code", "signed_out", t0 + Duration::from_millis(250 * i), min), "a result seen 4 times a second is said once");
        }
        assert!(g.check("claude-code", "ready", t0 + Duration::from_secs(61), min), "a change is said at once");
        assert!(g.check("other", "ready", t0 + Duration::from_secs(61), min), "another agent has its own memory");
        assert!(!g.check("claude-code", "ready", t0 + Duration::from_secs(100), min));
        assert!(g.check("claude-code", "ready", t0 + Duration::from_secs(125), min), "after a minute it is said again");
    }

    #[test]
    fn a_folder_is_summed_by_name_size_and_mode_never_by_contents() {
        let d = std::env::temp_dir().join(format!("iyakki-signlog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join(".claude.json"), "FAKE-SECRET-CONTENT").unwrap();
        let s = files_summary(&d);
        assert!(s.contains(".claude.json size=19 mode=") && s.contains("sub/") && !s.contains("FAKE-SECRET"), "{s}");
        assert!(file_summary(&d.join("nope")).ends_with("missing"));
        assert_eq!(host_of("https://claude.ai/oauth/authorize?state=abc123&code_challenge=zzz"), "claude.ai");
        let _ = std::fs::remove_dir_all(&d);
    }
}
