//! The persistent system log and crash forensics (docs/TROUBLESHOOTING.md, "The computer crashed or froze: where is the log"), in the normal
//! boot and the lean boot alike.
//!
//! The kernel log lives in RAM and is gone after a crash or a power cut. This module follows `/dev/kmsg` from the moment the data volume is
//! mounted and appends every line to the file of the LOCAL DAY, `/var/lib/iyakki/log/system-YYYY-MM-DD.log` (see `daylog.rs`): the boots
//! of a day share its file, each after a separator line naming the boot and the time; the last `log_keep_days` days (default 7) are kept.
//! Once a minute it also writes a vitals line (load, memory available, pressure, uptime) so the start of a stall shows later. It remembers
//! whether the last session ended cleanly (`session.json`, a clean marker written by the power-off and reboot paths): when it did not,
//! `unclean.json` names the day file that holds its end, the audit log gets a line and Settings -> Overview shows "The last session ended
//! unexpectedly".
//!
//! What it cannot do: a kernel that dies cannot write its own last words to a file. Lines are written at most 2 s late (at once for errors,
//! BUG, Oops, panic, Call Trace, RIP:, hung task, soft lockup, out of memory), so the log ends within 2 s of where the machine stopped, and shows
//! the oops when the kernel got to print one while the disk still answered. A hard hang with no printed message leaves a log that simply stops;
//! the last vitals line then says how long it was alive and how loaded it was. A root stick that does not wake after sleep stops the log
//! the same way, because the log lives on it (or on the data volume beside it).
//!
//! Never slows the system: the reader thread only fills a bounded queue, a separate writer thread does the (possibly slow) disk I/O, lines are
//! dropped and counted when the disk stalls, and nothing is written while the drive-loss watcher says the data volume is not healthy.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Folder under the data directory.
pub const LOG_SUBDIR: &str = "log";
pub const SESSION_FILE: &str = "session.json";
pub const UNCLEAN_FILE: &str = "unclean.json";
pub const SESSIONS_FILE: &str = "sessions.tsv";
/// The clean-shutdown marker (KI-3937): the power-off and reboot paths write the id of the boot that is ending; the next start reads
/// it, counts that boot as ended cleanly and removes the file. A boot that dies leaves no marker and is still reported.
pub const CLEAN_FILE: &str = "clean-shutdown";
/// One day's file may not grow past this (when it does it loses its OLDEST lines).
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The whole folder is kept under this (the oldest days go first, never today).
pub const MAX_DIR_BYTES: u64 = 64 * 1024 * 1024;
/// How often the vitals line is written.
pub const VITALS_EVERY: Duration = Duration::from_secs(60);
/// Lines waiting for the writer.
pub const QUEUE_CAP: usize = 4096;
/// The writer flushes at least this often.
pub const FLUSH_EVERY: Duration = Duration::from_secs(2);

// ------------------------------------------------------------------------------------------------ one kernel log record

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub level: u8,
    pub seq: u64,
    pub ts_us: u64,
    pub text: String,
}

/// `pri,seq,usec,flags;text` (the first line of a `/dev/kmsg` read; continuation lines start with a space and are dropped).
pub fn parse_record(rec: &str) -> Option<Record> {
    let first = rec.lines().next()?;
    let (head, text) = first.split_once(';')?;
    let mut f = head.split(',');
    let pri: u32 = f.next()?.parse().ok()?;
    let seq: u64 = f.next()?.parse().ok()?;
    let ts_us: u64 = f.next()?.parse().ok()?;
    Some(Record { level: (pri & 7) as u8, seq, ts_us, text: text.to_string() })
}

/// Lines that must reach the disk at once: level 3 (error) or worse, and the words a crash leaves.
pub fn is_urgent(level: u8, text: &str) -> bool {
    level <= 3 || ["BUG", "Oops", "panic", "Call Trace", "segfault", "Out of memory", "hung task", "soft lockup", "RIP:"].iter().any(|m| text.contains(m))
}

/// Words that mark a log tail as the end of a crash (a kernel that printed one of these did not end well).
pub fn has_crash_marker(tail: &str) -> bool {
    ["Kernel panic", "BUG:", "Oops", "Call Trace", "RIP:", "hung task", "soft lockup", "Out of memory", "general protection fault"].iter().any(|m| tail.contains(m))
}

/// Civil date of a day count since 1970-01-01 (the same algorithm as `iyakki_agent::clock::civil`).
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A clock before this (2025-01-01) has not been set: no wall-clock time is written.
pub const EARLIEST_SANE: i64 = 1_735_689_600;

/// `2026-10-23 16:40:01` (UTC) for a Unix time.
pub fn wall(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let rem = unix.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The text of one log line: wall-clock time (only when `now_unix` is plausible), the kernel's own time, the level, the message.
/// `uptime_us` is the kernel clock now: a record from the replayed buffer is placed on the wall clock by its distance from now.
pub fn format_line(r: &Record, now_unix: Option<i64>, uptime_us: u64) -> String {
    format_line_at(r, now_unix, uptime_us, 0)
}

/// [`format_line`] with the wall-clock time in the zone `offset_s` seconds from UTC.
pub fn format_line_at(r: &Record, now_unix: Option<i64>, uptime_us: u64, offset_s: i64) -> String {
    let wall_text = now_unix.map(|n| wall(n + offset_s - (uptime_us.saturating_sub(r.ts_us) / 1_000_000) as i64) + " ").unwrap_or_default();
    format!("{wall_text}[{:>5}.{:06}] <{}> {}", r.ts_us / 1_000_000, r.ts_us % 1_000_000, r.level, r.text)
}

// ------------------------------------------------------------------------------------------------ the bounded queue

#[derive(Default)]
pub struct Queue {
    lines: VecDeque<String>,
    pub dropped: u64,
    cap: usize,
    pub urgent: bool,
}

impl Queue {
    pub fn new(cap: usize) -> Queue {
        Queue { lines: VecDeque::new(), dropped: 0, cap, urgent: false }
    }

    /// Add a line; when full the OLDEST waiting line is dropped (and counted): the newest lines are the ones about the crash.
    pub fn push(&mut self, line: String, urgent: bool) {
        if self.lines.len() >= self.cap {
            self.lines.pop_front();
            self.dropped += 1;
        }
        self.lines.push_back(line);
        self.urgent |= urgent;
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Everything waiting as file text, with a note when lines were dropped since the last take.
    pub fn take(&mut self) -> String {
        let mut out = String::new();
        if self.dropped > 0 {
            out.push_str(&format!("-- {} kernel log lines were dropped here (the disk was slow or not answering) --\n", self.dropped));
            self.dropped = 0;
        }
        for l in self.lines.drain(..) {
            out.push_str(&l);
            out.push('\n');
        }
        self.urgent = false;
        out
    }
}

// ------------------------------------------------------------------------------------------------ the writer (pure parts)

/// What one flush does: nothing (nothing waiting, or the drive is not healthy: lines stay queued, bounded), or append `text`.
pub enum Flush {
    Nothing,
    Append(String),
}

/// Decide a flush. `healthy` is the drive-loss watcher's verdict; `due` is "the 2 s are over or an urgent line is waiting".
pub fn plan_flush(q: &mut Queue, healthy: bool, due: bool) -> Flush {
    if !healthy || q.is_empty() && q.dropped == 0 || !(due || q.urgent) {
        return Flush::Nothing;
    }
    Flush::Append(q.take())
}

/// Writes `text` as the whole file and makes it durable before returning (data and metadata). The session record is the only thing
/// that tells the next boot that this one never ended: written without this it can be lost in the minutes after boot, when a power
/// cut leaves a new file empty or missing (seen on the real image, `dist/qemu/unclean-shutdown-test.py`).
pub fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    if let Some(d) = path.parent() {
        if let Ok(dir) = std::fs::File::open(d) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// Append `text` to `path` and flush it to the disk; a file past `MAX_FILE_BYTES` loses its oldest lines (`daylog::append_capped`).
pub fn append_synced(path: &Path, text: &str) -> std::io::Result<()> {
    crate::daylog::append_capped(path, text, MAX_FILE_BYTES)
}

// ------------------------------------------------------------------------------------------------ sessions and rotation

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub boot_id: String,
    pub started: i64,
    pub cmdline: String,
    pub clean: bool,
}

fn esc(s: &str) -> String {
    s.chars().flat_map(|c| match c {
        '"' => vec!['\\', '"'],
        '\\' => vec!['\\', '\\'],
        '\n' | '\r' | '\t' => vec![' '],
        c => vec![c],
    }).collect()
}

fn field(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\":"))? + key.len() + 3;
    let rest = text[at..].trim_start();
    if let Some(r) = rest.strip_prefix('"') {
        let (mut out, mut chars) = (String::new(), r.chars());
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.push(chars.next()?),
                '"' => return Some(out),
                c => out.push(c),
            }
        }
        None
    } else {
        Some(rest.split([',', '}']).next()?.trim().to_string())
    }
}

impl Session {
    pub fn to_json(&self) -> String {
        format!("{{\"boot_id\":\"{}\",\"started\":{},\"cmdline\":\"{}\",\"clean\":{}}}\n", esc(&self.boot_id), self.started, esc(&self.cmdline), self.clean)
    }

    pub fn parse(text: &str) -> Option<Session> {
        Some(Session { boot_id: field(text, "boot_id")?, started: field(text, "started")?.parse().ok()?, cmdline: field(text, "cmdline").unwrap_or_default(), clean: field(text, "clean")? == "true" })
    }
}

/// What the next boot learns about the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unclean {
    pub boot_id: String,
    pub started: i64,
    /// The previous boot's last kernel log line and how long it had been up (from that line's kernel time).
    pub last_line: String,
    pub uptime_s: u64,
    /// File name (inside the log folder) the kernel log was kept under.
    pub file: String,
    pub audited: bool,
    pub seen: bool,
    pub marker: bool,
}

impl Unclean {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"boot_id\":\"{}\",\"started\":{},\"last_line\":\"{}\",\"uptime_s\":{},\"file\":\"{}\",\"audited\":{},\"seen\":{},\"marker\":{}}}\n",
            esc(&self.boot_id), self.started, esc(&self.last_line), self.uptime_s, esc(&self.file), self.audited, self.seen, self.marker
        )
    }

    pub fn parse(text: &str) -> Option<Unclean> {
        Some(Unclean {
            boot_id: field(text, "boot_id")?,
            started: field(text, "started")?.parse().ok()?,
            last_line: field(text, "last_line").unwrap_or_default(),
            uptime_s: field(text, "uptime_s")?.parse().ok()?,
            file: field(text, "file")?,
            audited: field(text, "audited")? == "true",
            seen: field(text, "seen")? == "true",
            marker: field(text, "marker")? == "true",
        })
    }
}

fn is_log_file(name: &str) -> bool {
    (name.starts_with("kmsg-") && name.ends_with(".log")) || crate::daylog::day_from_file_name(name).is_some()
}

fn is_crash_file(name: &str) -> bool {
    name.starts_with("kmsg-crash-")
}

/// The last `max` bytes of a file as text.
pub fn tail_text(path: &Path, max: u64) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(max)));
    let mut b = Vec::new();
    let _ = f.read_to_end(&mut b);
    String::from_utf8_lossy(&b).into_owned()
}

/// The last `n` lines of a file.
pub fn last_lines(path: &Path, n: usize) -> Vec<String> {
    let t = tail_text(path, 256 * 1024);
    let all: Vec<&str> = t.lines().collect();
    all[all.len().saturating_sub(n)..].iter().map(|s| s.to_string()).collect()
}

/// How much of a kept log is copied to a person's folder (the end of it, where a crash is).
pub const COPY_BYTES: u64 = 2 * 1024 * 1024;

/// Copy the end of the kept log `name` (a bare file name inside `log_dir`) to a new file in `dest_dir`, for a person who wants to send
/// it or look at it elsewhere. The copy starts at a line start, is named `iyakki-session-log-<date>-<time>.log` (a number is added when
/// that exists; nothing is ever overwritten), is private to its owner (mode 0600) and holds the same text the viewer shows. Returns the
/// new path. `now_unix` only names the file.
pub fn copy_to_folder(log_dir: &Path, name: &str, dest_dir: &Path, now_unix: i64) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains('/') || name.contains("..") || !is_log_file(name) {
        return Err("that is not a kept kernel log".into());
    }
    let src = log_dir.join(name);
    if !src.is_file() {
        return Err("that log is not there any more".into());
    }
    if !dest_dir.is_dir() {
        return Err("the folder to copy into does not exist".into());
    }
    let mut text = tail_text(&src, COPY_BYTES);
    if std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0) > COPY_BYTES {
        // the cut is almost always inside a line: start at the next one
        text = text.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or_default();
    }
    let stamp = wall(now_unix).replace(['-', ':'], "").replace(' ', "-");
    for n in 0..100u32 {
        let file = if n == 0 { format!("iyakki-session-log-{stamp}.log") } else { format!("iyakki-session-log-{stamp}-{n}.log") };
        let path = dest_dir.join(&file);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut f) => {
                f.write_all(text.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| format!("{file}: {e}"))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{file}: {e}")),
        }
    }
    Err("too many copies with the same name; delete some".into())
}

/// Kernel seconds of a log line (`... [  123.456789] ...`).
pub fn line_uptime(line: &str) -> Option<u64> {
    let a = line.find('[')? + 1;
    let b = line[a..].find(']')? + a;
    line[a..b].trim().split('.').next()?.parse().ok()
}

fn dir_files(dir: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        is_log_file(&n).then(|| (n, e.metadata().map(|m| m.len()).unwrap_or(0)))
    }).collect();
    v.sort();
    v
}

fn mtime(dir: &Path, name: &str) -> u64 {
    std::fs::metadata(dir.join(name)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// What the clock, the zone and the setting say: handed in, so a test can fake all three.
#[derive(Clone)]
pub struct DayEnv {
    /// Unix time now.
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// The zone's offset from UTC in seconds at a Unix time.
    pub offset: Arc<dyn Fn(i64) -> i64 + Send + Sync>,
    /// How many days to keep (`log_keep_days`; 0 is the default 7).
    pub keep: Arc<dyn Fn() -> u32 + Send + Sync>,
}

impl DayEnv {
    /// A clock that stands still, no zone offset, the default number of days (the older call shape of `begin_session`).
    pub fn fixed(now: i64) -> DayEnv {
        DayEnv { clock: Arc::new(move || now), offset: Arc::new(|_| 0), keep: Arc::new(|| 0) }
    }

    /// The real clock, the given zone, and the days to keep read from the core's settings file in `data_dir` each time they are needed.
    pub fn real(data_dir: &Path, offset: Arc<dyn Fn(i64) -> i64 + Send + Sync>) -> DayEnv {
        let dd = data_dir.to_path_buf();
        DayEnv { clock: Arc::new(now_unix), offset, keep: Arc::new(move || crate::daylog::keep_days_from_settings(&dd)) }
    }

    fn today_at(&self, unix: i64) -> String {
        crate::daylog::day_of(unix, (self.offset)(unix))
    }
}

/// The last `max` bytes of `s`, from a character start.
fn tail_str(s: &str, max: usize) -> &str {
    let mut from = s.len().saturating_sub(max);
    while !s.is_char_boundary(from) {
        from += 1;
    }
    &s[from..]
}

/// Start-of-boot bookkeeping in `dir` (the `log` folder) with a clock that stands still at the session's start.
pub fn begin_session(dir: &Path, now: &Session) -> Option<Unclean> {
    begin_session_with(dir, now, &DayEnv::fixed(now.started))
}

/// Start-of-boot bookkeeping in `dir` (the `log` folder): read the previous session, find where its log ends (the day file that holds its
/// separator), note an unclean end, write this session and remove the days past the window. Returns what was found about the previous boot
/// (None when it ended cleanly or there was none).
pub fn begin_session_with(dir: &Path, now: &Session, env: &DayEnv) -> Option<Unclean> {
    let _ = std::fs::create_dir_all(dir);
    let prev = std::fs::read_to_string(dir.join(SESSION_FILE)).ok().and_then(|t| Session::parse(&t));
    let mut found = None;
    if let Some(mut p) = prev.filter(|p| p.boot_id != now.boot_id) {
        // the clean-shutdown marker counts only for the boot that ended, and is used up by this start (KI-3937)
        let clean_mark = std::fs::read_to_string(dir.join(CLEAN_FILE)).ok().map(|t| t.trim().to_string());
        if clean_mark.is_some() {
            let _ = std::fs::remove_file(dir.join(CLEAN_FILE));
        }
        p.clean |= clean_mark.as_deref() == Some(p.boot_id.as_str());
        if p.clean {
            // the last session ended cleanly: an older "ended unexpectedly" note no longer describes it (its day file stays until its day is old)
            if let Some(mut u) = read_unclean(dir).filter(|u| !u.seen) {
                u.seen = true;
                write_unclean(dir, &u);
            }
        }
        // where its log ends: the newest day file with its separator (the file of an earlier version is `kmsg-<id>.log`)
        let day_file = crate::daylog::end_day_of_boot(dir, &p.boot_id);
        let legacy = format!("kmsg-{}.log", p.boot_id);
        let text = match &day_file {
            Some(f) => crate::daylog::boot_block(&tail_text(&dir.join(f), 4 * 1024 * 1024), &p.boot_id).to_string(),
            None => tail_text(&dir.join(&legacy), 64 * 1024),
        };
        let marker = has_crash_marker(tail_str(&text, 64 * 1024));
        let crash = !p.clean || marker;
        let is_note = |l: &str| l.starts_with("=== ") || l.starts_with("-- ");
        let last_any = text.lines().rev().find(|l| !l.trim().is_empty() && !is_note(l)).unwrap_or("").to_string();
        let last = text.lines().rev().find(|l| !l.trim().is_empty() && !is_note(l) && !l.contains(" vitals: ")).unwrap_or("").to_string();
        let uptime = line_uptime(&last_any).unwrap_or(0);
        let kept = match day_file {
            Some(f) => f,
            None if dir.join(&legacy).exists() && crash => {
                let to = format!("kmsg-crash-{}.log", p.boot_id);
                let _ = std::fs::rename(dir.join(&legacy), dir.join(&to));
                to
            }
            None => String::new(),
        };
        // history for `iyakki log sessions`
        append_session_history(dir, &p, if p.clean && !marker { "clean" } else if p.clean { "clean-with-errors" } else { "unclean" }, uptime);
        if !p.clean {
            let u = Unclean { boot_id: p.boot_id.clone(), started: p.started, last_line: last, uptime_s: uptime, file: kept, audited: false, seen: false, marker };
            let _ = write_synced(&dir.join(UNCLEAN_FILE), &u.to_json());
            found = Some(u);
        }
    }
    let _ = write_synced(&dir.join(SESSION_FILE), &now.to_json());
    prune_days(dir, env, (env.clock)());
    found
}

/// Remove the days past the window and what is over the folder limit; a day that holds an unseen unclean end stays (up to 90 days).
fn prune_days(dir: &Path, env: &DayEnv, now: i64) -> Vec<String> {
    let protect = read_unclean(dir).filter(|u| !u.seen).map(|u| u.file);
    crate::daylog::prune(dir, &env.today_at(now), (env.keep)(), MAX_DIR_BYTES, now, protect.as_deref())
}

fn append_session_history(dir: &Path, p: &Session, how: &str, uptime: u64) {
    let path = dir.join(SESSIONS_FILE);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    lines.push(format!("{}\t{}\t{}\t{}\t{}", p.boot_id, p.started, how, uptime, p.cmdline.split_whitespace().filter(|w| w.starts_with("iyakki.") || *w == "quiet").collect::<Vec<_>>().join(" ")));
    let skip = lines.len().saturating_sub(200);
    let _ = std::fs::write(path, lines[skip..].join("\n") + "\n");
}

/// The marker the power-off and reboot paths write: this session ended cleanly.
pub fn mark_clean(dir: &Path) {
    if let Some(mut s) = std::fs::read_to_string(dir.join(SESSION_FILE)).ok().and_then(|t| Session::parse(&t)) {
        s.clean = true;
        let _ = write_synced(&dir.join(SESSION_FILE), &s.to_json());
    }
}

/// The clean-shutdown marker for the boot `boot_id` that is ending (KI-3937): written durably to `CLEAN_FILE`, and the session record
/// is flagged clean too when it belongs to that boot (never the record of another boot).
pub fn mark_clean_boot(dir: &Path, boot_id: &str) {
    // no log folder: the crash log never ran on this data volume (not mounted); nothing is created on another file system
    if !dir.is_dir() {
        return;
    }
    let _ = write_synced(&dir.join(CLEAN_FILE), &format!("{boot_id}\n"));
    if let Some(mut s) = std::fs::read_to_string(dir.join(SESSION_FILE)).ok().and_then(|t| Session::parse(&t)).filter(|s| s.boot_id == boot_id) {
        s.clean = true;
        let _ = write_synced(&dir.join(SESSION_FILE), &s.to_json());
    }
}

/// The pending "ended unexpectedly" note, if any.
pub fn read_unclean(dir: &Path) -> Option<Unclean> {
    std::fs::read_to_string(dir.join(UNCLEAN_FILE)).ok().and_then(|t| Unclean::parse(&t))
}

fn write_unclean(dir: &Path, u: &Unclean) {
    let _ = std::fs::write(dir.join(UNCLEAN_FILE), u.to_json());
}

/// "I have seen it": the flag is cleared (the crash file stays until the owner deletes it).
pub fn mark_seen(dir: &Path) {
    if let Some(mut u) = read_unclean(dir) {
        u.seen = true;
        write_unclean(dir, &u);
    }
}

/// Once per unclean end: the audit line's text, then the note is marked as audited. `record(event, detail)`.
pub fn audit_pending(dir: &Path, record: &dyn Fn(&str, &str)) {
    if let Some(mut u) = read_unclean(dir).filter(|u| !u.audited) {
        record(
            "system.unclean-shutdown",
            &format!("the session that started {} ended without a clean shutdown; up for about {} s; last kernel line: {}; log kept as {}", wall(u.started), u.uptime_s, u.last_line, if u.file.is_empty() { "(none)" } else { &u.file }),
        );
        u.audited = true;
        write_unclean(dir, &u);
    }
}

/// Files for the CLI and the viewer: (name, size) of the kept logs, the day files newest first, then an earlier version's per-boot files.
pub fn list_logs(dir: &Path, boot_id: &str) -> Vec<(String, u64)> {
    let all = dir_files(dir);
    let mut days: Vec<(String, u64)> = all.iter().filter(|f| crate::daylog::day_from_file_name(&f.0).is_some()).cloned().collect();
    days.sort_by(|a, b| b.0.cmp(&a.0));
    let mut old: Vec<(String, u64)> = all.into_iter().filter(|f| crate::daylog::day_from_file_name(&f.0).is_none()).collect();
    let rank = |n: &str| -> (u8, String) {
        if n == format!("kmsg-{boot_id}.log") { (0, String::new()) } else if let Some(i) = n.strip_prefix("kmsg-previous-") { (1, i.to_string()) } else { (2, n.to_string()) }
    };
    old.sort_by_key(|(n, _)| rank(n));
    days.extend(old);
    days
}

/// The log of the running day (the newest day file); an earlier version's file of this boot when no day file is there yet.
pub fn current_file(dir: &Path) -> Option<String> {
    if let Some((d, _)) = crate::daylog::list_days(dir).pop() {
        return Some(crate::daylog::day_file_name(&d));
    }
    let mut v: Vec<String> = dir_files(dir).into_iter().map(|f| f.0).filter(|n| !n.starts_with("kmsg-previous-") && !is_crash_file(n)).collect();
    v.sort_by_key(|n| mtime(dir, n));
    v.pop()
}

/// The day file before the running day's (the second newest), if there is one.
pub fn previous_file(dir: &Path) -> Option<String> {
    let days = crate::daylog::list_days(dir);
    days.len().checked_sub(2).map(|i| crate::daylog::day_file_name(&days[i].0))
}

/// The log of the session that ended unexpectedly (the day file `unclean.json` names, when it is still there), else an earlier version's newest crash file.
pub fn latest_crash(dir: &Path) -> Option<String> {
    if let Some(u) = read_unclean(dir).filter(|u| !u.file.is_empty() && dir.join(&u.file).is_file()) {
        return Some(u.file);
    }
    let mut v: Vec<String> = dir_files(dir).into_iter().map(|f| f.0).filter(|n| is_crash_file(n)).collect();
    v.sort_by_key(|n| mtime(dir, n));
    v.pop()
}

/// One finished session as `sessions.tsv` records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub boot_id: String,
    pub started: i64,
    /// `clean`, `clean-with-errors` or `unclean`.
    pub how: String,
    /// Uptime of the last kernel log line the session kept (seconds).
    pub uptime_s: u64,
}

impl Finished {
    /// The session did not end with a clean power-off or reboot.
    pub fn unclean(&self) -> bool {
        self.how == "unclean"
    }
}

/// The newest finished session in `dir` (the `log` folder): the one before the running session. None when there is no history.
pub fn last_finished(dir: &Path) -> Option<Finished> {
    let text = std::fs::read_to_string(dir.join(SESSIONS_FILE)).ok()?;
    let l = text.lines().rev().find(|l| l.split('\t').count() >= 4)?;
    let f: Vec<&str> = l.split('\t').collect();
    Some(Finished { boot_id: f[0].to_string(), started: f[1].parse().ok()?, how: f[2].to_string(), uptime_s: f[3].parse().unwrap_or(0) })
}

/// `iyakki log sessions` text.
pub fn sessions_text(dir: &Path, current: Option<&Session>) -> String {
    let mut out = String::from("boot id\tstarted (UTC)\tended\tup (s)\tentry\n");
    for l in std::fs::read_to_string(dir.join(SESSIONS_FILE)).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 4 {
            out.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", f[0], wall(f[1].parse().unwrap_or(0)), f[2], f[3], f.get(4).unwrap_or(&"")));
        }
    }
    if let Some(c) = current {
        out.push_str(&format!("{}\t{}\trunning\t-\t{}\n", c.boot_id, wall(c.started), c.cmdline.split_whitespace().filter(|w| w.starts_with("iyakki.") || *w == "quiet").collect::<Vec<_>>().join(" ")));
    }
    out
}

// ------------------------------------------------------------------------------------------------ the reader and writer threads

/// Where kernel log records come from (blocking). The real one reads `/dev/kmsg`; tests feed records.
pub trait Source: Send {
    /// The next record, or None when the source is finished.
    fn next(&mut self) -> Option<String>;
}

#[cfg(target_os = "linux")]
pub struct KmsgSource(std::fs::File);

#[cfg(target_os = "linux")]
impl KmsgSource {
    pub fn open() -> Option<KmsgSource> {
        std::fs::OpenOptions::new().read(true).open("/dev/kmsg").ok().map(KmsgSource)
    }
}

#[cfg(target_os = "linux")]
impl Source for KmsgSource {
    fn next(&mut self) -> Option<String> {
        let mut buf = vec![0u8; 8192];
        loop {
            match self.0.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => return Some(String::from_utf8_lossy(&buf[..n]).into_owned()),
                // records were overwritten before we read them: go on with the oldest left
                Err(e) if e.raw_os_error() == Some(libc::EPIPE) || e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
    }
}

/// Where a flush goes: one fixed file, or the file of the local day.
enum Target {
    Fixed,
    Days(DayTarget),
}

struct DayTarget {
    dir: PathBuf,
    boot_id: String,
    env: DayEnv,
    /// The day the last write went to (None before the first write of this boot).
    last_day: Mutex<Option<String>>,
    /// The zone offset and when it was read: the zone is asked at most once a minute.
    zone: Mutex<Option<(i64, i64)>>,
}

impl DayTarget {
    fn offset_at(&self, now: i64) -> i64 {
        let mut z = self.zone.lock().unwrap_or_else(|e| e.into_inner());
        match *z {
            Some((at, off)) if (now - at).abs() < 60 => off,
            _ => {
                let off = (self.env.offset)(now);
                *z = Some((now, off));
                off
            }
        }
    }
}

pub struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    /// The file this boot writes to (the log folder when it writes by day).
    pub path: PathBuf,
    target: Target,
}

impl Shared {
    pub fn new(path: PathBuf) -> Arc<Shared> {
        Arc::new(Shared { queue: Mutex::new(Queue::new(QUEUE_CAP)), wake: Condvar::new(), path, target: Target::Fixed })
    }

    /// A writer that appends to the file of the local day in `dir`, each boot after its separator line.
    pub fn for_days(dir: PathBuf, boot_id: &str, env: DayEnv) -> Arc<Shared> {
        let target = Target::Days(DayTarget { dir: dir.clone(), boot_id: boot_id.to_string(), env, last_day: Mutex::new(None), zone: Mutex::new(None) });
        Arc::new(Shared { queue: Mutex::new(Queue::new(QUEUE_CAP)), wake: Condvar::new(), path: dir, target })
    }

    fn offset_at(&self, now: i64) -> i64 {
        match &self.target {
            Target::Days(d) => d.offset_at(now),
            Target::Fixed => 0,
        }
    }

    /// The reader's job for one record. Never touches the disk.
    pub fn feed(&self, rec: &str, now_unix: Option<i64>, uptime_us: u64) {
        let Some(r) = parse_record(rec) else { return };
        let urgent = is_urgent(r.level, &r.text);
        let line = format_line_at(&r, now_unix, uptime_us, now_unix.map_or(0, |n| self.offset_at(n)));
        if let Ok(mut q) = self.queue.lock() {
            q.push(line, urgent);
            if urgent {
                self.wake.notify_one();
            }
        }
    }

    /// The once-a-minute vitals line. Never touches the disk.
    pub fn feed_vitals(&self, raw: &crate::daylog::RawVitals) {
        let now = match &self.target {
            Target::Days(d) => Some((d.env.clock)()).filter(|n| *n >= EARLIEST_SANE),
            Target::Fixed => None,
        };
        let line = crate::daylog::format_vitals(raw, now, now.map_or(0, |n| self.offset_at(n)));
        if let Ok(mut q) = self.queue.lock() {
            q.push(line, false);
        }
    }

    /// Where `text` goes now, and the text with this boot's separator in front when the day (or the boot's first write) needs one.
    fn plan(&self, text: String) -> (PathBuf, String, Option<String>) {
        let Target::Days(d) = &self.target else { return (self.path.clone(), text, None) };
        let now = (d.env.clock)();
        let off = d.offset_at(now);
        let day = crate::daylog::day_of(now, off);
        let last = d.last_day.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let path = d.dir.join(crate::daylog::day_file_name(&day));
        if last.as_deref() == Some(day.as_str()) {
            return (path, text, None);
        }
        let sep = crate::daylog::separator(&d.boot_id, now, off, last.is_some());
        (path, format!("{sep}\n{text}"), Some(day))
    }

    /// One writer round: wait up to `FLUSH_EVERY` (or until an urgent line), then write what is waiting if the drive is healthy.
    /// Returns false when nothing was written. `healthy` and `write` are parameters so a test can fake the drive.
    pub fn round(&self, wait: Duration, healthy: &dyn Fn() -> bool, write: &dyn Fn(&Path, &str) -> std::io::Result<()>) -> bool {
        let text = {
            let Ok(mut q) = self.queue.lock() else { return false };
            if !q.urgent {
                q = match self.wake.wait_timeout(q, wait) {
                    Ok((g, _)) => g,
                    Err(_) => return false,
                };
            }
            match plan_flush(&mut q, healthy(), true) {
                Flush::Nothing => return false,
                Flush::Append(t) => t,
            }
        };
        let (path, text, new_day) = self.plan(text);
        // the disk is touched WITHOUT the queue lock: a stalled write never stops the reader
        if write(&path, &text).is_err() {
            // the lines are lost; the count says so in the next flush
            if let Ok(mut q) = self.queue.lock() {
                q.dropped += text.lines().count() as u64;
            }
            return false;
        }
        if let (Some(day), Target::Days(d)) = (new_day, &self.target) {
            *d.last_day.lock().unwrap_or_else(|e| e.into_inner()) = Some(day);
            // a new day: the days past the window go (the same pass runs at the start of the boot)
            prune_days(&d.dir, &d.env, (d.env.clock)());
        }
        true
    }
}

static ACTIVE: Mutex<Option<Arc<Shared>>> = Mutex::new(None);
static CURRENT: Mutex<Option<Session>> = Mutex::new(None);

fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(target_os = "linux")] // only the kernel-log reader thread (Linux) uses it
fn uptime_us() -> u64 {
    crate::uptime_now().map_or(0, |s| (s * 1e6) as u64)
}

fn boot_id() -> String {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().replace('-', "");
    if id.len() >= 8 { id[..8].to_string() } else { format!("{:08x}", now_unix() as u32) }
}

/// What the writer asks the machine once a minute (the core's reader of `/proc`; a test gives made-up text).
pub type VitalsFn = Arc<dyn Fn() -> crate::daylog::RawVitals + Send + Sync>;

/// [`start_with`] with the real clock, UTC days and no vitals line.
pub fn start(data_dir: &Path) -> Option<Unclean> {
    start_with(data_dir, DayEnv::real(data_dir, Arc::new(|_| 0)), None)
}

/// Start the persistent log (once per boot, from `boot.rs`, as soon as the data volume is a writable mount). Safe to call again.
/// Returns what was found about an unclean end of the previous session (once per boot).
pub fn start_with(data_dir: &Path, env: DayEnv, vitals: Option<VitalsFn>) -> Option<Unclean> {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if active.is_some() {
        return None;
    }
    let dir = data_dir.join(LOG_SUBDIR);
    let session = Session { boot_id: boot_id(), started: now_unix(), cmdline: crate::cmdline_text().trim().to_string(), clean: false };
    let found = begin_session_with(&dir, &session, &env);
    let shared = Shared::for_days(dir, &session.boot_id, env);
    *active = Some(shared.clone());
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
    #[cfg(target_os = "linux")]
    {
        let reader = shared.clone();
        let _ = std::thread::Builder::new().name("iyakki-kmsg-read".into()).spawn(move || {
            let Some(mut src) = KmsgSource::open() else { return };
            while let Some(rec) = src.next() {
                let n = now_unix();
                reader.feed(&rec, (n >= EARLIEST_SANE).then_some(n), uptime_us());
            }
        });
    }
    let _ = std::thread::Builder::new().name("iyakki-kmsg-write".into()).spawn(move || {
        let mut last_vitals: Option<std::time::Instant> = None;
        loop {
            if let Some(v) = &vitals {
                if last_vitals.is_none_or(|t| t.elapsed() >= VITALS_EVERY) {
                    shared.feed_vitals(&v());
                    last_vitals = Some(std::time::Instant::now());
                }
            }
            shared.round(FLUSH_EVERY, &crate::loss::is_healthy, &|p, t| append_synced(p, t));
        }
    });
    found
}

/// Write what is waiting right now and mark the session clean (called by the power-off and reboot paths; best effort, never blocks long).
pub fn finish_clean(data_dir: &Path) {
    let shared = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(s) = shared {
        s.round(Duration::from_millis(1), &crate::loss::is_healthy, &|p, t| append_synced(p, t));
    }
    // KI-3937: the marker is written for the boot that is ending even when this process did not start the crash log itself
    mark_clean_boot(&data_dir.join(LOG_SUBDIR), &ending_boot_id());
}

/// The boot that is ending: the running session's, or this kernel's boot id when the crash log was started by another process.
pub fn ending_boot_id() -> String {
    current_session().map(|s| s.boot_id).unwrap_or_else(boot_id)
}

/// The current session (None before `start`).
pub fn current_session() -> Option<Session> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

// ------------------------------------------------------------------------------------------------ `iyakki log ...`

/// `iyakki log kernel [--previous] [--crash] [--day YYYY-MM-DD]` and `iyakki log sessions`; returns the text and whether it succeeded.
pub fn cli(args: &[String], data_dir: &Path, boot: &str) -> (String, bool) {
    let dir = data_dir.join(LOG_SUBDIR);
    match args.first().map(String::as_str) {
        Some("sessions") => (sessions_text(&dir, std::fs::read_to_string(dir.join(SESSION_FILE)).ok().and_then(|t| Session::parse(&t)).as_ref()), true),
        Some("kernel") => {
            let flag = |f: &str| args.iter().any(|a| a == f);
            if let Some(day) = args.iter().position(|a| a == "--day").and_then(|i| args.get(i + 1)) {
                return match crate::daylog::read_days(&dir, Some(day), 20_000, None) {
                    Ok(r) => (r.text, true),
                    Err(e) => (format!("{e}\n"), false),
                };
            }
            let days = crate::daylog::list_days(&dir);
            let name = if flag("--crash") {
                match latest_crash(&dir) {
                    Some(n) => n,
                    None => return ("No crash log is kept (no session ended unexpectedly).\n".into(), true),
                }
            } else if flag("--previous") {
                match days.len().checked_sub(2).map(|i| crate::daylog::day_file_name(&days[i].0)) {
                    Some(n) => n,
                    None => "kmsg-previous-1.log".to_string(),
                }
            } else if let Some((d, _)) = days.last() {
                crate::daylog::day_file_name(d)
            } else {
                format!("kmsg-{boot}.log")
            };
            match std::fs::read_to_string(dir.join(&name)) {
                Ok(t) => (t, true),
                Err(e) => (format!("{}: {e}\nFiles kept: {}\n", dir.join(&name).display(), list_logs(&dir, boot).iter().map(|f| f.0.clone()).collect::<Vec<_>>().join(", ")), false),
            }
        }
        _ => ("usage: iyakki log kernel [--previous] [--crash] [--day YYYY-MM-DD]   |   iyakki log sessions\n".into(), false),
    }
}

#[cfg(test)]
#[path = "crashlog_tests.rs"]
pub(crate) mod tests;
