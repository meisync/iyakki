//! Real-time options for the Raspberry Pi 5 and other boards, first step: CPU isolation (F-SDK-5800).
//!
//! A normal Linux kernel cannot give hard real-time bounds (that is PREEMPT_RT, a whole-kernel build option, later), but one core can be kept
//! free of ordinary work so a pinned task on it is not disturbed: `isolcpus` takes the core out of the scheduler's balancing, `nohz_full` stops
//! the timer tick on it while one task runs, `rcu_nocbs` moves RCU callbacks off it and `irqaffinity` keeps interrupts on the other cores.
//! This file is the part that needs no board: the words (validated), and the person's switch, which rewrites the one line of `cmdline.txt` of
//! the boot volume (turn on: the words are added; turn off: they are removed; any other word is left exactly as it is) and keeps the line it
//! replaced in `cmdline.txt.before-rt`. It changes the next start only; nothing is applied to a running system.
//!
//! Not here (needs the board or the core): the supervised `SCHED_FIFO` task with affinity, a core-pinning chat tool that asks (a core-api
//! addition), measuring the latency with `cyclictest`-like timing, and the PREEMPT_RT kernel flavour. Queued in BOARD-RUNS-WHEN-CONNECTED.md.
//!
//! To remove: delete this file, its line in lib.rs and the `rt` branch in `rpifirmware::run_rpi`.

use std::path::Path;

/// The words this file owns; turning the switch off removes exactly these keys (whatever their values), nothing else.
const KEYS: [&str; 4] = ["isolcpus", "nohz_full", "rcu_nocbs", "irqaffinity"];

/// A core list as the kernel writes it: `3`, `2-3`, `0-2`.
fn list(cores: &[u32]) -> String {
    // cores are sorted and unique here; runs become ranges
    let mut out = String::new();
    let mut i = 0;
    while i < cores.len() {
        let mut j = i;
        while j + 1 < cores.len() && cores[j + 1] == cores[j] + 1 {
            j += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        if j == i {
            out.push_str(&cores[i].to_string());
        } else {
            out.push_str(&format!("{}-{}", cores[i], cores[j]));
        }
        i = j + 1;
    }
    out
}

/// The command line words that isolate `isolate` out of `total` cores. Refused: no cores, a core outside the board, core 0 (the one that
/// must keep the boot work, the interrupts and the housekeeping), a core twice, and isolating every core but fewer than one left over.
pub fn isolation_words(total: u32, isolate: &[u32]) -> Result<String, String> {
    if total < 2 {
        return Err("isolating a core needs at least two cores".into());
    }
    if isolate.is_empty() {
        return Err("no core was named".into());
    }
    let mut iso = isolate.to_vec();
    iso.sort_unstable();
    if iso.windows(2).any(|w| w[0] == w[1]) {
        return Err("a core is named twice".into());
    }
    if let Some(c) = iso.iter().find(|c| **c >= total) {
        return Err(format!("core {c} does not exist: this board has cores 0 to {}", total - 1));
    }
    if iso[0] == 0 {
        return Err("core 0 keeps the system's own work and the interrupts: choose another core".into());
    }
    let rest: Vec<u32> = (0..total).filter(|c| !iso.contains(c)).collect();
    if rest.is_empty() {
        return Err("at least one core must stay for the system".into());
    }
    let (iso_l, rest_l) = (list(&iso), list(&rest));
    Ok(format!("isolcpus=domain,managed_irq,{iso_l} nohz_full={iso_l} rcu_nocbs={iso_l} irqaffinity={rest_l}"))
}

fn is_ours(word: &str) -> bool {
    word.split_once('=').is_some_and(|(k, _)| KEYS.contains(&k))
}

/// The command line without this file's words (the switch off). Other words, their order and a missing newline are kept.
pub fn without_isolation(line: &str) -> String {
    line.split_whitespace().filter(|w| !is_ours(w)).collect::<Vec<_>>().join(" ")
}

/// The command line with the isolation words added at the end (any older isolation words are replaced). A line that has no words at all
/// is refused: it is not a kernel command line and adding words to it would hide that.
pub fn with_isolation(line: &str, total: u32, isolate: &[u32]) -> Result<String, String> {
    let base = without_isolation(line);
    if base.is_empty() {
        return Err("cmdline.txt is empty: not changed".into());
    }
    Ok(format!("{base} {}", isolation_words(total, isolate)?))
}

/// Is the isolation switch on in this line?
pub fn is_on(line: &str) -> bool {
    line.split_whitespace().any(|w| w.starts_with("isolcpus="))
}

/// The person's switch on a boot volume folder: `Some(cores)` turns it on, `None` off. Reads `cmdline.txt` (one line), keeps the original in
/// `cmdline.txt.before-rt` (only when turning on and the file is not already the isolated one), writes through a temporary file and a rename.
/// Returns the new line.
pub fn switch(boot_dir: &Path, total: u32, isolate: Option<&[u32]>) -> Result<String, String> {
    let file = boot_dir.join("cmdline.txt");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if text.trim().lines().count() != 1 {
        return Err("cmdline.txt must be exactly one line; it was not changed".into());
    }
    let line = text.trim();
    let new = match isolate {
        Some(cores) => with_isolation(line, total, cores)?,
        None => without_isolation(line),
    };
    if isolate.is_some() && !is_on(line) {
        let keep = boot_dir.join("cmdline.txt.before-rt");
        std::fs::write(&keep, &text).map_err(|e| format!("{}: {e}", keep.display()))?;
    }
    let tmp = boot_dir.join("cmdline.txt.part");
    std::fs::write(&tmp, format!("{new}\n")).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(new)
}

/// `iyakki-usb rpi rt on --dir BOOT --cores 4 --isolate 3` / `rpi rt off --dir BOOT` / `rpi rt show --dir BOOT`.
pub fn run(args: &[String]) -> Result<String, String> {
    let flag = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).map(String::as_str);
    let dir = Path::new(flag("--dir").ok_or("--dir BOOT_FOLDER is needed")?);
    match args.first().map(String::as_str) {
        Some("on") => {
            let total: u32 = flag("--cores").unwrap_or("4").parse().map_err(|_| "--cores must be a number")?;
            let cores: Result<Vec<u32>, _> = flag("--isolate").ok_or("--isolate N[,N...] is needed")?.split(',').map(|c| c.trim().parse::<u32>()).collect();
            let cores = cores.map_err(|_| "--isolate must be core numbers like 3 or 2,3")?;
            Ok(format!("cmdline.txt is now: {}\nTakes effect at the next start; `rpi rt off` undoes it.\n", switch(dir, total, Some(&cores))?))
        }
        Some("off") => Ok(format!("cmdline.txt is now: {}\n", switch(dir, 4, None)?)),
        Some("show") => {
            let t = std::fs::read_to_string(dir.join("cmdline.txt")).map_err(|e| e.to_string())?;
            Ok(format!("real-time core isolation: {}\n", if is_on(t.trim()) { "on" } else { "off" }))
        }
        _ => Err("usage: iyakki-usb rpi rt on|off|show --dir BOOT [--cores N --isolate CORES]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "console=tty1 console=ttyAMA10,115200 rootwait panic=10 cgroup_enable=memory cgroup_memory=1 iyakki.ssh=1";

    #[test]
    fn one_isolated_core_of_four_gives_the_documented_words() {
        assert_eq!(isolation_words(4, &[3]).unwrap(), "isolcpus=domain,managed_irq,3 nohz_full=3 rcu_nocbs=3 irqaffinity=0-2");
        assert_eq!(isolation_words(4, &[2, 3]).unwrap(), "isolcpus=domain,managed_irq,2-3 nohz_full=2-3 rcu_nocbs=2-3 irqaffinity=0-1");
        assert_eq!(isolation_words(8, &[5, 6, 7]).unwrap(), "isolcpus=domain,managed_irq,5-7 nohz_full=5-7 rcu_nocbs=5-7 irqaffinity=0-4");
        assert_eq!(isolation_words(8, &[7, 1]).unwrap(), "isolcpus=domain,managed_irq,1,7 nohz_full=1,7 rcu_nocbs=1,7 irqaffinity=0,2-6", "unsorted input, gaps");
    }

    #[test]
    fn unsafe_choices_are_refused_with_a_reason() {
        for (total, cores, why) in [(1u32, vec![0u32], "two cores"), (4, vec![], "no core"), (4, vec![4], "does not exist"), (4, vec![0], "core 0"), (4, vec![3, 3], "twice"), (4, vec![1, 2, 3, 0], "core 0"), (2, vec![1, 1], "twice")] {
            let e = isolation_words(total, &cores).unwrap_err();
            assert!(e.contains(why), "{total} {cores:?}: {e}");
        }
        assert!(isolation_words(2, &[1]).is_ok(), "one core of two is fine: core 0 stays");
    }

    #[test]
    fn on_adds_the_words_at_the_end_and_off_removes_only_them() {
        let on = with_isolation(BASE, 4, &[3]).unwrap();
        assert_eq!(on, format!("{BASE} isolcpus=domain,managed_irq,3 nohz_full=3 rcu_nocbs=3 irqaffinity=0-2"));
        assert!(is_on(&on) && !is_on(BASE));
        assert_eq!(without_isolation(&on), BASE, "off gives the original line back, word for word");
        assert_eq!(with_isolation(&on, 4, &[2, 3]).unwrap().matches("isolcpus=").count(), 1, "turning on twice replaces, never doubles");
        // a person's own irqaffinity or nohz_full word is also this file's key: it is replaced, which is the documented behaviour
        assert_eq!(without_isolation("a=1 irqaffinity=0 b=2"), "a=1 b=2");
        assert_eq!(with_isolation("", 4, &[3]).unwrap_err(), "cmdline.txt is empty: not changed");
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("iyakki-rt-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_switch_rewrites_one_line_keeps_the_original_and_goes_back() {
        let d = scratch("switch");
        std::fs::write(d.join("cmdline.txt"), format!("{BASE}\n")).unwrap();
        let on = switch(&d, 4, Some(&[3])).unwrap();
        assert!(on.contains("isolcpus=domain,managed_irq,3"));
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt")).unwrap(), format!("{on}\n"));
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt.before-rt")).unwrap(), format!("{BASE}\n"), "the replaced line is kept");
        // a second ON keeps the FIRST backup (the one without the words), it does not overwrite it with the isolated line
        switch(&d, 4, Some(&[2, 3])).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt.before-rt")).unwrap(), format!("{BASE}\n"));
        let off = switch(&d, 4, None).unwrap();
        assert_eq!(off, BASE);
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt")).unwrap(), format!("{BASE}\n"));
        assert!(!d.join("cmdline.txt.part").exists(), "no temporary file is left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bad_file_or_choice_changes_nothing() {
        let d = scratch("bad");
        assert!(switch(&d, 4, Some(&[3])).is_err(), "no cmdline.txt");
        std::fs::write(d.join("cmdline.txt"), "a b\nc d\n").unwrap();
        assert!(switch(&d, 4, Some(&[3])).unwrap_err().contains("exactly one line"));
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt")).unwrap(), "a b\nc d\n");
        std::fs::write(d.join("cmdline.txt"), format!("{BASE}\n")).unwrap();
        assert!(switch(&d, 4, Some(&[0])).is_err());
        assert_eq!(std::fs::read_to_string(d.join("cmdline.txt")).unwrap(), format!("{BASE}\n"), "a refused choice leaves the file");
        assert!(!d.join("cmdline.txt.before-rt").exists(), "and writes no backup");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_command_line_front_end() {
        let d = scratch("cli");
        std::fs::write(d.join("cmdline.txt"), format!("{BASE}\n")).unwrap();
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let dir = d.to_str().unwrap();
        assert!(run(&a(&["show", "--dir", dir])).unwrap().contains("off"));
        assert!(run(&a(&["on", "--dir", dir, "--isolate", "3"])).unwrap().contains("next start"));
        assert!(run(&a(&["show", "--dir", dir])).unwrap().contains("on"));
        assert!(run(&a(&["on", "--dir", dir, "--isolate", "x"])).is_err());
        assert!(run(&a(&["off", "--dir", dir])).is_ok());
        assert!(run(&a(&["show", "--dir", dir])).unwrap().contains("off"));
        assert!(run(&a(&["sideways"])).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
