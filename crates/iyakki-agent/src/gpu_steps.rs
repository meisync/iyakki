//! The two GPU steps of Quick install (Local models group) and the test prompt (F-GPU-01, F-GPU-03; docs/GPU-K3S.md).
//!
//! * [`run_vulkan`] ("GPU for local models (Vulkan)", stage 1): looks at the GPUs, waits for the cluster, makes the render nodes
//!   openable, deploys a generic device plugin that advertises them as `iyakki.dev/gpu`, runs a smoke pod that asks for one and lists the
//!   Vulkan devices, and gives Lemonade its GPU settings when it is deployed. No CDI and no restart of the cluster.
//! * [`run_nvidia`] ("NVIDIA GPU driver (CUDA)", stage 3): refuses early when the card or the image cannot do it, downloads the vendor
//!   files at the person's click, loads the open modules, makes the device nodes, writes the CDI spec, deploys the device plugin, waits for
//!   `nvidia.com/gpu` on the node and runs `nvidia-smi` in a pod.
//! * [`run_rocm`] ("AMD GPU compute (ROCm)", stage 2): refuses at once while the images are not pinned or the card cannot do it, labels the node,
//!   deploys AMD's device plugin, waits for `amd.com/gpu`, runs `rocminfo` in a pod and gives Lemonade (and Ollama, when its ROCm image is pinned) the card.
//! * [`ensure_runtime`] puts back, after a start, what lives in RAM: the CDI specs, the module and the device nodes.
//! * [`run_test`] sends the test prompt and reports tokens per second.
//!
//! Everything goes through [`crate::quickinstall::StepEnv`] (the cluster, the clock, the log) and [`GpuEnv`] (files under a root, programs,
//! the download); the tests give both a fake.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::gpu;
use crate::gpu_nvidia as nv;
use crate::gpu_workloads as wl;
use crate::gpucdi;
use crate::quickinstall::{Item, StepEnv};
use crate::wsexec::Out;
pub use iyakki_shared::gpu_steps::{Compute, Background, take_background, merge_background, set_background};

/// What the GPU steps do to the machine besides the cluster.
pub trait GpuEnv {
    /// The file system root (`/`; a folder in tests).
    fn root(&self) -> PathBuf;
    /// The data folder (`/var/lib/iyakki`).
    fn data(&self) -> PathBuf;
    /// The managed k3s's `--data-dir`.
    fn k3s_data(&self) -> PathBuf;
    /// The kernel log.
    fn dmesg(&mut self) -> String;
    /// Run a program (modprobe, sh, mknod): argv, timeout.
    fn run(&mut self, argv: &[String], timeout: Duration) -> Out;
    /// Download, verify and keep the vendor `.run` at `layout.run()`; progress goes to the log.
    fn download_run(&mut self, layout: &nv::Layout) -> Result<(), String>;
    /// `kubectl` against the managed cluster.
    fn kubectl(&mut self, args: &[&str]) -> Out;
    /// Ask the supervisor to restart the managed cluster.
    fn request_restart(&mut self) -> Result<(), String>;
    /// `k3s ctr ARGS` against the managed cluster's containerd (the core's own privileged route to it; the dev shell has none).
    fn ctr(&mut self, _args: &[&str]) -> Out {
        Out { code: Some(1), stderr: "the cluster's containerd cannot be reached from here".into(), ..Default::default() }
    }
    /// NVIDIA's published checksum text for the download, when it can be fetched (`None`: not reachable; the pinned value still applies).
    fn published_checksum(&mut self) -> Option<String>;
    /// Lemonade's API on this machine: the root (`http://127.0.0.1:13305`) and an HTTP client with this timeout (`None`: not reachable from here).
    fn lemonade_upstream(&mut self, _timeout: Duration) -> Option<(String, std::sync::Arc<dyn iyakki_proxy::Upstream>)> {
        None
    }
}

fn gpu_env<'a>(env: &'a mut dyn StepEnv) -> Result<&'a mut dyn GpuEnv, String> {
    env.gpu().ok_or_else(|| "the GPU steps are not available here".to_string())
}

fn argv(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn dev_dri(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join("dev/dri")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("renderD")).collect();
    v.sort();
    v
}

fn cdi_dir(root: &Path) -> PathBuf {
    root.join(gpucdi::SPEC_DIR.trim_start_matches('/'))
}

/// Which k3s server process is running: `pid:start time` of the first process whose command line is `k3s server ...`, read from `<root>/proc`.
/// A restart of the cluster changes it; the API answering (or not) for a moment is no proof that a restart happened (the install of 2026-11-26 on a
/// Lenovo Legion Pro 5 saw "not ready" for a blink, went on, and the restart came after the smoke pod ran).
pub fn k3s_marker(root: &Path) -> Option<String> {
    for e in std::fs::read_dir(root.join("proc")).ok()?.flatten() {
        let pid = e.file_name().to_string_lossy().to_string();
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let cmd = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let args: Vec<&[u8]> = cmd.split(|b| *b == 0).filter(|a| !a.is_empty()).collect();
        let is_k3s = args.first().is_some_and(|a| a.rsplit(|b| *b == b'/').next() == Some(&b"k3s"[..])) && args.get(1).is_some_and(|a| *a == b"server");
        if !is_k3s {
            continue;
        }
        let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
        let after = stat.rsplit_once(')')?.1;
        let start = after.split_whitespace().nth(19)?;
        return Some(format!("{pid}:{start}"));
    }
    None
}

/// Wait until the cluster's containerd reads CDI specs (the drop-ins are written and k3s has rendered its configuration with them) and the
/// node is Ready again. Asks for a restart once when the drop-ins are new, or when the spec folder was created after containerd started (it only
/// watches a folder that exists when it starts: the spec was written, the pod then starts without nvidia-smi, "executable file not found in $PATH",
/// found 2026-11-26 on a Lenovo Legion Pro 5).
fn make_containerd_read_cdi(env: &mut dyn StepEnv, wait: Duration, poll: Duration, spec_dir_is_new: bool) -> Result<(), String> {
    let (k3s_data, ready_cdi) = {
        let g = gpu_env(env)?;
        (g.k3s_data(), gpucdi::cluster_cdi_enabled(&g.k3s_data()))
    };
    let changed = gpucdi::ensure_dropins(&k3s_data)?;
    if ready_cdi && !changed && !spec_dir_is_new {
        env.say("the cluster's containerd reads CDI specs already");
        return Ok(());
    }
    env.say(if spec_dir_is_new && !changed { "the CDI spec folder was created just now, after the cluster's containerd started: the cluster restarts once so that its containerd watches it" } else if changed { "containerd needs a small setting (CDI on): written as a drop-in in the cluster's data folder; the cluster restarts once" } else { "the cluster has not read the CDI setting yet; restarting it once" });
    let root = gpu_env(env)?.root();
    let before = k3s_marker(&root);
    gpu_env(env)?.request_restart()?;
    // the restart is asynchronous (a request file the service picks up): when CDI is already on, nothing in the configuration changes, so "enabled and
    // ready" is true at once, before the restart has happened, and the next step would run on the old containerd (the smoke pod then had no nvidia-smi).
    // Wait until the k3s server process is a different one, and say so when it never is.
    if ready_cdi && !changed {
        match before {
            Some(old) => {
                let fast = poll.min(Duration::from_secs(2));
                let mut down_waited = Duration::ZERO;
                let budget = wait.min(Duration::from_secs(300));
                loop {
                    match k3s_marker(&root) {
                        Some(now) if now != old => break,
                        _ if down_waited >= budget => {
                            return Err(format!("the cluster was asked to restart so that its containerd watches the CDI spec folder, but the k3s server (process {old}) was still the same after {} s (the restart request was not picked up; restart it by hand and run this again)", budget.as_secs()));
                        }
                        _ => {}
                    }
                    env.sleep(fast);
                    down_waited += fast;
                }
            }
            None => env.say("the k3s server process could not be found to tell when it restarted; waiting for the cluster to answer again"),
        }
    }
    // a restart takes the API server away for a while: wait for the configuration to be rendered again, then for Ready
    let mut waited = Duration::ZERO;
    env.sleep(poll);
    loop {
        let (enabled, ready) = (gpucdi::cluster_cdi_enabled(&k3s_data), env.cluster_ready());
        if enabled && ready {
            return Ok(());
        }
        if waited >= wait {
            return Err(format!("the cluster did not come back with CDI on after {} minutes (is its containerd configuration in {} rendered with the drop-in? docs/GPU-K3S.md, troubleshooting)", wait.as_secs() / 60, gpucdi::containerd_dir(&k3s_data).display()));
        }
        env.sleep(poll);
        waited += poll;
    }
}

/// Create a smoke pod, wait for it to finish, read its log, delete it. Returns the log.
fn run_smoke_pod(env: &mut dyn StepEnv, g: wl::Gpu, timeout: Duration, poll: Duration) -> Result<String, String> {
    let (name, manifest) = wl::smoke_pod(g);
    run_pod(env, name, &manifest, timeout, poll)
}

/// Apply a pod (with the namespace), wait until it ends, return its log and delete it again.
fn run_pod(env: &mut dyn StepEnv, name: &str, manifest: &str, timeout: Duration, poll: Duration) -> Result<String, String> {
    let _ = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "delete", "pod", name, "--ignore-not-found", "--wait=true"]);
    env.kubectl_apply(name, &wl::namespace_and(manifest))?;
    let mut waited = Duration::ZERO;
    let phase = loop {
        let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "get", "pod", name, "-o", "jsonpath={.status.phase}"]);
        let p = out.stdout.trim().to_string();
        if p == "Succeeded" || p == "Failed" {
            break p;
        }
        if waited >= timeout {
            let d = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "describe", "pod", name]);
            let tail: Vec<&str> = d.stdout.lines().rev().take(8).collect();
            let _ = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "delete", "pod", name, "--ignore-not-found", "--wait=false"]);
            return Err(format!("the smoke pod did not finish in {} minutes (phase {}); its last events: {}", timeout.as_secs() / 60, if p.is_empty() { "unknown" } else { &p }, tail.into_iter().rev().collect::<Vec<_>>().join(" | ")));
        }
        if p.is_empty() || p == "Pending" {
            say_pull(env, &p, waited);
        }
        env.sleep(poll);
        waited += poll;
    };
    let log = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "logs", name]);
    let text = format!("{}{}", log.stdout, log.stderr);
    let _ = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "delete", "pod", name, "--ignore-not-found", "--wait=false"]);
    if phase == "Failed" && text.trim().is_empty() {
        return Err("the smoke pod failed and printed nothing".into());
    }
    Ok(text)
}

/// One layer of an image being pulled, as `ctr content active` lists it: bytes read so far, bytes expected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ingest {
    pub done: u64,
    pub total: u64,
}

/// A size as containerd prints it (`52.0MiB`, `3kB`, `0B`, `1.2GiB`), in bytes.
fn parse_size(t: &str) -> Option<u64> {
    let t = t.trim();
    let at = t.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (num, unit) = t.split_at(at);
    let n: f64 = num.parse().ok()?;
    let mult: f64 = match unit.to_ascii_lowercase().as_str() {
        "b" => 1.0,
        "kb" | "kib" => 1024.0,
        "mb" | "mib" => 1024.0 * 1024.0,
        "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

/// The layers being pulled right now, from `ctr content active` (a table: REF, SINCE, then the bytes read and the bytes expected). The two sizes are
/// the last two words of a line; the smaller is what was read, the larger what is expected, so the order of the two columns does not matter.
pub fn parse_content_active(text: &str) -> Vec<Ingest> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let n = w.len();
            if n < 3 {
                return None;
            }
            let (a, b) = (parse_size(w[n - 2])?, parse_size(w[n - 1])?);
            let total = a.max(b);
            (total > 0).then_some(Ingest { done: a.min(b), total })
        })
        .collect()
}

/// The sentence for a pull in progress: how much of how much (the layers that are being pulled now), in megabytes.
pub fn pull_line(l: &[Ingest]) -> Option<String> {
    if l.is_empty() {
        return None;
    }
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let (done, total) = (l.iter().map(|i| i.done).sum::<u64>(), l.iter().map(|i| i.total).sum::<u64>());
    Some(format!("  pulling the image: {:.1} of {:.1} MB ({} layer{} now)", mb(done), mb(total), l.len(), if l.len() == 1 { "" } else { "s" }))
}

/// While a pod waits for its image: say how far the pull is (the bytes containerd has read), or at least that the pod is waiting, so the job
/// keeps showing signs of work (its log moves) and the Installs panel does not call a running pull "no activity" (KI: 2m31s on the Lenovo).
/// Nothing is fetched here: it only reads what the cluster is already doing.
fn say_pull(env: &mut dyn StepEnv, phase: &str, waited: Duration) {
    let listed = match gpu_env(env) {
        Ok(g) => g.ctr(&["-n", "k8s.io", "content", "active"]),
        Err(_) => return,
    };
    let line = if listed.code == Some(0) { pull_line(&parse_content_active(&listed.stdout)) } else { None };
    let line = line.unwrap_or_else(|| format!("  waiting for the image: the pod is {} ({} s so far)", if phase.is_empty() { "starting" } else { phase }, waited.as_secs()));
    env.say(&line);
}

fn say_lines(env: &mut dyn StepEnv, text: &str, max: usize) {
    for l in text.lines().filter(|l| !l.trim().is_empty()).take(max) {
        env.say(&format!("  {}", l.trim()));
    }
}

/// Is a Lemonade Deployment in the cluster?
fn lemonade_deployed(env: &mut dyn StepEnv) -> bool {
    match gpu_env(env) {
        Ok(g) => g.kubectl(&["-n", wl::NAMESPACE, "get", "deployment", "lemonade", "-o", "name"]).code == Some(0),
        Err(_) => false,
    }
}

/// After a GPU item patched Lemonade: set its llama.cpp backend through its API and say what was chosen (a note, never an error: the item
/// itself was proven by its smoke test). Nothing when Lemonade is not deployed or runs on the CPU by choice.
fn set_lemonade_backend(env: &mut dyn StepEnv, nvidia_installed: bool, card: Option<crate::gpu_lemonade_backend::Card>, vulkan: bool) {
    let Some(data) = env.gpu().map(|g| g.data()) else { return };
    if !lemonade_deployed(env) || lemonade_compute(&data) == Compute::Cpu {
        return;
    }
    match crate::gpu_lemonade_backend::set_backend(env, nvidia_installed, card, vulkan) {
        Ok(_) => {}
        Err(e) => env.say(&format!("  note: {e}")),
    }
}

/// Is the Ollama Deployment of Quick install in the cluster?
fn ollama_deployed(env: &mut dyn StepEnv) -> bool {
    match gpu_env(env) {
        Ok(g) => g.kubectl(&["-n", wl::NAMESPACE, "get", "deployment", crate::quickinstall::ollama_cluster::NAME, "-o", "name"]).code == Some(0),
        Err(_) => false,
    }
}

/// Give the Ollama Deployment the GPU the same way Lemonade gets it (a patch; a failure is a note, not an error).
fn patch_ollama(env: &mut dyn StepEnv, g: wl::Gpu, gid: Option<u32>) {
    if !ollama_deployed(env) {
        return;
    }
    let Ok(ge) = gpu_env(env) else { return };
    let out = ge.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", crate::quickinstall::ollama_cluster::NAME, "--type", "strategic", "-p", &wl::ollama_patch(g, gid)]);
    if out.code == Some(0) {
        env.say(&format!("  Ollama got {} too; it restarts", g.resource()));
    } else {
        env.say(&format!("  note: Ollama could not be given the GPU: {}", out.combined().trim()));
    }
}

// ------------------------------------------------------------------------------------------------ Lemonade: GPU or CPU



fn compute_file(data: &Path) -> PathBuf {
    data.join("lemonade-compute")
}

/// The person's choice for Lemonade (a file on the data volume); with none made it is the GPU.
pub fn lemonade_compute(data: &Path) -> Compute {
    // a computer with its own profile has its own choice (a computer that never chose gets the default, not another computer's choice)
    match crate::hwprofile::extra_get(data, crate::hwprofile::EXTRA_GPU) {
        Some(serde_json::Value::String(w)) => return Compute::parse(&w).unwrap_or(Compute::Gpu),
        Some(_) => return Compute::Gpu,
        None => {}
    }
    std::fs::read_to_string(compute_file(data)).ok().and_then(|t| Compute::parse(&t)).unwrap_or(Compute::Gpu)
}

/// Keep the choice for the next start and the next install.
pub fn set_lemonade_compute(data: &Path, c: Compute) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    crate::hwprofile::extra_set(data, crate::hwprofile::EXTRA_GPU, serde_json::Value::String(c.word().to_string()));
    std::fs::write(compute_file(data), format!("{}\n", c.word())).map_err(|e| e.to_string())
}

/// Put Lemonade's Deployment in line with the choice: with `Cpu` the GPU limit and backend are taken away; with `Gpu` it gets the path the cluster
/// advertises (NVIDIA first, else the Vulkan one). Says what it did; nothing to do when Lemonade is not deployed or no GPU step has been run.
pub fn apply_lemonade_compute(env: &mut dyn StepEnv, c: Compute) -> Result<String, String> {
    if !lemonade_deployed(env) {
        return Ok("Lemonade is not installed yet; the choice is kept for when it is".into());
    }
    let (root, nodes_json) = {
        let g = gpu_env(env)?;
        (g.root(), g.kubectl(&["get", "nodes", "-o", "json"]).stdout)
    };
    let patch = match c {
        Compute::Cpu => wl::lemonade_unpatch(),
        Compute::Gpu => {
            if wl::node_resource_count(&nodes_json, wl::NVIDIA_RESOURCE) > 0 {
                wl::lemonade_patch(wl::Gpu::Nvidia, None)
            } else if wl::node_resource_count(&nodes_json, wl::GPU_RESOURCE) > 0 {
                let nodes: Vec<String> = gpu::vulkan_usable(&gpu::detect(&root)).iter().filter_map(|g| g.render.clone()).collect();
                let (_, gid) = open_render_nodes(&root, &nodes);
                wl::lemonade_patch(wl::Gpu::Vulkan, gid)
            } else {
                return Ok("no GPU step is installed yet; Lemonade stays on the CPU until it is (Store -> Setup)".into());
            }
        }
    };
    let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", "lemonade", "--type", "strategic", "-p", &patch]);
    if out.code != Some(0) {
        return Err(format!("could not change where Lemonade runs: {}", out.combined().trim()));
    }
    Ok(match c {
        Compute::Gpu => "Lemonade uses the GPU; it restarts".into(),
        Compute::Cpu => "Lemonade uses the CPU; it restarts".into(),
    })
}

/// After Lemonade was (re)deployed: give it the GPU again when the person's choice is the GPU and a GPU step is installed (applying the
/// manifest again removes the patch). A note, never an error.
pub fn reapply_lemonade_gpu(env: &mut dyn StepEnv) {
    let Some(data) = env.gpu().map(|g| g.data()) else { return };
    if lemonade_compute(&data) != Compute::Gpu {
        return;
    }
    match apply_lemonade_compute(env, Compute::Gpu) {
        Ok(m) => env.say(&format!("  {m}")),
        Err(e) => env.say(&format!("  note: {e}")),
    }
}

// ------------------------------------------------------------------------------------------------ stage 1

/// Make the DRM render nodes openable by an unprivileged user (mode 0666, as render nodes are on most systems: the kernel checks the GPU
/// itself, a render node cannot change the display). Returns the nodes changed, and the group of the first (for pods that run as a user).
pub fn open_render_nodes(root: &Path, nodes: &[String]) -> (Vec<String>, Option<u32>) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut changed = Vec::new();
    let mut gid = None;
    for n in nodes {
        let p = root.join("dev/dri").join(n);
        let Ok(m) = std::fs::metadata(&p) else { continue };
        gid.get_or_insert(m.gid());
        if m.permissions().mode() & 0o006 != 0o006 && std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o666)).is_ok() {
            changed.push(n.clone());
        }
    }
    (changed, gid)
}

/// "GPU for local models (Vulkan)".
pub fn run_vulkan(env: &mut dyn StepEnv, wait: Duration, poll: Duration) -> Result<(), String> {
    let (root, dmesg) = {
        let g = gpu_env(env)?;
        (g.root(), g.dmesg())
    };
    env.say(&format!("[0/6] looking at the graphics hardware (read-only: /sys/bus/pci/devices); licence: {}", Item::GpuVulkan.licence()));
    let gpus = gpu::detect(&root);
    if gpus.is_empty() {
        return Err("no graphics device found on this machine".into());
    }
    for g in &gpus {
        let (ok, why) = gpu::vulkan_verdict(g);
        env.say(&format!("  {} {}\n      {why}", if ok { "usable:" } else { "not usable:" }, g.line()));
    }
    let usable = gpu::vulkan_usable(&gpus);
    if usable.is_empty() {
        let missing = gpu::missing_firmware(&dmesg);
        let more = if missing.is_empty() { String::new() } else { format!(" The kernel could not load: {}.", missing.join(", ")) };
        return Err(format!("none of the GPUs can run Vulkan for pods yet (reasons above).{more}"));
    }
    env.say("[1/6] checking the cluster");
    crate::quickinstall::wait_for_cluster(env, wait, poll)?;
    let nodes: Vec<String> = usable.iter().filter_map(|g| g.render.clone()).collect();
    env.say(&format!("[2/6] making the render nodes openable by pods ({})", nodes.join(", ")));
    let (changed, gid) = open_render_nodes(&root, &nodes);
    if !changed.is_empty() {
        env.say(&format!("  mode 0666 now: {}", changed.join(", ")));
    }
    env.say(&format!("[3/6] deploying the generic device plugin (Apache-2.0, squat/generic-device-plugin; the cluster pulls it now): {} as {}", nodes.join(", "), wl::GPU_RESOURCE));
    let out = env.kubectl_apply("gpu-device-plugin", &wl::generic_plugin_manifest(&nodes))?;
    say_lines(env, &out, 4);
    let mut waited = Duration::ZERO;
    loop {
        let o = gpu_env(env)?.kubectl(&["get", "nodes", "-o", "json"]);
        let n = wl::node_resource_count(&o.stdout, wl::GPU_RESOURCE);
        if n > 0 {
            env.say(&format!("  the node reports {} = {n}", wl::GPU_RESOURCE));
            break;
        }
        if waited >= Duration::from_secs(600) {
            let logs = gpu_env(env)?.kubectl(&["-n", "kube-system", "logs", "daemonset/iyakki-gpu-device-plugin", "--tail=10"]);
            return Err(format!("the node does not report {} after 10 minutes. Plugin log: {}", wl::GPU_RESOURCE, logs.combined().lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ")));
        }
        env.sleep(poll);
        waited += poll;
    }
    env.say(&format!("[4/6] smoke test: an unprivileged pod asks for one GPU and lists the Vulkan devices it sees (the first run pulls {}, about 300 MB)", wl::LLAMA_VULKAN_IMAGE));
    let log = run_smoke_pod(env, wl::Gpu::Vulkan, Duration::from_secs(1500), poll)?;
    say_lines(env, &log, 10);
    let seen = wl::smoke_ok(wl::Gpu::Vulkan, &log)?;
    env.say(&format!("  the pod sees: {seen}"));
    env.say("[5/6] Lemonade");
    let data = gpu_env(env)?.data();
    if lemonade_deployed(env) && lemonade_compute(&data) == Compute::Cpu {
        env.say("  Lemonade is set to run on the CPU; it keeps that (change it in Settings -> Models or by chat)");
    } else if lemonade_deployed(env) {
        let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", "lemonade", "--type", "strategic", "-p", &wl::lemonade_patch(wl::Gpu::Vulkan, gid)]);
        if out.code != Some(0) {
            return Err(format!("could not give Lemonade the GPU: {}", out.combined().trim()));
        }
        env.say(&format!("  Lemonade got {} and the Vulkan backend; it restarts", wl::GPU_RESOURCE));
    } else {
        env.say("  Lemonade is not installed; install it from Store -> Setup and run this step again to give it the GPU");
    }
    patch_ollama(env, wl::Gpu::Vulkan, gid);
    let nvidia_marker = crate::quickinstall::marked(&data, Item::GpuNvidia);
    set_lemonade_backend(env, nvidia_marker.is_some(), nvidia_marker.as_deref().and_then(crate::gpu_lemonade_backend::card_from_detail), true);
    let detail = format!("{} ({}); pods ask for {}: 1", usable[0].name, usable[0].render.clone().unwrap_or_default(), wl::GPU_RESOURCE);
    crate::quickinstall::mark_verified(env, Item::GpuVulkan, &detail)?;
    env.say(&format!("[6/6] done: {detail}"));
    Ok(())
}

// ------------------------------------------------------------------------------------------------ stage 3

/// The order and the early refusals: what [`run_nvidia`] looks at first. Exposed for the page and for tests.
pub fn nvidia_facts(root: &Path, data: &Path) -> nv::Facts {
    let all = gpu::detect(root);
    nv::machine_facts(root, data, &all)
}

/// Load the modules, make the nodes. Returns the GPUs the driver found.
fn load_driver(env: &mut dyn StepEnv) -> Result<Vec<(u32, Option<String>)>, String> {
    let root = gpu_env(env)?.root();
    // the kernel looks for nvidia/<version>/gsp_*.bin under the stage's firmware folder first: without it the card cannot start
    point_at_staged_firmware(env)?;
    // nouveau can be loaded without driving the card (it is loaded by alias at start and may leave the card unbound): take it out first, or the
    // two drivers compete for the same device. A card nouveau really drives was refused earlier ([`nv::Stage::NouveauInTheWay`]).
    if gpu::module_loaded(&root, "nouveau") {
        let o = gpu_env(env)?.run(&argv(&["modprobe", "-r", "nouveau"]), Duration::from_secs(60));
        if o.code == Some(0) {
            env.say("  nouveau loaded but not driving the card: unloaded");
        } else {
            env.say(&format!("  nouveau loaded but not driving the card, and it could not be unloaded (exit {}): {}; loading nvidia anyway, the next step tells whether that works", o.code.map_or("none".into(), |c| c.to_string()), o.combined().trim()));
        }
    }
    for m in ["nvidia", "nvidia-uvm"] {
        let out = gpu_env(env)?.run(&nv::modprobe_argv(m), Duration::from_secs(120));
        if out.code != Some(0) {
            let dm = gpu_env(env)?.dmesg();
            let lines = gpu::kernel_lines(&dm, &[]);
            return Err(format!("modprobe {m} failed: {} {}", out.combined().trim(), lines.into_iter().rev().take(4).collect::<Vec<_>>().join(" | ")));
        }
        env.say(&format!("  loaded {m}"));
    }
    let saved = nv::allow_power_saving(&root);
    if !saved.is_empty() {
        env.say(&format!("  power saving on for {} (the card powers down when idle)", saved.join(", ")));
    }
    match nv::loaded_version(&root) {
        Some(v) if v == nv::NVIDIA_VERSION => env.say(&format!("  the loaded driver is {v}, as pinned")),
        Some(v) => return Err(format!("the loaded NVIDIA driver is {v}, not the pinned {}: the module in this image and the vendor files differ", nv::NVIDIA_VERSION)),
        None => return Err("/proc/driver/nvidia/version is not readable: the driver did not start".into()),
    }
    let found = nv::driver_gpus(&root);
    if found.is_empty() {
        let dm = gpu_env(env)?.dmesg();
        return Err(format!("the NVIDIA driver loaded but found no GPU. Kernel lines: {}", gpu::kernel_lines(&dm, &[]).into_iter().rev().take(5).collect::<Vec<_>>().join(" | ")));
    }
    let proc_devices = std::fs::read_to_string(root.join("proc/devices")).unwrap_or_default();
    let minors: Vec<u32> = found.iter().map(|(m, _)| *m).collect();
    for n in nv::nodes_to_make(&minors, &proc_devices) {
        let path = root.join(n.path.trim_start_matches('/'));
        if path.exists() {
            continue;
        }
        let out = gpu_env(env)?.run(&argv(&["mknod", "-m", "666", &path.display().to_string(), "c", &n.major.to_string(), &n.minor.to_string()]), Duration::from_secs(10));
        if out.code != Some(0) && !path.exists() {
            return Err(format!("could not make {} (exit {}): {}", path.display(), out.code.map_or("none".into(), |c| c.to_string()), out.combined().trim()));
        }
        env.say(&format!("  made {} ({}:{})", n.path, n.major, n.minor));
    }
    Ok(found)
}

/// Write both CDI specs of the NVIDIA driver (the documented name and the device plugin's).
fn write_nvidia_specs(root: &Path, data: &Path, gpus: &[(u32, Option<String>)]) -> Result<Vec<PathBuf>, String> {
    let l = nv::Layout::new(data);
    let mut v = Vec::new();
    for kind in [gpucdi::NVIDIA_KIND, gpucdi::PLUGIN_KIND] {
        let spec = nv::cdi_spec(kind, root, &l, gpus)?;
        v.push(gpucdi::write_spec(&cdi_dir(root), &spec)?);
    }
    Ok(v)
}

/// "NVIDIA GPU driver (CUDA)".
pub fn run_nvidia(env: &mut dyn StepEnv, wait: Duration, poll: Duration) -> Result<(), String> {
    let (root, data) = {
        let g = gpu_env(env)?;
        (g.root(), g.data())
    };
    for l in nv::licence_notice().lines() {
        env.say(l);
    }
    let facts = nvidia_facts(&root, &data);
    let stage = nv::next_stage(&facts);
    env.say(&format!("[0/9] where this stands: {}", stage.words()));
    if stage.refuses() {
        return Err(stage.words().to_string());
    }
    let layout = nv::Layout::new(&data);
    env.say("[1/9] checking the cluster");
    crate::quickinstall::wait_for_cluster(env, wait, poll)?;
    // ---- the vendor files
    if layout.staged() && layout.firmware_staged() {
        env.say(&format!("[2/9] the vendor files for {} are staged already ({})", nv::NVIDIA_VERSION, layout.stage().display()));
    } else {
        if layout.staged() {
            env.say(&format!("  the staged vendor files lack the GSP firmware (nvidia/{}/gsp_*.bin): the package is fetched again", nv::NVIDIA_VERSION));
        }
        env.say(&format!("[2/9] downloading {} ({} MB) from download.nvidia.com; it is checked against the checksum pinned in IYAKKI and the one NVIDIA publishes", nv::run_file(), nv::RUN_BYTES >> 20));
        gpu_env(env)?.download_run(&layout)?;
        env.say("[3/9] download verified; unpacking it here (no installer script runs)");
        let _ = std::fs::remove_dir_all(layout.extracted());
        // the archive is zstd-compressed and NVIDIA's own unpacker carries a glibc `zstd` that cannot run on this system: unpack it natively,
        // and fall back to `sh <file> --extract-only` only when the file is not of that kind
        match nv::extract_makeself_zstd(&layout.run(), &layout.extracted()) {
            Ok(n) => env.say(&format!("  unpacked {n} files from the zstd archive")),
            Err(why) => {
                env.say(&format!("  native unpack not possible ({why}); trying `sh <file> --extract-only`"));
                let _ = std::fs::remove_dir_all(layout.extracted());
                let out = gpu_env(env)?.run(&argv(&["sh", &layout.run().display().to_string(), "--extract-only", "--target", &layout.extracted().display().to_string()]), Duration::from_secs(900));
                if out.code != Some(0) {
                    return Err(format!("unpacking failed (needs `sh`, `tail`, and a `zstd` or `xz` that runs here): {}", out.combined().trim().chars().take(300).collect::<String>()));
                }
            }
        }
        let s = nv::stage(&layout.extracted(), &layout)?;
        env.say(&format!("  staged {} libraries (+{} links), {} programs, {} firmware files, Vulkan ICD {} · {} MB in {}", s.libs, s.links, s.bins, s.firmware, if s.icd { "yes" } else { "no" }, s.bytes >> 20, layout.stage().display()));
        nv::clean_download(&layout);
        env.say("  the download and the unpacked tree were deleted (only the stage stays)");
    }
    // ---- the driver
    env.say("[4/9] loading the NVIDIA open modules and making the device nodes");
    let found = load_driver(env)?;
    for (m, u) in &found {
        env.say(&format!("  GPU minor {m}{}", u.as_ref().map(|u| format!(" · {u}")).unwrap_or_default()));
    }
    // ---- CDI
    env.say("[5/9] writing the CDI specs nvidia.com/gpu and k8s.device-plugin.nvidia.com/gpu");
    let spec_dir_is_new = !cdi_dir(&root).is_dir();
    for p in write_nvidia_specs(&root, &data, &found)? {
        env.say(&format!("  {}", p.display()));
    }
    env.say("[6/9] making sure the cluster's containerd reads CDI specs");
    make_containerd_read_cdi(env, wait, poll, spec_dir_is_new)?;
    // ---- the plugin
    env.say(&format!("[7/9] deploying the NVIDIA device plugin (Apache-2.0, {}; the cluster pulls it now)", nv::PLUGIN_IMAGE));
    let manifest = nv::plugin_manifest(wl::KUBELET_DIR, &layout.stage().display().to_string());
    let out = env.kubectl_apply("nvidia-device-plugin", &manifest)?;
    say_lines(env, &out, 4);
    wait_for_nvidia_plugin(env, poll, &mut false)?;
    // ---- proof
    env.say(&format!("[8/9] smoke test: nvidia-smi in a pod ({}; the first run pulls it, about 200 MB)", nv::CUDA_BASE_IMAGE));
    let log = run_smoke_pod(env, wl::Gpu::Nvidia, Duration::from_secs(1200), poll)?;
    say_lines(env, &log, 14);
    let seen = wl::smoke_ok(wl::Gpu::Nvidia, &log)?;
    let data = gpu_env(env)?.data();
    if lemonade_deployed(env) && lemonade_compute(&data) == Compute::Cpu {
        env.say("  Lemonade is set to run on the CPU; it keeps that");
    } else if lemonade_deployed(env) {
        let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", "lemonade", "--type", "strategic", "-p", &wl::lemonade_patch(wl::Gpu::Nvidia, None)]);
        if out.code == Some(0) {
            env.say("  Lemonade got nvidia.com/gpu: 1 and the CUDA backend; it restarts");
        } else {
            env.say(&format!("  note: Lemonade could not be given the GPU: {}", out.combined().trim()));
        }
    }
    patch_ollama(env, wl::Gpu::Nvidia, None);
    set_lemonade_backend(env, true, wl::smi_card(&log).map(|c| crate::gpu_lemonade_backend::Card { name: c.name, total_mib: c.total_mib }), crate::quickinstall::marked(&data, Item::GpuVulkan).is_some());
    let detail = format!("driver {} · {} · pods request nvidia.com/gpu", nv::NVIDIA_VERSION, seen);
    crate::quickinstall::mark_verified(env, Item::GpuNvidia, &detail)?;
    env.say(&format!("[9/9] done: {detail}"));
    Ok(())
}


// ------------------------------------------------------------------------------------------------ reading the device plugin pod (KI-45500)

/// Where the NVIDIA device plugin's pod stands, read from `kubectl get pods -o json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginPod {
    pub name: String,
    /// "running", "ContainerCreating", "CrashLoopBackOff", "StartError (exec ...)" ... in plain words.
    pub state: String,
    pub restarts: u64,
    /// The container stopped or cannot start (a crash loop, a start error, an image that cannot be pulled).
    pub failing: bool,
    /// The text the cluster gave for the last stop (the runtime's message, e.g. `exec ...: exec format error`).
    pub last_message: String,
    /// The exit code of the last stop, when the cluster named one.
    pub exit_code: Option<i64>,
    /// The last stop began and ended in the same second (`startedAt == finishedAt`): a start that dies at once.
    pub lived_zero_seconds: bool,
}

/// Read the plugin's pod from the list `kubectl` printed; `None` when there is no pod (yet).
pub fn plugin_pod(json: &str) -> Option<PluginPod> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let pod = v["items"].as_array()?.first()?;
    let name = pod["metadata"]["name"].as_str().unwrap_or("").to_string();
    let cs = pod["status"]["containerStatuses"].as_array().and_then(|a| a.first());
    let phase = pod["status"]["phase"].as_str().unwrap_or("Pending").to_string();
    let Some(cs) = cs else {
        return Some(PluginPod { name, state: if phase == "Pending" { "Pending".into() } else { phase }, restarts: 0, failing: false, last_message: String::new(), exit_code: None, lived_zero_seconds: false });
    };
    let restarts = cs["restartCount"].as_u64().unwrap_or(0);
    // the stop before this one (a crash loop shows it under lastState); a container that is down right now shows it under state
    let term = if cs["lastState"]["terminated"].is_object() { &cs["lastState"]["terminated"] } else { &cs["state"]["terminated"] };
    let exit_code = term["exitCode"].as_i64();
    let lived_zero_seconds = matches!((term["startedAt"].as_str(), term["finishedAt"].as_str()), (Some(a), Some(b)) if !a.is_empty() && a == b);
    let last_message = [term["message"].as_str(), term["reason"].as_str()].into_iter().flatten().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": ");
    let (state, failing) = if let Some(w) = cs["state"]["waiting"]["reason"].as_str() {
        let bad = matches!(w, "CrashLoopBackOff" | "ErrImagePull" | "ImagePullBackOff" | "CreateContainerError" | "RunContainerError" | "StartError" | "CreateContainerConfigError" | "InvalidImageName");
        (w.to_string(), bad)
    } else if let Some(t) = cs["state"]["terminated"].as_object() {
        (format!("stopped ({})", t.get("reason").and_then(|r| r.as_str()).unwrap_or("exited")), true)
    } else if cs["state"]["running"].is_object() {
        ("running".to_string(), false)
    } else {
        (phase, false)
    };
    Some(PluginPod { name, state, restarts, failing, last_message, exit_code, lived_zero_seconds })
}

const PLUGIN_SELECTOR: &str = "app.kubernetes.io/name=nvidia-device-plugin";

fn read_plugin_pod(env: &mut dyn StepEnv) -> Result<Option<PluginPod>, String> {
    let out = gpu_env(env)?.kubectl(&["-n", "kube-system", "get", "pods", "-l", PLUGIN_SELECTOR, "-o", "json"]);
    Ok(plugin_pod(&out.stdout))
}

/// The last line of the pod's log (the stop before this one first: a crash loop keeps no running container to read). When containerd lost
/// the container the pod's own log only says "unable to retrieve container logs"; the daemonset's log is tried too, and that line is skipped.
fn plugin_last_line(env: &mut dyn StepEnv, pod: &str) -> String {
    let sets: [Vec<&str>; 3] = [
        vec!["-n", "kube-system", "logs", pod, "--previous", "--tail=5"],
        vec!["-n", "kube-system", "logs", pod, "--tail=5"],
        vec!["-n", "kube-system", "logs", "daemonset/nvidia-device-plugin", "--tail=5"],
    ];
    for args in sets {
        let out = match gpu_env(env) {
            Ok(g) => g.kubectl(&args),
            Err(_) => return String::new(),
        };
        if let Some(l) = out.combined().lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("unable to retrieve container logs")) {
            return l.chars().take(300).collect();
        }
    }
    String::new()
}

/// A start that dies at once with exit 255, again and again, and nothing says why: the signature of a damaged cached image whose log is lost.
fn looks_like_damaged_image(pod: &PluginPod, log: &str) -> bool {
    let other_cause = !pod.last_message.is_empty() && pod.last_message != "Error";
    pod.failing && pod.exit_code == Some(255) && pod.lived_zero_seconds && pod.restarts >= 5 && log.is_empty() && !other_cause
}

/// What to do about a failing plugin pod once it was seen: the sentence for the person, and whether it is the damaged-image case.
fn plugin_failure(env: &mut dyn StepEnv, pod: &PluginPod) -> (String, bool) {
    let log = plugin_last_line(env, &pod.name);
    let text = format!("{} {}", pod.last_message, log);
    let said = text.contains("exec format error");
    let inferred = !said && looks_like_damaged_image(pod, &log);
    let exec_format = said || inferred;
    let line = if !log.is_empty() { log } else { pod.last_message.clone() };
    let words = if inferred {
        format!("the NVIDIA device plugin pod {} dies at once (exit code 255, restarted {} times) and the cluster keeps no log of it; inferred: the cluster's copy of the image {} does not fit this computer", pod.name, pod.restarts, nv::PLUGIN_IMAGE)
    } else if exec_format {
        format!("the NVIDIA device plugin pod {} cannot start: `{}` (the cluster's copy of the image {} does not fit this computer)", pod.name, line, nv::PLUGIN_IMAGE)
    } else {
        format!("the NVIDIA device plugin pod {} is {} (restarted {} times){}", pod.name, pod.state, pod.restarts, if line.is_empty() { String::new() } else { format!(": last line `{line}`") })
    };
    (words, exec_format)
}

/// Remove the cached plugin image from the cluster's containerd and delete the pod so that it is pulled again. Every name of the image
/// (the tag and the `@sha256` forms) goes with `--sync`, and its index content too: removing the tag alone left the damaged content behind.
fn drop_plugin_image(env: &mut dyn StepEnv, pod: &str) -> Result<(), String> {
    const REPO: &str = "nvcr.io/nvidia/k8s-device-plugin";
    env.say(&format!("removing the cached image {} (every name of it, with its content) from the cluster's containerd (once), then deleting the pod {pod} so that it is pulled again", nv::PLUGIN_IMAGE));
    let listed = gpu_env(env)?.ctr(&["-n", "k8s.io", "images", "ls", "-q"]);
    let mut names: Vec<String> = listed.stdout.lines().map(str::trim).filter(|n| n.starts_with(REPO)).map(String::from).collect();
    if !names.iter().any(|n| n == nv::PLUGIN_IMAGE) {
        names.push(nv::PLUGIN_IMAGE.to_string());
    }
    // the digests behind those names: from the `@sha256` forms and from the DIGEST column of the full list
    let mut digests: Vec<String> = names.iter().filter_map(|n| n.split_once('@').map(|(_, d)| d.to_string())).collect();
    let table = gpu_env(env)?.ctr(&["-n", "k8s.io", "images", "ls"]);
    for l in table.stdout.lines().filter(|l| l.trim_start().starts_with(REPO)) {
        digests.extend(l.split_whitespace().filter(|w| w.starts_with("sha256:")).map(String::from));
    }
    digests.sort();
    digests.dedup();
    let mut args = vec!["-n", "k8s.io", "images", "rm", "--sync"];
    args.extend(names.iter().map(String::as_str));
    let out = gpu_env(env)?.ctr(&args);
    let said = out.combined();
    // an image that is already gone is what was asked for
    if out.code != Some(0) && !said.contains("not found") {
        return Err(format!("the cached image could not be removed from the cluster's containerd: {}", said.trim().chars().take(300).collect::<String>()));
    }
    for d in &digests {
        // content that is still in use or already gone is left; only the pull that follows matters
        let _ = gpu_env(env)?.ctr(&["-n", "k8s.io", "content", "rm", d]);
    }
    env.say(&format!("  removed {} names of the image and tried {} content digests", names.len(), digests.len()));
    let out = gpu_env(env)?.kubectl(&["-n", "kube-system", "delete", "pod", pod, "--wait=false"]);
    if out.code != Some(0) {
        return Err(format!("the pod {pod} could not be deleted: {}", out.combined().trim().chars().take(300).collect::<String>()));
    }
    Ok(())
}

/// Why the plugin found no devices: the driver could not start the card. The firmware the kernel still cannot load is named with the click
/// that gets it; otherwise the last kernel lines about the card.
fn no_devices_reason(env: &mut dyn StepEnv) -> String {
    let Ok(g) = gpu_env(env) else { return String::new() };
    let (root, data, dmesg) = (g.root(), g.data(), g.dmesg());
    let gaps = nvidia_gaps(&root, &data, &dmesg);
    if !gaps.is_empty() {
        return format!("The driver found no usable GPU: {}", gaps.iter().map(|x| x.sentence()).collect::<Vec<_>>().join("; "));
    }
    let lines = gpu::kernel_lines(&dmesg, &[]);
    if lines.is_empty() {
        "The driver found no usable GPU (the kernel log says nothing about the card)".to_string()
    } else {
        format!("The driver found no usable GPU. Kernel lines: {}", lines.into_iter().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | "))
    }
}

/// Wait until the node reports `nvidia.com/gpu`, reading the plugin pod at every look: a pod that crashes is reported in plain words at once
/// (with its last log line), and when it says `exec format error` the cached image is removed once and the wait starts again. `recovered`
/// tells whether that was done already (in this run, or by the caller); a second failure ends it with both lines.
fn wait_for_nvidia_plugin(env: &mut dyn StepEnv, poll: Duration, recovered: &mut bool) -> Result<(), String> {
    let mut waited = Duration::ZERO;
    let mut told = String::new();
    let mut first_failure: Option<String> = None;
    loop {
        let out = gpu_env(env)?.kubectl(&["get", "nodes", "-o", "json"]);
        let n = wl::node_resource_count(&out.stdout, wl::NVIDIA_RESOURCE);
        if n > 0 {
            env.say(&format!("  the node reports nvidia.com/gpu = {n}"));
            return Ok(());
        }
        match read_plugin_pod(env)? {
            Some(pod) => {
                let now = format!("waiting for the node to report nvidia.com/gpu: pod {} is {}{}", pod.name, pod.state, if pod.restarts > 0 { format!(", restarted {} times", pod.restarts) } else { String::new() });
                if now != told {
                    env.say(&format!("  {now}"));
                    told = now;
                } else if matches!(pod.state.as_str(), "ContainerCreating" | "Pending" | "PodInitializing") {
                    // the same words as before: the image is being pulled; say how far
                    say_pull(env, &pod.state, waited);
                }
                if pod.failing {
                    let (words, exec_format) = plugin_failure(env, &pod);
                    if exec_format && !*recovered {
                        env.say(&format!("  {words}"));
                        *recovered = true;
                        first_failure = Some(words);
                        drop_plugin_image(env, &pod.name)?;
                        waited = Duration::ZERO;
                        told.clear();
                        env.sleep(poll);
                        continue;
                    }
                    let words = if words.contains("no devices") { format!("{words}. {}", no_devices_reason(env)) } else { words };
                    return Err(match first_failure {
                        Some(first) => format!("the NVIDIA device plugin still fails after the cached image was removed and pulled again. First: {first}. Again: {words}"),
                        None => words,
                    });
                }
            }
            None => {
                let now = "waiting for the node to report nvidia.com/gpu: the device plugin pod is not there yet".to_string();
                if now != told {
                    env.say(&format!("  {now}"));
                    told = now;
                }
            }
        }
        if waited >= Duration::from_secs(900) {
            let logs = gpu_env(env)?.kubectl(&["-n", "kube-system", "logs", "daemonset/nvidia-device-plugin", "--tail=15"]);
            return Err(format!("the node does not report nvidia.com/gpu after 15 minutes. Plugin log: {}", logs.combined().lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ")));
        }
        env.sleep(poll);
        waited += poll;
    }
}

/// Repair of "NVIDIA GPU driver (CUDA)" that is installed but whose node does not report the GPU (`iyakki dev setup repair`, the Store's Repair):
/// reads the plugin pod, runs the recovery of [`wait_for_nvidia_plugin`] when the image is damaged, and waits for the GPU.
pub fn run_nvidia_repair(env: &mut dyn StepEnv, wait: Duration, poll: Duration) -> Result<(), String> {
    env.say("[1/3] checking the cluster");
    crate::quickinstall::wait_for_cluster(env, wait, poll)?;
    let out = gpu_env(env)?.kubectl(&["get", "nodes", "-o", "json"]);
    let pod = read_plugin_pod(env)?;
    if wl::node_resource_count(&out.stdout, wl::NVIDIA_RESOURCE) > 0 && pod.as_ref().is_none_or(|p| !p.failing) {
        env.say("[3/3] the node reports nvidia.com/gpu and the device plugin runs: nothing to repair");
        return Ok(());
    }
    // the card cannot start without its firmware, and no plugin can show a card that did not start: this comes before the pod. It fails
    // in plain words when the package is not on this computer (a repair downloads nothing: that is the person's click on Install).
    env.say(&format!("[2/3] checking the GPU firmware of driver {}", nv::NVIDIA_VERSION));
    let pointed = point_at_staged_firmware(env)?;
    env.say("[3/3] reading the device plugin pod");
    let mut recovered = false;
    if let Some(p) = pod.filter(|p| p.failing) {
        let (words, exec_format) = plugin_failure(env, &p);
        env.say(&format!("  {words}"));
        if exec_format {
            recovered = true;
            drop_plugin_image(env, &p.name)?;
            env.sleep(poll);
        } else if pointed {
            // the pod failed because the card could not start; it can now: start it again at once instead of waiting for its back-off
            env.say(&format!("  the kernel finds the firmware now: deleting the pod {} so that it starts again", p.name));
            let out = gpu_env(env)?.kubectl(&["-n", "kube-system", "delete", "pod", &p.name, "--wait=false"]);
            if out.code != Some(0) {
                return Err(format!("the pod {} could not be deleted: {}", p.name, out.combined().trim().chars().take(300).collect::<String>()));
            }
            env.sleep(poll);
        }
    }
    wait_for_nvidia_plugin(env, poll, &mut recovered)
}

// ------------------------------------------------------------------------------------------------ stage 2 (AMD compute)

/// "AMD GPU compute (ROCm)" with the images this build carries. Fails closed while they are not pinned.
pub fn run_rocm(env: &mut dyn StepEnv, wait: Duration, poll: Duration) -> Result<(), String> {
    run_rocm_with(env, &iyakki_shared::gpu_rocm::Pins::shipped(), wait, poll)
}

/// The same with the pins given (tests; and the build that carries the owner's digests).
pub fn run_rocm_with(env: &mut dyn StepEnv, pins: &iyakki_shared::gpu_rocm::Pins, wait: Duration, poll: Duration) -> Result<(), String> {
    use crate::gpu_rocm as rocm;
    env.say(&format!("[0/7] AMD GPU compute (ROCm); licence: {}", Item::GpuRocm.licence()));
    pins.check()?;
    let root = gpu_env(env)?.root();
    let gpus = gpu::detect(&root);
    let mut usable = Vec::new();
    for g in &gpus {
        let (ok, why) = rocm::rocm_verdict(g, &root);
        if g.vendor == gpu::Vendor::Amd {
            env.say(&format!("  {} {}\n      {why}", if ok { "usable:" } else { "not usable:" }, g.line()));
        }
        if ok {
            usable.push(g.name.clone());
        }
    }
    if usable.is_empty() {
        return Err("no AMD card here can run ROCm for pods (reasons above); local models keep using Vulkan".into());
    }
    env.say("[1/7] checking the cluster");
    crate::quickinstall::wait_for_cluster(env, wait, poll)?;
    env.say(&format!("[2/7] marking this node ({}=true) so AMD's device plugin runs only here", rocm::NODE_LABEL));
    let out = gpu_env(env)?.kubectl(&["label", "nodes", "--all", &format!("{}=true", rocm::NODE_LABEL), "--overwrite"]);
    if out.code != Some(0) {
        return Err(format!("could not label the node: {}", out.combined().trim()));
    }
    env.say("[3/7] deploying AMD's device plugin (Apache-2.0; the cluster pulls the pinned image now)");
    let manifest = rocm::amd_plugin_manifest(&pins.plugin, wl::KUBELET_DIR)?;
    let out = env.kubectl_apply("amd-device-plugin", &manifest)?;
    say_lines(env, &out, 4);
    let mut waited = Duration::ZERO;
    loop {
        let o = gpu_env(env)?.kubectl(&["get", "nodes", "-o", "json"]);
        let n = wl::node_resource_count(&o.stdout, iyakki_shared::gpu_rocm::RESOURCE);
        if n > 0 {
            env.say(&format!("  the node reports {} = {n}", iyakki_shared::gpu_rocm::RESOURCE));
            break;
        }
        if waited >= Duration::from_secs(900) {
            let logs = gpu_env(env)?.kubectl(&["-n", "kube-system", "logs", "daemonset/iyakki-amd-gpu-device-plugin", "--tail=15"]);
            return Err(format!("the node does not report {} after 15 minutes. Plugin log: {}", iyakki_shared::gpu_rocm::RESOURCE, logs.combined().lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ")));
        }
        env.sleep(poll);
        waited += poll;
    }
    env.say("[4/7] smoke test: rocminfo in a pod that asks for one card (the first run pulls the ROCm image)");
    let pod = rocm::rocm_smoke_pod(&pins.smoke, wl::NAMESPACE)?;
    let log = run_pod(env, "gpu-smoke-rocm", &pod, Duration::from_secs(2400), poll)?;
    say_lines(env, &log, 14);
    let seen = rocm::rocm_smoke_ok(&log)?;
    env.say(&format!("  the pod sees: {seen}"));
    env.say("[5/7] Lemonade");
    let data = gpu_env(env)?.data();
    if lemonade_deployed(env) && lemonade_compute(&data) == Compute::Cpu {
        env.say("  Lemonade is set to run on the CPU; it keeps that");
    } else if lemonade_deployed(env) {
        let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", "lemonade", "--type", "strategic", "-p", &rocm::lemonade_rocm_patch()]);
        if out.code != Some(0) {
            return Err(format!("could not give Lemonade the card: {}", out.combined().trim()));
        }
        env.say("  Lemonade got amd.com/gpu and the ROCm backend; it restarts");
    } else {
        env.say("  Lemonade is not installed; install it from Store -> Setup and run this step again to give it the card");
    }
    env.say("[6/7] Ollama");
    if !ollama_deployed(env) {
        env.say("  Ollama is not installed; nothing to do");
    } else if let Some(img) = pins.ollama_image() {
        let patch = rocm::ollama_rocm_patch(Some(img))?;
        let out = gpu_env(env)?.kubectl(&["-n", wl::NAMESPACE, "patch", "deployment", crate::quickinstall::ollama_cluster::NAME, "--type", "strategic", "-p", &patch]);
        env.say(&if out.code == Some(0) { "  Ollama got amd.com/gpu and its ROCm image; it restarts".to_string() } else { format!("  note: Ollama could not be given the card: {}", out.combined().trim()) });
    } else {
        env.say("  Ollama stays as it is: no ROCm build of it is pinned yet");
    }
    let detail = format!("{seen} · pods request {}: 1", iyakki_shared::gpu_rocm::RESOURCE);
    crate::quickinstall::mark_verified(env, Item::GpuRocm, &detail)?;
    env.say(&format!("[7/7] done: {detail}"));
    Ok(())
}

// ------------------------------------------------------------------------------------------------ the NVIDIA card off and on

/// What the kernel says about each NVIDIA card's power, for the log: `0000:01:00.0 suspended`.
fn nvidia_power_state(root: &Path) -> String {
    gpu::detect(root).iter().filter(|g| g.is_nvidia()).map(|g| format!("{} {}", g.pci, std::fs::read_to_string(root.join("sys/bus/pci/devices").join(&g.pci).join("power/runtime_status")).map(|t| t.trim().to_string()).unwrap_or_else(|_| "unknown".into()))).collect::<Vec<_>>().join(", ")
}

/// Switch the NVIDIA card off (`sleep`) or on again. A laptop card idles at 20 W or more while the driver is loaded and anything (the device
/// plugin's health checks, a pod) keeps it open, and the driver's own power saving cannot then work. **Off**: stop the NVIDIA device plugin,
/// unload the driver (the file [`nv::sleep_marker`] keeps it off across a restart), and say what the kernel reports. **On**: remove the file, load
/// the driver and make the nodes and CDI specs, deploy the plugin. Pods that use the card must be stopped first: the driver does not unload while
/// one holds it, and then nothing is changed except the plugin, which is put back.
pub fn run_nvidia_power(env: &mut dyn StepEnv, sleep: bool, _wait: Duration, poll: Duration) -> Result<(), String> {
    let (root, data) = {
        let g = gpu_env(env)?;
        (g.root(), g.data())
    };
    let layout = nv::Layout::new(&data);
    if !layout.staged() {
        return Err("the NVIDIA driver is not installed: Setup > Hardware > NVIDIA GPU driver".into());
    }
    let marker = nv::sleep_marker(&data);
    let plugin = || nv::plugin_manifest(wl::KUBELET_DIR, &layout.stage().display().to_string());
    if sleep {
        env.say("[1/3] stopping the NVIDIA device plugin (its health checks keep the card awake)");
        let out = gpu_env(env)?.kubectl(&["-n", "kube-system", "delete", "daemonset", "nvidia-device-plugin", "--ignore-not-found", "--wait=true", "--timeout=60s"]);
        say_lines(env, &out.combined(), 3);
        env.say("[2/3] unloading the NVIDIA driver");
        let mut failed = None;
        for m in ["nvidia-uvm", "nvidia-drm", "nvidia-modeset", "nvidia"] {
            let o = gpu_env(env)?.run(&argv(&["modprobe", "-r", m]), Duration::from_secs(60));
            if o.code != Some(0) && failed.is_none() && gpu::module_loaded(&root, &m.replace('-', "_")) {
                failed = Some(format!("{m}: {}", o.combined().trim()));
            }
        }
        if let Some(why) = failed {
            // put the plugin back so nothing is left half done
            let _ = env.kubectl_apply("nvidia-device-plugin", &plugin());
            return Err(format!("the driver would not unload ({why}). Something still uses the card: stop pods that ask for nvidia.com/gpu (Lemonade with the CUDA backend is one) and try again"));
        }
        std::fs::create_dir_all(marker.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
        std::fs::write(&marker, "off\n").map_err(|e| format!("{}: {e}", marker.display()))?;
        env.sleep(poll);
        env.say(&format!("[3/3] done: the NVIDIA driver is unloaded and stays off after a restart. The kernel reports: {}", nvidia_power_state(&root)));
        return Ok(());
    }
    env.say("[1/3] loading the NVIDIA driver");
    let _ = std::fs::remove_file(&marker);
    let found = load_driver(env)?;
    env.say("[2/3] writing the CDI specs");
    write_nvidia_specs(&root, &data, &found)?;
    env.say("[3/3] deploying the NVIDIA device plugin");
    let out = env.kubectl_apply("nvidia-device-plugin", &plugin())?;
    say_lines(env, &out, 3);
    env.say("done: the node reports nvidia.com/gpu again in a minute or so");
    Ok(())
}

// ------------------------------------------------------------------------------------------------ after a start

/// nouveau is the driver bound to an NVIDIA card (a nouveau module that is only loaded, driving nothing, is not).
pub fn nouveau_drives_nvidia(gpus: &[gpu::Gpu]) -> bool {
    gpus.iter().any(|g| g.is_nvidia() && g.driver.as_deref() == Some("nouveau"))
}

/// The lines the system log gets for the result of one [`ensure_runtime`] pass after a start: every refusal as a warning (what the screen shows as a
/// toast is not kept anywhere else), every step that worked as information. `attempt` counts from 1 (the restore is tried at most three times).
pub fn restore_log_lines(attempt: u32, results: &[Result<String, String>]) -> Vec<(bool, String)> {
    results
        .iter()
        .map(|r| match r {
            Ok(m) => (false, format!("GPU restore after the start (try {attempt}): {m}")),
            Err(e) => (true, format!("GPU restore after the start (try {attempt}) FAILED: {e}")),
        })
        .collect()
}

/// Write [`restore_log_lines`] to the system log.
pub fn log_restore(attempt: u32, results: &[Result<String, String>]) {
    for (bad, line) in restore_log_lines(attempt, results) {
        if bad {
            log::warn!("{line}");
        } else {
            log::info!("{line}");
        }
    }
}

/// The firmware files the kernel asked for and still cannot load, each with its source (the one reading `iyakki dev info`, DOCTOR, the
/// Hardware firmware list and the NVIDIA install share; [`iyakki_shared::fwneed`]). `dmesg` is the kernel log.
///
/// A file counts while the kernel still cannot find it in its search folders; of a family of versions (`iwlwifi-cc-a0-*.ucode`, tried from
/// the newest down) only the first version the release has counts, and none once the kernel finds any version of the family.
pub fn firmware_gaps(root: &Path, data: &Path, dmesg: &str) -> Vec<iyakki_shared::fwneed::Gap> {
    use iyakki_shared::{fwextra, fwneed};
    let m = fwextra::manifest();
    let reqs = fwextra::parse_log(fwneed::after_last_marker(dmesg), m);
    let dirs = fwneed::search_dirs_now(root);
    let (needs, _) = fwextra::needs(&reqs, m);
    let asked: Vec<(String, String)> = needs
        .iter()
        .filter(|n| match fwextra::family_key(&n.request.name) {
            Some(k) => !fwneed::family_loadable(&k, &dirs),
            None => true,
        })
        .map(|n| (n.request.name.clone(), n.request.driver.clone()))
        .collect();
    fwneed::gaps(&asked, &dirs, &|n| m.resolve(n).is_some(), &|v| nv::stage_firmware_dir(data, v))
}

/// [`firmware_gaps`] of the running system (reads the kernel log: a few milliseconds).
pub fn firmware_gaps_now(data: &Path) -> Vec<iyakki_shared::fwneed::Gap> {
    firmware_gaps(Path::new("/"), data, &iyakki_core_local::starters::dmesg())
}

/// The gaps that are files of NVIDIA's own driver package.
fn nvidia_gaps(root: &Path, data: &Path, dmesg: &str) -> Vec<iyakki_shared::fwneed::Gap> {
    firmware_gaps(root, data, dmesg).into_iter().filter(|g| matches!(g.source, iyakki_shared::fwneed::Source::NvidiaDriver { .. })).collect()
}

/// What the status of "NVIDIA GPU driver (CUDA)" adds when the card's firmware is not loaded (`None`: the kernel has what it asked for).
pub fn nvidia_firmware_note(root: &Path, data: &Path, dmesg: &str) -> Option<String> {
    let g = nvidia_gaps(root, data, dmesg);
    (!g.is_empty()).then(|| g.iter().map(|x| x.sentence()).collect::<Vec<_>>().join("; "))
}

/// Is the NVIDIA card's CDI spec written under `root` (it lives in RAM and is written again after every start, [`ensure_runtime`])? A pod made
/// before that gets no card (KI-50400).
pub fn nvidia_spec_written(root: &Path) -> bool {
    cdi_dir(root).join(format!("{}.json", gpucdi::NVIDIA_KIND.replace('/', "-"))).is_file()
}

/// Whether the start has GPU state to put back ([`ensure_runtime`]): a finished step (its marker), or NVIDIA's package staged by a click
/// whose install did not finish (the kernel still has to be told where the firmware is: without that the card cannot start and the
/// install cannot be finished or repaired after a restart, KI-45501).
pub fn restore_wanted(data: &Path) -> bool {
    crate::quickinstall::marked(data, Item::GpuVulkan).is_some() || crate::quickinstall::marked(data, Item::GpuNvidia).is_some() || nv::Layout::new(data).firmware_staged()
}

/// The firmware step Install and Repair share: tell the kernel where the staged GSP firmware is and say what it finds there now.
/// `Ok(true)`: the search path was changed. An `Err` is the plain sentence for the person (nothing staged, or the kernel still cannot find
/// the file it asked for).
fn point_at_staged_firmware(env: &mut dyn StepEnv) -> Result<bool, String> {
    let (root, data, dmesg) = {
        let g = gpu_env(env)?;
        (g.root(), g.data(), g.dmesg())
    };
    let l = nv::Layout::new(&data);
    let files = l.firmware_files();
    if files.is_empty() {
        // name the file the kernel asked for when the log has it
        let asked = nvidia_gaps(&root, &data, &dmesg);
        let name = asked.first().map(|g| g.name.clone()).unwrap_or_else(|| format!("nvidia/{}/gsp_*.bin", nv::NVIDIA_VERSION));
        return Err(format!(
            "GPU firmware {name} missing: NVIDIA's driver package is not on this computer (or its copy has no firmware). It comes with NVIDIA's own package, not with IYAKKI: install it from Store, Setup, {} (press Install; it is downloaded from NVIDIA at your click, nothing is downloaded by a repair)",
            Item::GpuNvidia.title()
        ));
    }
    let names: Vec<String> = files.iter().map(|f| format!("nvidia/{}/{f}", nv::NVIDIA_VERSION)).collect();
    let changed = nv::point_kernel_at_firmware(&root, &l)?;
    if changed {
        env.say(&format!("  firmware search path set to {} (it did not name it, so the kernel could not load {})", l.firmware().display(), names.join(", ")));
    }
    if nv::firmware_param(&root).exists() {
        let dirs = iyakki_shared::fwneed::search_dirs_now(&root);
        if let Some(lost) = names.iter().find(|n| !iyakki_shared::fwneed::loadable(n, &dirs)) {
            return Err(format!("GPU firmware {lost} is staged but the kernel still cannot find it under {}: the card cannot start", l.firmware().display()));
        }
        env.say(&format!("  the kernel finds {} under {}", names.join(", "), l.firmware().display()));
    }
    Ok(changed)
}

/// After every start of IYAKKI the RAM holds nothing of what the GPU steps did: put the CDI specs back and, when the NVIDIA step ran,
/// load the driver again. Cheap when everything is there. Returns a line per thing done.
pub fn ensure_runtime(root: &Path, data: &Path, run: &mut dyn FnMut(&[String]) -> Out) -> Vec<Result<String, String>> {
    let mut out = Vec::new();
    let marked = |it: Item| crate::quickinstall::marked(data, it).is_some();
    if marked(Item::GpuVulkan) {
        // the render nodes are made again at every start (devtmpfs); the device plugin in the cluster finds them by its own
        let (changed, _) = open_render_nodes(root, &dev_dri(root));
        if !changed.is_empty() {
            out.push(Ok(format!("GPU: render nodes made openable again ({})", changed.join(", "))));
        }
    }
    // the kernel loads the nvidia module by itself a few seconds into the boot, long before this runs, and asks for the GSP firmware when the card
    // is first opened (by the device plugin or a pod): the search path must name the stage's firmware folder at every start, whether or not the
    // CDI specs and the modules need doing; without it "Direct firmware load for nvidia/<version>/gsp_ga10x.bin failed" and no pod can use the card.
    // It does NOT wait for the item's marker (KI-45501): an install that stopped after the download (the plugin did not come up) leaves the
    // package staged and no marker, and after a restart neither Repair nor the plugin could ever see the card. Telling the kernel where a file
    // is changes nothing else, so it is done whenever the card and the staged firmware are both here.
    let has_card = gpu::has_nvidia(&gpu::detect(root));
    if has_card {
        let l = nv::Layout::new(data);
        if l.firmware_staged() {
            match nv::point_kernel_at_firmware(root, &l) {
                Ok(true) => out.push(Ok(format!("GPU: firmware search path set to {}", l.firmware().display()))),
                Ok(false) => {}
                Err(e) => out.push(Err(format!("GPU: the firmware search path could not be set, so the NVIDIA card cannot start: {e}"))),
            }
        }
    }
    // the install moves between computers (a disk that is carried from one to another): the marker says the NVIDIA step ran on SOME computer; on one
    // without an NVIDIA card the driver finds no GPU ("NVRM: No NVIDIA GPU found") and loading it again and again only fills the log
    if marked(Item::GpuNvidia) && !nv::sleep_marker(data).exists() && has_card {
        let l = nv::Layout::new(data);
        let have = cdi_dir(root).join(format!("{}.json", gpucdi::NVIDIA_KIND.replace('/', "-"))).is_file();
        if have {
            // everything is there: nothing to do (and nothing to say)
        } else if !l.staged() {
            out.push(Err("GPU: the NVIDIA step ran on this install but the vendor files are not staged on this computer: run Store, Setup, NVIDIA GPU driver again".into()));
        } else if nouveau_drives_nvidia(&gpu::detect(root)) {
            out.push(Err("GPU: the NVIDIA driver was not loaded: nouveau drives the card; start with the kernel option modprobe.blacklist=nouveau (docs/GPU-K3S.md, step 9)".into()));
        } else {
            let r = (|| -> Result<String, String> {
                nv::point_kernel_at_firmware(root, &l)?;
                // nouveau loaded by alias but driving nothing: take it out first, and say what happened
                if gpu::module_loaded(root, "nouveau") {
                    let o = run(&argv(&["modprobe", "-r", "nouveau"]));
                    if o.code != Some(0) {
                        out.push(Err(format!("GPU: nouveau could not be unloaded (exit {}): {}; loading nvidia anyway", o.code.map_or("none".into(), |c| c.to_string()), o.combined().trim())));
                    }
                }
                for m in ["nvidia", "nvidia-uvm"] {
                    let o = run(&nv::modprobe_argv(m));
                    if o.code != Some(0) {
                        return Err(format!("modprobe {m} failed: {}", o.combined().trim()));
                    }
                }
                let found = nv::driver_gpus(root);
                let proc_devices = std::fs::read_to_string(root.join("proc/devices")).unwrap_or_default();
                for n in nv::nodes_to_make(&found.iter().map(|(m, _)| *m).collect::<Vec<_>>(), &proc_devices) {
                    let path = root.join(n.path.trim_start_matches('/'));
                    if !path.exists() {
                        let o = run(&argv(&["mknod", "-m", "666", &path.display().to_string(), "c", &n.major.to_string(), &n.minor.to_string()]));
                        // the driver's own helper or udev may have made the node between the check and the call: a node that is there is a node made
                        if o.code != Some(0) && !path.exists() {
                            return Err(format!("mknod {} failed (exit {}): {}", path.display(), o.code.map_or("none".into(), |c| c.to_string()), o.combined().trim()));
                        }
                    }
                }
                write_nvidia_specs(root, data, &found).map(|p| format!("GPU: NVIDIA driver loaded again, wrote {} CDI spec(s)", p.len()))
            })();
            out.push(r);
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ the test prompt

/// Where a model server for the test might answer: Lemonade's API and the GPU Ollama's loopback port.
pub fn test_endpoints(lemonade_bases: &[String]) -> Vec<String> {
    let mut v: Vec<String> = lemonade_bases.to_vec();
    v.push("http://127.0.0.1:11435/v1".into());
    v
}

/// `iyakki quick-install gpu-test`: send the test prompt to the first server that answers; print the result and keep it.
pub fn run_test(data: &Path, bases: &[String], up: &dyn iyakki_proxy::Upstream, now: &dyn Fn() -> f64, say: &mut dyn FnMut(&str)) -> Result<gpu::TestResult, String> {
    say(&format!("test prompt: \"{}\"", gpu::TEST_PROMPT));
    let mut last = String::from("no local model server answers (install Lemonade, or the GPU Ollama, and pull a chat model)");
    for b in bases {
        say(&format!("trying {b}"));
        match gpu::test_prompt(up, b, None, now) {
            Ok(r) => {
                say(&format!("reply: {}", r.reply.replace('\n', " ")));
                say(&r.line());
                gpu::save_last_test(data, &r.line())?;
                return Ok(r);
            }
            Err(e) => {
                say(&format!("  {e}"));
                last = e;
            }
        }
    }
    Err(last)
}

// ------------------------------------------------------------------------------------------------ the GPU page

/// What the page reads at once (files only): the GPUs, the driver state without the kernel log, the markers of the two steps and the last
/// test result. The pods and the kernel log come from [`refresh_async`].
pub fn quick_report(root: &Path, data: &Path) -> gpu::Report {
    let gpus = gpu::detect(root);
    gpu::Report {
        driver: gpu::driver_state(root, &gpus, ""),
        gpus,
        pods: Vec::new(),
        pods_note: "looking...".into(),
        last_test: gpu::last_test(data),
        stage1: crate::quickinstall::marked(data, Item::GpuVulkan),
        stage3: crate::quickinstall::marked(data, Item::GpuNvidia),
    }
}

/// Read the kernel log and ask the managed cluster for its pods, on a thread; [`take_background`] returns the answer once.
pub fn refresh_async(svc: std::sync::Arc<crate::services::Services>) {
    set_background(None);
    let _ = std::thread::Builder::new().name("iyakki-gpu-refresh".into()).spawn(move || {
        let dm = crate::wsexec::Runner::run(&crate::wsexec::System, Path::new("/"), &["dmesg".to_string()], &[], Duration::from_secs(5), 4 << 20, None);
        let mut b = Background { kernel_log: dm.stdout, ..Default::default() };
        if svc.k3sdev.installed().is_some() {
            let o = svc.k3sdev.kubectl(&["get", "pods", "-A", "-o", "json"]);
            if o.code == Some(0) {
                b.pods = gpu::pods_using_gpu(&o.stdout);
            } else {
                b.pods_note = format!("cluster not answering: {}", o.combined().lines().last().unwrap_or("").trim());
            }
        } else {
            b.pods_note = "no managed cluster".into();
        }
        set_background(Some(b));
    });
}

#[cfg(test)]
#[path = "gpu_steps_tests.rs"]
pub(crate) mod tests;
