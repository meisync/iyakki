//! SYSTEM on the UI SDK, the shell's side: the app's `SystemPort` over the same readers the usual SYSTEM screen uses (`system_port.rs`: the core's host facts, the
//! memory, hardware, audio and cluster facets, the agent runs, the programs started for the person, the audit log). The app is the crate `iyakki-app-system`;
//! the tile that carries it is `sdk_apps::SystemTile`, the person's choice under the id `system` (`display_sdk_apps_set` with app `system`); the usual screen
//! (`system.rs` over `iyakki-tile-system`) stays the default.
//!
//! The older tile's state machine does the reading and the rates (the processor percentage from two samples, the network and disk rates, the pod table of the
//! dev cluster, the cluster's health read in the background): this port runs it as it is and hands the app the plain figures of one [`Snapshot`], so the two
//! screens can never disagree about a number.

use iyakki_sysinfo_model::{self as sysinfo, SysRoots};
use iyakki_tile_system::port::SystemPort as TilePort;
use iyakki_ui_sdk::system::{DiskLine, MineLine, ProcLine, Snapshot, SystemPort};

use super::system_port::CxPort;
use super::AppCx;

pub struct CoreSystemPort {
    cx: AppCx,
    tile: iyakki_tile_system::SystemApp,
    roots: SysRoots,
    data_dir: std::path::PathBuf,
    /// "What is this pod busy with" is read on its own thread into this cache (apart from the older tile's, which would take the answer for its own log window).
    busy: iyakki_sysinfo_model::sysprocs::PodCache,
}

impl CoreSystemPort {
    pub fn new(cx: &AppCx) -> CoreSystemPort {
        CoreSystemPort::with_roots(cx, SysRoots::real(), "/var/lib/iyakki".into())
    }

    /// The same port over a made-up `/proc` and data folder (a test).
    pub fn with_roots(cx: &AppCx, roots: SysRoots, data_dir: std::path::PathBuf) -> CoreSystemPort {
        CoreSystemPort { cx: cx.clone(), tile: iyakki_tile_system::SystemApp::with_roots(roots.clone(), data_dir.clone()), roots, data_dir, busy: iyakki_sysinfo_model::sysprocs::PodCache::new() }
    }
}

fn mine_line(o: &iyakki_tile_system::OwnedProc) -> MineLine {
    let n = &o.net;
    let mut net = Vec::new();
    if n.connections > 0 {
        net.push(format!("{} connection{}", n.connections, if n.connections == 1 { "" } else { "s" }));
    }
    if n.listening > 0 {
        net.push(format!("{} listening", n.listening));
    }
    if n.udp > 0 {
        net.push(format!("{} UDP", n.udp));
    }
    MineLine { pid: o.proc.pid, name: o.proc.name.clone(), owner: o.owner.clone(), what: o.what.clone(), net: net.join(", "), protected: sysinfo::protected(o.proc.pid).unwrap_or("").to_string() }
}

impl SystemPort for CoreSystemPort {
    fn snapshot(&mut self) -> Snapshot {
        let port = CxPort(&self.cx);
        self.tile.refresh_with(&port);
        let admin = port.is_admin();
        let host = port.host();
        let mem = host.memory_of(&self.roots);
        let procs = match (&self.tile.cur, admin) {
            (Some(c), true) => c
                .procs
                .iter()
                .map(|p| ProcLine {
                    pid: p.pid,
                    user: p.user.clone(),
                    name: p.name.clone(),
                    cpu: self.tile.proc_cpu.get(&p.pid).copied().unwrap_or(0.0),
                    rss: p.rss,
                    service: self.tile.rows.get(&p.pid).and_then(|r| r.label.as_ref()).map(|l| format!("{}/{}", l.ns, l.pod)).unwrap_or_else(|| sysinfo::sysprocs::fallback_service(p)),
                    protected: sysinfo::protected(p.pid).unwrap_or("").to_string(),
                    // the disk rates are read by the core's own port (webservice/tilesystem.rs); this in-process port has no reader for them yet
                    io_read: 0.0,
                    io_write: 0.0,
                })
                .collect(),
            _ => Vec::new(),
        };
        let disks = [("Data disk", self.data_dir.to_string_lossy().into_owned()), ("System disk", "/".to_string())]
            .into_iter()
            .filter_map(|(label, path)| port.disk_space(&path).ok().map(|(free, total)| DiskLine { label: label.into(), free, total }))
            .collect();
        Snapshot {
            admin,
            cpu_now: self.tile.history.last().copied().unwrap_or(0.0),
            cpus: host.cpu_count(&self.roots),
            history: self.tile.history.clone(),
            mem_total: mem.total,
            mem_used: mem.used(),
            swap_total: mem.swap_total,
            swap_used: mem.swap_total.saturating_sub(mem.swap_free),
            zram: self.tile.zram_line.clone(),
            load: host.load_average(&self.roots),
            uptime_s: host.uptime_of(&self.roots),
            temp: host.hottest_temp(&self.roots),
            scheduler: port.scheduler_running(),
            disks,
            net: self.tile.net_rate,
            disk_io: self.tile.disk_rate,
            mac: self.tile.mac_line.clone(),
            host_name: self.tile.host_name.clone(),
            about: self.tile.about_line.clone(),
            gpu: self.tile.gpu_lines.clone(),
            sound: self.tile.sound_line.clone(),
            cluster: port.cluster_health(),
            procs,
            threads: Vec::new(),
            runs: self.tile.live.clone(),
            wasm: self.tile.wasm.clone(),
            mine: port.programs_mine(&self.roots).iter().map(mine_line).collect(),
            hardware: Vec::new(),
        }
    }

    fn read_hardware(&mut self) -> Vec<String> {
        let port = CxPort(&self.cx);
        if !port.is_admin() {
            return Vec::new();
        }
        port.hardware_report()
    }

    fn hardware_empty_reason(&mut self) -> String {
        if CxPort(&self.cx).is_admin() {
            "No hardware facts came back: the core refused the read or gave none. Press Read again; if it stays empty, run `iyakki dev info` from another computer to see the same facts.".into()
        } else {
            "Only an administrator can read the hardware page.".into()
        }
    }

    fn signal(&mut self, pid: u32, hard: bool, mine: bool) -> Result<String, String> {
        let port = CxPort(&self.cx);
        if !mine && !port.is_admin() {
            return Err("only an administrator may stop any process".into());
        }
        if let Some(why) = sysinfo::protected(pid) {
            return Err(format!("process {pid} cannot be stopped: {why}"));
        }
        // from My programs the ownership is checked again against the machine as it is now
        if mine {
            port.program_stop(&self.roots, pid, hard)
        } else {
            port.host().signal(pid, hard).map(|_| format!("{} process {pid}.", if hard { "Killed" } else { "Asked to stop" }))
        }
    }

    fn stop_run(&mut self, id: &str) -> bool {
        let port = CxPort(&self.cx);
        // a person may stop only their own runs
        let own = port.live_runs().into_iter().find(|r| r.id == id).is_some_and(|r| port.is_admin() || r.user == port.user());
        own && port.stop_live(id)
    }

    fn stop_all_runs(&mut self) -> usize {
        let port = CxPort(&self.cx);
        let user = port.user();
        let only = if port.is_admin() { None } else { Some(user.as_str()) };
        port.stop_all_live(only)
    }

    fn audit(&mut self, action: &str, subject: &str) {
        CxPort(&self.cx).audit(action, subject);
    }

    fn cluster_log(&mut self, lines: usize) -> Result<String, String> {
        let port = CxPort(&self.cx);
        if !port.is_admin() {
            return Err("only an administrator reads the dev cluster's log".into());
        }
        if !port.cluster_installed() {
            return Err("no dev cluster is installed".into());
        }
        Ok(port.cluster_log_tail(lines))
    }

    fn ask_pod_busy(&mut self, namespace: &str, pod: &str) -> Result<(), String> {
        let port = CxPort(&self.cx);
        if !port.is_admin() {
            return Err("only an administrator reads what a pod is busy with".into());
        }
        if self.busy.asking() {
            return Err("an answer is still being read".into());
        }
        self.busy.ask_busy(port.cluster_kubectl(), namespace.to_string(), pod.to_string());
        Ok(())
    }

    fn take_pod_busy(&mut self) -> Option<(String, String)> {
        self.busy.take_answer()
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        crate::ui::clipboard::copy(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::SystemTile;
    use crate::apps::App;

    #[test]
    fn the_port_reads_the_machine_through_the_older_tiles_state_and_refuses_what_is_not_allowed() {
        let cx = crate::apps::tests::cx_with_admin_store("system-sdk-port");
        let mut p = CoreSystemPort::new(&cx);
        let s = p.snapshot();
        assert!(s.cpus >= 1);
        #[cfg(target_os = "linux")]
        assert!(s.mem_total > 0, "the real /proc has memory");
        assert!(s.procs.iter().all(|x| x.pid > 0));
        let e = p.signal(1, false, false).unwrap_err();
        assert!(e.contains("system itself"), "{e}");
        assert!(!p.stop_run("no-such-run"));
        assert_eq!(p.stop_all_runs(), 0, "no run is going on in a test");
    }

    #[test]
    fn the_port_reads_the_cluster_log_and_a_pod_only_for_an_administrator_with_a_cluster() {
        let cx = crate::apps::tests::cx_with_admin_store("system-sdk-log");
        let mut p = CoreSystemPort::new(&cx);
        let e = p.cluster_log(10).unwrap_err();
        assert!(e.contains("no dev cluster"), "{e}");
        assert!(p.take_pod_busy().is_none(), "nothing was asked");
        assert!(p.copy("a line of the log").is_ok());
    }

    #[test]
    fn a_pod_the_cluster_did_not_name_and_the_clusters_own_programs_are_grouped_by_what_they_are_not_all_as_host() {
        // KI-8401: on a machine whose pod table is empty every process was one `host` group, so a pod could not be asked about.
        let cx = crate::apps::tests::cx_with_admin_store("system-sdk-groups");
        let d = crate::apps::tests::temp_dir("system-sdk-groups-sys");
        let proc = d.join("proc");
        std::fs::create_dir_all(proc.join("net")).unwrap();
        std::fs::write(proc.join("stat"), "cpu  100 0 0 800 0 0 0 0 0 0\ncpu0 100 0 0 800 0 0 0 0 0 0\n").unwrap();
        std::fs::write(d.join("passwd"), "root:x:0:0::/root:/bin/sh\n").unwrap();
        let uid = "7c1e2f3a-aaaa-4bbb-8ccc-0123456789ab";
        let cg = format!("0::/kubepods.slice/kubepods-burstable.slice/kubepods-burstable-pod{}.slice/cri-containerd-0123456789abcdef.scope\n", uid.replace('-', "_"));
        for (pid, name, cgroup) in [(1u32, "iyakki", ""), (7, "coredns", cg.as_str()), (9, "k3s-server", ""), (10, "containerd", ""), (11, "containerd-shim", "")] {
            let p = proc.join(pid.to_string());
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("stat"), format!("{pid} ({name}) S 1 0 0 0 0 0 0 0 0 0 10 0 0 0 20 0 1 0 5 1 1000 0\n")).unwrap();
            std::fs::write(p.join("status"), "Uid:\t0\t0\t0\t0\n").unwrap();
            std::fs::write(p.join("cmdline"), format!("/usr/bin/{name}\0")).unwrap();
            std::fs::write(p.join("cgroup"), cgroup).unwrap();
        }
        let roots = SysRoots { proc, sys: d.join("sys"), passwd: d.join("passwd") };
        let mut p = CoreSystemPort::with_roots(&cx, roots, d.join("data"));
        let s = p.snapshot();
        let service = |pid: u32| s.procs.iter().find(|x| x.pid == pid).unwrap_or_else(|| panic!("no process {pid}: {:?}", s.procs.iter().map(|x| x.pid).collect::<Vec<_>>())).service.clone();
        assert_eq!(service(1), "", "the shell is the host's own");
        assert_eq!(service(7), "pod 7c1e2f3a", "a pod's process with no name from the cluster still shows which pod");
        assert_eq!(service(9), "k3s");
        assert_eq!(service(10), "containerd");
        assert_eq!(service(11), "containerd");
    }

    #[test]
    fn the_tile_opens_the_system_app_and_names_it_like_the_usual_screen() {
        let t = SystemTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("System", false));
    }
}
