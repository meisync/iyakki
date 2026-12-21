//! The persistent system log kept BY LOCAL DAY (F-SYS-04): `log/system-YYYY-MM-DD.log`, appended across the boots of that day (each boot
//! starts with a separator line naming the boot id, the time and the zone), the last N days kept (setting `log_keep_days`, default 7,
//! 1 to 90), older days removed at start and when the day changes, the folder bounded (oldest days first, never today).
//!
//! The pure parts live here (names, days, pruning, the vitals line, reading a day for the developer's `dev logs --kernel` and the chat
//! tool); `crashlog.rs` owns the threads that write. Nothing here reads `/proc`: the vitals text is handed in by the core's reader
//! (`iyakki_core_local::vitals`), so a test supplies made-up text.

use std::io::Write;
use std::path::Path;

use crate::crashlog::{civil, tail_text};

pub const DEFAULT_KEEP_DAYS: u32 = 7;
pub const MIN_KEEP_DAYS: u32 = 1;
pub const MAX_KEEP_DAYS: u32 = 90;
/// The most bytes one read answer holds (the newest lines are kept).
pub const READ_MAX_BYTES: usize = 256 * 1024;
/// Lines of each day an answer holds unless the caller asks for another number.
pub const READ_DEFAULT_TAIL: usize = 400;
const READ_MAX_TAIL: usize = 20_000;
const DAY_SECS: i64 = 86_400;
const CAP_NOTE: &str = "-- older lines of this day were dropped here (the file reached its size limit) --\n";

/// The number of days to keep: 0 (not set) is 7, the rest is held to 1..=90.
pub fn clamp_keep_days(n: u32) -> u32 {
    if n == 0 { DEFAULT_KEEP_DAYS } else { n.clamp(MIN_KEEP_DAYS, MAX_KEEP_DAYS) }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `2026-12-16`: the local calendar day of a Unix time, given the zone's offset from UTC in seconds.
pub fn day_of(unix: i64, offset_s: i64) -> String {
    let (y, m, d) = civil((unix + offset_s).div_euclid(DAY_SECS));
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn day_file_name(day: &str) -> String {
    format!("system-{day}.log")
}

/// Is this exactly `YYYY-MM-DD` and a real calendar date?
pub fn valid_day(s: &str) -> bool {
    day_number(s).is_some()
}

/// The day as a count of days since 1970-01-01, or None when `s` is not a real `YYYY-MM-DD`.
pub fn day_number(day: &str) -> Option<i64> {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d): (i64, u32, u32) = (day[..4].parse().ok()?, day[5..7].parse().ok()?, day[8..].parse().ok()?);
    let n = days_from_civil(y, m, d);
    (civil(n) == (y, m, d)).then_some(n)
}

/// The day a file name stands for (`system-2026-12-16.log` is `2026-12-16`), None for any other name.
pub fn day_from_file_name(name: &str) -> Option<String> {
    let day = name.strip_prefix("system-")?.strip_suffix(".log")?;
    valid_day(day).then(|| day.to_string())
}

/// `+05:30`.
pub fn offset_text(offset_s: i64) -> String {
    let a = offset_s.abs();
    format!("{}{:02}:{:02}", if offset_s < 0 { '-' } else { '+' }, a / 3600, a % 3600 / 60)
}

/// The local time text of a Unix time (`2026-12-16 05:00:00`).
pub fn local_wall(unix: i64, offset_s: i64) -> String {
    crate::crashlog::wall(unix + offset_s)
}

/// The line that starts a boot's part of a day file. `continued`: the boot was already running when the day changed (or the zone did).
pub fn separator(boot_id: &str, unix: i64, offset_s: i64, continued: bool) -> String {
    format!("=== boot {boot_id} {} {} ({}) ===", if continued { "continues" } else { "started" }, local_wall(unix, offset_s), offset_text(offset_s))
}

/// The day files in `dir`: (day, bytes), oldest first.
pub fn list_days(dir: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| day_from_file_name(&e.file_name().to_string_lossy()).map(|d| (d, e.metadata().map(|m| m.len()).unwrap_or(0)))).collect();
    v.sort();
    v
}

fn legacy(name: &str) -> bool {
    name.starts_with("kmsg-") && name.ends_with(".log")
}

fn mtime(dir: &Path, name: &str) -> i64 {
    std::fs::metadata(dir.join(name)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// Remove what is too old or too much. Day files at or beyond `keep_days` back from `today` go (a day after today never goes by age); an
/// earlier version's per-boot files (`kmsg-*.log`) go when their file time is older than the window; the day named by `protect` (an
/// unclean end nobody has looked at yet) stays up to 90 days. Then, while the folder holds more than `max_dir_bytes`: per-boot files first,
/// then the oldest days, never today. Returns the names removed.
pub fn prune(dir: &Path, today: &str, keep_days: u32, max_dir_bytes: u64, now_unix: i64, protect: Option<&str>) -> Vec<String> {
    let keep = clamp_keep_days(keep_days) as i64;
    let mut removed = Vec::new();
    let rm = |name: &str, removed: &mut Vec<String>| {
        if std::fs::remove_file(dir.join(name)).is_ok() {
            removed.push(name.to_string());
            true
        } else {
            false
        }
    };
    let Some(today_n) = day_number(today) else { return removed };
    let mut old: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| legacy(n)).collect();
    old.sort();
    for n in &old {
        if mtime(dir, n) < now_unix - keep * DAY_SECS {
            rm(n, &mut removed);
        }
    }
    let protect_day = protect.and_then(day_from_file_name);
    for (day, _) in list_days(dir) {
        let n = day_number(&day).unwrap_or(i64::MAX);
        let age = today_n - n;
        if age < keep {
            continue;
        }
        if protect_day.as_deref() == Some(day.as_str()) && age < MAX_KEEP_DAYS as i64 {
            continue;
        }
        rm(&day_file_name(&day), &mut removed);
    }
    // the folder bound
    let sizes = |dir: &Path| -> u64 {
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            legacy(&n) || day_from_file_name(&n).is_some()
        }).map(|e| e.metadata().map(|m| m.len()).unwrap_or(0)).sum()
    };
    let mut total = sizes(dir);
    if total > max_dir_bytes {
        let mut left: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| legacy(n)).collect();
        left.sort_by_key(|n| (mtime(dir, n), n.clone()));
        for n in left {
            if total <= max_dir_bytes {
                break;
            }
            let size = std::fs::metadata(dir.join(&n)).map(|m| m.len()).unwrap_or(0);
            if rm(&n, &mut removed) {
                total = total.saturating_sub(size);
            }
        }
    }
    if total > max_dir_bytes {
        let mut days = list_days(dir);
        // the protected day is the last one to go
        days.sort_by_key(|(d, _)| (protect_day.as_deref() == Some(d.as_str()), d.clone()));
        for (day, size) in days {
            if total <= max_dir_bytes {
                break;
            }
            if day == today {
                continue;
            }
            if rm(&day_file_name(&day), &mut removed) {
                total = total.saturating_sub(size);
            }
        }
    }
    removed
}

/// Append `text` and make it durable. A file that would pass `max_bytes` loses its OLDEST lines (a note says so): the end of the day is the part
/// a hang or a crash needs, so it is never the part that is dropped.
pub fn append_capped(path: &Path, text: &str, max_bytes: u64) -> std::io::Result<()> {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if len + text.len() as u64 <= max_bytes {
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(path)?;
        f.write_all(text.as_bytes())?;
        return f.sync_data();
    }
    let mut all = std::fs::read(path).unwrap_or_default();
    all.extend_from_slice(text.as_bytes());
    let keep = (max_bytes as usize / 4 * 3).max(1);
    let mut from = all.len().saturating_sub(keep);
    if from > 0 {
        // start at a line start
        from = all[from..].iter().position(|b| *b == b'\n').map_or(all.len(), |i| from + i + 1);
    }
    let mut out = Vec::with_capacity(keep + CAP_NOTE.len());
    out.extend_from_slice(CAP_NOTE.as_bytes());
    out.extend_from_slice(&all[from..]);
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(path)?;
    f.write_all(&out)?;
    f.sync_all()
}

// ------------------------------------------------------------------------------------------------ the vitals line

/// The kernel's own text for the vitals, as the core's reader read it (any of them may be empty: the file is not there).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawVitals {
    pub loadavg: String,
    pub meminfo: String,
    pub pressure_cpu: String,
    pub pressure_memory: String,
    pub pressure_io: String,
    pub uptime: String,
}

/// The `avg10` of the `some` line of a pressure file.
pub fn psi_avg10(text: &str) -> Option<f64> {
    let l = text.lines().find(|l| l.starts_with("some "))?;
    l.split_whitespace().find_map(|w| w.strip_prefix("avg10=")).and_then(|v| v.parse().ok())
}

fn mem_available_mb(meminfo: &str) -> Option<u64> {
    let l = meminfo.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = l.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// One compact line: the load, the memory still available, the 10 second pressure of the processor, memory and disk, and how long the
/// computer has been up, in the same shape as a kernel line so the end-of-session reader finds its uptime.
pub fn format_vitals(raw: &RawVitals, now_unix: Option<i64>, offset_s: i64) -> String {
    let up: f64 = raw.uptime.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let (secs, micros) = (up as u64, ((up - up.floor()) * 1e6) as u64);
    let load: Vec<&str> = raw.loadavg.split_whitespace().take(3).collect();
    let load = if load.len() == 3 { load.join(" ") } else { "-".into() };
    let mem = mem_available_mb(&raw.meminfo).map_or("-".to_string(), |m| format!("{m} MB"));
    let psi = |t: &str| psi_avg10(t).map_or("-".to_string(), |v| format!("{v:.2}"));
    let upt = if raw.uptime.trim().is_empty() { "-".to_string() } else { format!("{secs} s") };
    let when = now_unix.map(|n| format!("{} ", local_wall(n, offset_s))).unwrap_or_default();
    format!("{when}[{secs:>5}.{micros:06}] <6> vitals: load {load} memavail {mem} psi10 cpu {} mem {} io {} up {upt}", psi(&raw.pressure_cpu), psi(&raw.pressure_memory), psi(&raw.pressure_io))
}

// ------------------------------------------------------------------------------------------------ boots inside the day files

/// The part of a day file one boot wrote: from its separator line up to the next boot's separator.
pub fn boot_block<'a>(text: &'a str, boot_id: &str) -> &'a str {
    let head = format!("=== boot {boot_id} ");
    let start = if text.starts_with(&head) { Some(0) } else { text.rfind(&format!("\n{head}")).map(|i| i + 1) };
    let Some(s) = start else { return "" };
    match text[s + 1..].find("\n=== boot ") {
        Some(i) => &text[s..s + 1 + i + 1],
        None => &text[s..],
    }
}

/// The newest day file that holds a separator of this boot: where its end is.
pub fn end_day_of_boot(dir: &Path, boot_id: &str) -> Option<String> {
    let head = format!("=== boot {boot_id} ");
    list_days(dir).into_iter().rev().map(|(d, _)| day_file_name(&d)).find(|n| tail_text(&dir.join(n), 9 * 1024 * 1024).contains(&head))
}

/// `log_keep_days` from the core's settings file in `data_dir` (default 7 when the file or the key is missing or unreadable).
pub fn keep_days_from_settings(data_dir: &Path) -> u32 {
    let text = std::fs::read_to_string(data_dir.join("settings.json")).unwrap_or_default();
    let n = text.find("\"log_keep_days\"").and_then(|i| {
        let rest = text[i + "\"log_keep_days\"".len()..].trim_start().strip_prefix(':')?.trim_start();
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u32>().ok()
    });
    clamp_keep_days(n.unwrap_or(0))
}

// ------------------------------------------------------------------------------------------------ reading

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayRead {
    /// The text: each file under a `--- name ---` line, the newest lines of each.
    pub text: String,
    /// The files it came from, oldest first.
    pub files: Vec<String>,
    /// Lines were left out (the tail was asked for, or the answer is size bounded).
    pub truncated: bool,
}

/// The persistent log for a developer or the assistant. `day` (`YYYY-MM-DD`) names one day; without it the answer is today (the newest day
/// file) and the day that holds an unclean end (`unclean_file`), when there is one. Each file gives its last `tail` lines; the whole answer
/// is held to [`READ_MAX_BYTES`], newest lines kept.
pub fn read_days(dir: &Path, day: Option<&str>, tail: usize, unclean_file: Option<&str>) -> Result<DayRead, String> {
    let tail = if tail == 0 { READ_DEFAULT_TAIL } else { tail.min(READ_MAX_TAIL) };
    let files: Vec<String> = match day {
        Some(d) => {
            if !valid_day(d) {
                return Err("the day must be written YYYY-MM-DD".into());
            }
            let n = day_file_name(d);
            if !dir.join(&n).is_file() {
                let kept: Vec<String> = list_days(dir).into_iter().map(|x| x.0).collect();
                return Err(format!("no log is kept for {d}{}", if kept.is_empty() { String::new() } else { format!(" (days kept: {})", kept.join(", ")) }));
            }
            vec![n]
        }
        None => {
            let Some((today, _)) = list_days(dir).pop() else { return Err("no persistent system log is kept yet on this computer".into()) };
            let today = day_file_name(&today);
            let mut v = Vec::new();
            if let Some(u) = unclean_file.filter(|u| day_from_file_name(u).is_some() && *u != today && dir.join(u).is_file()) {
                v.push(u.to_string());
            }
            v.push(today);
            v
        }
    };
    let mut out = DayRead { files: files.clone(), ..Default::default() };
    let mut parts: Vec<String> = Vec::new();
    for f in &files {
        let window = READ_MAX_BYTES as u64 + 4096;
        let size = std::fs::metadata(dir.join(f)).map(|m| m.len()).unwrap_or(0);
        let t = tail_text(&dir.join(f), window);
        let mut lines: Vec<&str> = t.lines().collect();
        if size > window && !lines.is_empty() {
            lines.remove(0); // the cut is inside a line
            out.truncated = true;
        }
        if lines.len() > tail {
            lines.drain(..lines.len() - tail);
            out.truncated = true;
        }
        parts.push(format!("--- {f} ---\n{}\n", lines.join("\n")));
    }
    let mut text = parts.join("");
    if text.len() > READ_MAX_BYTES {
        let mut from = text.len() - READ_MAX_BYTES;
        while !text.is_char_boundary(from) {
            from += 1;
        }
        from = text[from..].find('\n').map_or(text.len(), |i| from + i + 1);
        text = format!("[earlier lines left out]\n{}", &text[from..]);
        out.truncated = true;
    }
    out.text = text;
    Ok(out)
}

#[cfg(test)]
#[path = "daylog_tests.rs"]
mod tests;
