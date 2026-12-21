//! "What is using memory, the disk, the processor, and is that normal?" One function for the chat tools (`system_top`, `system_busy_why`) and for the
//! button "What is it busy with" on a line that is not a pod, so the screen and the assistant always say the same. It reads only the snapshot the core
//! gave (the core read /proc; this program reads nothing of the machine).

use iyakki_ui_sdk::system::{human_bytes, ProcLine, Snapshot};

/// A process using this much of one processor, or this many bytes a second written, is not what an idle machine does.
const BUSY_CPU: f32 = 25.0;
const BUSY_CORE_CPU: f32 = 20.0;
const BUSY_WRITE: f64 = 100_000.0;
/// Memory above this share of the machine is worth a word.
const BIG_MEM_SHARE: f64 = 0.25;

/// What `system_top` can order by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Cpu,
    Memory,
    Write,
    Read,
}

impl By {
    pub fn parse(s: &str) -> Option<By> {
        Some(match s.to_lowercase().as_str() {
            "cpu" | "processor" => By::Cpu,
            "memory" | "mem" | "ram" => By::Memory,
            "write" | "writes" | "disk" | "disk_write" => By::Write,
            "read" | "reads" | "disk_read" => By::Read,
            _ => return None,
        })
    }
}

fn who(p: &ProcLine) -> String {
    let mut s = p.user.clone();
    if !p.service.is_empty() {
        s = format!("{s} · {}", p.service);
    }
    s
}

fn line(p: &ProcLine, by: By) -> String {
    let what = match by {
        By::Cpu => format!("{:.0}% of one core", p.cpu),
        By::Memory => human_bytes(p.rss),
        By::Write => format!("writing {}/s · reading {}/s", human_bytes(p.io_write as u64), human_bytes(p.io_read as u64)),
        By::Read => format!("reading {}/s · writing {}/s", human_bytes(p.io_read as u64), human_bytes(p.io_write as u64)),
    };
    let more = if by == By::Memory { String::new() } else { format!(" · {}", human_bytes(p.rss)) };
    format!("{} {}: {what}{more} · {}", p.pid, p.name, who(p))
}

/// The top `n` processes (at most 25) by the chosen figure; processes with nothing to show for a disk figure are left out.
pub fn top(snap: &Snapshot, by: By, n: usize) -> String {
    let mut v: Vec<&ProcLine> = snap.procs.iter().collect();
    match by {
        By::Cpu => v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss))),
        By::Memory => v.sort_by(|a, b| b.rss.cmp(&a.rss)),
        By::Write => {
            v.retain(|p| p.io_write > 0.0);
            v.sort_by(|a, b| b.io_write.partial_cmp(&a.io_write).unwrap_or(std::cmp::Ordering::Equal))
        }
        By::Read => {
            v.retain(|p| p.io_read > 0.0);
            v.sort_by(|a, b| b.io_read.partial_cmp(&a.io_read).unwrap_or(std::cmp::Ordering::Equal))
        }
    }
    if v.is_empty() {
        return match by {
            By::Write => "No process is writing to a disk in the last seconds.".into(),
            By::Read => "No process is reading from a disk in the last seconds.".into(),
            _ => "No process was listed.".into(),
        };
    }
    v.iter().take(n.clamp(1, 25)).map(|p| line(p, by)).collect::<Vec<_>>().join("\n")
}

/// One word for a process on an idle machine: what it does and whether that is normal.
fn verdict(p: &ProcLine, snap: &Snapshot) -> String {
    let mut odd: Vec<String> = Vec::new();
    if p.pid == 1 && p.cpu >= BUSY_CORE_CPU {
        let t = snap.threads.first().map(|t| format!(" (busiest thread: {} {:.0}%)", t.name, t.cpu)).unwrap_or_default();
        odd.push(format!("the system itself uses {:.0}% of a core{t}", p.cpu));
    } else if p.pid != 1 && p.cpu >= BUSY_CPU {
        odd.push(format!("{:.0}% of a core", p.cpu));
    }
    if p.io_write >= BUSY_WRITE {
        odd.push(format!("writing {}/s", human_bytes(p.io_write as u64)));
    }
    if snap.mem_total > 0 && p.rss as f64 >= snap.mem_total as f64 * BIG_MEM_SHARE {
        odd.push(format!("holds {} of memory", human_bytes(p.rss)));
    }
    if odd.is_empty() {
        "expected for an idle machine".into()
    } else {
        format!("unexpected for an idle machine: {}", odd.join(", "))
    }
}

/// The answer to "what is it busy with": the top processors, writers and memory users with a verdict each, and the threads of process 1.
pub fn busy_why(snap: &Snapshot) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    let mut pick = |by: By, n: usize, out: &mut Vec<String>, head: &str| {
        let mut v: Vec<&ProcLine> = snap.procs.iter().collect();
        match by {
            By::Cpu => v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
            By::Write => {
                v.retain(|p| p.io_write > 0.0);
                v.sort_by(|a, b| b.io_write.partial_cmp(&a.io_write).unwrap_or(std::cmp::Ordering::Equal))
            }
            _ => v.sort_by(|a, b| b.rss.cmp(&a.rss)),
        }
        out.push(head.to_string());
        for p in v.into_iter().take(n) {
            if !seen.contains(&p.pid) {
                seen.push(p.pid);
            }
            out.push(format!("{} · {}", line(p, by), verdict(p, snap)));
        }
    };
    pick(By::Cpu, 3, &mut out, "Using the processor:");
    pick(By::Write, 3, &mut out, "Writing to a disk:");
    pick(By::Memory, 3, &mut out, "Holding memory:");
    if !snap.threads.is_empty() {
        out.push(String::new());
        out.push(format!("Threads of process 1 (the core): {}", snap.threads.iter().take(6).map(|t| format!("{} {:.0}%", t.name, t.cpu)).collect::<Vec<_>>().join(", ")));
    }
    out.join("\n")
}
