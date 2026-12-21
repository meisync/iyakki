use super::*;
use std::path::PathBuf;

/// 2026-12-15 23:30:00 UTC.
const DEC15_2330: i64 = 1_797_377_400;
const DAY: i64 = 86_400;

fn tmp(tag: &str) -> PathBuf {
    crate::crashlog::tests::tmp(&format!("daylog-{tag}"))
}

fn put(dir: &Path, name: &str, bytes: usize) {
    std::fs::write(dir.join(name), vec![b'x'; bytes]).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn the_keep_days_setting_is_clamped_to_one_to_ninety_and_zero_means_seven() {
    assert_eq!(clamp_keep_days(0), 7, "0 is the default");
    assert_eq!((clamp_keep_days(1), clamp_keep_days(7), clamp_keep_days(90)), (1, 7, 90));
    assert_eq!(clamp_keep_days(91), 90);
    assert_eq!(clamp_keep_days(u32::MAX), 90);
}

#[test]
fn a_day_is_the_local_calendar_day_of_the_time_with_the_zone_offset() {
    assert_eq!(day_of(0, 0), "1970-01-01");
    assert_eq!(day_of(-1, 0), "1969-12-31");
    assert_eq!(day_of(DEC15_2330, 0), "2026-12-15");
    assert_eq!(day_of(DEC15_2330, 19_800), "2026-12-16", "India is 5 h 30 min ahead: half past eleven in the evening in UTC is next morning there");
    assert_eq!(day_of(DEC15_2330, -8 * 3600), "2026-12-15");
    assert_eq!(day_file_name("2026-12-16"), "system-2026-12-16.log");
}

#[test]
fn only_a_well_formed_day_file_name_is_a_day_file_and_nothing_can_climb_out_of_the_folder() {
    assert_eq!(day_from_file_name("system-2026-12-16.log").as_deref(), Some("2026-12-16"));
    for bad in ["system-2026-13-01.log", "system-2026-12-32.log", "system-2026-12-16.log.tmp", "kmsg-aaaa.log", "system-../x.log", "system-2026-12-1.log", "../system-2026-12-16.log", "system-2026-12-16.log/x", ""] {
        assert_eq!(day_from_file_name(bad), None, "{bad}");
    }
    assert!(valid_day("2026-02-28") && !valid_day("2026-02-30") && !valid_day("26-02-28") && !valid_day("2026/02/28") && !valid_day("2026-02-28 "));
    assert_eq!(day_number("1970-01-02"), Some(1));
    assert_eq!(day_number("2026-12-16").unwrap() - day_number("2026-12-15").unwrap(), 1);
}

#[test]
fn every_boot_starts_a_day_with_a_clear_separator_naming_the_boot_the_time_and_the_zone() {
    let s = separator("ab12cd34", DEC15_2330, 19_800, false);
    assert!(s.starts_with("=== ") && s.contains("boot ab12cd34") && s.contains("2026-12-16 05:00:00") && s.contains("+05:30") && s.contains("started"), "{s}");
    let c = separator("ab12cd34", DEC15_2330, 0, true);
    assert!(c.contains("boot ab12cd34") && c.contains("continues") && c.contains("+00:00") && !c.contains("started"), "{c}");
    assert_eq!(offset_text(-8 * 3600), "-08:00");
    assert_eq!(offset_text(0), "+00:00");
    assert!(!s.contains('\n'));
}

#[test]
fn a_psi_line_gives_its_ten_second_average_and_vitals_are_one_compact_line() {
    assert_eq!(psi_avg10("some avg10=1.25 avg60=0.50 avg300=0.10 total=123\nfull avg10=9.00 avg60=0 avg300=0 total=1\n"), Some(1.25));
    assert_eq!(psi_avg10(""), None);
    assert_eq!(psi_avg10("full avg10=3.00 avg60=0 avg300=0 total=1\n"), None, "only the some line counts");
    let raw = RawVitals {
        loadavg: "0.52 0.40 0.31 1/423 8812\n".into(),
        meminfo: "MemTotal:       16000000 kB\nMemFree:          100000 kB\nMemAvailable:    5242880 kB\n".into(),
        pressure_cpu: "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n".into(),
        pressure_memory: "some avg10=0.50 avg60=0.00 avg300=0.00 total=0\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n".into(),
        pressure_io: "some avg10=12.34 avg60=3.00 avg300=1.00 total=9\n".into(),
        uptime: "3600.75 12000.00\n".into(),
    };
    let l = format_vitals(&raw, Some(DEC15_2330), 0);
    assert!(l.starts_with("2026-12-15 23:30:00 [ 3600.750000] <6> vitals:"), "{l}");
    for want in ["load 0.52 0.40 0.31", "memavail 5120 MB", "psi10 cpu 0.00 mem 0.50 io 12.34", "up 3600 s"] {
        assert!(l.contains(want), "{want} in {l}");
    }
    assert!(!l.contains('\n') && l.len() < 200, "{l}");
    assert_eq!(line_uptime_of(&l), Some(3600), "the end-of-session reader finds the uptime in a vitals line too");
    // nothing readable: dashes, never a panic; a clock that is not set gives no time prefix
    let empty = format_vitals(&RawVitals::default(), None, 0);
    assert!(empty.starts_with("[    0.000000] <6> vitals:") && empty.contains("load -") && empty.contains("memavail -") && empty.contains("psi10 cpu - mem - io -"), "{empty}");
}

fn line_uptime_of(l: &str) -> Option<u64> {
    crate::crashlog::line_uptime(l)
}

#[test]
fn a_full_file_drops_its_oldest_lines_and_keeps_the_newest() {
    let d = tmp("cap");
    let p = d.join("system-2026-12-16.log");
    let line = "0123456789012345678901234567890123456789012345678901234567890123456789012345678\n"; // 80 bytes
    for _ in 0..10 {
        append_capped(&p, line, 1000).unwrap();
    }
    assert_eq!(std::fs::metadata(&p).unwrap().len(), 800);
    append_capped(&p, "newest line one\nnewest line two\n", 1000).unwrap();
    append_capped(&p, &line.repeat(5), 1000).unwrap();
    append_capped(&p, "the very last words\n", 1000).unwrap();
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.len() <= 1000 + 200, "bounded: {}", t.len());
    assert!(t.ends_with("the very last words\n"), "the end is never lost: {t}");
    assert!(t.contains("older lines of this day were dropped"), "says so: {t}");
    assert!(t.lines().all(|l| l.len() == 79 || l.contains("older lines") || l.starts_with("newest") || l.starts_with("the very")), "no half line at the cut: {t}");
    // a single write bigger than the cap keeps its tail
    append_capped(&p, &"y\n".repeat(2000), 1000).unwrap();
    assert!(std::fs::metadata(&p).unwrap().len() <= 1200);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn old_days_are_removed_and_the_keep_window_counts_today() {
    let d = tmp("window");
    for day in ["2026-12-08", "2026-12-09", "2026-12-10", "2026-12-14", "2026-12-15", "2026-12-16"] {
        put(&d, &day_file_name(day), 100);
    }
    put(&d, "sessions.tsv", 10);
    put(&d, "unclean.json", 10);
    let gone = prune(&d, "2026-12-16", 7, MAX_DIR, DEC15_2330, None);
    assert_eq!(gone, ["system-2026-12-08.log", "system-2026-12-09.log"], "7 days: the 10th and later stay, 16th back to 10th");
    assert!(names(&d).contains(&"sessions.tsv".into()) && names(&d).contains(&"unclean.json".into()), "other files are not touched");
    let gone = prune(&d, "2026-12-16", 2, MAX_DIR, DEC15_2330, None);
    assert_eq!(gone, ["system-2026-12-10.log", "system-2026-12-14.log"], "two days: today and yesterday");
    assert_eq!(prune(&d, "2026-12-16", 2, MAX_DIR, DEC15_2330, None), Vec::<String>::new(), "nothing more to do");
    // a clock that went backwards (a day in the future is present) removes nothing that is newer than today
    put(&d, "system-2026-12-20.log", 100);
    assert!(prune(&d, "2026-12-16", 1, MAX_DIR, DEC15_2330, None).contains(&"system-2026-12-15.log".to_string()));
    assert!(d.join("system-2026-12-20.log").exists(), "a day after today is never removed by age");
    let _ = std::fs::remove_dir_all(&d);
}

const MAX_DIR: u64 = 64 * 1024 * 1024;

#[test]
fn when_the_folder_is_too_big_the_oldest_days_go_first_and_today_never() {
    let d = tmp("pressure");
    for day in ["2026-12-12", "2026-12-13", "2026-12-14", "2026-12-15", "2026-12-16"] {
        put(&d, &day_file_name(day), 1000);
    }
    let gone = prune(&d, "2026-12-16", 7, 2500, DEC15_2330, None);
    assert_eq!(gone, ["system-2026-12-12.log", "system-2026-12-13.log", "system-2026-12-14.log"], "oldest first until it fits");
    // today alone is larger than the limit: it stays
    let gone = prune(&d, "2026-12-16", 7, 500, DEC15_2330, None);
    assert_eq!(gone, ["system-2026-12-15.log"]);
    assert!(d.join("system-2026-12-16.log").exists(), "the current day is never removed");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_day_that_holds_an_unseen_unclean_end_outlives_the_window_but_not_ninety_days() {
    let d = tmp("protect");
    put(&d, "system-2026-12-10.log", 100);
    put(&d, "system-2026-12-14.log", 100);
    put(&d, "system-2026-12-16.log", 100);
    let gone = prune(&d, "2026-12-16", 2, MAX_DIR, DEC15_2330, Some("system-2026-12-10.log"));
    assert_eq!(gone, ["system-2026-12-14.log"], "the protected day stays past the window");
    // 90 days later it goes like any other
    put(&d, "system-2027-03-20.log", 100);
    let gone = prune(&d, "2027-03-20", 2, MAX_DIR, DEC15_2330 + 94 * DAY, Some("system-2026-12-10.log"));
    assert!(gone.contains(&"system-2026-12-10.log".to_string()), "{gone:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn old_per_boot_files_of_the_earlier_version_go_only_when_older_than_the_window() {
    let d = tmp("legacy");
    put(&d, "kmsg-aaaa0001.log", 100);
    put(&d, "kmsg-previous-1.log", 100);
    put(&d, "kmsg-crash-bbbb0002.log", 100);
    put(&d, "system-2026-12-20.log", 100);
    // files were just written: they are inside the window and stay
    let now = std::fs::metadata(d.join("kmsg-aaaa0001.log")).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert!(prune(&d, "2026-12-16", 7, MAX_DIR, now, None).is_empty(), "inside the window");
    // eight days later all three are older than seven days
    let gone = prune(&d, "2026-12-24", 7, MAX_DIR, now + 8 * DAY, None);
    assert_eq!(gone, ["kmsg-aaaa0001.log", "kmsg-crash-bbbb0002.log", "kmsg-previous-1.log"], "{gone:?}");
    assert!(d.join("system-2026-12-20.log").exists(), "day files follow the day rule, not the file time");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_boot_block_is_what_one_boot_wrote_and_its_end_day_is_the_newest_file_that_holds_it() {
    let text = "=== boot aaaa0001 started 2026-12-16 05:00:00 (+00:00) ===\nl1\n=== boot bbbb0002 started 2026-12-16 06:00:00 (+00:00) ===\nl2\nl3\n";
    assert_eq!(boot_block(text, "aaaa0001"), "=== boot aaaa0001 started 2026-12-16 05:00:00 (+00:00) ===\nl1\n");
    assert!(boot_block(text, "bbbb0002").ends_with("l2\nl3\n") && boot_block(text, "bbbb0002").starts_with("=== boot bbbb0002"));
    assert_eq!(boot_block(text, "nobody"), "");
    let d = tmp("endday");
    std::fs::write(d.join("system-2026-12-15.log"), "=== boot bbbb0002 started 2026-12-15 20:00:00 (+00:00) ===\nl\n").unwrap();
    std::fs::write(d.join("system-2026-12-16.log"), "=== boot bbbb0002 continues 2026-12-16 00:00:00 (+00:00) ===\nl\n=== boot cccc0003 started 2026-12-16 07:00:00 (+00:00) ===\n").unwrap();
    assert_eq!(end_day_of_boot(&d, "bbbb0002").as_deref(), Some("system-2026-12-16.log"));
    assert_eq!(end_day_of_boot(&d, "cccc0003").as_deref(), Some("system-2026-12-16.log"));
    assert_eq!(end_day_of_boot(&d, "dddd0004"), None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_number_of_days_to_keep_is_read_from_the_settings_file_and_a_bad_file_means_seven() {
    let d = tmp("settings");
    assert_eq!(keep_days_from_settings(&d), 7, "no file");
    std::fs::write(d.join("settings.json"), "{\n  \"tool_log_days\": 3,\n  \"log_keep_days\": 30\n}").unwrap();
    assert_eq!(keep_days_from_settings(&d), 30);
    std::fs::write(d.join("settings.json"), r#"{"log_keep_days":500}"#).unwrap();
    assert_eq!(keep_days_from_settings(&d), 90, "clamped");
    std::fs::write(d.join("settings.json"), r#"{"log_keep_days":0}"#).unwrap();
    assert_eq!(keep_days_from_settings(&d), 7);
    std::fs::write(d.join("settings.json"), "not json at all").unwrap();
    assert_eq!(keep_days_from_settings(&d), 7);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn reading_gives_today_and_the_unclean_day_by_default_or_one_named_day_and_is_bounded() {
    let d = tmp("read");
    std::fs::write(d.join("system-2026-12-15.log"), "a1\na2\na3\n").unwrap();
    std::fs::write(d.join("system-2026-12-16.log"), "b1\nb2\nb3\nb4\n").unwrap();
    std::fs::write(d.join("system-2026-12-10.log"), "c1\nc2\n").unwrap();
    let r = read_days(&d, None, 100, None).unwrap();
    assert_eq!(r.files, ["system-2026-12-16.log"]);
    assert!(r.text.contains("b4") && !r.text.contains("a1"), "{}", r.text);
    let r = read_days(&d, None, 100, Some("system-2026-12-10.log")).unwrap();
    assert_eq!(r.files, ["system-2026-12-10.log", "system-2026-12-16.log"], "the unclean day first, then today");
    assert!(r.text.contains("system-2026-12-10.log") && r.text.contains("c2") && r.text.contains("b4"));
    let r = read_days(&d, Some("2026-12-15"), 2, None).unwrap();
    assert_eq!(r.files, ["system-2026-12-15.log"]);
    assert!(r.text.contains("a3") && r.text.contains("a2") && !r.text.contains("a1"), "tail 2: {}", r.text);
    assert!(r.truncated);
    assert!(read_days(&d, Some("2026-12-14"), 10, None).unwrap_err().contains("no log is kept for 2026-12-14"));
    for bad in ["../../etc/passwd", "2026-12-1", "today", "2026-12-15/../x"] {
        assert!(read_days(&d, Some(bad), 10, None).unwrap_err().contains("YYYY-MM-DD"), "{bad}");
    }
    // the answer is size bounded, newest lines kept
    let big: String = (0..60_000).map(|i| format!("line {i:06} some kernel text that makes the line longer\n")).collect();
    std::fs::write(d.join("system-2026-12-16.log"), &big).unwrap();
    let r = read_days(&d, Some("2026-12-16"), 1_000_000, None).unwrap();
    assert!(r.text.len() <= READ_MAX_BYTES + 200 && r.truncated, "{}", r.text.len());
    assert!(r.text.contains("line 059999") && !r.text.contains("line 000000"));
    // no log at all: a plain sentence
    let e = tmp("read-empty");
    assert!(read_days(&e, None, 10, None).unwrap_err().contains("no persistent system log"));
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&e);
}
