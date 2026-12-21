//! "How is the machine doing against its performance budgets?" (F-PERF-03). The chat tool `performance_report` gives the same figures as
//! `dist/release/measure-runtime.sh` (which measures them in QEMU) and judges each against `dist/release/runtime-budgets.json`; a test keeps this table equal to
//! that file. Like `busy`, it reads only the snapshot the core gave and the event statistics the UI host keeps (`iyakki_ui_sdk::host`); it reads nothing of the machine.
//! A figure this machine cannot give is `unmeasured`, never `ok`. To remove: this file, its `mod` line, the tool in `chat_tools.rs` and the rows F-PERF-03.

use iyakki_ui_sdk::host::EventStat;
use iyakki_ui_sdk::system::Snapshot;

/// One ceiling. `max` is `None` until it was measured (then the figure is shown with "no budget").
#[derive(Clone, Debug)]
pub struct Budget {
    pub id: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub max: Option<f64>,
}

/// The budgets of `dist/release/runtime-budgets.json`, same order, same ids and ceilings (a test compares them).
pub const BUDGETS: [Budget; 11] = [
    Budget { id: "boot_to_sign_in_s", label: "kernel clock at the first picture of the sign-in screen", unit: "s", max: Some(9.0) },
    Budget { id: "pid1_idle_cpu_pct", label: "process 1 (the core) at idle, percent of one core", unit: "%", max: Some(6.0) },
    Budget { id: "pid1_top_thread_cpu_pct", label: "busiest thread of process 1 at idle, percent of one core", unit: "%", max: Some(3.5) },
    Budget { id: "ui_idle_cpu_pct", label: "the UI program at idle, percent of one core", unit: "%", max: Some(5.0) },
    Budget { id: "idle_write_kib_s_total", label: "bytes written to the disks at idle", unit: "KiB/s", max: Some(150.0) },
    Budget { id: "idle_write_kib_s_top_process", label: "busiest disk writer at idle", unit: "KiB/s", max: Some(40.0) },
    Budget { id: "idle_ram_mib", label: "memory in use at idle", unit: "MiB", max: Some(2200.0) },
    Budget { id: "app_open_ms_max", label: "slowest of five apps from the click to the first state that shows it", unit: "ms", max: Some(600.0) },
    Budget { id: "ui_cpu_pointer_pct", label: "the UI program while the pointer moves over three open apps", unit: "%", max: Some(45.0) },
    Budget { id: "ui_event_max_ms", label: "longest event or heartbeat of the UI while the pointer moves", unit: "ms", max: Some(50.0) },
    Budget { id: "ui_event_p95_ms", label: "p95 of the UI's events while the pointer moves", unit: "ms", max: None },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ok,
    Over,
    NoBudget,
    Unmeasured,
}

#[derive(Clone, Debug)]
pub struct Reading {
    pub id: &'static str,
    pub value: Option<f64>,
    pub state: State,
    /// Why there is no value, or the budget and what it was measured on.
    pub note: String,
}

const ONLY_QEMU: &str = "only measured by the QEMU run (dist/release/measure-runtime.sh)";

/// The figure of one budget that this machine can give from the snapshot and the UI's event statistics, or why it cannot.
fn value_of(id: &str, snap: &Snapshot, events: &[EventStat]) -> Result<f64, String> {
    let kib = |b: f64| b / 1024.0;
    match id {
        "pid1_idle_cpu_pct" => snap.procs.iter().find(|p| p.pid == 1).map(|p| p.cpu as f64).ok_or_else(|| "process 1 is not in the list (administrators only)".into()),
        "pid1_top_thread_cpu_pct" => snap.threads.first().map(|t| t.cpu as f64).ok_or_else(|| "no thread figures yet".into()),
        "ui_idle_cpu_pct" => snap.procs.iter().filter(|p| p.name.starts_with("iyakki-ui")).map(|p| p.cpu as f64).reduce(f64::max).ok_or_else(|| "the UI is not a program of its own here".into()),
        "idle_write_kib_s_total" => Ok(kib(snap.disk_io.1)),
        "idle_write_kib_s_top_process" => Ok(kib(snap.procs.iter().map(|p| p.io_write).fold(0.0, f64::max))),
        "idle_ram_mib" => Ok(snap.mem_used as f64 / (1024.0 * 1024.0)),
        "ui_event_max_ms" => events.iter().filter(|e| !e.tick).map(|e| e.max_ms as f64).reduce(f64::max).ok_or_else(|| "the UI has counted no event yet".into()),
        "ui_event_p95_ms" => events.iter().filter(|e| !e.tick).map(|e| e.p95_ms as f64).reduce(f64::max).ok_or_else(|| "the UI has counted no event yet".into()),
        _ => Err(ONLY_QEMU.into()),
    }
}

/// A verdict for each budget. A budget whose figure is not available is `Unmeasured`, never `Ok`.
pub fn readings(budgets: &[Budget], snap: &Snapshot, events: &[EventStat]) -> Vec<Reading> {
    budgets
        .iter()
        .map(|b| match value_of(b.id, snap, events) {
            Err(why) => Reading { id: b.id, value: None, state: State::Unmeasured, note: why },
            Ok(v) => match b.max {
                None => Reading { id: b.id, value: Some(v), state: State::NoBudget, note: "no budget yet".into() },
                Some(m) if v > m => Reading { id: b.id, value: Some(v), state: State::Over, note: format!("over the budget of {m} {}", b.unit) },
                Some(m) => Reading { id: b.id, value: Some(v), state: State::Ok, note: format!("budget {m} {}", b.unit) },
            },
        })
        .collect()
}

/// The report as words: one line for each budget, then the busiest thread of process 1 and a reminder that the budgets are for an idle machine.
pub fn report_text(budgets: &[Budget], snap: &Snapshot, events: &[EventStat]) -> String {
    let mut out = vec!["Performance against the runtime budgets (the idle budgets mean something only on a machine nobody is using):".to_string()];
    for (r, b) in readings(budgets, snap, events).iter().zip(budgets) {
        let word = match r.state {
            State::Ok => "ok",
            State::Over => "over",
            State::NoBudget => "no budget",
            State::Unmeasured => "unmeasured",
        };
        let v = r.value.map_or("-".to_string(), |v| format!("{v:.1} {}", b.unit));
        out.push(format!("{word:<10} {:<30} {v} ({}; {})", r.id, b.label, r.note));
    }
    if let Some(t) = snap.threads.first() {
        out.push(format!("The busiest thread of process 1 is {} at {:.0}% of one core.", t.name, t.cpu));
    }
    out.join("\n")
}

/// The report with the shipped budgets and the event statistics this program has counted.
pub fn report(snap: &Snapshot) -> String {
    report_text(&BUDGETS, snap, &iyakki_ui_sdk::host::all_event_stats())
}
