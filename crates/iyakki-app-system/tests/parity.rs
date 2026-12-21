//! Parity of the SDK SYSTEM app with the older tile (`iyakki-tile-system`, F-SDK-7702): both are given the same machine (the older tile through a port whose kernel readings are
//! canned and whose processes never use processor time between two readings, so every process is at 0 percent in both; the new app through a `MemSystem` snapshot of the same
//! processes) and the same keys; after every key the page, the order of the processes, the chosen row, the question being asked, the signals that reached the machine, the runs
//! stopped and the audit lines are compared. The pictures are compared by eye (the migration template). This file goes away with the older tile.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use iyakki_app_system::{SystemApp, ID};
use iyakki_sysinfo_model::kubectl::Kubectl;
use iyakki_sysinfo_model::{CpuTimes, DiskCounters, DiskUse, Memory, NetCounters, NetUse, Proc, SysRoots};
use iyakki_tile_api::system::{ClusterHealth, LiveRun, MemStats, WasmTask};
use iyakki_tile_system::port::{OwnedProc, SysRead, SystemPort};
use iyakki_tile_system::SystemApp as OldApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::system::{MemSystem, MineLine, ProcLine, Snapshot};
use iyakki_uikit::ui::{Event, Key};

const ME: &str = "ann";

/// The machine both are given: (pid, name, user, rss bytes).
const PROCS: [(u32, &str, &str, u64); 5] = [(10, "busy", "root", 9000), (11, "idle", "ann", 100), (12, "Zed", "ann", 5000), (13, "alpha", "root", 100), (14, "mid", "ann", 5000)];

fn proc(pid: u32, name: &str, user: &str, rss: u64) -> Proc {
    Proc { pid, ppid: 1, uid: 1000, user: user.into(), name: name.into(), cmd: format!("/usr/bin/{name}"), state: 'S', threads: 1, ticks: 100, rss, start_ticks: 0, cgroup: String::new() }
}

fn run(id: &str, user: &str) -> LiveRun {
    LiveRun { id: id.into(), user: user.into(), prompt: "tidy the folder".into(), started: 1, pending: 0, steps: 3, tokens: 0, last: String::new() }
}

// ---- the older tile's port

struct Machine {
    signals: Mutex<Vec<(u32, bool)>>,
}

/// The processes that were signalled are gone from the machine afterwards (the made-up machine of the new app does the same).
fn gone(m: &Machine) -> Vec<u32> {
    m.signals.lock().unwrap().iter().map(|s| s.0).collect()
}

impl SysRead for Machine {
    fn cpu_times(&self, _r: &SysRoots) -> CpuTimes {
        CpuTimes { busy: 100, total: 1000 }
    }
    fn cpu_count(&self, _r: &SysRoots) -> usize {
        4
    }
    fn memory_of(&self, _r: &SysRoots) -> Memory {
        Memory { total: 8 << 30, available: 6 << 30, swap_total: 0, swap_free: 0 }
    }
    fn load_average(&self, _r: &SysRoots) -> (f32, f32, f32) {
        (0.5, 0.4, 0.3)
    }
    fn uptime_of(&self, _r: &SysRoots) -> u64 {
        93_784
    }
    fn hottest_temp(&self, _r: &SysRoots) -> Option<f32> {
        Some(51.0)
    }
    fn net_counters(&self, _r: &SysRoots) -> Vec<NetCounters> {
        vec![]
    }
    fn disk_counters(&self, _r: &SysRoots) -> Vec<DiskCounters> {
        vec![]
    }
    fn net_use(&self, _r: &SysRoots, _p: &[u32]) -> std::collections::HashMap<u32, NetUse> {
        Default::default()
    }
    fn processes(&self, _r: &SysRoots) -> Vec<Proc> {
        let gone = gone(self);
        PROCS.iter().filter(|p| !gone.contains(&p.0)).map(|(p, n, u, r)| proc(*p, n, u, *r)).collect()
    }
    fn signal(&self, pid: u32, hard: bool) -> Result<(), String> {
        self.signals.lock().unwrap().push((pid, hard));
        Ok(())
    }
}

struct NoKube;
impl Kubectl for NoKube {
    fn kubectl(&self, _a: &[&str]) -> Result<String, String> {
        Err("no cluster".into())
    }
}

struct OldMachine {
    admin: bool,
    host: Machine,
    live: RefCell<Vec<LiveRun>>,
    mine: Vec<OwnedProc>,
    program_stops: RefCell<Vec<(u32, bool)>>,
    log: RefCell<Vec<(String, String)>>,
}

impl SystemPort for OldMachine {
    fn user(&self) -> String {
        ME.into()
    }
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn audit(&self, action: &str, subject: &str) {
        self.log.borrow_mut().push((action.into(), subject.into()));
    }
    fn host(&self) -> Box<dyn SysRead + '_> {
        Box::new(&self.host)
    }
    fn memory_stats(&self) -> MemStats {
        Default::default()
    }
    fn mac_summary(&self) -> Option<String> {
        None
    }
    fn hardware_report(&self) -> Vec<String> {
        vec!["CPU: fake".into()]
    }
    fn disk_space(&self, _p: &str) -> Result<(u64, u64), String> {
        Ok((30_000_000_000, 120_000_000_000))
    }
    fn audio_summary(&self, _p: &std::path::Path) -> String {
        String::new()
    }
    fn gpu_lines(&self, _r: &std::path::Path) -> Vec<String> {
        vec![]
    }
    fn hostname(&self) -> String {
        "fakehost".into()
    }
    fn machine_about(&self) -> String {
        String::new()
    }
    fn cluster_installed(&self) -> bool {
        false
    }
    fn cluster_running(&self) -> bool {
        false
    }
    fn cluster_health(&self) -> ClusterHealth {
        ClusterHealth::default()
    }
    fn cluster_refresh_health(&self) -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }
    fn cluster_kubectl(&self) -> Arc<dyn Kubectl> {
        Arc::new(NoKube)
    }
    fn cluster_log_tail(&self, _l: usize) -> String {
        String::new()
    }
    fn live_runs(&self) -> Vec<LiveRun> {
        self.live.borrow().clone()
    }
    fn stop_live(&self, id: &str) -> bool {
        let mut v = self.live.borrow_mut();
        let n = v.len();
        v.retain(|r| r.id != id);
        v.len() != n
    }
    fn stop_all_live(&self, only: Option<&str>) -> usize {
        let mut v = self.live.borrow_mut();
        let n = v.len();
        v.retain(|r| only.is_some_and(|u| r.user != u));
        n - v.len()
    }
    fn wasm_tasks(&self) -> Vec<WasmTask> {
        vec![]
    }
    fn programs_mine(&self, _r: &SysRoots) -> Vec<OwnedProc> {
        self.mine.clone()
    }
    fn program_stop(&self, _r: &SysRoots, pid: u32, hard: bool) -> Result<String, String> {
        self.program_stops.borrow_mut().push((pid, hard));
        Ok("stopped".into())
    }
    fn redact(&self, line: &str) -> String {
        line.to_string()
    }
    fn scheduler_running(&self) -> bool {
        false
    }
}

fn old_machine(admin: bool) -> OldMachine {
    OldMachine {
        admin,
        host: Machine { signals: Mutex::new(vec![]) },
        live: RefCell::new(vec![run("r1", ME), run("r2", "bob")]),
        mine: vec![OwnedProc { proc: proc(21, "sleep", ME, 100), owner: ME.into(), what: "sleep 60".into(), net: NetUse::default(), disk: DiskUse::default() }],
        program_stops: RefCell::new(vec![]),
        log: RefCell::new(vec![]),
    }
}

fn new_machine(admin: bool) -> MemSystem {
    let mut s = Snapshot::empty();
    s.admin = admin;
    s.procs = if admin { PROCS.iter().map(|(p, n, u, r)| ProcLine { pid: *p, user: (*u).into(), name: (*n).into(), cpu: 0.0, rss: *r, service: String::new(), protected: String::new(), io_read: 0.0, io_write: 0.0 }).collect() } else { Vec::new() };
    s.runs = if admin { vec![run("r1", ME), run("r2", "bob")] } else { vec![run("r1", ME)] };
    s.mine = vec![MineLine { pid: 21, name: "sleep".into(), owner: ME.into(), what: "sleep 60".into(), net: String::new(), protected: String::new() }];
    MemSystem::new(s)
}

#[derive(Clone, Copy, Debug)]
enum K {
    Ch(char),
    Tab,
    Down,
    Up,
    Home,
    End,
    Esc,
}

struct Pair {
    machine: OldMachine,
    old: OldApp,
    mem: MemSystem,
    new: Host<SystemApp>,
}

fn pair(admin: bool) -> Pair {
    let machine = old_machine(admin);
    let mut old = OldApp::with_roots(SysRoots { proc: "/nonexistent/proc".into(), sys: "/nonexistent/sys".into(), passwd: "/nonexistent/passwd".into() }, "/nonexistent/data".into());
    old.refresh_with(&machine);
    let mem = new_machine(admin);
    let new = Host::new(SystemApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1200, 800), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    Pair { machine, old, mem, new }
}

impl Pair {
    fn press(&mut self, k: K) {
        let (ok, uk) = match k {
            K::Ch(c) => (Key::Char(c), UiKey::Char(c)),
            K::Tab => (Key::Tab, UiKey::Tab),
            K::Down => (Key::Down, UiKey::Down),
            K::Up => (Key::Up, UiKey::Up),
            K::Home => (Key::Home, UiKey::Home),
            K::End => (Key::End, UiKey::End),
            K::Esc => (Key::Esc, UiKey::Esc),
        };
        self.old.handle_with(&Event::Key(ok), &self.machine);
        self.new.key(uk, Mods::NONE);
    }

    /// What each shows and has done, written the same way.
    fn same(&mut self, step: &str) {
        let (old_page, new_page) = (format!("{:?}", self.old.page()), format!("{:?}", self.new.app.page()));
        assert_eq!(old_page, new_page, "{step}: the page");
        let old_pids: Vec<u32> = self.old.sorted().iter().map(|p| p.pid).collect();
        let new_pids: Vec<u32> = self.new.app.sorted().iter().map(|p| p.pid).collect();
        if self.new.app.snapshot().admin {
            assert_eq!(old_pids, new_pids, "{step}: the order of the processes");
        }
        assert_eq!(self.old.sel[match self.old.page() {
            iyakki_tile_system::app::Page::Overview => 0,
            iyakki_tile_system::app::Page::Processes => 1,
            iyakki_tile_system::app::Page::Agents => 2,
            iyakki_tile_system::app::Page::Hardware => 3,
            iyakki_tile_system::app::Page::Mine => 4,
        }], self.new.app.chosen(), "{step}: the chosen row");
        assert_eq!(format!("{:?}", self.old.confirm), format!("{:?}", self.new.app.confirming()), "{step}: the question");
    }
}

#[test]
fn the_pages_follow_the_role_and_tab_steps_through_them_in_the_same_order() {
    for admin in [true, false] {
        let mut p = pair(admin);
        p.same("opened");
        let mut seen = vec![format!("{:?}", p.new.app.page())];
        for _ in 0..(if admin { 5 } else { 3 }) {
            p.press(K::Tab);
            p.same("tab");
            seen.push(format!("{:?}", p.new.app.page()));
        }
        assert_eq!(seen.first(), seen.last(), "tab goes round");
        assert_eq!(seen.len() - 1, if admin { 5 } else { 3 }, "the number of pages follows the role");
        // a page that is not there is not reached by its number
        p.press(K::Ch('5'));
        p.same("page number five");
    }
}

#[test]
fn the_processes_are_ordered_and_chosen_the_same_way_by_every_sort_key() {
    let mut p = pair(true);
    p.press(K::Ch('2'));
    p.same("the processes page");
    for key in ['c', 'm', 'p', 'n'] {
        p.press(K::Ch(key));
        p.same(&format!("sorted by {key}"));
        p.press(K::Down);
        p.press(K::Down);
        p.same("two rows down");
        p.press(K::End);
        p.same("the end");
        p.press(K::Up);
        p.same("one up");
        p.press(K::Home);
        p.same("the home row");
    }
    // the memory order itself (the processes that tie keep the order they were read in)
    p.press(K::Ch('m'));
    let order: Vec<u32> = p.new.app.sorted().iter().map(|x| x.pid).collect();
    assert_eq!(order[0], 10, "the biggest first: {order:?}");
}

#[test]
fn a_process_is_stopped_or_killed_only_after_a_yes_and_the_same_signal_reaches_the_machine() {
    let mut p = pair(true);
    p.press(K::Ch('2'));
    p.press(K::Ch('m'));
    p.press(K::Ch('k'));
    p.same("asked to stop the biggest");
    assert!(p.new.app.confirming().is_some(), "a question is asked first");
    p.press(K::Ch('n'));
    p.same("a no");
    assert!(p.machine.host.signals.lock().unwrap().is_empty() && !p.mem.calls().iter().any(|c| c.starts_with("signal")), "a no sends nothing");
    p.press(K::Ch('K'));
    p.same("asked to kill");
    p.press(K::Ch('y'));
    p.same("a yes");
    let old_signals = p.machine.host.signals.lock().unwrap().clone();
    let new_signals: Vec<String> = p.mem.calls().into_iter().filter(|c| c.starts_with("signal")).collect();
    assert_eq!(old_signals, vec![(10, true)], "the older tile killed process 10");
    assert_eq!(new_signals, vec!["signal 10 kill any".to_string()], "the new app killed process 10");
    // what was written to the audit log: the same action and the same subject
    let old_audit: Vec<String> = p.machine.log.borrow().iter().map(|(a, s)| format!("{a} {s}")).collect();
    let new_audit: Vec<String> = p.mem.audit().iter().map(|(a, s)| format!("{a} {s}")).collect();
    assert_eq!(old_audit, new_audit, "the audit lines");
}

#[test]
fn the_agents_page_stops_one_run_or_all_after_a_yes_and_the_programs_of_the_person_are_asked_to_stop() {
    let mut p = pair(true);
    p.press(K::Ch('3'));
    p.same("the agents page");
    p.press(K::Ch('X'));
    p.same("asked to stop every run");
    p.press(K::Ch('n'));
    p.same("a no");
    assert_eq!(p.machine.live.borrow().len(), 2, "a no stops nothing");
    p.press(K::Ch('x'));
    assert_eq!(p.machine.live.borrow().len(), 1, "the older tile stopped the chosen run");
    assert!(p.mem.calls().iter().any(|c| c == "stop_run r1"), "the new app stopped the chosen run: {:?}", p.mem.calls());
    p.press(K::Ch('X'));
    p.press(K::Ch('y'));
    assert!(p.machine.live.borrow().is_empty());
    assert!(p.mem.calls().iter().any(|c| c == "stop_all_runs"));
    // the programs of the person: a stop asks first and names the same process
    p.press(K::Ch('5'));
    // the older tile reads the person's programs on its next heartbeat while the page is open; the test gives it that heartbeat
    p.old.refresh_with(&p.machine);
    p.same("the programs of the person");
    p.press(K::Ch('k'));
    p.same("asked to stop the person's program");
    p.press(K::Ch('y'));
    assert_eq!(p.machine.program_stops.borrow().as_slice(), [(21, false)], "the older tile stopped program 21");
    assert!(p.mem.calls().iter().any(|c| c == "signal 21 stop mine"), "{:?}", p.mem.calls());
    p.press(K::Esc);
}
