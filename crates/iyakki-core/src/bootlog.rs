//! A copy of the kernel log on the data volume during a lean boot (docs/BOOT-SPEED.md), so a start that ends in a blank screen can be read
//! afterwards by plugging the stick into another computer: `iyakki/boot-lean.log` on the data volume (`/var/lib/iyakki/boot-lean.log`).
//! The first stage writes its own log to `boot/stage1.log` on the boot volume; this one starts where that one ends.
//! The file is rewritten every few seconds for the first two minutes (the whole log so far, at most 256 KB, newest kept), so it shows how far
//! IYAKKI got even when it never reaches the sign-in screen. Failures are silent: a log must never stop the boot.

#[cfg(target_os = "linux")]
use std::io::Read;
use std::path::PathBuf;

/// Largest copy kept.
pub const MAX_BYTES: usize = 256 * 1024;

/// One `/dev/kmsg` record (`pri,seq,usec,flags;text`) as `[ s.uuuuuu] text`; continuation lines are dropped.
pub fn format_record(rec: &str) -> Option<String> {
    let first = rec.lines().next()?;
    let (head, text) = first.split_once(';')?;
    let usec: u64 = head.split(',').nth(2)?.parse().ok()?;
    Some(format!("[{:>5}.{:06}] {}", usec / 1_000_000, usec % 1_000_000, text))
}

/// The newest `max` bytes of `text`, starting at a line.
pub fn keep_tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut cut = text.len() - max;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    match text[cut..].find('\n') {
        Some(i) => &text[cut + i + 1..],
        None => &text[cut..],
    }
}

/// The kernel log as text (non-blocking read of /dev/kmsg from its start).
#[cfg(target_os = "linux")]
pub fn read_kmsg() -> String {
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open("/dev/kmsg") else { return String::new() };
    let mut out = String::new();
    let mut buf = vec![0u8; 8192];
    while let Ok(n) = f.read(&mut buf) {
        if n == 0 {
            break;
        }
        if let Some(l) = format_record(&String::from_utf8_lossy(&buf[..n])) {
            out.push_str(&l);
            out.push('\n');
        }
    }
    out
}

#[cfg(not(target_os = "linux"))]
pub fn read_kmsg() -> String {
    String::new()
}

/// A kernel-log record for one of our own lines: `<6>` (info), one line, at most 900 bytes. Written to `/dev/kmsg` it lands in the same log as the
/// kernel's messages, so it is in `boot-lean.log` (this module), in `dmesg` and on the screen of a verbose start, in the right order.
pub fn kmsg_line(text: &str) -> String {
    let mut t: String = text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    let mut cut = t.len().min(900);
    while !t.is_char_boundary(cut) {
        cut -= 1;
    }
    t.truncate(cut);
    format!("<6>iyakki: {t}\n")
}

/// Put one line of ours into the kernel log. A log must never stop the boot: every failure is silent.
pub fn note(text: &str) {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open("/dev/kmsg") {
            let _ = f.write_all(kmsg_line(text).as_bytes());
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = text;
}

/// The module names of `/proc/modules`.
pub fn parse_modules(text: &str) -> std::collections::BTreeSet<String> {
    text.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

/// What changed between two module lists, as one line (`modules: +kvm -snd (12 loaded)`), or `None`. Past 40 changes the names are cut.
pub fn modules_diff(before: &std::collections::BTreeSet<String>, now: &std::collections::BTreeSet<String>) -> Option<String> {
    let mut parts: Vec<String> = now.difference(before).map(|m| format!("+{m}")).chain(before.difference(now).map(|m| format!("-{m}"))).collect();
    if parts.is_empty() {
        return None;
    }
    let total = parts.len();
    if total > 40 {
        parts.truncate(40);
        parts.push(format!("... {} more", total - 40));
    }
    Some(format!("modules: {} ({} loaded)", parts.join(" "), now.len()))
}

/// Say which modules came (and went) since the last look, so the log shows when `kvm`, `btrfs` or a graphics driver was loaded relative to the rest.
fn modules_note(seen: &mut std::collections::BTreeSet<String>) {
    if let Ok(t) = std::fs::read_to_string("/proc/modules") {
        let now = parse_modules(&t);
        if let Some(line) = modules_diff(seen, &now) {
            note(&line);
        }
        *seen = now;
    }
}

/// Most records kept in the saved folder, and most taken from the store in one start.
pub const MAX_SAVED_RECORDS: usize = 40;

/// Move what the firmware's pstore (`/sys/fs/pstore`) kept of an earlier start (the kernel's last messages when it panicked, or when a lockup or a
/// hung task was turned into a panic) onto the data volume, so a start that ended in a blank screen can be read afterwards. A record is taken out
/// of the store only after its copy was written (the firmware's variable store is small and must not fill). Returns the names saved.
pub fn save_pstore(src: &std::path::Path, dst: &std::path::Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(src) else { return Vec::new() };
    let mut saved = Vec::new();
    for e in rd.flatten().take(MAX_SAVED_RECORDS) {
        let from = e.path();
        if !from.is_file() {
            continue;
        }
        if std::fs::read_dir(dst).map(|d| d.count()).unwrap_or(0) >= MAX_SAVED_RECORDS {
            break;
        }
        let Ok(mut bytes) = std::fs::read(&from) else { continue };
        bytes.truncate(MAX_BYTES);
        if std::fs::create_dir_all(dst).is_err() {
            break;
        }
        let name: String = e.file_name().to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' }).collect();
        let mut to = dst.join(format!("{name}.txt"));
        let mut n = 2;
        while to.exists() {
            to = dst.join(format!("{name}.{n}.txt"));
            n += 1;
        }
        if std::fs::write(&to, &bytes).is_ok() && std::fs::remove_file(&from).is_ok() {
            saved.push(e.file_name().to_string_lossy().to_string());
        }
    }
    saved
}

fn write_copy(path: &std::path::Path) {
    use std::io::Write;
    let text = read_kmsg();
    let text = keep_tail(&text, MAX_BYTES);
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(path) {
        let _ = f.write_all(text.as_bytes());
        let _ = f.sync_all();
    }
}

/// Start the copy (lean boot only): now, then every 2 s for 12 s, then every 5 s up to two minutes; each round also notes the modules that came or went.
pub fn start(path: PathBuf) {
    let _ = std::thread::Builder::new().name("iyakki-bootlog".into()).spawn(move || {
        let mut seen = std::collections::BTreeSet::new();
        note("boot log: the core is running; this copy of the kernel log is rewritten every few seconds for two minutes");
        let saved = save_pstore(std::path::Path::new("/sys/fs/pstore"), &path.with_file_name("pstore-saved"));
        if !saved.is_empty() {
            note(&format!("pstore: {} record(s) of an earlier start saved in pstore-saved on the data volume: {}", saved.len(), saved.join(" ")));
        }
        modules_note(&mut seen);
        write_copy(&path);
        for i in 0..26u64 {
            std::thread::sleep(std::time::Duration::from_secs(if i < 6 { 2 } else { 5 }));
            modules_note(&mut seen);
            write_copy(&path);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_become_log_lines_and_the_copy_stays_bounded() {
        assert_eq!(format_record("6,12,1500000,-;usb 2-1: new SuperSpeed USB device\n SUBSYSTEM=usb\n").as_deref(), Some("[    1.500000] usb 2-1: new SuperSpeed USB device"));
        assert_eq!(format_record("nonsense"), None);
        let t = "aaaa\nbbbb\ncccc\n";
        assert_eq!(keep_tail(t, 100), t);
        assert_eq!(keep_tail(t, 8), "cccc\n");
        assert!(keep_tail(&t.repeat(1000), MAX_BYTES).len() <= MAX_BYTES);
    }

    #[test]
    fn a_note_is_one_kernel_log_line_and_the_module_changes_name_what_came_and_went() {
        assert_eq!(kmsg_line("build volume: mounted\nwith a second line"), "<6>iyakki: build volume: mounted with a second line\n");
        assert!(kmsg_line(&"x".repeat(5000)).len() <= 1000, "one record stays short");
        let a = parse_modules("btrfs 4190104 1 - Live 0x0\nsnd 12 3 snd_hda - Live 0x0\n");
        assert_eq!(a.iter().map(String::as_str).collect::<Vec<_>>(), ["btrfs", "snd"]);
        let b = parse_modules("btrfs 1 1 - Live 0x0\nkvm 1 0 - Live 0x0\nkvm_amd 1 0 - Live 0x0\namdgpu 1 0 - Live 0x0\n");
        assert_eq!(modules_diff(&a, &b).as_deref(), Some("modules: +amdgpu +kvm +kvm_amd -snd (4 loaded)"));
        assert_eq!(modules_diff(&b, &b), None, "no change, no line");
        let many: std::collections::BTreeSet<String> = (0..400).map(|i| format!("m{i:03}")).collect();
        let line = modules_diff(&std::collections::BTreeSet::new(), &many).unwrap();
        assert!(line.len() < 900 && line.contains("(400 loaded)"), "a long list is cut: {}", line.len());
    }

    #[test]
    fn what_pstore_kept_of_an_earlier_start_is_saved_once_and_taken_out_of_the_firmwares_store() {
        let d = std::env::temp_dir().join(format!("iyakki-pstore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (src, dst) = (d.join("pstore"), d.join("saved"));
        assert!(save_pstore(&src, &dst).is_empty(), "no pstore: nothing, and no folder made");
        assert!(!dst.exists());
        std::fs::create_dir_all(&src).unwrap();
        assert!(save_pstore(&src, &dst).is_empty() && !dst.exists(), "an empty pstore makes no folder either");
        std::fs::write(src.join("dmesg-efi-1700000000001"), "Kernel panic - not syncing: hung task\n").unwrap();
        std::fs::write(src.join("dmesg-efi-1700000000002"), vec![b'x'; MAX_BYTES + 100]).unwrap();
        std::fs::create_dir_all(src.join("a-folder")).unwrap();
        let mut saved = save_pstore(&src, &dst);
        saved.sort();
        assert_eq!(saved, ["dmesg-efi-1700000000001", "dmesg-efi-1700000000002"], "files only");
        assert!(std::fs::read_to_string(dst.join("dmesg-efi-1700000000001.txt")).unwrap().contains("hung task"));
        assert_eq!(std::fs::metadata(dst.join("dmesg-efi-1700000000002.txt")).unwrap().len() as usize, MAX_BYTES, "one record stays bounded");
        assert!(std::fs::read_dir(&src).unwrap().flatten().all(|e| e.path().is_dir()), "what was saved is taken out of the store");
        // a second start with a record of the same name never overwrites the first copy
        std::fs::write(src.join("dmesg-efi-1700000000001"), "second").unwrap();
        assert_eq!(save_pstore(&src, &dst), ["dmesg-efi-1700000000001"]);
        assert!(dst.join("dmesg-efi-1700000000001.txt").exists() && dst.join("dmesg-efi-1700000000001.2.txt").exists());
        // the saved folder stays small: past the limit nothing more is taken (and nothing is lost: it stays in the store)
        for i in 0..MAX_SAVED_RECORDS {
            std::fs::write(dst.join(format!("fill-{i}.txt")), "x").unwrap();
        }
        std::fs::write(src.join("dmesg-efi-late"), "late").unwrap();
        assert!(save_pstore(&src, &dst).is_empty() && src.join("dmesg-efi-late").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_lean_log_starts_only_when_the_first_stage_mounted_the_data_volume() {
        let src = include_str!("boot.rs");
        let body = src.split("pub fn mount_data_volume").nth(1).unwrap().split("let roots = iyakki_storage::Roots::real();").next().unwrap();
        assert!(body.contains("crate::bootlog::start("), "started in the lean branch");
        assert!(!src.split("let roots = iyakki_storage::Roots::real();").nth(1).unwrap().split("pub fn dir_is_mount_point").next().unwrap().contains("bootlog"), "not in the normal path");
    }
}
