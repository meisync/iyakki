use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::daylog;

pub(crate) fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-crashlog-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sess(id: &str, started: i64) -> Session {
    Session { boot_id: id.into(), started, cmdline: "quiet iyakki.ssh=1 BOOT_IMAGE=/boot/bzImage".into(), clean: false }
}

#[test]
fn records_are_parsed_and_urgent_lines_are_recognised() {
    let r = parse_record("3,812,5140900,-;ata1: link is slow\n SUBSYSTEM=ata\n").unwrap();
    assert_eq!((r.level, r.seq, r.ts_us, r.text.as_str()), (3, 812, 5_140_900, "ata1: link is slow"));
    assert_eq!(parse_record("30,1,2,-;x").unwrap().level, 6, "facility bits are dropped: 30 = daemon, info");
    assert_eq!(parse_record("garbage"), None);
    assert!(is_urgent(3, "anything") && is_urgent(2, "x") && !is_urgent(6, "usb 2-1: new device"));
    for w in ["BUG: unable to handle", "Oops: 0002", "Kernel panic - not syncing", "Call Trace:", "RIP: 0010:foo", "Out of memory: Killed", "INFO: task hung task", "watchdog: soft lockup", "foo[12]: segfault at 0"] {
        assert!(is_urgent(6, w), "{w}");
    }
    assert!(has_crash_marker("a\nKernel panic - not syncing\n") && !has_crash_marker("all fine\nusb new device\n"));
}

#[test]
fn lines_get_a_wall_clock_only_when_the_clock_is_plausible() {
    let r = Record { level: 4, seq: 1, ts_us: 12_345_678, text: "hello".into() };
    assert_eq!(format_line(&r, None, 20_000_000), "[   12.345678] <4> hello");
    // now = 2026-10-23 16:00:20 UTC with the kernel at 20 s; the record is 7.65 s older (whole seconds)
    let now = 1_792_771_220;
    assert_eq!(wall(now), "2026-10-23 16:00:20");
    assert_eq!(format_line(&r, Some(now), 20_000_000), "2026-10-23 16:00:13 [   12.345678] <4> hello");
}

#[test]
fn the_queue_is_bounded_drops_the_oldest_and_says_so() {
    let mut q = Queue::new(3);
    for i in 0..5 {
        q.push(format!("l{i}"), false);
    }
    assert_eq!((q.len(), q.dropped), (3, 2));
    let t = q.take();
    assert!(t.starts_with("-- 2 kernel log lines were dropped") && t.ends_with("l2\nl3\nl4\n"), "{t}");
    assert!(q.is_empty() && q.dropped == 0);
}

#[test]
fn nothing_is_written_while_the_drive_is_not_healthy_and_lines_wait_bounded() {
    let mut q = Queue::new(2);
    q.push("a".into(), true);
    assert!(matches!(plan_flush(&mut q, false, true), Flush::Nothing), "an unhealthy drive is never written to, even for an urgent line");
    q.push("b".into(), false);
    q.push("c".into(), false);
    assert_eq!((q.len(), q.dropped), (2, 1), "bounded while waiting");
    q.urgent = false;
    assert!(matches!(plan_flush(&mut q, true, false), Flush::Nothing), "neither due nor urgent");
    assert!(matches!(plan_flush(&mut q, true, true), Flush::Append(t) if t.contains("dropped") && t.contains("c")));
}

#[test]
fn the_reader_never_waits_for_the_disk_and_the_writer_follows_the_watcher() {
    let d = tmp("stall");
    let sh = Shared::new(d.join("kmsg-x.log"));
    let healthy = AtomicBool::new(false);
    let hf = || healthy.load(Ordering::SeqCst);
    let write = |p: &Path, t: &str| append_synced(p, t);
    // 10 000 records arrive while the drive is lost: feeding stays instant and bounded
    let t0 = std::time::Instant::now();
    for i in 0..10_000u32 {
        sh.feed(&format!("6,{i},{},-;line {i}", i as u64 * 1000), None, 10_000_000);
    }
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert!(!sh.round(Duration::from_millis(1), &hf, &write), "lost drive: nothing written");
    assert!(!sh.path.exists());
    healthy.store(true, Ordering::SeqCst);
    assert!(sh.round(Duration::from_millis(1), &hf, &write));
    let text = std::fs::read_to_string(&sh.path).unwrap();
    assert!(text.starts_with("-- 5904 kernel log lines were dropped") && text.contains("line 9999") && !text.contains("line 0\n"), "{}", &text[..200.min(text.len())]);
    assert_eq!(text.lines().count(), 1 + QUEUE_CAP);
    // a failing disk drops what it was given and counts it
    let bad = |_: &Path, _: &str| -> std::io::Result<()> { Err(std::io::Error::other("stalled")) };
    sh.feed("6,1,1,-;x", None, 0);
    assert!(!sh.round(Duration::from_millis(1), &hf, &bad));
    sh.feed("6,2,2,-;y", None, 0);
    assert!(sh.round(Duration::from_millis(1), &hf, &write));
    assert!(std::fs::read_to_string(&sh.path).unwrap().contains("1 kernel log lines were dropped"));
    // an urgent line wakes the writer at once instead of after the wait
    sh.feed("2,3,3,-;Kernel panic - not syncing", None, 0);
    let t0 = std::time::Instant::now();
    assert!(sh.round(Duration::from_secs(30), &hf, &write) && t0.elapsed() < Duration::from_secs(5));
    assert!(std::fs::read_to_string(&sh.path).unwrap().contains("Kernel panic"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_session_json_round_trips_with_awkward_text() {
    let s = Session { boot_id: "ab12".into(), started: 1_792_771_000, cmdline: "a \"quoted\" back\\slash\tTAB".into(), clean: true };
    let back = Session::parse(&s.to_json()).unwrap();
    assert_eq!((back.boot_id.as_str(), back.started, back.clean), ("ab12", 1_792_771_000, true));
    assert!(back.cmdline.starts_with("a \"quoted\" back\\slash"));
    let u = Unclean { boot_id: "z".into(), started: 5, last_line: "[ 3.0] <6> \"x\"".into(), uptime_s: 3, file: "kmsg-crash-z.log".into(), audited: false, seen: true, marker: true };
    assert_eq!(Unclean::parse(&u.to_json()), Some(u));
    assert_eq!(Session::parse("not json"), None);
}

#[test]
fn a_session_that_did_not_end_cleanly_is_detected_kept_and_reported_once() {
    let d = tmp("unclean");
    // boot 1 writes its log and dies (no clean marker)
    assert_eq!(begin_session(&d, &sess("boot0001", 1_000)), None, "no earlier session");
    std::fs::write(d.join("kmsg-boot0001.log"), "[    1.000000] <6> start\n[   99.500000] <6> snd_hda: something\n").unwrap();
    // boot 2
    let u = begin_session(&d, &sess("boot0002", 2_000)).expect("unclean");
    assert_eq!((u.boot_id.as_str(), u.uptime_s, u.file.as_str()), ("boot0001", 99, "kmsg-crash-boot0001.log"));
    assert!(u.last_line.contains("snd_hda") && !u.audited && !u.seen);
    assert!(d.join("kmsg-crash-boot0001.log").exists() && !d.join("kmsg-boot0001.log").exists());
    let lines = std::cell::RefCell::new(Vec::new());
    audit_pending(&d, &|e, det| lines.borrow_mut().push((e.to_string(), det.to_string())));
    audit_pending(&d, &|e, det| lines.borrow_mut().push((e.to_string(), det.to_string())));
    let l = lines.borrow();
    assert_eq!(l.len(), 1, "audited once");
    assert_eq!(l[0].0, "system.unclean-shutdown");
    assert!(l[0].1.contains("snd_hda") && l[0].1.contains("99 s") && l[0].1.contains("kmsg-crash-boot0001.log"), "{}", l[0].1);
    assert!(!read_unclean(&d).unwrap().seen);
    mark_seen(&d);
    assert!(read_unclean(&d).unwrap().seen);
    // boot 2 ends cleanly: boot 3 finds nothing new and shifts the file to previous-1
    std::fs::write(d.join("kmsg-boot0002.log"), "[ 1.0] <6> fine\n").unwrap();
    mark_clean(&d);
    assert_eq!(begin_session(&d, &sess("boot0003", 3_000)), None);
    assert!(d.join("kmsg-crash-boot0001.log").exists(), "an earlier version's crash file is left for the age rule, not shifted");
    let hist = std::fs::read_to_string(d.join(SESSIONS_FILE)).unwrap();
    assert!(hist.contains("boot0001\t1000\tunclean\t99") && hist.contains("boot0002\t2000\tclean\t"), "{hist}");
    let txt = sessions_text(&d, Some(&sess("boot0003", 3_000)));
    assert!(txt.contains("unclean") && txt.contains("running") && txt.contains("1970-01-01"), "{txt}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_clean_boot_that_printed_a_panic_marker_keeps_its_file_as_a_crash_file_without_the_alarm() {
    let d = tmp("marker");
    begin_session(&d, &sess("aaaa0001", 10));
    std::fs::write(d.join("kmsg-aaaa0001.log"), "[ 5.0] <6> x\n[ 6.0] <0> Kernel panic - not syncing: fatal\n").unwrap();
    mark_clean(&d);
    assert_eq!(begin_session(&d, &sess("aaaa0002", 20)), None);
    assert!(d.join("kmsg-crash-aaaa0001.log").exists(), "kept until the owner clears it");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_command_line_tool_prints_the_files() {
    let data = tmp("cli");
    let dir = data.join(LOG_SUBDIR);
    begin_session(&dir, &sess("cur00001", 50));
    std::fs::write(dir.join("kmsg-cur00001.log"), "[ 1.0] <6> now\n").unwrap();
    std::fs::write(dir.join("kmsg-previous-1.log"), "[ 1.0] <6> before\n").unwrap();
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(cli(&a(&["kernel"]), &data, "cur00001").0.contains("now"));
    assert!(cli(&a(&["kernel", "--previous"]), &data, "cur00001").0.contains("before"));
    let (t, ok) = cli(&a(&["kernel", "--crash"]), &data, "cur00001");
    assert!(ok && t.contains("No crash log"));
    std::fs::write(dir.join("kmsg-crash-z.log"), "[ 1.0] <0> boom\n").unwrap();
    assert!(cli(&a(&["kernel", "--crash"]), &data, "cur00001").0.contains("boom"));
    assert!(cli(&a(&["sessions"]), &data, "cur00001").0.contains("running"));
    assert!(!cli(&a(&["nonsense"]), &data, "x").1);
    let (t, ok) = cli(&a(&["kernel", "--previous"]), &tmp("empty"), "x");
    assert!(!ok && t.contains("kmsg-previous-1.log"));
    let _ = std::fs::remove_dir_all(&data);
}


#[test]
fn the_last_finished_session_is_the_newest_line_of_the_history() {
    let d = tmp("lastfin");
    assert_eq!(last_finished(&d), None, "no history yet");
    std::fs::write(d.join(SESSIONS_FILE), "aaaa1111\t1793980000\tclean\t300\tquiet\nbbbb2222\t1793981000\tunclean\t42\tquiet\n").unwrap();
    let f = last_finished(&d).unwrap();
    assert_eq!((f.boot_id.as_str(), f.started, f.how.as_str(), f.uptime_s, f.unclean()), ("bbbb2222", 1793981000, "unclean", 42, true));
    std::fs::write(d.join(SESSIONS_FILE), "aaaa1111\t1793980000\tclean-with-errors\t300\tquiet\nnot a line\n").unwrap();
    assert!(!last_finished(&d).unwrap().unclean(), "damaged lines are skipped; errors in a clean session are still clean");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_kept_log_is_copied_to_a_private_new_file_in_the_persons_folder_and_nothing_is_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let d = tmp("copy");
    let (log, home) = (d.join("log"), d.join("home"));
    std::fs::create_dir_all(&log).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(log.join("kmsg-crash-aaaa1111.log"), "line one\nline two\nBUG: the last words\n").unwrap();
    let t = 1_793_981_000;
    let a = copy_to_folder(&log, "kmsg-crash-aaaa1111.log", &home, t).unwrap();
    assert_eq!(a.parent().unwrap(), home.as_path());
    assert!(a.file_name().unwrap().to_string_lossy().starts_with("iyakki-session-log-2026") && a.to_string_lossy().ends_with(".log"), "{a:?}");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "line one\nline two\nBUG: the last words\n");
    assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o600, "private to its owner");
    // a second copy in the same second gets its own name; the first is untouched
    let b = copy_to_folder(&log, "kmsg-crash-aaaa1111.log", &home, t).unwrap();
    assert_ne!(a, b);
    assert!(std::fs::read_to_string(&a).unwrap().contains("last words"));
    // names that are not a kept log, a missing log and a missing folder are refused in words
    for bad in ["", "../x.log", "kmsg-../../etc/passwd.log", "session.json", "unclean.json", "kmsg-a/b.log"] {
        assert!(copy_to_folder(&log, bad, &home, t).is_err(), "{bad}");
    }
    assert!(copy_to_folder(&log, "kmsg-crash-gone.log", &home, t).unwrap_err().contains("not there"));
    assert!(copy_to_folder(&log, "kmsg-crash-aaaa1111.log", &d.join("nowhere"), t).unwrap_err().contains("does not exist"));
    // a log bigger than the cap is cut at the start of a line and keeps its end
    let big: String = (0..COPY_BYTES / 9 + 5000).map(|i| format!("l{i:07}\n")).collect();
    assert!(big.len() as u64 > COPY_BYTES);
    std::fs::write(log.join("kmsg-big.log"), &big).unwrap();
    let c = copy_to_folder(&log, "kmsg-big.log", &home, t).unwrap();
    let got = std::fs::read_to_string(&c).unwrap();
    assert!(got.len() as u64 <= COPY_BYTES && got.starts_with('l') && got.ends_with(&format!("l{:07}\n", COPY_BYTES / 9 + 4999)), "{} bytes", got.len());
    assert!(got.lines().all(|l| l.len() == 8), "every kept line is whole");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------- KI-3937: a clean restart (`iyakki dev reboot`) is not a crash

#[test]
fn ki_3937_a_clean_restart_leaves_a_marker_the_next_start_reads_and_clears_and_no_crash_is_reported() {
    let d = tmp("ki3937-clean");
    assert_eq!(begin_session(&d, &sess("boot0001", 1_000)), None);
    std::fs::write(d.join("kmsg-boot0001.log"), "[ 1.0] <6> start\n[ 50.0] <6> reboot: Restarting system\n").unwrap();
    // the reboot path leaves the clean-shutdown marker for the boot that is ending
    mark_clean_boot(&d, "boot0001");
    assert_eq!(std::fs::read_to_string(d.join(CLEAN_FILE)).unwrap().trim(), "boot0001");
    // even when the flag in the session record was not written (another process, a lost write), the marker is enough
    std::fs::write(d.join(SESSION_FILE), sess("boot0001", 1_000).to_json()).unwrap();
    assert_eq!(begin_session(&d, &sess("boot0002", 2_000)), None, "a clean restart is no crash");
    assert!(!d.join(CLEAN_FILE).exists(), "the next start reads the marker and clears it");
    assert!(read_unclean(&d).is_none(), "no 'ended unexpectedly' note");
    assert!(!d.join("kmsg-crash-boot0001.log").exists());
    let hist = std::fs::read_to_string(d.join(SESSIONS_FILE)).unwrap();
    assert!(hist.contains("boot0001\t1000\tclean\t"), "{hist}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_without_a_clean_marker_the_last_session_is_still_reported_as_ended_unexpectedly() {
    let d = tmp("ki3937-crash");
    begin_session(&d, &sess("boot0001", 1_000));
    std::fs::write(d.join("kmsg-boot0001.log"), "[ 1.0] <6> start\n[ 70.0] <6> still running\n").unwrap();
    // no marker: the machine died
    let u = begin_session(&d, &sess("boot0002", 2_000)).expect("a real crash is reported");
    assert_eq!((u.boot_id.as_str(), u.uptime_s), ("boot0001", 70));
    assert!(!read_unclean(&d).unwrap().seen);
    assert!(d.join("kmsg-crash-boot0001.log").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_a_marker_left_by_another_boot_does_not_hide_a_crash_and_is_cleared() {
    let d = tmp("ki3937-other");
    begin_session(&d, &sess("boot0001", 1_000));
    std::fs::write(d.join(CLEAN_FILE), "boot0000\n").unwrap();
    assert!(begin_session(&d, &sess("boot0002", 2_000)).is_some(), "only the marker of the session that ended counts");
    assert!(!d.join(CLEAN_FILE).exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_a_marker_written_during_the_new_boot_is_not_used_up_by_a_restart_of_the_same_boot() {
    // a second begin_session in the same boot (the core restarted itself) must not take the marker of the boot that is running
    let d = tmp("ki3937-same");
    begin_session(&d, &sess("boot0001", 1_000));
    mark_clean_boot(&d, "boot0001");
    assert_eq!(begin_session(&d, &sess("boot0001", 1_000)), None);
    assert!(d.join(CLEAN_FILE).exists(), "the marker waits for the next boot");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_a_clean_session_after_a_crash_quiets_the_older_note_and_keeps_the_crash_file() {
    let d = tmp("ki3937-older");
    begin_session(&d, &sess("boot0001", 1_000));
    std::fs::write(d.join("kmsg-boot0001.log"), "[ 9.0] <6> x\n").unwrap();
    assert!(begin_session(&d, &sess("boot0002", 2_000)).is_some());
    assert!(!read_unclean(&d).unwrap().seen, "nobody looked at it yet");
    mark_clean_boot(&d, "boot0002");
    assert_eq!(begin_session(&d, &sess("boot0003", 3_000)), None);
    assert!(read_unclean(&d).unwrap().seen, "the last session ended cleanly: the older note no longer says it did not");
    assert!(d.join("kmsg-crash-boot0001.log").exists(), "the crash file stays until the owner clears it");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_the_marker_only_flips_the_session_record_of_its_own_boot() {
    let d = tmp("ki3937-flip");
    begin_session(&d, &sess("boot0001", 1_000));
    mark_clean_boot(&d, "boot9999");
    assert!(!Session::parse(&std::fs::read_to_string(d.join(SESSION_FILE)).unwrap()).unwrap().clean);
    mark_clean_boot(&d, "boot0001");
    assert!(Session::parse(&std::fs::read_to_string(d.join(SESSION_FILE)).unwrap()).unwrap().clean);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ki_3937_finish_clean_marks_the_boot_that_is_ending() {
    // finish_clean names the running session's boot (or this kernel's boot id when the crash log was started by another process)
    let id = ending_boot_id();
    assert!(!id.is_empty());
    if let Some(s) = current_session() {
        assert_eq!(id, s.boot_id);
    }
    let data = tmp("ki3937-finish");
    let dir = data.join(LOG_SUBDIR);
    begin_session(&dir, &sess(&id, 1_000));
    finish_clean(&data);
    assert_eq!(std::fs::read_to_string(dir.join(CLEAN_FILE)).unwrap().trim(), id);
    assert_eq!(begin_session(&dir, &sess("nextboot", 2_000)), None);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_session_record_is_written_whole_and_durably_and_a_longer_old_file_does_not_leave_a_tail() {
    let d = std::env::temp_dir().join(format!("iyakki-crashlog-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("session.json");
    std::fs::write(&f, "x".repeat(500)).unwrap();
    write_synced(&f, "{\"a\":1}").unwrap();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "{\"a\":1}");
    // a new file is made too, and nothing else is left behind in the folder
    let g = d.join("new.json");
    write_synced(&g, "{}").unwrap();
    assert_eq!(std::fs::read_to_string(&g).unwrap(), "{}");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------- F-SYS-04: the log is kept by local day

use std::sync::atomic::AtomicI64;

/// 2026-12-15 23:59:30 UTC, 2026-12-16 00:00:30 UTC, 2026-12-16 06:00:00 UTC.
const DEC15_235930: i64 = 1_797_379_170;
const DEC16_000030: i64 = 1_797_379_230;
const DEC16_0600: i64 = 1_797_400_800;
const DAY: i64 = 86_400;

fn day_env(clock: &Arc<AtomicI64>, offset: i64, keep: u32) -> DayEnv {
    let c = clock.clone();
    DayEnv { clock: Arc::new(move || c.load(Ordering::SeqCst)), offset: Arc::new(move |_| offset), keep: Arc::new(move || keep) }
}

fn healthy() -> bool {
    true
}

fn flush(sh: &Shared) -> bool {
    sh.round(Duration::from_millis(1), &healthy, &|p, t| append_synced(p, t))
}

fn day_files(d: &Path) -> Vec<String> {
    daylog::list_days(d).into_iter().map(|x| daylog::day_file_name(&x.0)).collect()
}

fn kline(seq: u32, up: u64, text: &str) -> String {
    format!("6,{seq},{},-;{text}", up * 1_000_000)
}

#[test]
fn two_boots_in_one_day_append_to_the_same_day_file_each_after_its_own_separator() {
    let d = tmp("two-boots");
    let clock = Arc::new(AtomicI64::new(DEC16_0600));
    let env = day_env(&clock, 0, 7);
    let a = Shared::for_days(d.clone(), "aaaa0001", env.clone());
    a.feed(&kline(1, 5, "first boot line"), Some(DEC16_0600), 5_000_000);
    assert!(flush(&a));
    clock.store(DEC16_0600 + 3600, Ordering::SeqCst);
    let b = Shared::for_days(d.clone(), "bbbb0002", env);
    b.feed(&kline(1, 4, "second boot line"), Some(DEC16_0600 + 3600), 4_000_000);
    assert!(flush(&b));
    assert_eq!(day_files(&d), ["system-2026-12-16.log"], "one file for the day, not one per boot");
    let t = std::fs::read_to_string(d.join("system-2026-12-16.log")).unwrap();
    let (i1, i2, l1, l2) = (t.find("=== boot aaaa0001 started 2026-12-16 06:00:00 (+00:00) ===").unwrap(), t.find("=== boot bbbb0002 started 2026-12-16 07:00:00 (+00:00) ===").unwrap(), t.find("first boot line").unwrap(), t.find("second boot line").unwrap());
    assert!(i1 < l1 && l1 < i2 && i2 < l2, "{t}");
    assert_eq!(t.matches("=== boot").count(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_day_rolls_at_local_midnight_with_a_continues_line_and_lines_go_to_the_day_they_were_written() {
    let d = tmp("midnight");
    let clock = Arc::new(AtomicI64::new(DEC15_235930));
    let a = Shared::for_days(d.clone(), "aaaa0001", day_env(&clock, 0, 7));
    a.feed(&kline(1, 100, "before midnight"), Some(DEC15_235930), 100_000_000);
    assert!(flush(&a));
    clock.store(DEC16_000030, Ordering::SeqCst);
    a.feed(&kline(2, 160, "after midnight"), Some(DEC16_000030), 160_000_000);
    assert!(flush(&a));
    assert_eq!(day_files(&d), ["system-2026-12-15.log", "system-2026-12-16.log"]);
    let (t15, t16) = (std::fs::read_to_string(d.join("system-2026-12-15.log")).unwrap(), std::fs::read_to_string(d.join("system-2026-12-16.log")).unwrap());
    assert!(t15.contains("before midnight") && !t15.contains("after midnight") && t15.contains("boot aaaa0001 started 2026-12-15 23:59:30"), "{t15}");
    assert!(t16.starts_with("=== boot aaaa0001 continues 2026-12-16 00:00:30 (+00:00) ==="), "{t16}");
    assert!(t16.contains("after midnight") && !t16.contains("before midnight"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_day_is_the_local_one_with_the_zone_offset_and_lines_carry_local_time() {
    let d = tmp("zone");
    // half past eleven in the evening in UTC is half past four in the morning of the next day at +05:30
    let clock = Arc::new(AtomicI64::new(DEC15_235930 - 30 * 60));
    let a = Shared::for_days(d.clone(), "aaaa0001", day_env(&clock, 19_800, 7));
    a.feed(&kline(1, 10, "hello"), Some(DEC15_235930 - 30 * 60), 10_000_000);
    assert!(flush(&a));
    assert_eq!(day_files(&d), ["system-2026-12-16.log"]);
    let t = std::fs::read_to_string(d.join("system-2026-12-16.log")).unwrap();
    assert!(t.contains("started 2026-12-16 04:59:30 (+05:30)") && t.contains("2026-12-16 04:59:30 [   10.000000] <6> hello"), "{t}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn old_days_are_removed_when_the_day_changes_and_the_setting_decides_how_many_stay() {
    let d = tmp("old-days");
    for n in 1..=9 {
        std::fs::write(d.join(format!("system-2026-12-{:02}.log", 6 + n)), "old\n").unwrap();
    } // 12-07 .. 12-15
    let clock = Arc::new(AtomicI64::new(DEC15_235930));
    let a = Shared::for_days(d.clone(), "aaaa0001", day_env(&clock, 0, 3));
    a.feed(&kline(1, 1, "x"), Some(DEC15_235930), 1_000_000);
    assert!(flush(&a));
    assert_eq!(day_files(&d), ["system-2026-12-13.log", "system-2026-12-14.log", "system-2026-12-15.log"], "start of the boot's first write keeps today and two earlier days (setting 3)");
    clock.store(DEC16_000030, Ordering::SeqCst);
    a.feed(&kline(2, 2, "y"), Some(DEC16_000030), 2_000_000);
    assert!(flush(&a));
    assert_eq!(day_files(&d), ["system-2026-12-14.log", "system-2026-12-15.log", "system-2026-12-16.log"], "and again when the day changes");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_current_day_is_never_removed_even_when_the_folder_is_over_its_limit() {
    let d = tmp("cap-pressure");
    std::fs::write(d.join("system-2026-12-14.log"), vec![b'o'; 5000]).unwrap();
    let ps = daylog::prune(&d, "2026-12-16", 7, 100, DEC16_0600, None);
    assert_eq!(ps, ["system-2026-12-14.log"]);
    std::fs::write(d.join("system-2026-12-16.log"), vec![b't'; 5000]).unwrap();
    assert!(daylog::prune(&d, "2026-12-16", 7, 100, DEC16_0600, None).is_empty());
    assert!(d.join("system-2026-12-16.log").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_vitals_line_goes_into_the_day_file_between_the_kernel_lines() {
    let d = tmp("vitals");
    let clock = Arc::new(AtomicI64::new(DEC16_0600));
    let a = Shared::for_days(d.clone(), "aaaa0001", day_env(&clock, 0, 7));
    a.feed(&kline(1, 30, "kernel line"), Some(DEC16_0600), 30_000_000);
    let raw = daylog::RawVitals { loadavg: "1.50 1.00 0.50 2/300 99\n".into(), meminfo: "MemAvailable:  2097152 kB\n".into(), pressure_cpu: "some avg10=0.00 avg60=0 avg300=0 total=0\n".into(), pressure_memory: "some avg10=7.25 avg60=0 avg300=0 total=0\n".into(), pressure_io: "some avg10=0.10 avg60=0 avg300=0 total=0\n".into(), uptime: "61.5 100.0\n".into() };
    a.feed_vitals(&raw);
    assert!(flush(&a));
    let t = std::fs::read_to_string(d.join("system-2026-12-16.log")).unwrap();
    let v = t.lines().find(|l| l.contains("vitals:")).expect("a vitals line");
    assert!(v.contains("load 1.50 1.00 0.50") && v.contains("memavail 2048 MB") && v.contains("mem 7.25") && v.contains("up 61 s") && v.starts_with("2026-12-16 06:00:00"), "{v}");
    assert!(t.find("kernel line").unwrap() < t.find("vitals:").unwrap());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_session_that_died_names_the_day_file_that_holds_its_end_and_the_last_kernel_line_is_not_a_vitals_line() {
    let d = tmp("unclean-day");
    let clock = Arc::new(AtomicI64::new(DEC16_0600));
    let env = day_env(&clock, 0, 7);
    assert_eq!(begin_session_with(&d, &sess("aaaa0001", DEC16_0600), &env), None);
    let a = Shared::for_days(d.clone(), "aaaa0001", env.clone());
    a.feed(&kline(1, 3500, "usb 1-2: reset high-speed USB device"), Some(DEC16_0600), 3_500_000_000);
    clock.store(DEC16_0600 + 100, Ordering::SeqCst);
    a.feed_vitals(&daylog::RawVitals { uptime: "3600.0 1.0\n".into(), loadavg: "9.00 8.00 7.00 1/1 1\n".into(), ..Default::default() });
    assert!(flush(&a));
    // the machine hangs: no clean marker. The next boot reports it.
    clock.store(DEC16_0600 + 1800, Ordering::SeqCst);
    let u = begin_session_with(&d, &sess("bbbb0002", DEC16_0600 + 1800), &env).expect("unclean");
    assert_eq!((u.boot_id.as_str(), u.file.as_str()), ("aaaa0001", "system-2026-12-16.log"));
    assert!(u.last_line.contains("usb 1-2: reset") && !u.last_line.contains("vitals"), "{}", u.last_line);
    assert_eq!(u.uptime_s, 3600, "how long it was up comes from the newest line of any kind, the vitals line");
    let on_disk = read_unclean(&d).unwrap();
    assert_eq!(on_disk.file, "system-2026-12-16.log");
    let lines = std::cell::RefCell::new(Vec::new());
    audit_pending(&d, &|e, det| lines.borrow_mut().push((e.to_string(), det.to_string())));
    assert!(lines.borrow()[0].1.contains("system-2026-12-16.log"), "{:?}", lines.borrow());
    assert_eq!(latest_crash(&d).as_deref(), Some("system-2026-12-16.log"), "the viewer's crash file is the day file");
    assert_eq!(current_file(&d).as_deref(), Some("system-2026-12-16.log"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_day_with_an_unseen_unclean_end_stays_past_the_window_until_the_note_is_seen() {
    let d = tmp("unclean-keep");
    let clock = Arc::new(AtomicI64::new(DEC15_235930));
    let env1 = day_env(&clock, 0, 1);
    begin_session_with(&d, &sess("aaaa0001", DEC15_235930 - 600), &env1);
    let a = Shared::for_days(d.clone(), "aaaa0001", env1);
    a.feed(&kline(1, 600, "last words of the dead boot"), Some(DEC15_235930), 600_000_000);
    assert!(flush(&a));
    // next day, setting 1: only today would stay, but the day with the unseen end is kept
    clock.store(DEC16_0600, Ordering::SeqCst);
    let env2 = day_env(&clock, 0, 1);
    let u = begin_session_with(&d, &sess("bbbb0002", DEC16_0600), &env2).expect("unclean");
    assert_eq!(u.file, "system-2026-12-15.log");
    assert!(d.join("system-2026-12-15.log").exists(), "kept for the person to read");
    // the next boot after a clean one: the note is seen and the old day follows the rule
    mark_clean_boot(&d, "bbbb0002");
    begin_session_with(&d, &sess("cccc0003", DEC16_0600 + 60), &env2);
    assert!(!d.join("system-2026-12-15.log").exists(), "no longer protected: it goes like any other old day");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_clean_boot_that_printed_a_panic_marker_is_a_clean_session_in_the_history_with_errors() {
    let d = tmp("marker-day");
    let clock = Arc::new(AtomicI64::new(DEC16_0600));
    let env = day_env(&clock, 0, 7);
    begin_session_with(&d, &sess("aaaa0001", DEC16_0600), &env);
    let a = Shared::for_days(d.clone(), "aaaa0001", env.clone());
    a.feed("0,5,6000000,-;Kernel panic - not syncing: test", Some(DEC16_0600), 6_000_000);
    assert!(flush(&a));
    mark_clean_boot(&d, "aaaa0001");
    assert_eq!(begin_session_with(&d, &sess("bbbb0002", DEC16_0600 + 600), &env), None);
    let hist = std::fs::read_to_string(d.join(SESSIONS_FILE)).unwrap();
    assert!(hist.contains("aaaa0001\t") && hist.contains("clean-with-errors"), "{hist}");
    assert!(d.join("system-2026-12-16.log").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_command_line_tool_prints_a_day_and_the_files_by_day() {
    let data = tmp("cli-day");
    let dir = data.join(LOG_SUBDIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("system-2026-12-15.log"), "=== boot x ===\nyesterday line\n").unwrap();
    std::fs::write(dir.join("system-2026-12-16.log"), "=== boot x ===\ntoday line\n").unwrap();
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let (t, ok) = cli(&a(&["kernel"]), &data, "x");
    assert!(ok && t.contains("today line") && !t.contains("yesterday"), "{t}");
    assert!(cli(&a(&["kernel", "--previous"]), &data, "x").0.contains("yesterday line"));
    assert!(cli(&a(&["kernel", "--day", "2026-12-15"]), &data, "x").0.contains("yesterday line"));
    let (t, ok) = cli(&a(&["kernel", "--day", "2026-12-01"]), &data, "x");
    assert!(!ok && t.contains("no log is kept for 2026-12-01"), "{t}");
    assert_eq!(previous_file(&dir).as_deref(), Some("system-2026-12-15.log"));
    assert_eq!(previous_file(&tmp("prev-none")), None);
    let names: Vec<String> = list_logs(&dir, "x").into_iter().map(|f| f.0).collect();
    assert_eq!(names, ["system-2026-12-16.log", "system-2026-12-15.log"], "newest day first");
    // copying a day file works like copying any kept log
    let home = data.join("home");
    std::fs::create_dir_all(&home).unwrap();
    assert!(copy_to_folder(&dir, "system-2026-12-15.log", &home, DEC16_0600).is_ok());
    let _ = std::fs::remove_dir_all(&data);
    let _ = DAY;
}
