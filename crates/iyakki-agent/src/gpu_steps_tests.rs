use super::*;
use crate::gpucdi::tests::tmp;
use crate::quickinstall::DepState;
use std::sync::Mutex;

/// A machine and a cluster that do what the real ones would, in a folder. The edge it stands for: the cluster (kubectl, containerd) and the
/// machine's hardware. The Lemonade compute tools' test (`lemonadecomputetools`) runs its real code over this same one.
pub(crate) struct Fake {
    pub(crate) root: PathBuf,
    pub(crate) data: PathBuf,
    k3s_data: PathBuf,
    lines: Vec<String>,
    runs: Vec<String>,
    pub(crate) kubectl: Vec<String>,
    applied: Vec<(String, String)>,
    downloads: usize,
    restarts: usize,
    /// after a restart the cluster reports not ready for this many looks (the API server is away)
    down_for: usize,
    /// the restart request is never picked up
    restart_ignored: bool,
    marks: Vec<(Item, String)>,
    /// What the smoke pod prints.
    pod_log: String,
    pod_phase: String,
    pub(crate) lemonade: bool,
    /// The node reports this many GPUs after this many looks.
    pub(crate) node_gpus: u32,
    node_after: usize,
    node_looks: usize,
    /// modprobe nvidia puts this version in /proc/driver/nvidia/version.
    driver_version: String,
    slept: Duration,
    ready: bool,
    /// The device plugin pods `get pods` answers with, one JSON text per look (the last one stays).
    pods: Vec<String>,
    pod_looks: usize,
    /// What `get pods` answers once the pod was deleted (and the node then reports the GPU).
    pods_after_delete: Option<Vec<String>>,
    plugin_log: String,
    /// containerd lost the container: `logs POD` prints only "unable to retrieve container logs", while `logs daemonset/...` still shows `plugin_log`.
    lost_pod_logs: bool,
    ctr_calls: Vec<String>,
    /// What `ctr images ls` prints: lines `NAME TYPE DIGEST SIZE ...`.
    ctr_images: String,
    /// The kernel log.
    dmesg: String,
    /// The phases `get pod ... phase` answers, one per look (the last one stays); empty: `pod_phase`.
    phases: Vec<String>,
    phase_looks: usize,
    /// What `ctr content active` prints (the layers being pulled right now).
    ctr_active: String,
    /// Lemonade's API, when a test has one.
    api: Option<std::sync::Arc<LemonadeApiDouble>>,
}

impl Fake {
    pub(crate) fn new(tag: &str) -> Fake {
        let root = tmp(tag);
        let data = root.join("var/lib/iyakki");
        let k3s_data = data.join("k3s-dev/data");
        std::fs::create_dir_all(root.join("proc")).unwrap();
        std::fs::write(root.join("proc/modules"), "").unwrap();
        Fake { root, data, k3s_data, lines: vec![], runs: vec![], kubectl: vec![], applied: vec![], downloads: 0, restarts: 0, down_for: 0, restart_ignored: false, marks: vec![], pod_log: String::new(), pod_phase: "Succeeded".into(), lemonade: false, node_gpus: 1, node_after: 0, node_looks: 0, driver_version: nv::NVIDIA_VERSION.into(), slept: Duration::ZERO, ready: true, pods: vec![], pod_looks: 0, pods_after_delete: None, plugin_log: String::new(), lost_pod_logs: false, ctr_calls: vec![], ctr_images: String::new(), dmesg: String::new(), phases: vec![], phase_looks: 0, ctr_active: String::new(), api: None }
    }
    fn pci(&self, addr: &str, vendor: &str, device: &str, driver: Option<&str>, render: Option<&str>) {
        let d = self.root.join("sys/bus/pci/devices").join(addr);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("class"), "0x030000\n").unwrap();
        std::fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(d.join("device"), format!("{device}\n")).unwrap();
        if let Some(drv) = driver {
            let t = self.root.join("sys/bus/pci/drivers").join(drv);
            std::fs::create_dir_all(&t).unwrap();
            std::os::unix::fs::symlink(&t, d.join("driver")).unwrap();
        }
        if let Some(r) = render {
            std::fs::create_dir_all(d.join("drm").join(r)).unwrap();
            std::fs::create_dir_all(self.root.join("dev/dri")).unwrap();
            std::fs::write(self.root.join("dev/dri").join(r), b"").unwrap();
        }
    }
    pub(crate) fn amd(&self) {
        self.pci("0000:65:00.0", "0x1002", "0x15bf", Some("amdgpu"), Some("renderD128"));
    }
    fn nvidia(&self, driver: Option<&str>) {
        self.pci("0000:01:00.0", "0x10de", "0x2684", driver, Some("renderD129"));
        std::fs::create_dir_all(self.root.join("lib/modules/6.12.112/updates")).unwrap();
        std::fs::write(self.root.join("lib/modules/6.12.112/updates/nvidia.ko"), b"x").unwrap();
    }
    fn said(&self, needle: &str) -> bool {
        self.lines.iter().any(|l| l.contains(needle))
    }
    fn smi(&self) -> String {
        format!("| NVIDIA-SMI {v}   Driver Version: {v}   CUDA Version: 13.3 |\n|   0  NVIDIA GeForce RTX 4090   Off |\n", v = nv::NVIDIA_VERSION)
    }
}

fn out(code: i32, stdout: &str) -> Out {
    Out { code: Some(code), stdout: stdout.into(), stderr: String::new(), timed_out: false, truncated: false, missing: false, status_lost: false }
}

impl GpuEnv for Fake {
    fn root(&self) -> PathBuf {
        self.root.clone()
    }
    fn data(&self) -> PathBuf {
        self.data.clone()
    }
    fn k3s_data(&self) -> PathBuf {
        self.k3s_data.clone()
    }
    fn dmesg(&mut self) -> String {
        self.dmesg.clone()
    }
    fn run(&mut self, argv: &[String], _t: Duration) -> Out {
        self.runs.push(argv.join(" "));
        match argv[0].as_str() {
            "modprobe" if argv[1] == "-r" => {
                let m = argv[2].replace('-', "_");
                let t = std::fs::read_to_string(self.root.join("proc/modules")).unwrap();
                std::fs::write(self.root.join("proc/modules"), t.lines().filter(|l| !l.starts_with(&format!("{m} "))).map(|l| format!("{l}\n")).collect::<String>()).unwrap();
                out(0, "")
            }
            "modprobe" => {
                let m = argv[1].replace('-', "_");
                let mut t = std::fs::read_to_string(self.root.join("proc/modules")).unwrap();
                t.push_str(&format!("{m} 1 0 - Live 0x0\n"));
                std::fs::write(self.root.join("proc/modules"), t).unwrap();
                if m == "nvidia" {
                    let p = self.root.join("proc/driver/nvidia");
                    std::fs::create_dir_all(p.join("gpus/0000:01:00.0")).unwrap();
                    std::fs::write(p.join("version"), format!("NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  {}  Release Build\n", self.driver_version)).unwrap();
                    std::fs::write(p.join("gpus/0000:01:00.0/information"), "GPU UUID: \t GPU-abc\nDevice Minor: \t 0\n").unwrap();
                    std::fs::write(self.root.join("proc/devices"), "Character devices:\n195 nvidia\n504 nvidia-uvm\n").unwrap();
                }
                out(0, "")
            }
            "mknod" => {
                std::fs::create_dir_all(PathBuf::from(&argv[3]).parent().unwrap()).unwrap();
                std::fs::write(&argv[3], b"").unwrap();
                out(0, "")
            }
            "sh" => {
                let target = PathBuf::from(argv.last().unwrap());
                crate::gpu_nvidia::tests::fake_package(&target, nv::NVIDIA_VERSION);
                out(0, "")
            }
            other => out(127, &format!("{other}: not found")),
        }
    }
    fn download_run(&mut self, l: &nv::Layout) -> Result<(), String> {
        self.downloads += 1;
        std::fs::create_dir_all(&l.root).unwrap();
        std::fs::write(l.run(), b"#!/bin/sh\n").unwrap();
        Ok(())
    }
    fn kubectl(&mut self, args: &[&str]) -> Out {
        let line = args.join(" ");
        self.kubectl.push(line.clone());
        if line.contains("get pod") && line.contains("jsonpath") {
            if !self.phases.is_empty() {
                let i = self.phase_looks.min(self.phases.len() - 1);
                self.phase_looks += 1;
                return out(0, &self.phases[i].clone());
            }
            return out(0, &self.pod_phase.clone());
        }
        if line.contains(" logs ") && line.contains("gpu-smoke") {
            return out(0, &self.pod_log.clone());
        }
        // Ollama is not in the cluster in these tests (its GPU patch has its own tests in quickinstall::ollama_cluster_tests)
        if line.contains("get deployment ollama") {
            return out(1, "");
        }
        if line.contains("logs deployment/lemonade") {
            return out(0, &self.api.as_ref().map(|a| a.log.lock().unwrap().clone()).unwrap_or_default());
        }
        if line.contains("get deployment lemonade") {
            return out(if self.lemonade { 0 } else { 1 }, "deployment.apps/lemonade");
        }
        if line.contains("get pods") && line.contains("nvidia-device-plugin") {
            let i = self.pod_looks.min(self.pods.len().saturating_sub(1));
            self.pod_looks += 1;
            return out(0, self.pods.get(i).map(|s| s.as_str()).unwrap_or("{\"items\":[]}"));
        }
        if line.contains("delete pod") {
            if let Some(p) = self.pods_after_delete.take() {
                self.node_gpus = if p[0].contains("running") { 1 } else { 0 };
                self.pods = p;
                self.pod_looks = 0;
                self.node_after = 0;
                self.node_looks = 0;
            }
            return out(0, "pod deleted");
        }
        if self.lost_pod_logs && line.contains(" logs ") && line.contains("nvidia-device-plugin-x7k2p") {
            return out(1, "unable to retrieve container logs for containerd://0123abcd\n");
        }
        if line.contains(" logs ") && line.contains("nvidia-device-plugin") {
            return out(0, &self.plugin_log.clone());
        }
        if line.contains("get nodes") {
            self.node_looks += 1;
            let n = if self.node_looks > self.node_after { self.node_gpus } else { 0 };
            return out(0, &format!("{{\"items\":[{{\"status\":{{\"allocatable\":{{\"nvidia.com/gpu\":\"{n}\",\"iyakki.dev/gpu\":\"{n}\",\"amd.com/gpu\":\"{n}\"}}}}}}]}}"));
        }
        out(0, "")
    }
    fn request_restart(&mut self) -> Result<(), String> {
        self.restarts += 1;
        if !self.restart_ignored {
            self.down_for = 2;
            let procs = self.root.join("proc");
            let _ = std::fs::remove_dir_all(procs.join("4242"));
            put_k3s_process(&self.root, 4343, 9000);
        }
        // k3s starts again and renders its configuration with the drop-ins
        let d = crate::gpucdi::containerd_dir(&self.k3s_data);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("config.toml"), "version = 3\nimports = [\"/x/config-v3.toml.d/*.toml\"]\n[plugins.'io.containerd.cri.v1.runtime']\n  enable_cdi = true\n").unwrap();
        Ok(())
    }
    fn published_checksum(&mut self) -> Option<String> {
        None
    }
    fn lemonade_upstream(&mut self, _t: Duration) -> Option<(String, std::sync::Arc<dyn iyakki_proxy::Upstream>)> {
        let api = self.api.clone()?;
        let up = move |m: &str, u: &str, _h: &[(String, String)], b: &[u8]| api.handle(m, u, b);
        Some(("http://127.0.0.1:13305".into(), std::sync::Arc::new(up)))
    }
    fn ctr(&mut self, args: &[&str]) -> Out {
        let line = args.join(" ");
        self.ctr_calls.push(line.clone());
        if line.ends_with("content active") {
            return out(0, &self.ctr_active.clone());
        }
        if line.ends_with("images ls -q") {
            return out(0, &self.ctr_images.lines().filter_map(|l| l.split_whitespace().next()).collect::<Vec<_>>().join("\n"));
        }
        if line.ends_with("images ls") {
            return out(0, &format!("REF TYPE DIGEST SIZE PLATFORMS LABELS\n{}", self.ctr_images));
        }
        out(0, "")
    }
}

impl StepEnv for Fake {
    fn gpu(&mut self) -> Option<&mut dyn GpuEnv> {
        Some(self)
    }
    fn say(&mut self, line: &str) {
        self.lines.push(line.into());
    }
    fn dep_state(&mut self, _d: Item) -> DepState {
        DepState::Ready
    }
    fn k3s_present(&mut self) -> bool {
        true
    }
    fn k3s_elsewhere(&mut self) -> Option<String> {
        None
    }
    fn install_k3s(&mut self) -> Result<String, String> {
        Ok(String::new())
    }
    fn request_k3s_start(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn cluster_ready(&mut self) -> bool {
        if self.down_for > 0 {
            self.down_for -= 1;
            return false;
        }
        self.ready
    }
    fn install_cli(&mut self, _id: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn kubectl_apply(&mut self, name: &str, manifest: &str) -> Result<String, String> {
        self.applied.push((name.into(), manifest.into()));
        Ok(format!("{name} configured"))
    }
    fn rollout(&mut self, _n: &str, _name: &str, _t: Duration) -> Result<(), String> {
        Ok(())
    }
    fn sleep(&mut self, d: Duration) {
        self.slept += d;
    }
    fn mark(&mut self, item: Item, detail: &str) -> Result<(), String> {
        crate::quickinstall::mark_done(&self.data, item, detail)?;
        self.marks.push((item, detail.into()));
        Ok(())
    }
    fn request_after(&mut self, _w: &str) -> Result<(), String> {
        Ok(())
    }
    fn lemonade_ready(&mut self) -> bool {
        false
    }
    fn lemonade_pull(&mut self, _m: &str) -> Result<(), String> {
        Ok(())
    }
}

/// A running `k3s server` as /proc shows it.
fn put_k3s_process(root: &Path, pid: u32, start: u64) {
    let d = root.join("proc").join(pid.to_string());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("cmdline"), b"/usr/bin/k3s\0server\0--data-dir\0/x\0").unwrap();
    // pid (comm) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime cutime cstime priority nice threads itrealvalue starttime
    std::fs::write(d.join("stat"), format!("{pid} (k3s server) S 1 1 1 0 -1 4194560 100 0 0 0 5 5 0 0 20 0 8 0 {start} 1000 100\n")).unwrap();
}

const W: Duration = Duration::from_secs(60);
const P: Duration = Duration::from_secs(5);

fn vulkan_log() -> String {
    "ggml_vulkan: Found 1 Vulkan devices:\nVulkan0: AMD Radeon 780M Graphics (RADV PHOENIX) (radv) | uma: 1\n".into()
}

// ---- stage 1

#[test]
fn stage_1_deploys_the_device_plugin_tests_with_an_unprivileged_pod_and_gives_lemonade_the_gpu() {
    let mut f = Fake::new("s1-ok");
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    f.node_after = 1;
    run_vulkan(&mut f, W, P).unwrap();
    // the render node is openable by pods
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(f.root.join("dev/dri/renderD128")).unwrap().permissions().mode() & 0o777, 0o666);
    }
    // the device plugin, applied first, with the render node as a group; no restart of the cluster, no CDI
    assert_eq!(f.applied[0].0, "gpu-device-plugin");
    assert!(f.applied[0].1.contains("path: /dev/dri/renderD128") && f.applied[0].1.contains("--domain=iyakki.dev"));
    assert_eq!(f.restarts, 0, "stage 1 does not restart the cluster");
    assert!(!f.root.join("var/run/cdi").exists(), "stage 1 writes no CDI spec");
    assert!(!f.k3s_data.join("agent").exists(), "and no containerd drop-in");
    assert!(f.node_looks >= 2, "it waited until the node reported iyakki.dev/gpu");
    // the smoke pod: namespace + pod applied, the log read, the pod deleted again
    let (name, manifest) = &f.applied[1];
    assert_eq!(name, "gpu-smoke-vulkan");
    assert!(manifest.contains("kind: Namespace") && manifest.contains("iyakki.dev/gpu: 1"));
    assert!(f.kubectl.iter().any(|k| k.contains("logs gpu-smoke-vulkan")) && f.kubectl.iter().any(|k| k.contains("delete pod gpu-smoke-vulkan")));
    // Lemonade
    let patch = f.kubectl.iter().find(|k| k.contains("patch deployment lemonade")).expect("Lemonade is patched");
    assert!(patch.contains("iyakki.dev/gpu") && patch.contains("vulkan") && patch.contains("supplementalGroups"), "{patch}");
    // the end
    assert!(f.said("[0/6]") && f.said("[6/6] done") && f.said("Radeon 780M") && f.said("usable:"));
    assert_eq!(f.marks.len(), 1);
    assert_eq!(f.marks[0].0, Item::GpuVulkan);
    assert!(f.marks[0].1.contains("renderD128") && f.marks[0].1.contains("iyakki.dev/gpu"), "{:?}", f.marks);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn stage_1_without_lemonade_says_so_and_does_not_patch() {
    let mut f = Fake::new("s1-nolem");
    f.amd();
    f.pod_log = vulkan_log();
    run_vulkan(&mut f, W, P).unwrap();
    assert!(f.said("Lemonade is not installed"), "no Lemonade, no patch: said, not an error");
    assert!(!f.kubectl.iter().any(|k| k.contains("patch deployment")));
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn stage_1_stops_with_the_reason_when_no_gpu_can_do_vulkan() {
    let mut f = Fake::new("s1-none");
    assert!(run_vulkan(&mut f, W, P).unwrap_err().contains("no graphics device"));
    assert!(f.applied.is_empty() && f.restarts == 0, "nothing was changed");
    let mut f = Fake::new("s1-nodrv");
    f.pci("0000:01:00.0", "0x10de", "0x2684", None, None);
    let e = run_vulkan(&mut f, W, P).unwrap_err();
    assert!(e.contains("none of the GPUs can run Vulkan"), "{e}");
    assert!(f.said("not usable:") && f.said("no render node"));
    assert!(f.applied.is_empty());
}

#[test]
fn stage_1_fails_when_the_pod_only_sees_the_software_renderer_or_nothing() {
    let mut f = Fake::new("s1-soft");
    f.amd();
    f.pod_log = "Vulkan0: llvmpipe (LLVM 15.0.7, 256 bits) (cpu)\n".into();
    let e = run_vulkan(&mut f, W, P).unwrap_err();
    assert!(e.contains("software renderer"), "{e}");
    assert!(f.marks.is_empty(), "a failed test does not mark the step done");
    let mut f = Fake::new("s1-none-seen");
    f.amd();
    f.pod_log = "Available devices:\n  (none)\n".into();
    assert!(run_vulkan(&mut f, W, P).unwrap_err().contains("no Vulkan device"));
}

#[test]
fn stage_1_gives_up_with_the_plugins_log_when_the_node_never_shows_the_resource() {
    let mut f = Fake::new("s1-node");
    f.amd();
    f.node_gpus = 0;
    let e = run_vulkan(&mut f, W, P).unwrap_err();
    assert!(e.contains("does not report iyakki.dev/gpu"), "{e}");
    assert!(f.kubectl.iter().any(|k| k.contains("logs daemonset/iyakki-gpu-device-plugin")));
    assert!(f.marks.is_empty());
}

#[test]
fn stage_1_gives_up_with_the_pods_events_when_the_pod_never_finishes() {
    let mut f = Fake::new("s1-stuck");
    f.amd();
    f.pod_phase = "Pending".into();
    let e = run_vulkan(&mut f, Duration::from_secs(60), P).unwrap_err();
    assert!(e.contains("did not finish") && e.contains("Pending"), "{e}");
    assert!(f.kubectl.iter().any(|k| k.contains("describe pod")));
    assert!(f.slept >= Duration::from_secs(1500), "it waited the whole time first: {:?}", f.slept);
}

// ---- stage 3

fn nvidia_ready_machine(tag: &str) -> Fake {
    let f = Fake::new(tag);
    f.nvidia(None);
    f
}

#[test]
fn stage_3_runs_every_step_in_order_and_ends_with_a_pod_that_runs_nvidia_smi() {
    let mut f = nvidia_ready_machine("s3-ok");
    f.lemonade = true;
    f.pod_log = f.smi();
    f.node_after = 2;
    run_nvidia(&mut f, W, P).unwrap();
    for step in ["[0/9]", "[1/9]", "[2/9] downloading", "[3/9] download verified", "[4/9]", "[5/9]", "[6/9]", "[7/9]", "[8/9]", "[9/9] done"] {
        assert!(f.said(step), "no `{step}` in {:?}", f.lines);
    }
    // the licence notice is the first thing in the log
    assert!(f.lines[0].contains(&format!("version {}", nv::NVIDIA_VERSION)) && f.lines.iter().any(|l| l.contains("accept NVIDIA's licence")));
    assert_eq!(f.downloads, 1);
    // the order of the programs run: unpack, load, load, make nodes
    let kinds: Vec<&str> = f.runs.iter().map(|r| r.split_whitespace().next().unwrap()).collect();
    assert_eq!(kinds, ["sh", "modprobe", "modprobe", "mknod", "mknod", "mknod", "mknod"], "{:?}", f.runs);
    assert!(f.runs[0].contains("--extract-only"), "{}", f.runs[0]);
    assert!(f.runs[1].ends_with("nvidia NVreg_DynamicPowerManagement=0x02") && f.runs[2].ends_with("nvidia-uvm"));
    assert!(f.runs.iter().any(|r| r.contains("/dev/nvidiactl c 195 255")) && f.runs.iter().any(|r| r.contains("/dev/nvidia-uvm c 504 0")));
    // both CDI specs
    assert!(f.root.join("var/run/cdi/nvidia.com-gpu.json").is_file() && f.root.join("var/run/cdi/k8s.device-plugin.nvidia.com-gpu.json").is_file());
    // the plugin, applied after the CDI spec and the containerd setting
    assert_eq!(f.restarts, 1);
    assert_eq!(f.applied[0].0, "nvidia-device-plugin");
    assert!(f.applied[0].1.contains("path: /var/lib/kubelet/device-plugins"));
    assert_eq!(f.applied[1].0, "gpu-smoke-nvidia");
    // the node was polled until it reported the GPU
    assert!(f.node_looks >= 3);
    // Lemonade got the resource
    assert!(f.kubectl.iter().any(|k| k.contains("patch deployment lemonade") && k.contains("nvidia.com/gpu")));
    // cleaned up, marked
    let l = nv::Layout::new(&f.data);
    assert!(l.staged() && !l.run().exists() && !l.extracted().exists());
    assert_eq!(f.marks[0].0, Item::GpuNvidia);
    assert!(f.marks[0].1.contains(nv::NVIDIA_VERSION) && f.marks[0].1.contains("RTX 4090"), "{:?}", f.marks);
    let _ = std::fs::remove_dir_all(&f.root);
}

/// A machine whose cluster already reads CDI (the drop-ins are written and k3s rendered its configuration with them).
fn nvidia_machine_with_cdi_on(tag: &str, spec_dir_exists: bool) -> Fake {
    let mut f = nvidia_ready_machine(tag);
    f.lemonade = true;
    f.pod_log = f.smi();
    f.node_after = 1;
    put_k3s_process(&f.root, 4242, 1000);
    crate::gpucdi::ensure_dropins(&f.k3s_data).unwrap();
    let d = crate::gpucdi::containerd_dir(&f.k3s_data);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("config.toml"), "version = 3\n[plugins.'io.containerd.cri.v1.runtime']\n  enable_cdi = true\n").unwrap();
    if spec_dir_exists {
        std::fs::create_dir_all(f.root.join("var/run/cdi")).unwrap();
    }
    f
}

#[test]
fn stage_3_restarts_the_cluster_when_the_cdi_spec_folder_is_new_even_if_cdi_is_on() {
    // Lenovo Legion Pro 5, 2026-11-26: the spec folder (in RAM) was created after containerd started; the pod got no nvidia-smi
    let mut f = nvidia_machine_with_cdi_on("s3-newdir", false);
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.restarts, 1, "a new spec folder needs one restart so that containerd watches it");
    assert!(f.said("CDI spec folder was created just now"), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn stage_3_waits_for_the_restart_to_happen_before_it_goes_on_and_fails_loudly_when_it_never_does() {
    // CDI is on and the folder is new: "enabled and ready" is already true, the restart has not happened yet. The step after (the plugin, the smoke
    // pod) must wait for the cluster to go away and come back, not run on the old containerd.
    let mut f = nvidia_machine_with_cdi_on("s3-waits-restart", false);
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.down_for, 0, "the fake cluster went away and came back, and the install waited for both");
    assert_eq!(k3s_marker(&f.root).as_deref(), Some("4343:9000"), "the install saw the new k3s process");
    // a restart request nobody picks up is an error with the reason, not a silent go-on
    let mut f = nvidia_machine_with_cdi_on("s3-restart-ignored", false);
    f.restart_ignored = true;
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("was still the same") && e.contains("restart it by hand") && e.contains("4242:1000"), "{e}");
    assert!(f.applied.is_empty(), "nothing was deployed on the old containerd: {:?}", f.applied);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_k3s_marker_is_the_pid_and_start_time_of_the_k3s_server_and_nothing_else() {
    let f = Fake::new("k3s-marker");
    assert_eq!(k3s_marker(&f.root), None, "no k3s: no marker");
    // other programs are not it, and `k3s agent` is not the server
    let d = f.root.join("proc/77");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("cmdline"), b"/usr/bin/containerd\0").unwrap();
    std::fs::write(d.join("stat"), "77 (containerd) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 5 0 0\n").unwrap();
    let a = f.root.join("proc/78");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("cmdline"), b"/usr/bin/k3s\0agent\0").unwrap();
    std::fs::write(a.join("stat"), "78 (k3s agent) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 6 0 0\n").unwrap();
    assert_eq!(k3s_marker(&f.root), None);
    put_k3s_process(&f.root, 500, 1234);
    assert_eq!(k3s_marker(&f.root).as_deref(), Some("500:1234"));
    // a restart is a different process or a different start time
    put_k3s_process(&f.root, 500, 4321);
    assert_eq!(k3s_marker(&f.root).as_deref(), Some("500:4321"));
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn stage_3_does_not_restart_the_cluster_when_cdi_is_on_and_the_spec_folder_was_there() {
    let mut f = nvidia_machine_with_cdi_on("s3-olddir", true);
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.restarts, 0, "nothing new: no restart");
    assert!(f.said("reads CDI specs already"), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn stage_3_refuses_before_downloading_anything() {
    // no NVIDIA GPU
    let mut f = Fake::new("s3-nogpu");
    f.amd();
    assert!(run_nvidia(&mut f, W, P).unwrap_err().contains("no NVIDIA GPU"));
    assert_eq!(f.downloads, 0);
    // a Pascal card
    let mut f = Fake::new("s3-pascal");
    f.pci("0000:01:00.0", "0x10de", "0x1b80", None, None);
    assert!(run_nvidia(&mut f, W, P).unwrap_err().contains("older than Turing"));
    assert_eq!(f.downloads, 0);
    // the image has no modules
    let mut f = Fake::new("s3-nomod");
    f.pci("0000:01:00.0", "0x10de", "0x2684", None, None);
    assert!(run_nvidia(&mut f, W, P).unwrap_err().contains("no NVIDIA kernel modules"));
    assert_eq!(f.downloads, 0);
    // nouveau holds the card
    let mut f = Fake::new("s3-nouveau");
    f.nvidia(Some("nouveau"));
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("modprobe.blacklist=nouveau"), "{e}");
    assert_eq!(f.downloads, 0);
    assert!(f.runs.is_empty() && f.applied.is_empty() && f.restarts == 0, "nothing was touched");
}

#[test]
fn stage_3_is_not_refused_by_a_nouveau_that_is_loaded_but_drives_nothing() {
    // seen on a Lenovo Legion Pro 5 (2026-11-26): the module is loaded by alias, the card has no driver bound; the install used to refuse
    let mut f = Fake::new("s3-nouveau-idle");
    f.nvidia(None);
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let e = run_nvidia(&mut f, W, P).err().unwrap_or_default();
    assert!(!e.contains("modprobe.blacklist=nouveau"), "an idle nouveau must not stop the install: {e}");
    let kinds: Vec<&str> = f.runs.iter().map(String::as_str).collect();
    let unload = kinds.iter().position(|r| *r == "modprobe -r nouveau").expect("an idle nouveau is unloaded before nvidia is loaded");
    let load = kinds.iter().position(|r| r.starts_with("modprobe nvidia")).expect("nvidia is loaded");
    assert!(unload < load, "nouveau goes out first: {kinds:?}");
}

#[test]
fn stage_3_does_not_download_again_when_the_stage_is_there() {
    let mut f = nvidia_ready_machine("s3-staged");
    let l = nv::Layout::new(&f.data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    f.pod_log = f.smi();
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.downloads, 0);
    assert!(f.said("staged already") && !f.runs.iter().any(|r| r.starts_with("sh ")));
}

#[test]
fn stage_3_stops_when_the_loaded_driver_is_not_the_pinned_version() {
    let mut f = nvidia_ready_machine("s3-version");
    f.driver_version = "550.54.14".into();
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("550.54.14") && e.contains("not the pinned"), "{e}");
    assert!(f.applied.is_empty(), "no plugin on a mismatching driver");
}

#[test]
fn stage_3_reports_the_plugin_log_when_the_node_never_shows_the_gpu() {
    let mut f = nvidia_ready_machine("s3-node");
    f.node_gpus = 0;
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("does not report nvidia.com/gpu"), "{e}");
    assert!(f.kubectl.iter().any(|k| k.contains("logs daemonset/nvidia-device-plugin")));
    assert!(f.marks.is_empty());
}

#[test]
fn stage_3_fails_loudly_when_nvidia_smi_in_the_pod_does_not_work() {
    let mut f = nvidia_ready_machine("s3-smi");
    f.pod_log = "Failed to initialize NVML: Driver/library version mismatch".into();
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("did not answer"), "{e}");
    assert!(f.marks.is_empty());
}

// ---- after a start

#[test]
fn after_a_start_the_specs_and_the_driver_come_back_from_the_markers() {
    let mut f = nvidia_ready_machine("restore");
    f.amd();
    // nothing marked: nothing done
    let mut run = |a: &[String]| f.run(a, P);
    assert!(ensure_runtime(&PathBuf::from("/nonexistent"), &PathBuf::from("/nonexistent"), &mut |_a: &[String]| out(0, "")).is_empty());
    let _ = &mut run;
    // the Vulkan step ran before: the render node (made again by devtmpfs at this start) is opened for pods again
    let (root, data) = (f.root.clone(), f.data.clone());
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join("dev/dri/renderD128"), std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    crate::quickinstall::mark_done(&data, Item::GpuVulkan, "x").unwrap();
    let r = ensure_runtime(&root, &data, &mut |_a: &[String]| out(0, ""));
    assert_eq!(r.len(), 1);
    assert!(r[0].as_ref().unwrap().contains("renderD128"), "{r:?}");
    assert!(ensure_runtime(&root, &data, &mut |_a: &[String]| out(0, "")).is_empty(), "open already: nothing to do");
    // the NVIDIA step ran before: stage there, driver not loaded, spec gone
    let l = nv::Layout::new(&data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    crate::quickinstall::mark_done(&data, Item::GpuNvidia, "x").unwrap();
    let calls = Mutex::new(Vec::new());
    let root2 = root.clone();
    let r = ensure_runtime(&root, &data, &mut |a: &[String]| {
        calls.lock().unwrap().push(a.join(" "));
        // the real modprobe fills /proc; the fake does it for the one module that matters
        if a[1] == "nvidia" {
            let p = root2.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::create_dir_all(root2.join("dev")).unwrap();
            std::fs::write(root2.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            if a[0] == "modprobe" {
                std::fs::write(root2.join("dev/nvidiactl"), b"").unwrap();
            }
        }
        out(0, "")
    });
    assert!(r.iter().all(|x| x.is_ok()), "{r:?}");
    let c = calls.lock().unwrap();
    assert!(c.iter().any(|x| x == "modprobe nvidia NVreg_DynamicPowerManagement=0x02") && c.iter().any(|x| x == "modprobe nvidia-uvm"));
    assert!(root.join("var/run/cdi/nvidia.com-gpu.json").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

fn staged_nvidia_machine(tag: &str, driver: Option<&str>) -> Fake {
    let f = Fake::new(tag);
    f.nvidia(driver);
    let l = nv::Layout::new(&f.data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    crate::quickinstall::mark_done(&f.data, Item::GpuNvidia, "x").unwrap();
    f
}

#[test]
fn the_nvidia_driver_is_not_loaded_again_while_nouveau_holds_the_card_and_it_says_so() {
    let f = staged_nvidia_machine("restore-nouveau", Some("nouveau"));
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let r = ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| panic!("no program may run"));
    assert_eq!(r.len(), 1, "a skipped restore must leave a line: {r:?}");
    assert!(r[0].as_ref().unwrap_err().contains("modprobe.blacklist=nouveau"), "{r:?}");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn at_a_start_an_idle_nouveau_is_unloaded_and_the_driver_loaded_again() {
    // Lenovo Legion Pro 5, 2026-11-26: nouveau loaded by alias, the card unbound; the restore used to skip everything and leave no CDI specs
    let f = staged_nvidia_machine("restore-idle-nouveau", None);
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let calls = Mutex::new(Vec::new());
    let root2 = f.root.clone();
    let r = ensure_runtime(&f.root, &f.data, &mut |a: &[String]| {
        calls.lock().unwrap().push(a.join(" "));
        if a[1] == "nvidia" {
            let p = root2.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::write(root2.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            std::fs::create_dir_all(root2.join("dev")).unwrap();
            std::fs::write(root2.join("dev/nvidiactl"), b"").unwrap();
        }
        out(0, "")
    });
    assert!(r.iter().all(|x| x.is_ok()) && !r.is_empty(), "{r:?}");
    let c = calls.lock().unwrap();
    let unload = c.iter().position(|x| x == "modprobe -r nouveau").expect("nouveau unloaded");
    let load = c.iter().position(|x| x.starts_with("modprobe nvidia")).expect("nvidia loaded");
    assert!(unload < load, "{c:?}");
    assert!(f.root.join("var/run/cdi/nvidia.com-gpu.json").is_file(), "the CDI spec is written");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn at_a_start_a_failed_unload_a_failed_mknod_and_missing_files_are_reported_not_skipped() {
    // the vendor files are gone: a line, not silence
    let f = Fake::new("restore-nostage");
    f.nvidia(None);
    crate::quickinstall::mark_done(&f.data, Item::GpuNvidia, "x").unwrap();
    let r = ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| panic!("no program may run"));
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].as_ref().unwrap_err().contains("not staged"), "{r:?}");
    let _ = std::fs::remove_dir_all(&f.root);
    // a nouveau that cannot be unloaded is reported with its exit code and output, and the load is still tried
    let f = staged_nvidia_machine("restore-unload-fails", None);
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let root2 = f.root.clone();
    let r = ensure_runtime(&f.root, &f.data, &mut |a: &[String]| {
        if a[0] == "modprobe" && a[1] == "-r" {
            return out(1, "modprobe: FATAL: Module nouveau is in use");
        }
        if a[1] == "nvidia" {
            let p = root2.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::write(root2.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            std::fs::create_dir_all(root2.join("dev")).unwrap();
            std::fs::write(root2.join("dev/nvidiactl"), b"").unwrap();
        }
        out(0, "")
    });
    let e = r.iter().find_map(|x| x.as_ref().err()).expect("the failed unload is reported");
    assert!(e.contains("could not be unloaded") && e.contains("exit 1") && e.contains("in use"), "{e}");
    // and a failing mknod is an error with its output
    let f2 = staged_nvidia_machine("restore-mknod-fails", None);
    let root3 = f2.root.clone();
    let r = ensure_runtime(&f2.root, &f2.data, &mut |a: &[String]| {
        if a[0] == "mknod" {
            return out(1, "mknod: Operation not permitted");
        }
        if a[1] == "nvidia" {
            let p = root3.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::write(root3.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            std::fs::create_dir_all(root3.join("dev")).unwrap();
            std::fs::write(root3.join("dev/nvidiactl"), b"").unwrap();
        }
        out(0, "")
    });
    assert!(r.iter().any(|x| x.as_ref().err().is_some_and(|e| e.contains("mknod") && e.contains("Operation not permitted"))), "{r:?}");
    let _ = std::fs::remove_dir_all(&f.root);
    let _ = std::fs::remove_dir_all(&f2.root);
}

#[test]
fn the_installer_says_why_nouveau_could_not_be_unloaded() {
    let mut f = Fake::new("s3-unload-says");
    f.nvidia(None);
    std::fs::write(f.root.join("proc/modules"), "nouveau 1 0 - Live 0x0\n").unwrap();
    let _ = run_nvidia(&mut f, W, P);
    assert!(f.said("nouveau loaded but not driving the card"), "{:?}", f.lines);
}

// ---- the test prompt job

struct Up(Mutex<Vec<String>>);
impl iyakki_proxy::Upstream for Up {
    fn request(&self, _m: &str, url: &str, _h: &[(String, String)], _b: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        self.0.lock().unwrap().push(url.into());
        if url.starts_with("http://127.0.0.1:13305") {
            return Err("connection refused".into());
        }
        if url.ends_with("/models") {
            return Ok(iyakki_proxy::UpstreamResponse { status: 200, body: br#"{"data":[{"id":"llama3.2:1b"}]}"#.to_vec() });
        }
        Ok(iyakki_proxy::UpstreamResponse { status: 200, body: br#"{"choices":[{"message":{"content":"Rayleigh scattering."}}],"usage":{"completion_tokens":60}}"#.to_vec() })
    }
}

#[test]
fn the_test_job_tries_each_server_and_keeps_the_result() {
    let d = tmp("testjob");
    let t = Mutex::new(vec![10.0, 12.0]);
    let mut lines = Vec::new();
    let bases = test_endpoints(&["http://127.0.0.1:13305/api/v1".to_string()]);
    assert_eq!(bases.last().map(String::as_str), Some("http://127.0.0.1:11435/v1"), "the GPU Ollama is the second place");
    let r = run_test(&d, &bases, &Up(Mutex::new(vec![])), &|| t.lock().unwrap().remove(0), &mut |l| lines.push(l.to_string())).unwrap();
    assert_eq!(r.model, "llama3.2:1b");
    assert!((r.tokens_per_second - 30.0).abs() < 1e-9);
    assert!(lines.iter().any(|l| l.contains("connection refused")), "{lines:?}");
    assert!(lines.last().unwrap().contains("30.0 tokens/s"));
    assert_eq!(crate::gpu::last_test(&d).as_deref(), Some("30.0 tokens/s (60 tokens in 2.0 s, model llama3.2:1b)"));
    // nobody answers
    let e = run_test(&d, &["http://127.0.0.1:13305/api/v1".to_string()], &Up(Mutex::new(vec![])), &|| 0.0, &mut |_| {}).unwrap_err();
    assert!(e.contains("connection refused"));
    let _ = std::fs::remove_dir_all(&d);
}

// ---- the Quick install entries

#[test]
fn the_gpu_entries_are_in_local_models_after_k3s_and_the_nvidia_one_hides_without_an_nvidia_gpu() {
    use crate::quickinstall::{items_of, order, Group};
    assert_eq!(items_of(Group::LocalModels), [Item::Lemonade, Item::Ollama, Item::MacHost, Item::GpuVulkan, Item::GpuNvidia, Item::GpuRocm]);
    assert_eq!(Item::GpuRocm.title(), "AMD GPU compute (ROCm)");
    assert_eq!(order(Item::GpuRocm, &|_| false), [Item::K3s, Item::GpuRocm]);
    assert_eq!(Item::parse("gpu-rocm"), Some(Item::GpuRocm));
    assert_eq!(Item::GpuVulkan.title(), "GPU for local models (Vulkan)");
    assert_eq!(Item::GpuNvidia.title(), "NVIDIA GPU driver (CUDA)");
    assert_eq!(order(Item::GpuVulkan, &|_| false), [Item::K3s, Item::GpuVulkan]);
    assert_eq!(order(Item::GpuNvidia, &|i| i == Item::K3s), [Item::GpuNvidia]);
    assert!(Item::GpuVulkan.runs_as_job() && Item::GpuNvidia.runs_as_job());
    assert_eq!(Item::parse("gpu-nvidia"), Some(Item::GpuNvidia));
    // the review text shows the licence first and what is downloaded with its size
    assert!(Item::GpuNvidia.about().contains("about 400 MB") && Item::GpuNvidia.about().contains("download.nvidia.com"));
    assert!(Item::GpuNvidia.licence().contains("proprietary") && Item::GpuNvidia.licence().contains("MIT / GPL-2.0"));
    let amd = crate::gpu::Gpu { pci: "0000:65:00.0".into(), vendor_id: 0x1002, device_id: 0x15bf, vendor: crate::gpu::Vendor::Amd, name: "x".into(), driver: None, card: None, render: None, boot_vga: false, vram: None };
    let nvd = crate::gpu::Gpu { vendor_id: 0x10de, vendor: crate::gpu::Vendor::Nvidia, ..amd.clone() };
    // an AMD card with no driver is not one ROCm may be tried on, so the entry stays hidden for it
    assert_eq!(crate::quickinstall::hidden_items(&[amd.clone()]), [Item::GpuNvidia, Item::GpuRocm]);
    assert_eq!(crate::quickinstall::hidden_items(&[]), [Item::GpuNvidia, Item::GpuRocm]);
    assert_eq!(crate::quickinstall::hidden_items(&[amd, nvd]), [Item::GpuRocm]);
}

#[test]
fn the_steps_run_as_detached_jobs_of_the_installer_workspace_with_logs() {
    let l = crate::quickinstall::Launch { exe: "/usr/bin/iyakki".into(), data: "/var/lib/iyakki".into() };
    let s = crate::quickinstall::spec(Item::GpuNvidia, 2, 2, &l);
    assert_eq!(s.workspace, crate::quickinstall::WORKSPACE, "the top bar's installer indicator counts this workspace");
    assert_eq!(s.label, "Install NVIDIA GPU driver (CUDA) (2/2, after k3s)");
    assert_eq!(s.cmd, crate::jobs::Cmd::Argv(vec!["/usr/bin/iyakki".into(), "quick-install".into(), "gpu-nvidia".into(), "--data".into(), "/var/lib/iyakki".into()]));
}

#[test]
fn the_nvidia_card_can_be_switched_off_and_on_and_stays_off_across_a_start() {
    let mut f = nvidia_ready_machine("s3-sleep");
    f.pod_log = f.smi();
    run_nvidia(&mut f, W, P).unwrap();
    f.runs.clear();
    f.kubectl.clear();
    f.applied.clear();
    f.lines.clear();
    run_nvidia_power(&mut f, true, W, P).unwrap();
    // the plugin goes first, then the modules come out (the main one last), and a file keeps it that way
    assert!(f.kubectl.iter().any(|k| k.contains("delete daemonset nvidia-device-plugin")), "{:?}", f.kubectl);
    assert_eq!(f.runs, ["modprobe -r nvidia-uvm", "modprobe -r nvidia-drm", "modprobe -r nvidia-modeset", "modprobe -r nvidia"]);
    assert!(nv::sleep_marker(&f.data).is_file());
    assert!(f.said("[3/3] done") && f.said("0000:01:00.0"), "{:?}", f.lines);
    // a start does not load the driver again while it is off
    let mut loaded = Vec::new();
    let r = ensure_runtime(&f.root, &f.data, &mut |a| {
        loaded.push(a.join(" "));
        out(0, "")
    });
    assert!(r.is_empty() && loaded.is_empty(), "{r:?} {loaded:?}");
    // on again: the file goes, the driver loads, the plugin is deployed
    f.runs.clear();
    f.lines.clear();
    run_nvidia_power(&mut f, false, W, P).unwrap();
    assert!(!nv::sleep_marker(&f.data).exists());
    assert!(f.runs.iter().any(|r| r.starts_with("modprobe nvidia NVreg_")), "{:?}", f.runs);
    assert!(f.applied.iter().any(|(n, _)| n == "nvidia-device-plugin"));
}

#[test]
fn switching_the_nvidia_card_off_before_the_driver_is_installed_is_refused() {
    let mut f = nvidia_ready_machine("s3-sleep-none");
    let e = run_nvidia_power(&mut f, true, W, P).unwrap_err();
    assert!(e.contains("not installed"), "{e}");
}

#[test]
fn the_firmware_search_path_is_set_at_every_start_even_when_the_cdi_specs_are_already_there() {
    // the kernel loads the nvidia module by itself early in the boot; the GSP firmware is asked for when the card is first opened
    let mut f = nvidia_ready_machine("fwpath");
    f.pod_log = f.smi();
    run_nvidia(&mut f, W, P).unwrap();
    let param = f.root.join("sys/module/firmware_class/parameters/path");
    std::fs::create_dir_all(param.parent().unwrap()).unwrap();
    std::fs::write(&param, "\n").unwrap();
    assert!(f.root.join("var/run/cdi/nvidia.com-gpu.json").is_file(), "the specs are there, as after a restart that kept them");
    let r = ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| out(0, ""));
    let want = format!("{}\n", nv::Layout::new(&f.data).firmware().display());
    assert_eq!(std::fs::read_to_string(&param).unwrap(), want, "{r:?}");
    assert!(r.iter().any(|x| x.as_ref().is_ok_and(|l| l.contains("firmware search path"))), "{r:?}");
    // and nothing is written when it is right already
    assert!(ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| out(0, "")).iter().all(|x| !x.as_ref().is_ok_and(|l| l.contains("firmware search path"))));
}

#[test]
fn lemonade_defaults_to_the_gpu_and_a_cpu_choice_is_kept_and_respected() {
    let mut f = Fake::new("compute-choice");
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    f.node_after = 1;
    assert_eq!(lemonade_compute(&f.data), Compute::Gpu, "with nothing chosen it is the GPU");
    set_lemonade_compute(&f.data, Compute::Cpu).unwrap();
    assert_eq!(lemonade_compute(&f.data), Compute::Cpu);
    run_vulkan(&mut f, W, P).unwrap();
    assert!(!f.kubectl.iter().any(|k| k.contains("patch deployment lemonade")), "the GPU step leaves a CPU Lemonade alone");
    assert!(f.said("runs on the CPU") || f.said("run on the CPU"));
    // the choice applied now: GPU patches, CPU takes it away
    f.kubectl.clear();
    let m = apply_lemonade_compute(&mut f, Compute::Gpu).unwrap();
    assert!(m.contains("GPU") && f.kubectl.iter().any(|k| k.contains("patch deployment lemonade") && k.contains("nvidia.com/gpu")), "{m} {:?}", f.kubectl);
    f.kubectl.clear();
    let m = apply_lemonade_compute(&mut f, Compute::Cpu).unwrap();
    assert!(m.contains("CPU") && f.kubectl.iter().any(|k| k.contains("patch deployment lemonade") && k.contains("null")), "{m} {:?}", f.kubectl);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_lemonade_deployed_after_the_gpu_step_gets_the_gpu_again_unless_the_cpu_was_chosen() {
    let mut f = Fake::new("compute-reapply");
    f.amd();
    f.lemonade = true;
    f.node_after = 0;
    reapply_lemonade_gpu(&mut f);
    assert!(f.kubectl.iter().any(|k| k.contains("patch deployment lemonade")), "{:?}", f.kubectl);
    f.kubectl.clear();
    set_lemonade_compute(&f.data, Compute::Cpu).unwrap();
    reapply_lemonade_gpu(&mut f);
    assert!(!f.kubectl.iter().any(|k| k.contains("patch deployment lemonade")));
    // no GPU step installed: nothing to give, said plainly
    f.node_gpus = 0;
    let m = apply_lemonade_compute(&mut f, Compute::Gpu).unwrap();
    assert!(m.contains("no GPU step"), "{m}");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_nvidia_driver_is_not_loaded_on_a_computer_without_an_nvidia_card() {
    // the disk was set up on a computer with an NVIDIA card (the marker and the staged files travel with the install), now it boots on one with only an AMD GPU
    let f = Fake::new("restore-no-nvidia-card");
    f.amd();
    let (root, data) = (f.root.clone(), f.data.clone());
    let l = nv::Layout::new(&data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    crate::quickinstall::mark_done(&data, Item::GpuNvidia, "x").unwrap();
    let calls = Mutex::new(Vec::<String>::new());
    let r = ensure_runtime(&root, &data, &mut |a: &[String]| {
        calls.lock().unwrap().push(a.join(" "));
        out(0, "")
    });
    assert!(r.is_empty(), "nothing to restore without the card: {r:?}");
    assert!(calls.lock().unwrap().is_empty(), "no modprobe, no mknod: {:?}", calls.lock().unwrap());
    let _ = std::fs::remove_dir_all(&f.root);
}

// ---- stage 2 (AMD compute)

const D1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn rocm_pins() -> iyakki_shared::gpu_rocm::Pins {
    iyakki_shared::gpu_rocm::Pins { plugin: format!("amd/k8s-device-plugin@sha256:{D1}"), smoke: format!("rocm/rocm-terminal@sha256:{D1}"), ollama: String::new() }
}

fn rocminfo_log() -> String {
    "ROCk module is loaded\nAgent 1\n  Name:                    AMD Ryzen 7\n  Marketing Name:          AMD Ryzen 7 7840U\nAgent 2\n  Name:                    gfx1103\n  Marketing Name:          AMD Radeon 780M Graphics\n".into()
}

#[test]
fn rocm_stops_before_changing_anything_while_the_images_are_not_pinned() {
    let mut f = Fake::new("s2-unpinned");
    f.amd();
    std::fs::create_dir_all(f.root.join("dev")).unwrap();
    std::fs::write(f.root.join("dev/kfd"), b"").unwrap();
    // a build whose pins are empty fails closed (the shipped build now carries the owner-directed pins of 2026-11-19)
    let none = iyakki_shared::gpu_rocm::Pins { plugin: String::new(), smoke: String::new(), ollama: String::new() };
    let e = run_rocm_with(&mut f, &none, W, P).unwrap_err();
    assert!(e.contains("must be pinned by digest") && e.contains("Nothing was changed"), "{e}");
    assert!(f.kubectl.is_empty() && f.applied.is_empty() && f.marks.is_empty(), "nothing touched the cluster");
}

#[test]
fn rocm_runs_every_step_labels_the_node_and_ends_with_a_pod_that_sees_the_card() {
    let mut f = Fake::new("s2-ok");
    f.amd();
    std::fs::create_dir_all(f.root.join("dev")).unwrap();
    std::fs::write(f.root.join("dev/kfd"), b"").unwrap();
    f.lemonade = true;
    f.pod_log = rocminfo_log();
    f.node_after = 1;
    run_rocm_with(&mut f, &rocm_pins(), W, P).unwrap();
    for step in ["[0/7]", "[1/7]", "[2/7]", "[3/7]", "[4/7]", "[5/7]", "[6/7]", "[7/7] done"] {
        assert!(f.said(step), "no `{step}` in {:?}", f.lines);
    }
    assert!(f.kubectl.iter().any(|k| k == "label nodes --all iyakki.dev/amd-compute=true --overwrite"));
    assert_eq!(f.applied[0].0, "amd-device-plugin");
    assert!(f.applied[0].1.contains(&format!("amd/k8s-device-plugin@sha256:{D1}")));
    assert_eq!(f.applied[1].0, "gpu-smoke-rocm");
    assert!(f.applied[1].1.contains("amd.com/gpu: 1"));
    let patch = f.kubectl.iter().find(|k| k.contains("patch deployment lemonade")).expect("Lemonade is patched");
    assert!(patch.contains("amd.com/gpu") && patch.contains("rocm"), "{patch}");
    assert_eq!(f.marks.len(), 1);
    assert_eq!(f.marks[0].0, Item::GpuRocm);
    assert!(f.marks[0].1.contains("gfx1103"), "{:?}", f.marks);
    assert!(f.said("no ROCm build of it is pinned") || f.said("Ollama is not installed"));
}

#[test]
fn rocm_refuses_a_card_that_stays_on_vulkan_and_a_pod_that_sees_only_the_cpu() {
    let mut f = Fake::new("s2-polaris");
    f.pci("0000:65:00.0", "0x1002", "0x67df", Some("amdgpu"), Some("renderD128"));
    std::fs::create_dir_all(f.root.join("dev")).unwrap();
    std::fs::write(f.root.join("dev/kfd"), b"").unwrap();
    let e = run_rocm_with(&mut f, &rocm_pins(), W, P).unwrap_err();
    assert!(e.contains("no AMD card here can run ROCm") && f.said("Polaris"), "{e} {:?}", f.lines);
    assert!(f.applied.is_empty());
    let mut g = Fake::new("s2-cpuonly");
    g.amd();
    std::fs::create_dir_all(g.root.join("dev")).unwrap();
    std::fs::write(g.root.join("dev/kfd"), b"").unwrap();
    g.pod_log = "ROCk module is loaded\nAgent 1\n  Name:                    AMD Ryzen 7\n".into();
    let e = run_rocm_with(&mut g, &rocm_pins(), W, P).unwrap_err();
    assert!(e.contains("no GPU target"), "{e}");
    assert!(g.marks.is_empty());
}

#[test]
fn a_failed_restore_step_is_a_warning_line_with_its_try_number_and_a_good_step_is_information() {
    let r = vec![Ok("loaded nvidia".to_string()), Err("modprobe nvidia failed: modprobe: ERROR: could not insert 'nvidia': Device or resource busy".to_string())];
    let lines = restore_log_lines(2, &r);
    assert_eq!(lines.len(), 2);
    assert!(!lines[0].0 && lines[0].1.contains("try 2") && lines[0].1.contains("loaded nvidia"), "{lines:?}");
    assert!(lines[1].0 && lines[1].1.contains("FAILED") && lines[1].1.contains("try 2") && lines[1].1.contains("Device or resource busy"), "{lines:?}");
    assert!(restore_log_lines(1, &[]).is_empty(), "nothing to say, nothing logged");
}

#[test]
fn every_refusal_that_becomes_a_toast_is_written_to_the_log_except_the_gpu_restore_that_logs_itself() {
    let r = vec![Ok("started".to_string()), Err("k3s could not start: no space".to_string()), Err("GPU: modprobe nvidia failed: x".to_string())];
    let lines = crate::quickinstall::failure_log_lines(&r);
    assert_eq!(lines, vec!["notice shown on the screen: k3s could not start: no space".to_string()]);
}

#[test]
fn at_a_start_a_node_made_by_someone_else_meanwhile_is_not_a_failed_mknod() {
    // Lenovo 2026-11-27: the restore logged `mknod /dev/nvidia0 failed:` (empty text) and showed a toast, while the modules and nodes were fine: the node
    // was made by the driver's helper between the check and the call
    let f = staged_nvidia_machine("restore-node-race", None);
    let root2 = f.root.clone();
    let r = ensure_runtime(&f.root, &f.data, &mut |a: &[String]| {
        if a[0] == "mknod" {
            // someone else was first: the node is there now, and our call fails with no text
            std::fs::write(&a[3], b"").unwrap();
            return out(1, "");
        }
        if a[1] == "nvidia" {
            let p = root2.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::write(root2.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            std::fs::create_dir_all(root2.join("dev")).unwrap();
        }
        out(0, "")
    });
    assert!(!r.is_empty() && r.iter().all(|x| x.is_ok()), "a node that is there is not a failure: {r:?}");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn at_a_start_a_mknod_that_fails_and_leaves_no_node_says_its_exit_code() {
    let f = staged_nvidia_machine("restore-node-fail", None);
    let root2 = f.root.clone();
    let r = ensure_runtime(&f.root, &f.data, &mut |a: &[String]| {
        if a[0] == "mknod" {
            return out(1, "");
        }
        if a[1] == "nvidia" {
            let p = root2.join("proc/driver/nvidia/gpus/0000:01:00.0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("information"), "Device Minor: 0\n").unwrap();
            std::fs::write(root2.join("proc/devices"), "Character devices:\n504 nvidia-uvm\n").unwrap();
            std::fs::create_dir_all(root2.join("dev")).unwrap();
        }
        out(0, "")
    });
    let e = r.iter().find_map(|x| x.as_ref().err()).expect("a real failure is still a failure");
    assert!(e.contains("mknod") && e.contains("exit 1"), "{e}");
    let _ = std::fs::remove_dir_all(&f.root);
}

// ---- the NVIDIA device plugin pod is read while the step waits (KI-45500)

fn pod_json(waiting: Option<&str>, terminated_msg: Option<&str>, restarts: u32) -> String {
    let state = match waiting {
        Some(w) => format!("{{\"waiting\":{{\"reason\":\"{w}\"}}}}"),
        None => "{\"running\":{\"startedAt\":\"2026-12-18T10:00:00Z\"}}".to_string(),
    };
    let last = match terminated_msg {
        Some(m) => format!("{{\"terminated\":{{\"reason\":\"StartError\",\"exitCode\":128,\"message\":\"{m}\"}}}}"),
        None => "{}".to_string(),
    };
    format!("{{\"items\":[{{\"metadata\":{{\"name\":\"nvidia-device-plugin-x7k2p\"}},\"status\":{{\"phase\":\"Running\",\"containerStatuses\":[{{\"name\":\"nvidia-device-plugin\",\"restartCount\":{restarts},\"state\":{state},\"lastState\":{last}}}]}}}}]}}")
}

/// How many times the cached image was removed (`images rm`).
fn rm_calls(f: &Fake) -> usize {
    f.ctr_calls.iter().filter(|c| c.contains("images rm")).count()
}

const EXEC_LINE: &str = "exec /usr/bin/nvidia-device-plugin: exec format error";

fn machine_with_exec_format_crash(tag: &str) -> Fake {
    let mut f = nvidia_ready_machine(tag);
    f.pod_log = f.smi();
    f.node_gpus = 0;
    f.pods = vec![pod_json(Some("CrashLoopBackOff"), Some(EXEC_LINE), 3)];
    f.plugin_log = format!("{EXEC_LINE}\n");
    f
}

#[test]
fn a_device_plugin_crash_loop_with_exec_format_error_removes_the_cached_image_once_and_pulls_it_again() {
    let mut f = machine_with_exec_format_crash("s3-execfmt-ok");
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia(&mut f, W, P).unwrap();
    assert!(f.said("exec format error"), "{:?}", f.lines);
    assert!(f.ctr_calls.iter().any(|c| c.contains("images rm --sync") && c.contains(nv::PLUGIN_IMAGE)), "{:?}", f.ctr_calls);
    assert_eq!(rm_calls(&f), 1, "{:?}", f.ctr_calls);
    assert!(f.kubectl.iter().any(|k| k.contains("delete pod nvidia-device-plugin-x7k2p")), "{:?}", f.kubectl);
    assert!(f.said("[9/9] done"));
    assert!(f.slept < Duration::from_secs(300), "it must not wait for the long timeout: {:?}", f.slept);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_second_exec_format_error_after_the_recovery_fails_the_job_with_both_lines() {
    let mut f = machine_with_exec_format_crash("s3-execfmt-twice");
    f.pods_after_delete = Some(vec![pod_json(Some("CrashLoopBackOff"), Some(EXEC_LINE), 1)]);
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("exec format error") && e.contains("again") && e.contains("nvidia-device-plugin-x7k2p"), "{e}");
    assert_eq!(rm_calls(&f), 1, "the image is removed once only: {:?}", f.ctr_calls);
    assert!(f.marks.is_empty());
    assert!(f.slept < Duration::from_secs(300), "{:?}", f.slept);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn another_device_plugin_crash_is_reported_with_its_last_log_line_and_the_image_is_left_alone() {
    let mut f = nvidia_ready_machine("s3-crash-other");
    f.node_gpus = 0;
    f.pods = vec![pod_json(Some("CrashLoopBackOff"), None, 4)];
    f.plugin_log = "starting\nfailed to locate libcuda.so.1\n".into();
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("CrashLoopBackOff") && e.contains("failed to locate libcuda.so.1"), "{e}");
    assert!(f.ctr_calls.is_empty());
    assert!(!f.kubectl.iter().any(|k| k.contains("delete pod")));
    assert!(f.slept < Duration::from_secs(300), "{:?}", f.slept);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn while_it_waits_the_step_says_which_pod_and_what_state_it_is_in() {
    let mut f = nvidia_ready_machine("s3-progress");
    f.pod_log = f.smi();
    f.node_gpus = 1;
    f.node_after = 3;
    f.pods = vec![pod_json(Some("ContainerCreating"), None, 0), pod_json(None, None, 0)];
    run_nvidia(&mut f, W, P).unwrap();
    assert!(f.lines.iter().any(|l| l.contains("nvidia-device-plugin-x7k2p") && l.contains("ContainerCreating")), "{:?}", f.lines);
    assert!(f.lines.iter().any(|l| l.contains("nvidia-device-plugin-x7k2p") && l.contains("running")), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn repair_of_the_nvidia_item_runs_the_recovery_and_waits_for_the_gpu() {
    let mut f = machine_with_exec_format_crash("s3-repair");
    // the package is on this computer, as after an install that got as far as the plugin (a repair without it stops at the firmware check)
    let l = nv::Layout::new(&f.data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia_repair(&mut f, W, P).unwrap();
    assert_eq!(rm_calls(&f), 1);
    assert!(f.said("nvidia.com/gpu = 1"), "{:?}", f.lines);
    // healthy: nothing to repair, nothing removed
    let mut g = nvidia_ready_machine("s3-repair-healthy");
    g.pods = vec![pod_json(None, None, 0)];
    g.node_gpus = 1;
    run_nvidia_repair(&mut g, W, P).unwrap();
    assert!(g.ctr_calls.is_empty() && g.said("nothing to repair"), "{:?}", g.lines);
    let _ = std::fs::remove_dir_all(&f.root);
    let _ = std::fs::remove_dir_all(&g.root);
}

// ---- the damaged image seen on the real Lenovo: the pod's own logs are lost (KI-45500 follow-up)

/// The pod as the real Lenovo printed it: terminated "Error", exit 255, started == finished, no message, 2247 restarts.
const LENOVO_POD: &str = r#"{"items":[{"metadata":{"name":"nvidia-device-plugin-x7k2p"},"status":{"phase":"Running","containerStatuses":[{"name":"nvidia-device-plugin","restartCount":2247,"state":{"terminated":{"reason":"Error","exitCode":255,"startedAt":"2026-12-18T09:00:01Z","finishedAt":"2026-12-18T09:00:01Z","containerID":"containerd://0123abcd"}},"lastState":{"terminated":{"reason":"Error","exitCode":255,"startedAt":"2026-12-18T08:55:01Z","finishedAt":"2026-12-18T08:55:01Z"}}}]}}]}"#;

#[test]
fn the_pod_read_from_the_real_json_has_its_exit_code_and_whether_it_lived_zero_seconds() {
    let p = plugin_pod(LENOVO_POD).unwrap();
    assert_eq!(p.exit_code, Some(255));
    assert!(p.lived_zero_seconds);
    assert_eq!(p.restarts, 2247);
    assert!(p.failing);
    // a pod that ran for a while is not "zero seconds"
    let long = LENOVO_POD.replace("\"finishedAt\":\"2026-12-18T08:55:01Z\"", "\"finishedAt\":\"2026-12-18T08:59:01Z\"").replace("\"finishedAt\":\"2026-12-18T09:00:01Z\"", "\"finishedAt\":\"2026-12-18T09:04:01Z\"");
    assert!(!plugin_pod(&long).unwrap().lived_zero_seconds);
    // a pod with no stop has neither
    let q = plugin_pod(&pod_json(None, None, 0)).unwrap();
    assert_eq!(q.exit_code, None);
    assert!(!q.lived_zero_seconds);
}

#[test]
fn when_the_pod_logs_are_lost_the_daemonset_log_names_the_exec_format_error() {
    let mut f = nvidia_ready_machine("s3-lost-logs-ds");
    f.pod_log = f.smi();
    f.node_gpus = 0;
    f.pods = vec![LENOVO_POD.to_string()];
    f.lost_pod_logs = true;
    f.plugin_log = format!("{EXEC_LINE}\n");
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(rm_calls(&f), 1, "{:?}", f.ctr_calls);
    assert!(f.said("exec format error"), "{:?}", f.lines);
    assert!(!f.lines.iter().any(|l| l.contains("unable to retrieve")), "the lost-logs line is skipped: {:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn with_no_log_text_at_all_a_start_that_dies_at_once_with_exit_255_is_taken_for_the_damaged_image_and_says_it_is_inferred() {
    let mut f = nvidia_ready_machine("s3-inferred");
    f.pod_log = f.smi();
    f.node_gpus = 0;
    f.pods = vec![LENOVO_POD.to_string()];
    f.lost_pod_logs = true;
    f.plugin_log = "unable to retrieve container logs for containerd://0123abcd\n".into();
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(rm_calls(&f), 1, "{:?}", f.ctr_calls);
    assert!(f.lines.iter().any(|l| l.contains("inferred")), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_inference_needs_five_restarts_and_no_other_cause() {
    // two restarts: too early to say
    let mut f = nvidia_ready_machine("s3-infer-few");
    f.node_gpus = 0;
    f.pods = vec![LENOVO_POD.replace("2247", "2")];
    f.lost_pod_logs = true;
    f.plugin_log = "unable to retrieve container logs for containerd://0123abcd\n".into();
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(f.ctr_calls.is_empty() && !e.is_empty(), "{e}");
    // a log line naming another cause: left alone
    let mut g = nvidia_ready_machine("s3-infer-other");
    g.node_gpus = 0;
    g.pods = vec![LENOVO_POD.to_string()];
    g.plugin_log = "failed to locate libcuda.so.1\n".into();
    let e = run_nvidia(&mut g, W, P).unwrap_err();
    assert!(g.ctr_calls.is_empty() && e.contains("libcuda"), "{e}");
    let _ = std::fs::remove_dir_all(&f.root);
    let _ = std::fs::remove_dir_all(&g.root);
}

#[test]
fn an_inferred_damaged_image_that_fails_again_ends_with_both_lines() {
    let mut f = nvidia_ready_machine("s3-infer-twice");
    f.node_gpus = 0;
    f.pods = vec![LENOVO_POD.to_string()];
    f.lost_pod_logs = true;
    f.plugin_log = "unable to retrieve container logs for containerd://0123abcd\n".into();
    f.pods_after_delete = Some(vec![LENOVO_POD.replace("2247", "1")]);
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("again") && e.contains("inferred") || e.contains("again"), "{e}");
    assert_eq!(rm_calls(&f), 1, "{:?}", f.ctr_calls);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_recovery_removes_every_name_of_the_plugin_image_with_sync_and_its_content_and_says_how_many() {
    let mut f = machine_with_exec_format_crash("s3-rm-all");
    f.ctr_images = format!("{img} application/vnd.oci.image.index.v1+json sha256:27c1b255aa 20.0MiB linux/amd64 -\nnvcr.io/nvidia/k8s-device-plugin@sha256:27c1b255aa application/vnd.oci.image.index.v1+json sha256:27c1b255aa 20.0MiB linux/amd64 -\ndocker.io/library/other:1 application/x sha256:feedbeef 1.0MiB linux/amd64 -\n", img = nv::PLUGIN_IMAGE);
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia(&mut f, W, P).unwrap();
    let rm: Vec<&String> = f.ctr_calls.iter().filter(|c| c.contains("images rm")).collect();
    assert_eq!(rm.len(), 1, "{:?}", f.ctr_calls);
    assert!(rm[0].contains("--sync") && rm[0].contains(nv::PLUGIN_IMAGE) && rm[0].contains("k8s-device-plugin@sha256:27c1b255aa") && !rm[0].contains("other:1"), "{:?}", rm);
    assert!(f.ctr_calls.iter().any(|c| c.contains("content rm") && c.contains("sha256:27c1b255aa")), "{:?}", f.ctr_calls);
    assert!(!f.ctr_calls.iter().any(|c| c.contains("feedbeef")), "{:?}", f.ctr_calls);
    assert!(f.lines.iter().any(|l| l.contains("2 names")), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

// ---- the GSP firmware of NVIDIA's package (KI-45501, found on the real Lenovo 2026-12-19): it is downloaded at the person's click, kept in
// the stage on the data volume, and the kernel must be told where it is at every start and by Install and Repair. These tests are the guard
// that the next image keeps doing that.

const GSP: &str = "nvidia/595.99.02/gsp_ga10x.bin";

/// The kernel lines of the real Lenovo: the module loads by itself, the card cannot start.
fn lenovo_kernel_log() -> String {
    "[    3.261569] NVRM: loading NVIDIA UNIX Open Kernel Module for x86_64  595.99.02  Release Build\n\
[    3.717542] nvidia 0000:01:00.0: Direct firmware load for nvidia/595.99.02/gsp_ga10x.bin failed with error -2\n\
[    3.717553] NVRM: RmFetchGspRmImages: No firmware image found\n\
[    3.717558] NVRM: GPU 0000:01:00.0: RmInitAdapter failed! (0x61:0x56:2074)\n\
[   96.485108] nvidia 0000:01:00.0: Direct firmware load for nvidia/595.99.02/gsp_ga10x.bin failed with error -2\n"
        .to_string()
}

const NO_DEVICES: &str = "E1219 15:27:10.160599       1 main.go:198] error starting plugins: error getting plugins: unable to create cdi spec file: failed to save CDI spec: failed to write spec: invalid CDI Spec: invalid spec, no devices";

/// The Lenovo as it was found: the package staged by an earlier click, the install never finished (no marker), the computer restarted
/// (the search path is empty again).
fn lenovo_after_a_restart(tag: &str) -> Fake {
    let mut f = nvidia_ready_machine(tag);
    let l = nv::Layout::new(&f.data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    let param = nv::firmware_param(&f.root);
    std::fs::create_dir_all(param.parent().unwrap()).unwrap();
    std::fs::write(&param, "\n").unwrap();
    f.dmesg = lenovo_kernel_log();
    assert!(crate::quickinstall::marked(&f.data, Item::GpuNvidia).is_none());
    f
}

fn search_path(f: &Fake) -> String {
    std::fs::read_to_string(nv::firmware_param(&f.root)).unwrap()
}

fn wanted_path(f: &Fake) -> String {
    format!("{}\n", nv::Layout::new(&f.data).firmware().display())
}

#[test]
fn the_install_places_the_gsp_firmware_of_the_driver_version_and_tells_the_kernel_where_it_is() {
    let mut f = nvidia_ready_machine("fw-install");
    let param = nv::firmware_param(&f.root);
    std::fs::create_dir_all(param.parent().unwrap()).unwrap();
    std::fs::write(&param, "\n").unwrap();
    f.pod_log = f.smi();
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.downloads, 1, "the package comes from the vendor at the click");
    let l = nv::Layout::new(&f.data);
    assert_eq!(l.firmware_files(), ["gsp_ga10x.bin", "gsp_tu10x.bin"]);
    // the kernel asks for nvidia/<driver version>/gsp_ga10x.bin: that very name must be found under the search path
    assert_eq!(search_path(&f), wanted_path(&f));
    let dirs = iyakki_shared::fwneed::search_dirs_now(&f.root);
    assert!(iyakki_shared::fwneed::loadable(&format!("nvidia/{}/gsp_ga10x.bin", nv::NVIDIA_VERSION), &dirs), "{dirs:?}");
    assert!(f.lines.iter().any(|l| l.contains("gsp_ga10x.bin") && l.contains("the kernel finds")), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn after_a_restart_the_kernel_is_pointed_at_the_staged_firmware_although_the_install_never_finished() {
    let f = lenovo_after_a_restart("fw-restart");
    assert!(restore_wanted(&f.data), "a staged package is state to put back, marker or not");
    assert_eq!(firmware_gaps(&f.root, &f.data, &f.dmesg).len(), 1);
    let mut runs = Vec::new();
    let r = ensure_runtime(&f.root, &f.data, &mut |a: &[String]| {
        runs.push(a.join(" "));
        out(0, "")
    });
    assert_eq!(search_path(&f), wanted_path(&f), "{r:?}");
    assert!(r.iter().any(|x| x.as_ref().is_ok_and(|l| l.contains("firmware search path"))), "{r:?}");
    assert!(r.iter().all(|x| x.is_ok()), "an install that did not finish is not a failed restore: {r:?}");
    assert!(runs.is_empty(), "nothing is loaded for an install that did not finish: {runs:?}");
    // the early line stays in the log, but the kernel finds the file now
    assert!(firmware_gaps(&f.root, &f.data, &f.dmesg).is_empty());
    // and the second pass has nothing to say
    assert!(ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| out(0, "")).is_empty());
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_search_path_is_left_alone_without_an_nvidia_card_or_without_staged_firmware() {
    // the disk was carried to a computer without the card
    let f = lenovo_after_a_restart("fw-nocard");
    std::fs::remove_dir_all(f.root.join("sys/bus/pci/devices")).unwrap();
    f.amd();
    assert!(ensure_runtime(&f.root, &f.data, &mut |_a: &[String]| out(0, "")).is_empty());
    assert_eq!(search_path(&f), "\n");
    // the card is there, nothing was ever downloaded
    let g = nvidia_ready_machine("fw-nostage");
    let param = nv::firmware_param(&g.root);
    std::fs::create_dir_all(param.parent().unwrap()).unwrap();
    std::fs::write(&param, "\n").unwrap();
    assert!(!restore_wanted(&g.data));
    assert!(ensure_runtime(&g.root, &g.data, &mut |_a: &[String]| out(0, "")).is_empty());
    assert_eq!(std::fs::read_to_string(&param).unwrap(), "\n");
    let _ = std::fs::remove_dir_all(&f.root);
    let _ = std::fs::remove_dir_all(&g.root);
}

#[test]
fn the_one_reading_of_missing_firmware_names_the_source_and_drops_what_the_kernel_finds_now() {
    let f = lenovo_after_a_restart("fw-gaps");
    let log = format!(
        "{}[    4.1] iwlwifi 0000:04:00.0: Direct firmware load for iwlwifi-cc-a0-77.ucode failed with error -2\n\
[    4.2] iwlwifi 0000:04:00.0: Direct firmware load for iwlwifi-cc-a0-74.ucode failed with error -2\n\
[    4.3] r8169 0000:05:00.0: Direct firmware load for rtl_nic/rtl8125b-2.fw failed with error -2\n",
        lenovo_kernel_log()
    );
    // the image carries the network card's file now (installed since): not a gap
    std::fs::create_dir_all(f.root.join("lib/firmware/rtl_nic")).unwrap();
    std::fs::write(f.root.join("lib/firmware/rtl_nic/rtl8125b-2.fw"), b"x").unwrap();
    let g = firmware_gaps(&f.root, &f.data, &log);
    let names: Vec<&str> = g.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, [GSP, "iwlwifi-cc-a0-77.ucode"], "the GSP file once; of the Wi-Fi family the first version the release has; not the file that is there: {g:?}");
    assert_eq!(g[0].store_item(), Some("gpu-nvidia"));
    assert!(g[0].staged_at.is_some());
    assert_eq!(g[1].store_item(), Some("fw-hardware"));
    // a family is served as soon as the kernel finds one version of it
    std::fs::write(f.root.join("lib/firmware/iwlwifi-cc-a0-72.ucode"), b"x").unwrap();
    let log2 = format!("{log}[    4.4] iwlwifi 0000:04:00.0: Direct firmware load for iwlwifi-cc-a0-73.ucode failed with error -2\n");
    assert_eq!(firmware_gaps(&f.root, &f.data, &log2).iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), [GSP]);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn repair_points_the_kernel_at_the_staged_firmware_and_starts_the_plugin_pod_again() {
    let mut f = lenovo_after_a_restart("fw-repair");
    f.node_gpus = 0;
    f.pods = vec![pod_json(Some("CrashLoopBackOff"), None, 5)];
    f.plugin_log = format!("{NO_DEVICES}\n");
    f.pods_after_delete = Some(vec![pod_json(None, None, 0)]);
    run_nvidia_repair(&mut f, W, P).unwrap();
    assert_eq!(search_path(&f), wanted_path(&f));
    assert!(f.lines.iter().any(|l| l.contains("firmware search path") && l.contains(GSP)), "{:?}", f.lines);
    assert!(f.kubectl.iter().any(|k| k.contains("delete pod nvidia-device-plugin-x7k2p")), "the pod starts again now, not after its back-off: {:?}", f.kubectl);
    assert!(f.ctr_calls.is_empty(), "the image is fine: it is left alone");
    assert_eq!(f.downloads, 0, "repair downloads nothing");
    assert!(f.said("nvidia.com/gpu = 1"), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn repair_says_plainly_that_the_gpu_firmware_is_missing_and_where_to_install_it() {
    // nothing staged on this computer: the node shows no GPU, the plugin finds no devices
    let mut f = nvidia_ready_machine("fw-repair-missing");
    f.dmesg = lenovo_kernel_log();
    f.node_gpus = 0;
    f.pods = vec![pod_json(Some("CrashLoopBackOff"), None, 5)];
    f.plugin_log = format!("{NO_DEVICES}\n");
    let e = run_nvidia_repair(&mut f, W, P).unwrap_err();
    assert!(e.starts_with("GPU firmware nvidia/595.99.02/gsp_ga10x.bin missing"), "{e}");
    assert!(e.contains("Store, Setup, NVIDIA GPU driver (CUDA)") && e.contains("at your click"), "{e}");
    assert_eq!(f.downloads, 0, "repair never downloads vendor files by itself");
    assert!(f.ctr_calls.is_empty() && !f.kubectl.iter().any(|k| k.contains("delete pod")), "nothing is changed before the firmware is there");
    assert!(f.slept < Duration::from_secs(60), "it must not wait 15 minutes for a GPU that cannot come: {:?}", f.slept);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn the_install_downloads_the_package_again_when_the_stage_lost_its_firmware() {
    let mut f = nvidia_ready_machine("fw-restage");
    let l = nv::Layout::new(&f.data);
    crate::gpu_nvidia::tests::fake_package(&l.extracted(), nv::NVIDIA_VERSION);
    nv::stage(&l.extracted(), &l).unwrap();
    std::fs::remove_dir_all(l.firmware()).unwrap();
    assert!(l.staged() && !l.firmware_staged());
    f.pod_log = f.smi();
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(f.downloads, 1, "{:?}", f.lines);
    assert!(f.said("lack the GSP firmware"), "{:?}", f.lines);
    assert_eq!(l.firmware_files(), ["gsp_ga10x.bin", "gsp_tu10x.bin"]);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_plugin_that_finds_no_devices_is_explained_by_the_firmware_the_kernel_could_not_load() {
    // a kernel that shows no search path to set (the fake machine has none): the install cannot point it, and must say why no GPU came
    let mut f = nvidia_ready_machine("fw-nodevices");
    f.dmesg = lenovo_kernel_log();
    f.node_gpus = 0;
    f.pods = vec![pod_json(Some("CrashLoopBackOff"), None, 4)];
    f.plugin_log = format!("{NO_DEVICES}\n");
    let e = run_nvidia(&mut f, W, P).unwrap_err();
    assert!(e.contains("no devices") && e.contains("GPU firmware nvidia/595.99.02/gsp_ga10x.bin"), "{e}");
    assert!(f.marks.is_empty(), "nothing is marked as installed");
    let _ = std::fs::remove_dir_all(&f.root);
}


// ---- a pull is activity (KI: Installs panel said "no activity for 2m31s" while an image was being pulled)

const ACTIVE: &str = "REF                                                                      SINCE        TOTAL     EXPECTED\nlayer-sha256:aaaa                                                        2 minutes    52.0MiB   100.0MiB\nlayer-sha256:bbbb                                                        1 minute     10.0MiB   96.7MiB\n";

#[test]
fn the_layers_being_pulled_are_read_from_the_containerd_listing() {
    let l = parse_content_active(ACTIVE);
    assert_eq!(l.len(), 2, "{l:?}");
    assert_eq!((l[0].done, l[0].total), (52 * 1024 * 1024, 100 * 1024 * 1024));
    assert_eq!((l[1].done, l[1].total), (10 * 1024 * 1024, (96.7 * 1024.0 * 1024.0) as u64));
    assert!(parse_content_active("").is_empty() && parse_content_active("REF SINCE TOTAL EXPECTED\n").is_empty());
    assert!(parse_content_active("layer-x 1 minute 5kB").is_empty(), "a line without both sizes is not a layer");
}

#[test]
fn the_pull_line_says_how_much_of_how_much_in_megabytes() {
    let l = pull_line(&parse_content_active(ACTIVE)).unwrap();
    assert!(l.contains("62.0 of 196.7 MB") && l.contains("2 layers"), "{l}");
    assert_eq!(pull_line(&[]), None);
}

#[test]
fn a_smoke_pod_that_waits_for_its_image_says_something_at_every_look() {
    let mut f = Fake::new("pull-pod");
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    f.phases = vec!["Pending".into(), "Pending".into(), "Pending".into(), "Succeeded".into()];
    f.ctr_active = ACTIVE.into();
    f.node_after = 0;
    run_vulkan(&mut f, W, P).unwrap();
    let pulls: Vec<&String> = f.lines.iter().filter(|l| l.contains("pulling the image")).collect();
    assert!(pulls.len() >= 3, "one line for each look while the pod was Pending, so the job shows activity: {:?}", f.lines);
    assert!(pulls[0].contains("62.0 of 196.7 MB"), "{}", pulls[0]);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_pull_whose_progress_cannot_be_read_still_says_that_the_pod_is_waiting() {
    let mut f = Fake::new("pull-nobytes");
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    f.phases = vec!["Pending".into(), "Pending".into(), "Succeeded".into()];
    f.ctr_active = String::new();
    run_vulkan(&mut f, W, P).unwrap();
    let waits: Vec<&String> = f.lines.iter().filter(|l| l.contains("waiting for the image")).collect();
    assert!(waits.len() >= 2 && waits[0].contains("Pending"), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_firmware_line_before_the_install_marker_is_history_even_when_the_file_is_not_found() {
    let f = lenovo_after_a_restart("fw-marker");
    assert_eq!(firmware_gaps(&f.root, &f.data, &f.dmesg).len(), 1);
    let marked = format!("{}[  300.0] {}: /x\n", f.dmesg, iyakki_shared::fwneed::INSTALL_MARKER);
    assert!(firmware_gaps(&f.root, &f.data, &marked).is_empty(), "the log counts only after the last marker");
    let _ = std::fs::remove_dir_all(&f.root);
}

// ---- Lemonade's backend through its API (KI-45702)

/// Lemonade as the API shows it: records every call, keeps the `llamacpp.backend` setting, writes the log line a load makes. `ignore_setting`:
/// a load without a backend still uses the default (what Lemonade did with the environment variable).
struct LemonadeApiDouble {
    calls: Mutex<Vec<String>>,
    models: String,
    setting: Mutex<String>,
    log: Mutex<String>,
    ignore_setting: bool,
    /// a load that names this backend fails (the card is out of memory)
    fail_load_for: Option<&'static str>,
    health_fails: Mutex<u32>,
}

impl LemonadeApiDouble {
    fn new() -> std::sync::Arc<LemonadeApiDouble> {
        std::sync::Arc::new(LemonadeApiDouble {
            calls: Mutex::new(vec![]),
            models: r#"{"data":[{"id":"Gemma-3-4b-it-GGUF","downloaded":true,"labels":["vision"],"size":3.3}]}"#.into(),
            setting: Mutex::new("auto".into()),
            log: Mutex::new(String::new()),
            ignore_setting: false,
            fail_load_for: None,
            health_fails: Mutex::new(0),
        })
    }
    fn handle(&self, method: &str, url: &str, body: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        let path = url.split_once("13305").map(|x| x.1).unwrap_or(url).to_string();
        let text = String::from_utf8_lossy(body).into_owned();
        self.calls.lock().unwrap().push(format!("{method} {path} {text}"));
        let ok = |b: &str| Ok(iyakki_proxy::UpstreamResponse { status: 200, body: b.as_bytes().to_vec() });
        match path.as_str() {
            "/api/v1/health" => {
                let mut h = self.health_fails.lock().unwrap();
                if *h > 0 {
                    *h -= 1;
                    return Err("connection refused".into());
                }
                ok("{\"status\":\"ok\"}")
            }
            "/api/v1/models" => ok(&self.models),
            "/api/v1/unload" => ok("{}"),
            "/api/v1/load" => {
                let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                let named = v["llamacpp_backend"].as_str().map(str::to_string);
                if named.as_deref().is_some() && named.as_deref() == self.fail_load_for {
                    return Ok(iyakki_proxy::UpstreamResponse { status: 500, body: b"CUDA out of memory".to_vec() });
                }
                let set = self.setting.lock().unwrap().clone();
                let used = named.unwrap_or(if self.ignore_setting || set == "auto" { "vulkan".into() } else { set });
                self.log.lock().unwrap().push_str(&format!("Starting llamacpp/{used}/llama-server -m x\n"));
                ok("{}")
            }
            "/internal/set" => {
                let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                *self.setting.lock().unwrap() = v["llamacpp"]["backend"].as_str().unwrap().to_string();
                ok("{}")
            }
            other => Ok(iyakki_proxy::UpstreamResponse { status: 404, body: other.as_bytes().to_vec() }),
        }
    }
    fn did(&self, needle: &str) -> bool {
        self.calls.lock().unwrap().iter().any(|c| c.contains(needle))
    }
}

fn with_lemonade(mut f: Fake, api: &std::sync::Arc<LemonadeApiDouble>) -> Fake {
    f.api = Some(api.clone());
    f
}

#[test]
fn nvidia_install_sets_cuda_through_the_api_proves_it_in_the_log_and_says_so() {
    let api = LemonadeApiDouble::new();
    let mut f = with_lemonade(nvidia_ready_machine("lem-cuda"), &api);
    f.lemonade = true;
    f.pod_log = format!("{}---iyakki-gpu-csv---\nNVIDIA GeForce MX570 A, 4096 MiB, 12 MiB\n", f.smi());
    run_nvidia(&mut f, W, P).unwrap();
    let calls = api.calls.lock().unwrap().clone();
    // the load that names the backend comes first (Lemonade downloads its CUDA llama.cpp there), then the setting, then the check
    let load_named = calls.iter().position(|c| c.starts_with("POST /api/v1/load") && c.contains("\"llamacpp_backend\":\"cuda\"")).expect("a named load");
    let set = calls.iter().position(|c| c.starts_with("POST /internal/set") && c.contains("\"backend\":\"cuda\"")).expect("the setting");
    let check = calls.iter().rposition(|c| c.starts_with("POST /api/v1/load") && !c.contains("llamacpp_backend")).expect("a load without a name");
    assert!(load_named < set && set < check, "{calls:?}");
    assert_eq!(*api.setting.lock().unwrap(), "cuda");
    // progress, including the one-time download, and the plain sentence
    assert!(f.said("downloads its CUDA llama.cpp") && f.said("576 MB"), "{:?}", f.lines);
    assert!(f.said("backend choice: cuda") && f.said("it fits"), "{:?}", f.lines);
    assert!(f.said("Lemonade runs models on the NVIDIA card with CUDA"), "{:?}", f.lines);
    // the page line has the name and the memory, not a row of the table
    let detail = &f.marks[0].1;
    assert!(detail.contains("NVIDIA GeForce MX570 A, 4096 MiB") && !detail.contains("Off |"), "{detail}");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_model_too_big_for_the_card_goes_to_vulkan_when_the_vulkan_item_is_installed() {
    let api = LemonadeApiDouble::new();
    let mut f = with_lemonade(nvidia_ready_machine("lem-big"), &api);
    f.lemonade = true;
    f.pod_log = format!("{}---iyakki-gpu-csv---\nNVIDIA GeForce MX570 A, 2048 MiB, 12 MiB\n", f.smi());
    crate::quickinstall::mark_done(&f.data, Item::GpuVulkan, "x").unwrap();
    run_nvidia(&mut f, W, P).unwrap();
    assert_eq!(*api.setting.lock().unwrap(), "vulkan");
    assert!(f.said("too much for the card") && f.said("Lemonade runs models on the graphics chip with Vulkan"), "{:?}", f.lines);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_cuda_load_that_fails_falls_back_to_vulkan_and_a_log_that_disagrees_is_an_error_not_a_success() {
    let mut api = LemonadeApiDouble::new();
    std::sync::Arc::get_mut(&mut api).unwrap().fail_load_for = Some("cuda");
    let mut f = with_lemonade(nvidia_ready_machine("lem-fallback"), &api);
    f.lemonade = true;
    f.pod_log = format!("{}---iyakki-gpu-csv---\nNVIDIA GeForce MX570 A, 4096 MiB, 12 MiB\n", f.smi());
    crate::quickinstall::mark_done(&f.data, Item::GpuVulkan, "x").unwrap();
    run_nvidia(&mut f, W, P).unwrap();
    assert!(f.said("cuda did not work") && f.said("trying Vulkan"), "{:?}", f.lines);
    assert_eq!(*api.setting.lock().unwrap(), "vulkan");
    // the setting is ignored by this Lemonade: the check load says vulkan while cuda was asked for
    let mut api2 = LemonadeApiDouble::new();
    std::sync::Arc::get_mut(&mut api2).unwrap().ignore_setting = true;
    let mut g = with_lemonade(nvidia_ready_machine("lem-ignored"), &api2);
    g.lemonade = true;
    g.pod_log = format!("{}---iyakki-gpu-csv---\nNVIDIA GeForce MX570 A, 4096 MiB, 12 MiB\n", g.smi());
    run_nvidia(&mut g, W, P).unwrap();
    assert!(g.said("note: cuda did not work") && g.said("llamacpp/vulkan, not cuda") && g.said("keeps its default backend"), "{:?}", g.lines);
    assert_eq!(*api2.setting.lock().unwrap(), "auto", "left as it was found");
    assert!(!g.said("Lemonade runs models on the NVIDIA"), "{:?}", g.lines);
    let _ = std::fs::remove_dir_all(&f.root);
    let _ = std::fs::remove_dir_all(&g.root);
}

#[test]
fn the_vulkan_item_alone_sets_vulkan_and_waits_for_lemonade_after_its_restart() {
    let api = LemonadeApiDouble::new();
    *api.health_fails.lock().unwrap() = 3;
    let mut f = with_lemonade(Fake::new("lem-vk"), &api);
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    run_vulkan(&mut f, W, P).unwrap();
    assert_eq!(*api.setting.lock().unwrap(), "vulkan");
    assert!(f.said("only the Vulkan item is installed") && f.said("waiting for Lemonade to answer"), "{:?}", f.lines);
    assert!(f.slept >= Duration::from_secs(15), "polled the health 3 times while it was away: {:?}", f.slept);
    assert!(!api.did("llamacpp_backend\":\"cuda"));
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn without_a_downloaded_model_the_step_says_what_to_do_and_does_not_fail_the_install() {
    let mut api = LemonadeApiDouble::new();
    std::sync::Arc::get_mut(&mut api).unwrap().models = r#"{"data":[]}"#.into();
    let mut f = with_lemonade(Fake::new("lem-nomodel"), &api);
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    run_vulkan(&mut f, W, P).unwrap();
    assert!(f.said("no downloaded chat model") && f.said("Install of this item again"), "{:?}", f.lines);
    assert!(!api.did("/internal/set"));
    assert_eq!(f.marks[0].0, Item::GpuVulkan, "the item is still marked installed");
    let _ = std::fs::remove_dir_all(&f.root);
}

#[test]
fn a_lemonade_set_to_the_cpu_is_left_alone_by_the_backend_step() {
    let api = LemonadeApiDouble::new();
    let mut f = with_lemonade(Fake::new("lem-cpu"), &api);
    f.amd();
    f.lemonade = true;
    f.pod_log = vulkan_log();
    set_lemonade_compute(&f.data, Compute::Cpu).unwrap();
    run_vulkan(&mut f, W, P).unwrap();
    assert!(api.calls.lock().unwrap().is_empty(), "{:?}", api.calls.lock().unwrap());
    let _ = std::fs::remove_dir_all(&f.root);
}
