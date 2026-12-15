// #[cfg(test)] -- this whole file is test code (k3sdev_tests.rs includes it); the marker keeps the BOUNDARY check from counting it.
//! A k3s kept across a live restart of the core (F-SDK-1371, KI-1601): the new program finds the server the old one left running and watches it,
//! instead of starting a second one that cannot bind its ports and ends in a "stopped and was restarted" alert.

use super::*;

/// A fake `/proc` entry for `pid`: `comm`, parent, the program the link `exe` points to and the command line.
fn fake_proc(proc_dir: &Path, pid: u32, ppid: u32, exe: &Path, cmdline: &[&str]) {
    let d = proc_dir.join(pid.to_string());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("comm"), "k3s\n").unwrap();
    std::fs::write(d.join("stat"), format!("{pid} (k3s) S {ppid} 1 1 0 0\n")).unwrap();
    std::fs::write(d.join("cmdline"), cmdline.iter().map(|a| format!("{a}\0")).collect::<String>()).unwrap();
    let _ = std::fs::remove_file(d.join("exe"));
    std::os::unix::fs::symlink(exe, d.join("exe")).unwrap();
}

#[test]
fn the_k3s_server_a_live_restart_of_the_core_left_running_is_found_by_program_and_parent_and_nothing_else_counts() {
    let w = world("k3sdev-own-find");
    let (proc_dir, bin, me) = (w.dir.join("proc"), w.d.layout.bin(), 500u32);
    // ours: a server of our own program, a child of the core
    fake_proc(&proc_dir, 710, me, &bin, &["k3s", "server", "--data-dir", "/x"]);
    // not ours: another parent, another program, an agent, a `kubectl` of our own program
    fake_proc(&proc_dir, 711, 1, &bin, &["k3s", "server"]);
    fake_proc(&proc_dir, 712, me, Path::new("/usr/local/bin/k3s"), &["k3s", "server"]);
    fake_proc(&proc_dir, 713, me, &bin, &["k3s", "agent"]);
    fake_proc(&proc_dir, 714, me, &bin, &["k3s", "kubectl", "get", "nodes"]);
    assert_eq!(own_server_pid(&proc_dir, &bin, me), Some(710));
    assert_eq!(own_server_pid(&proc_dir, &bin, 501), None, "a server of another core process is not adopted");
    std::fs::remove_dir_all(proc_dir.join("710")).unwrap();
    assert_eq!(own_server_pid(&proc_dir, &bin, me), None);
}

#[test]
fn a_core_that_starts_while_its_own_k3s_still_runs_adopts_it_without_a_second_k3s_a_stop_ends_it_and_no_outage_is_announced() {
    use std::os::unix::process::CommandExt;
    let w = world("k3sdev-adopt");
    let st = routes(GOOD_K3S.as_bytes(), &sha(GOOD_K3S.as_bytes()));
    w.d.install(&w.plan(&st, Backend::Native), &*st, "root").unwrap();
    w.nodes_ready();
    // the k3s of the program before the live restart: a real process of ours in its own group (as `spawn_native` makes it), with a fake /proc entry
    let mut old = Command::new("sleep").arg("600").process_group(0).spawn().unwrap();
    fake_proc(&w.dir.join("proc"), old.id(), std::process::id(), &w.d.layout.bin(), &["k3s", "server"]);
    std::fs::write(w.d.layout.kubeconfig(), "apiVersion: v1\n").unwrap();
    w.d.start("system").unwrap();
    assert!(wait_for(10, || w.d.state() == Svc::Running), "{:?}", w.d.state());
    assert!(lock(&w.d.child).is_none(), "no second k3s was spawned");
    assert_eq!(*lock(&w.d.adopted), Some(old.id()));
    assert!(w.d.layout.kubeconfig().exists(), "the kubeconfig of the running k3s is kept");
    let a = w.actions();
    assert!(a.contains(&"devcluster.adopted".to_string()) && !a.contains(&"devcluster.exited".to_string()), "{a:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(w.d.state(), Svc::Running, "it keeps running under the watch");
    assert!(w.d.take_alerts().is_empty(), "no 'stopped and was restarted' for a k3s that never stopped");
    // Stop ends the adopted process like one the program started itself
    w.d.stop("root").unwrap();
    assert!(old.wait().is_ok(), "the process ended");
    assert_eq!(w.d.state(), Svc::Stopped);
    assert!(lock(&w.d.adopted).is_none());
}

#[test]
fn an_adopted_k3s_that_ends_is_a_real_outage_and_the_usual_restart_with_a_back_off_follows() {
    use std::os::unix::process::CommandExt;
    let w = world("k3sdev-adopt-dies");
    let st = routes(GOOD_K3S.as_bytes(), &sha(GOOD_K3S.as_bytes()));
    w.d.install(&w.plan(&st, Backend::Native), &*st, "root").unwrap();
    w.nodes_ready();
    let mut old = Command::new("sleep").arg("600").process_group(0).spawn().unwrap();
    fake_proc(&w.dir.join("proc"), old.id(), std::process::id(), &w.d.layout.bin(), &["k3s", "server"]);
    std::fs::write(w.d.layout.kubeconfig(), "apiVersion: v1\n").unwrap();
    w.d.start("system").unwrap();
    assert!(wait_for(10, || w.d.state() == Svc::Running));
    let _ = old.kill();
    let _ = old.wait();
    assert!(wait_for(20, || w.d.take_alerts().iter().any(|a| matches!(a, Alert::Down(r) if r.contains("kept across")))), "the end of the adopted process is announced");
    assert!(wait_for(20, || lock(&w.d.child).is_some()), "the usual restart started a k3s of its own");
    assert!(lock(&w.d.adopted).is_none());
    let _ = w.d.stop("root");
}

/// The shape of the real k3s on the device (Mac mini 2018, 2026-11-29): the program rewrites its own title, so the command line is ONE string
/// "/var/lib/iyakki/k3s-dev/bin/k3s server" padded with NUL bytes (no separate "server" argument) and `comm` is "k3s-server".
fn fake_proc_retitled(proc_dir: &Path, pid: u32, ppid: u32, exe: &Path) {
    let d = proc_dir.join(pid.to_string());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("comm"), "k3s-server\n").unwrap();
    std::fs::write(d.join("stat"), format!("{pid} (k3s-server) S {ppid} 1 1 0 0\n")).unwrap();
    let mut raw = format!("{} server", exe.display()).into_bytes();
    raw.extend(std::iter::repeat(0u8).take(60));
    std::fs::write(d.join("cmdline"), raw).unwrap();
    let _ = std::fs::remove_file(d.join("exe"));
    std::os::unix::fs::symlink(exe, d.join("exe")).unwrap();
}

#[test]
fn the_real_k3s_server_whose_title_is_one_padded_string_is_found_and_a_retitled_agent_or_kubectl_is_not() {
    let w = world("k3sdev-own-find-retitled");
    let (proc_dir, bin, me) = (w.dir.join("proc"), w.d.layout.bin(), 500u32);
    // the real server's exe is the copy k3s unpacked under the install folder, not the downloaded file
    let unpacked = bin.parent().unwrap().parent().unwrap().join("data/data/0123abcd/bin/k3s");
    std::fs::create_dir_all(unpacked.parent().unwrap()).unwrap();
    std::fs::write(&unpacked, "x").unwrap();
    fake_proc_retitled(&proc_dir, 720, me, &unpacked);
    assert_eq!(own_server_pid(&proc_dir, &bin, me), Some(720));
    // a retitled "k3s agent" and a plain "k3s kubectl" of the same program are not servers
    let d = proc_dir.join("720");
    let mut raw = format!("{} agent", unpacked.display()).into_bytes();
    raw.extend(std::iter::repeat(0u8).take(10));
    std::fs::write(d.join("cmdline"), raw).unwrap();
    assert_eq!(own_server_pid(&proc_dir, &bin, me), None);
}

#[test]
fn the_new_core_process_autostarts_next_to_the_real_shaped_k3s_adopts_it_and_the_audit_lines_written_before_a_sign_in_are_not_lost() {
    use std::os::unix::process::CommandExt;
    let dir = tmp("k3sdev-autostart-real");
    let run = Arc::new(FakeRunner::new(&[]));
    let clis = Arc::new(CliManager::new(&dir.join("cli")));
    let d = K3sDev::new(&dir.join("data"), clis, run.clone());
    let machine = Machine { k3s_yaml: dir.join("etc/rancher/k3s/k3s.yaml"), lib_dir: dir.join("var/lib/rancher/k3s"), bins: vec![dir.join("usr/local/bin/k3s")], units: vec![], proc_dir: dir.join("proc") };
    std::fs::create_dir_all(&machine.proc_dir).unwrap();
    d.assume(true, true, false, false, machine, Duration::from_millis(10), Duration::from_millis(20));
    d.assume_connected(None);
    let w = World { d, run, dir: dir.clone(), audit: Arc::new(Mutex::new(vec![])) };
    let st = routes(GOOD_K3S.as_bytes(), &sha(GOOD_K3S.as_bytes()));
    w.d.install(&w.plan(&st, Backend::Native), &*st, "root").unwrap();
    w.nodes_ready();
    let mut old = Command::new("sleep").arg("600").process_group(0).spawn().unwrap();
    let unpacked = w.d.layout.bin().parent().unwrap().parent().unwrap().join("data/data/0123abcd/bin/k3s");
    std::fs::create_dir_all(unpacked.parent().unwrap()).unwrap();
    std::fs::write(&unpacked, "x").unwrap();
    fake_proc_retitled(&dir.join("proc"), old.id(), std::process::id(), &unpacked);
    std::fs::write(w.d.layout.kubeconfig(), "apiVersion: v1\n").unwrap();
    // what the old program's k3s left on the machine (the device has these after a boot): k3s.yaml as a link to our kubeconfig, and its data folder
    let yaml = dir.join("etc/rancher/k3s/k3s.yaml");
    std::fs::create_dir_all(yaml.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(w.d.layout.kubeconfig(), &yaml).unwrap();
    // the start hook of the new program: no audit sink yet (the sink is wired at the first sign-in, later)
    w.d.autostart();
    assert!(wait_for(10, || w.d.state() == Svc::Running), "{:?}", w.d.state());
    assert!(lock(&w.d.child).is_none(), "no second k3s was spawned");
    assert_eq!(*lock(&w.d.adopted), Some(old.id()));
    assert!(w.d.take_alerts().is_empty());
    // the sign-in wires the sink: what was decided before it arrives in the log
    let a2 = w.audit.clone();
    w.d.set_audit(Arc::new(move |u, a, x| a2.lock().unwrap().push((u.into(), a.into(), x.into()))));
    let a = w.actions();
    assert!(a.contains(&"devcluster.autostart".to_string()) && a.contains(&"devcluster.start".to_string()) && a.contains(&"devcluster.adopted".to_string()), "{a:?}");
    w.d.stop("root").unwrap();
    let _ = old.wait();
}
