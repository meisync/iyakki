//! The machine-readable progress lines (`PROGRESS <phase> <percent> <done> <total>`) that install.sh draws as a bar: order, totals, that the
//! human lines are unchanged, the failure line, and the `--progress-file` / `--quiet-progress` flags of `write`.
use super::cli::*;
use super::tests::{image_file, pattern, tmp_dir, Fake};
use super::*;
use std::io::Cursor;

struct P {
    phase: String,
    pct: u64,
    done: u64,
    total: u64,
}

fn parse(text: &str) -> Vec<P> {
    text.lines()
        .map(|l| {
            let w: Vec<&str> = l.splitn(6, ' ').collect();
            assert_eq!(w[0], "PROGRESS", "{l}");
            P { phase: w[1].into(), pct: w[2].parse().unwrap(), done: w[3].parse().unwrap(), total: w[4].parse().unwrap() }
        })
        .collect()
}

fn run(bytes: usize) -> (Vec<String>, String, Result<(), String>, u64) {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(bytes));
    let info = measure(&img).unwrap();
    let disk = choose(&f.env(), "sdb", info.bytes, &Override::default()).unwrap();
    let mut lines = Vec::new();
    let mut sink = LineProgress::new(Vec::new());
    let r = run_write_progress(&img, &disk, &info, &|f: &std::fs::File| f.sync_data(), &mut |l| lines.push(l), &mut sink);
    (lines, String::from_utf8(sink.into_inner()).unwrap(), r, info.bytes)
}

#[test]
fn the_progress_lines_come_in_order_monotone_and_with_the_right_totals() {
    // 20000 bytes in 4 MiB blocks is one block: the percentages still reach 100 and never repeat
    let (_, text, r, total) = run(20_000);
    r.unwrap();
    let v = parse(&text);
    assert!(!v.is_empty());
    let order = ["write", "flush", "readback", "verified"];
    let mut at = 0;
    let mut last_pct = 0;
    let mut last_done = 0;
    for p in &v {
        let i = order.iter().position(|o| *o == p.phase).unwrap_or_else(|| panic!("unknown phase {}", p.phase));
        assert!(i >= at, "phase {} came after a later phase", p.phase);
        if i != at {
            last_pct = 0;
            last_done = 0;
            at = i;
        }
        assert!(p.pct >= last_pct && p.done >= last_done, "not monotone at {} {}", p.phase, p.pct);
        assert_eq!(p.total, total, "{}", p.phase);
        assert!(p.done <= p.total && p.pct <= 100);
        last_pct = p.pct;
        last_done = p.done;
    }
    let of = |ph: &str| v.iter().filter(|p| p.phase == ph).collect::<Vec<_>>();
    assert_eq!(of("flush").len(), 1, "the flush line comes once");
    assert_eq!(of("flush")[0].pct, 0);
    for ph in ["write", "readback"] {
        let l = of(ph);
        assert_eq!(l.first().unwrap().pct, 0, "{ph} starts at 0");
        let last = l.last().unwrap();
        assert_eq!((last.pct, last.done), (100, total), "{ph} ends at 100 with every byte");
    }
    let last = v.last().unwrap();
    assert_eq!((last.phase.as_str(), last.pct, last.done, last.total), ("verified", 100, total, total));
}

#[test]
fn a_larger_image_gives_at_most_one_line_per_percent_and_many_of_them() {
    // 3 MiB image written in 4 MiB blocks would be one step: use the stream function with small blocks to see the 1 percent steps
    let mut sink = LineProgress::new(Vec::new());
    let mut out = Vec::new();
    write_stream_progress(&mut Cursor::new(pattern(10_000)), &mut out, 10_000, 50, &mut |_| {}, &mut sink).unwrap();
    let v = parse(&String::from_utf8(sink.into_inner()).unwrap());
    let w: Vec<u64> = v.iter().filter(|p| p.phase == "write").map(|p| p.pct).collect();
    assert_eq!(w, (0..=100).collect::<Vec<u64>>(), "one line at every percent, none twice");
    assert_eq!(v.iter().filter(|p| p.phase == "write").last().unwrap().done, 10_000);
}

#[test]
fn the_human_lines_on_stdout_are_the_same_with_and_without_the_progress_sink() {
    let (with, _, r, _) = run(20_000);
    r.unwrap();
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(20_000));
    let info = measure(&img).unwrap();
    let disk = choose(&f.env(), "sdb", info.bytes, &Override::default()).unwrap();
    let mut without = Vec::new();
    run_write(&img, &disk, &info, &mut |l| without.push(l)).unwrap();
    // the device node differs between the two fakes: compare with it blanked
    let norm = |v: Vec<String>| v.into_iter().map(|l| l.split(" from ").next().unwrap().split(" to ").next().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(norm(with), norm(without));
}

#[test]
fn a_failed_run_ends_with_one_failed_line_that_names_the_reason() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(20_000));
    let info = measure(&img).unwrap();
    let disk = choose(&f.env(), "sdb", info.bytes, &Override::default()).unwrap();
    let mut sink = LineProgress::new(Vec::new());
    let bad = |_: &std::fs::File| Err(std::io::Error::from_raw_os_error(5));
    let r = run_write_progress(&img, &disk, &info, &bad, &mut |_| {}, &mut sink);
    assert!(r.is_err());
    let text = String::from_utf8(sink.into_inner()).unwrap();
    let last = text.lines().last().unwrap();
    assert!(last.starts_with("PROGRESS failed 0 0 0 "), "{last}");
    assert!(last.len() > "PROGRESS failed 0 0 0 ".len(), "the reason is missing: {last}");
    assert_eq!(text.lines().filter(|l| l.starts_with("PROGRESS failed")).count(), 1);
    assert!(!text.contains("PROGRESS verified"));
}

fn write_cmd(extra: &[&str], f: &Fake, img: &Path) -> (i32, String, String) {
    let mut a: Vec<String> = vec![img.display().to_string(), "sdb".into()];
    a.extend(extra.iter().map(|s| s.to_string()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(b"sdb\n".to_vec());
    let code = write_command(&f.env(), &a, &mut Io { input: &mut input, out: &mut out, err: &mut err, test_yes: false, is_admin: true });
    (code, String::from_utf8_lossy(&out).to_string(), String::from_utf8_lossy(&err).to_string())
}

#[test]
fn write_with_progress_file_and_quiet_progress_keeps_the_typed_name_and_moves_the_percent_lines_to_the_file() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(20_000));
    let pf = dir.join("progress.txt");
    let (c0, plain, _) = write_cmd(&[], &f, &img);
    assert_eq!(c0, 0);
    assert!(plain.contains("written 100%") && plain.contains("read back 100%"), "plain mode keeps the 10 percent lines: {plain}");
    assert!(!pf.exists());
    let (c, out, err) = write_cmd(&["--progress-file", pf.to_str().unwrap(), "--quiet-progress"], &f, &img);
    assert_eq!(c, 0, "{err}");
    assert!(out.contains("Type the disk name") || out.contains("sdb"), "the typed-name question is still shown: {out}");
    for gone in ["written ", "read back ", "flushing the last data", "write finished and flushed", "verified:"] {
        assert!(!out.contains(gone), "{gone:?} is drawn by install.sh, not printed: {out}");
    }
    assert!(out.contains("writing "), "the line that names the disk stays: {out}");
    let text = std::fs::read_to_string(&pf).unwrap();
    assert!(text.lines().last().unwrap().starts_with("PROGRESS verified 100 "), "{text}");
}

#[test]
fn the_progress_flags_never_skip_the_typed_confirmation() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(20_000));
    let pf = dir.join("progress.txt");
    let a: Vec<String> = [img.to_str().unwrap(), "sdb", "--progress-file", pf.to_str().unwrap(), "--quiet-progress"].iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(b"nope\n".to_vec());
    let c = write_command(&f.env(), &a, &mut Io { input: &mut input, out: &mut out, err: &mut err, test_yes: false, is_admin: true });
    assert_ne!(c, 0);
    assert!(String::from_utf8_lossy(&err).contains("not confirmed"));
    assert!(std::fs::read(f.env().dev.join("sdb")).unwrap().iter().all(|b| *b == 0), "nothing was written");
    let seen = std::fs::read_to_string(&pf).unwrap_or_default();
    assert!(!seen.contains("PROGRESS write"), "no progress before a confirmation: {seen}");
}

#[test]
fn a_progress_flag_without_its_value_is_a_usage_error() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &pattern(100));
    let (c, _, e) = write_cmd(&["--progress-file"], &f, &img);
    assert_eq!(c, 2);
    assert!(e.contains("--progress-file"), "{e}");
}
