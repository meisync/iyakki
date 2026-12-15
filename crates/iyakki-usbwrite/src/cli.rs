//! The `list` and `write` commands as functions over a [`Platform`] and injected input and output, so the typed
//! confirmation, the refusals, the unmount step and the messages are tested once and used on every system.

use crate::*;
use std::io::{BufRead, Write};

pub const USAGE: &str = "usage:\n  iyakki-usbwrite list\n  iyakki-usbwrite write IMAGE DISK [--allow-non-removable DISK DISK] [--progress-file PATH | --progress-fd N] [--quiet-progress]\n\nIMAGE is a raw .img or an .img.zst. DISK is a whole disk such as sdb or /dev/sdb (on a Mac: disk4; on Windows: 1 or PhysicalDrive1).\nWriting needs administrator rights (sudo, or an Administrator Command Prompt on Windows) and erases the disk. The tool never asks for a password.";

/// Everything the write command needs from outside.
pub struct Io<'a> {
    pub input: &'a mut dyn BufRead,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
    pub test_yes: bool,
    pub is_admin: bool,
}

pub fn list_command(p: &dyn Platform, out: &mut dyn Write) -> i32 {
    let all = list_disks(p);
    let mut any = false;
    for (d, r) in &all {
        if r.is_empty() {
            any = true;
            let parts = if d.partitions.is_empty() { "no partitions".to_string() } else { d.partitions.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ") };
            let _ = writeln!(out, "{}  {}  {}  ({parts})", d.node.display(), human(d.bytes), d.model);
        }
    }
    if !any {
        let _ = writeln!(out, "no removable USB disk that may be written was found");
    }
    for (d, r) in &all {
        for x in r {
            let _ = writeln!(out, "not offered: {} ({}): {x}", d.name, d.model);
        }
    }
    0
}

pub fn write_command(p: &dyn Platform, args: &[String], io: &mut Io) -> i32 {
    let mut pos = Vec::new();
    let mut ov = Override::default();
    let mut progress_to: Option<String> = None;
    let mut quiet = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--allow-non-removable" {
            let (Some(a), Some(b)) = (args.get(i + 1), args.get(i + 2)) else {
                let _ = writeln!(io.err, "--allow-non-removable needs the disk name typed twice\n{USAGE}");
                return 2;
            };
            ov.names = Some((p.normalise(a), p.normalise(b)));
            i += 3;
        } else if args[i] == "--progress-file" || args[i] == "--progress-fd" {
            let Some(v) = args.get(i + 1) else {
                let _ = writeln!(io.err, "{} needs a value\n{USAGE}", args[i]);
                return 2;
            };
            progress_to = Some(if args[i] == "--progress-fd" {
                match v.parse::<u32>() {
                    Ok(n) if n > 2 => format!("/dev/fd/{n}"),
                    _ => {
                        let _ = writeln!(io.err, "--progress-fd needs a descriptor number above 2\n{USAGE}");
                        return 2;
                    }
                }
            } else {
                v.clone()
            });
            i += 2;
        } else if args[i] == "--quiet-progress" {
            quiet = true;
            i += 1;
        } else {
            pos.push(args[i].clone());
            i += 1;
        }
    }
    let [image, disk] = pos.as_slice() else {
        let _ = writeln!(io.err, "{USAGE}");
        return 2;
    };
    let image = PathBuf::from(image);
    let _ = writeln!(io.out, "reading the image to measure it (size and SHA-256)");
    let info = match measure(&image) {
        Ok(i) => i,
        Err(e) => {
            let _ = writeln!(io.err, "{e}");
            return 1;
        }
    };
    let _ = writeln!(io.out, "image: {} ({}), SHA-256 {}", human(info.bytes), if info.compressed { "zstd, written decompressed" } else { "raw" }, info.sha256);
    let chosen = match choose(p, disk, info.bytes, &ov) {
        Ok(d) => d,
        Err(e) => {
            for l in e {
                let _ = writeln!(io.err, "{l}");
            }
            return 1;
        }
    };
    // the progress channel is opened before the question, so a bad path stops the run while nothing has happened to the disk
    let mut line_sink: Option<LineProgress<std::fs::File>> = None;
    if let Some(path) = &progress_to {
        match open_progress(path) {
            Ok(f) => line_sink = Some(LineProgress::new(f)),
            Err(e) => {
                let _ = writeln!(io.err, "cannot open the progress channel {path}: {e}; nothing was written");
                return 1;
            }
        }
    }
    // with a progress channel and --quiet-progress, install.sh draws the bar: the lines it replaces are not printed (the writer's own
    // 10 percent lines, the flush and read-back notes and the verified line; failures and the question are never hidden)
    let quiet = quiet && line_sink.is_some();
    if p.needs_admin() && !io.is_admin && !io.test_yes {
        let _ = writeln!(io.err, "Writing a disk needs administrator rights. {} The tool never asks for, types or stores a password.", p.admin_hint());
        return 1;
    }
    let mounted = p.mounted_volumes(&chosen);
    if !mounted.is_empty() {
        let _ = writeln!(io.out, "These volumes of {} are mounted and will be unmounted first: {}", chosen.name, mounted.join(", "));
    }
    if !confirm(io.input, io.out, &chosen, io.test_yes) {
        let _ = writeln!(io.err, "not confirmed; nothing was written");
        return 1;
    }
    if !mounted.is_empty() {
        if let Err(e) = p.unmount(&chosen) {
            let _ = writeln!(io.err, "could not unmount {}: {e}; nothing was written", chosen.name);
            return 1;
        }
        let _ = writeln!(io.out, "unmounted {}", chosen.name);
    }
    // Check again right before the write: a disk may have been mounted while the person read the question.
    let again = match choose(p, disk, info.bytes, &ov) {
        Ok(d) => d,
        Err(e) => {
            for l in e {
                let _ = writeln!(io.err, "{l}");
            }
            return 1;
        }
    };
    let out = &mut *io.out;
    let mut none = NoProgress;
    let sink: &mut dyn ProgressSink = match line_sink.as_mut() {
        Some(s) => s,
        None => &mut none,
    };
    match run_write_progress(&image, &again, &info, &|f| p.flush_device(f), &mut |l| {
        if !(quiet && is_bar_line(&l)) {
            let _ = writeln!(out, "{l}");
        }
    }, sink) {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(io.err, "FAILED: {e}\nthe disk must not be used; write it again");
            1
        }
    }
}

/// The human lines that the bar of install.sh replaces.
fn is_bar_line(l: &str) -> bool {
    ["written ", "read back ", "flushing the last data", "write finished and flushed", "verified:"].iter().any(|p| l.starts_with(p))
}

/// A FIFO or file named by the caller (`--progress-file`), or a descriptor opened by the caller (`--progress-fd`, as /dev/fd/N; sudo closes
/// other descriptors, so install.sh uses the file form). Opened for appending; created only when it does not exist (a FIFO never needs it).
fn open_progress(path: &str) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).append(true);
    match o.open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.starts_with("/dev/fd/") => o.create(true).open(path),
        r => r,
    }
}
