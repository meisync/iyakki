//! `iyakki top`: the figures of the SYSTEM tile as text, once, for a terminal or a script. Below the shell and the apps, so the core program prints it
//! without linking either (F-SDK-1350); the SYSTEM tile re-exports it.

use std::time::Duration;

use iyakki_core_api::sysinfo::{self, SysRoots};
use iyakki_core_api::HostFacts;

/// `iyakki top`: the same figures as text, once, for a terminal or a script.
pub fn text_report(host: &dyn HostFacts, roots: &SysRoots, top: usize) -> String {
    let m = host.memory_of(roots);
    let (l1, l5, l15) = host.load_average(roots);
    let first = (host.cpu_times(roots), host.processes(roots));
    std::thread::sleep(Duration::from_millis(500));
    let second = (host.cpu_times(roots), host.processes(roots));
    let cpu = sysinfo::cpu_percent(first.0, second.0);
    let per = sysinfo::proc_cpu(&first.1, &second.1, 0.5);
    let mut out = format!("up {} · load {l1:.2} {l5:.2} {l15:.2} · processor {cpu:.0}% of {} · memory {} of {} used\n", sysinfo::human_duration(host.uptime_of(roots)), host.cpu_count(roots), sysinfo::human_bytes(m.used()), sysinfo::human_bytes(m.total));
    out.push_str(&format!("{:>7} {:<10} {:>5} {:>9}  {}\n", "PID", "USER", "CPU%", "MEMORY", "PROCESS"));
    let mut procs = second.1;
    procs.sort_by(|a, b| per.get(&b.pid).copied().unwrap_or(0.0).partial_cmp(&per.get(&a.pid).copied().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss)));
    for p in procs.iter().take(top) {
        let name = if p.cmd.is_empty() { format!("[{}]", p.name) } else { p.cmd.chars().take(80).collect() };
        out.push_str(&format!("{:>7} {:<10} {:>5.0} {:>9}  {}\n", p.pid, p.user.chars().take(10).collect::<String>(), per.get(&p.pid).copied().unwrap_or(0.0), sysinfo::human_bytes(p.rss), name));
    }
    out
}
