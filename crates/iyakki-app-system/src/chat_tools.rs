//! The chat tools of SYSTEM (row F-SDK-982): a free read for each page and one asking tool for each way the screen stops something (a process, a run, every run).
//! The core asks the person before an asking tool runs, so the Material question the screen shows is not shown again; the tool then does what the dialog's
//! confirm does (`run_confirmed`): the audit line, the port's call and the port's refusal in words.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::system::{human_bytes, human_duration};
use iyakki_ui_sdk::toolargs::Args;

use super::{Confirm, Page, Sort, SystemApp};

/// The most processes a read tool lists.
const MOST: usize = 25;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let pid = "{\"type\":\"object\",\"properties\":{\"pid\":{\"type\":\"integer\"},\"hard\":{\"type\":\"boolean\"}},\"required\":[\"pid\"]}";
    vec![
        ToolSpec::new("system_status", "Say how the machine is doing: processor, memory, load, uptime, heat, disks, network, host and the dev cluster", none, false),
        ToolSpec::new("system_processes", "List the busiest processes (administrators; sort is cpu, memory, pid or name; by_service=true groups them by service, one line per pod of the dev cluster; at most 25 lines)", "{\"type\":\"object\",\"properties\":{\"sort\":{\"type\":\"string\"},\"by_service\":{\"type\":\"boolean\"}}}", false),
        ToolSpec::new("system_runs", "List the assistant runs going on now (id, person, steps, what each waits for)", none, false),
        ToolSpec::new("system_mine", "List the programs started for the person (pid, name, what, network use)", none, false),
        ToolSpec::new("system_hardware", "List what the kernel found (administrators)", none, false),
        ToolSpec::new("system_pod_busy", "Read what a pod of the dev cluster is busy with: its recent log and usage (administrators; namespace and pod; the answer opens in the SYSTEM window)", "{\"type\":\"object\",\"properties\":{\"namespace\":{\"type\":\"string\"},\"pod\":{\"type\":\"string\"}},\"required\":[\"namespace\",\"pod\"]}", true),
        ToolSpec::new("system_cluster_log", "Read the end of the dev cluster's service log (administrators; at most 400 lines; the log may hold private data, so the person is asked)", none, true),
        ToolSpec::new("system_stop_process", "Ask a process to stop, or kill it with hard=true (pid; administrators any process, a person their own; process 1 and the shell are refused)", pid, true),
        ToolSpec::new("system_stop_run", "Stop one assistant run (id of the run)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("system_stop_all_runs", "Stop every assistant run that is going on", none, true),
    ]
}

impl SystemApp {
    /// The words the screen said after the action, as the answer of a tool; a refusal is the `Err`.
    fn said(&self, otherwise: &str) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok(otherwise.to_string()),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's dialog uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        self.status = None;
        self.refresh();
        match tool {
            "system_status" => {
                let s = &self.snap;
                let mut out = vec![
                    format!("{}: {}", s.host_name, s.about),
                    format!("Processor {:.0}% of {} cores; load {:.2} {:.2} {:.2}; up {}", s.cpu_now, s.cpus, s.load.0, s.load.1, s.load.2, human_duration(s.uptime_s)),
                    format!("Memory {} of {}; swap {} of {}", human_bytes(s.mem_used), human_bytes(s.mem_total), human_bytes(s.swap_used), human_bytes(s.swap_total)),
                ];
                if let Some(t) = s.temp {
                    out.push(format!("Heat {t:.0} degrees"));
                }
                for d in &s.disks {
                    out.push(format!("{}: {} free of {}", d.label, human_bytes(d.free), human_bytes(d.total)));
                }
                out.push(format!("Network in {}/s, out {}/s", human_bytes(s.net.0 as u64), human_bytes(s.net.1 as u64)));
                out.extend(s.gpu.iter().cloned());
                if !s.cluster.line.is_empty() {
                    out.push(s.cluster.line.clone());
                }
                Ok(out.join("\n"))
            }
            "system_processes" => {
                if !self.snap.admin {
                    return Err("Only an administrator sees every process; the programs of the person are in system_mine.".into());
                }
                self.sort = match args.str("sort").unwrap_or("cpu").to_lowercase().as_str() {
                    "cpu" => Sort::Cpu,
                    "memory" => Sort::Memory,
                    "pid" => Sort::Pid,
                    "name" => Sort::Name,
                    _ => return Err("The sort is cpu, memory, pid or name.".into()),
                };
                if args.bool("by_service").unwrap_or(false) {
                    let g = self.groups();
                    return Ok(g.iter().take(MOST).map(|g| format!("{}: {} process{} · {:.0}% · {}", g.name, g.count, if g.count == 1 { "" } else { "es" }, g.cpu, human_bytes(g.rss))).collect::<Vec<_>>().join("\n"));
                }
                let all = self.sorted();
                let more = all.len().saturating_sub(MOST);
                let mut lines: Vec<String> = all
                    .iter()
                    .take(MOST)
                    .map(|p| format!("{} {}: {:.0}% · {}{}{}", p.pid, p.name, p.cpu, human_bytes(p.rss), if p.service.is_empty() { String::new() } else { format!(" · {}", p.service) }, if p.protected.is_empty() { String::new() } else { format!(" · cannot be stopped: {}", p.protected) }))
                    .collect();
                if more > 0 {
                    lines.push(format!("and {more} more (sort or stop by pid to reach them)"));
                }
                Ok(lines.join("\n"))
            }
            "system_runs" => {
                if self.snap.runs.is_empty() {
                    return Ok("No run is going on.".into());
                }
                Ok(self.snap.runs.iter().map(|r| format!("{}: {} · {} steps{} · {} · {}", r.id, r.user, r.steps, if r.pending > 0 { format!(", {} waiting", r.pending) } else { String::new() }, r.prompt, r.last)).collect::<Vec<_>>().join("\n"))
            }
            "system_mine" => {
                if self.snap.mine.is_empty() {
                    return Ok("No program was started for you.".into());
                }
                Ok(self
                    .snap
                    .mine
                    .iter()
                    .map(|p| format!("{} {}: {}{}{}", p.pid, p.name, p.what, if p.net.is_empty() { String::new() } else { format!(" · {}", p.net) }, if p.protected.is_empty() { String::new() } else { format!(" · cannot be stopped: {}", p.protected) }))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "system_hardware" => {
                if !self.snap.admin {
                    return Err("Only an administrator sees the hardware page.".into());
                }
                self.goto(Page::Hardware);
                if self.snap.hardware.is_empty() {
                    return Ok("The kernel listed nothing.".into());
                }
                Ok(self.snap.hardware.join("\n"))
            }
            "system_pod_busy" => {
                if !self.snap.admin {
                    return Err("Only an administrator reads what a pod is busy with.".into());
                }
                let (ns, pod) = (args.str("namespace").unwrap_or("").to_string(), args.str("pod").unwrap_or("").to_string());
                if ns.is_empty() || pod.is_empty() {
                    return Err("Give the namespace and the pod.".into());
                }
                if !self.snap.procs.iter().any(|p| p.service == format!("{ns}/{pod}")) {
                    return Err("That pod has no process on this machine.".into());
                }
                self.port.audit("system.pod_busy", &format!("{ns}/{pod}"));
                self.port.ask_pod_busy(&ns, &pod)?;
                match self.port.take_pod_busy() {
                    Some((name, text)) => {
                        self.open_window(&format!("What {name} is busy with"), &text);
                        Ok(text)
                    }
                    None => Ok(format!("Reading what {pod} is busy with; the answer opens in the SYSTEM window.")),
                }
            }
            "system_cluster_log" => {
                if !self.snap.admin || !self.snap.cluster.installed {
                    return Err("The dev cluster's log is for administrators, and only when a dev cluster is installed.".into());
                }
                self.port.audit("devcluster.logs", "");
                let t = self.port.cluster_log(crate::LOG_LINES)?;
                self.open_window("The dev cluster's log", &t);
                Ok(if t.trim().is_empty() { "The log is empty.".to_string() } else { t })
            }
            "system_stop_process" => {
                let pid = args.uint("pid").ok_or("Give the pid of the process.")? as u32;
                let hard = args.bool("hard").unwrap_or(false);
                let found = self.snap.procs.iter().find(|p| p.pid == pid).map(|p| (p.name.clone(), p.protected.clone(), false)).filter(|_| self.snap.admin);
                let found = found.or_else(|| self.snap.mine.iter().find(|p| p.pid == pid).map(|p| (p.name.clone(), p.protected.clone(), true)));
                let (name, why, mine) = found.ok_or("There is no such process among the ones you may stop.")?;
                if !why.is_empty() {
                    return Err(format!("Process {pid} cannot be stopped: {why}."));
                }
                self.confirm = Some(Confirm::Signal { pid, name, hard, mine });
                self.run_confirmed();
                self.said("Done.")
            }
            "system_stop_run" => {
                let id = args.str("id").unwrap_or("").to_string();
                let at = self.snap.runs.iter().position(|r| r.id == id).ok_or("There is no run with that id.")?;
                self.sel[2] = at;
                self.stop_selected_run();
                self.said("Done.")
            }
            "system_stop_all_runs" => {
                if self.snap.runs.is_empty() {
                    return Err("No run is going on.".into());
                }
                self.confirm = Some(Confirm::StopAll);
                self.run_confirmed();
                self.said("Done.")
            }
            _ => Err(format!("SYSTEM has no tool named {tool}.")),
        }
    }
}
