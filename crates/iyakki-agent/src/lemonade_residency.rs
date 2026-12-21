//! Lemonade's models on the card and out of memory when idle: the calls (KI-50400, KI-50401; F-AI-21, F-AI-22). The decisions and the
//! sentences are in `iyakki_shared::lemonade_residency`; here are the check after a start of the computer (restart Lemonade once when its
//! container came up before the NVIDIA device plugin, so that it reaches the card), the idle watch that unloads models through Lemonade's
//! own `POST /api/v1/unload`, "Unload now", and the status. Everything goes through [`Ops`], which tests replace.

pub use iyakki_shared::lemonade_residency::*;

use crate::gpu_steps::Compute;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

/// What the functions need from the machine.
pub trait Ops {
    /// `GET /api/v1/health` of the Lemonade on this computer; `None` when nothing answers.
    fn health(&mut self) -> Option<Value>;
    /// `GET /api/v1/system-info`.
    fn system_info(&mut self) -> Option<Value>;
    /// The size of every model's files in MiB (`GET /api/v1/models`).
    fn sizes(&mut self) -> BTreeMap<String, u64>;
    /// `POST /api/v1/unload`: one model, or all with `None`.
    fn unload(&mut self, model: Option<&str>) -> Result<(), String>;
    /// Is the card ready for a new container (the CDI specs are written again after the start)?
    fn card_ready(&mut self) -> bool;
    /// Restart the Lemonade Deployment (a new pod, which the cluster starts only when the NVIDIA device plugin offers the card).
    fn restart(&mut self) -> Result<(), String>;
    fn sleep(&mut self, d: Duration);
    /// A line for the system log.
    fn note(&mut self, line: &str);
}

const STEP: Duration = Duration::from_secs(5);

fn wait_info(ops: &mut dyn Ops, tries: u32) -> Option<Value> {
    for i in 0..tries.max(1) {
        if let Some(v) = ops.system_info() {
            return Some(v);
        }
        if i + 1 < tries {
            ops.sleep(STEP);
        }
    }
    None
}

/// After a start of the computer: when Lemonade is meant to use the NVIDIA card and did not reach it, restart it once and look again.
/// `Ok`: the sentence of what was found or done. `Err`: it still does not reach the card (the sentence says what the person can do).
/// `tries`: how many looks, 5 s apart, each wait may take.
pub fn check_after_start(ops: &mut dyn Ops, compute: Compute, nvidia_installed: bool, tries: u32) -> Result<String, String> {
    if !nvidia_installed {
        return Ok("Lemonade was left as it is: the NVIDIA GPU driver is not installed on this computer".into());
    }
    if compute == Compute::Cpu {
        return Ok("Lemonade was left as it is: Lemonade is set to run on the CPU".into());
    }
    let Some(info) = wait_info(ops, tries) else {
        return Ok("Lemonade does not answer on this computer, so there is nothing to check".into());
    };
    let why = match after_start(compute, nvidia_installed, &info) {
        AfterStart::Nothing(w) => return Ok(format!("Lemonade was left as it is: {w}")),
        AfterStart::Fine(s) => return Ok(s),
        AfterStart::Restart(why) => why,
    };
    // the specs of the card are written again a little after the start: a pod made before that would be the same pod without the card
    let mut ready = ops.card_ready();
    for _ in 1..tries.max(1) {
        if ready {
            break;
        }
        ops.sleep(STEP);
        ready = ops.card_ready();
    }
    if !ready {
        return Err(format!("{why}. The NVIDIA card is not ready on this computer (its CDI specs are not written), so Lemonade was not restarted: open Store, Setup, NVIDIA GPU driver and press Repair"));
    }
    // never cut an answer that is being given
    for _ in 0..tries {
        let busy = ops.health().map(|h| parse_loaded(&h).iter().any(|m| m.busy)).unwrap_or(false);
        if !busy {
            break;
        }
        ops.sleep(STEP);
    }
    ops.note(&format!("{why}: restarting Lemonade once"));
    ops.restart().map_err(|e| format!("{why}. Restarting Lemonade failed: {e}"))?;
    // the old pod may answer for a few more seconds: only an answer that reaches the card counts, until the time is over
    for _ in 0..tries.max(1) {
        ops.sleep(STEP);
        if let Some(info) = ops.system_info() {
            if let AfterStart::Fine(s) = after_start(compute, nvidia_installed, &info) {
                return Ok(format!("{s} after one restart (it had started before the NVIDIA device plugin was ready)"));
            }
        }
    }
    Err(format!("{why}. It was restarted once and still does not reach the card, so its models run on the CPU and in RAM: open Store, Setup, NVIDIA GPU driver and press Repair"))
}

/// One pass of the idle watch at `now` (seconds of a steady clock): unload what was not used for the chosen time. One line per model.
pub fn watch_once(ops: &mut dyn Ops, watch: &mut IdleWatch, now: u64, keep: KeepLoaded) -> Vec<Result<String, String>> {
    let Some(h) = ops.health() else { return vec![] };
    let loaded = parse_loaded(&h);
    watch
        .tick(now, &loaded, keep)
        .into_iter()
        .map(|name| match ops.unload(Some(&name)) {
            Ok(()) => Ok(format!("Lemonade: {name} was unloaded after {} without use (it loads again on the next use)", keep.label())),
            Err(e) => Err(format!("Lemonade: {name} was not used for {} but could not be unloaded: {e}", keep.label())),
        })
        .collect()
}

/// "Unload now": every model out of Lemonade's memory, unless one is answering right now.
pub fn unload_now(ops: &mut dyn Ops) -> Result<String, String> {
    let Some(h) = ops.health() else { return Err("Lemonade does not answer on this computer.".into()) };
    let loaded = parse_loaded(&h);
    if loaded.is_empty() {
        return Ok("No model is loaded in Lemonade: there is nothing to unload.".into());
    }
    if let Some(m) = loaded.iter().find(|m| m.busy) {
        return Err(format!("{} is answering right now, so nothing was unloaded. Try again when it is done.", m.name));
    }
    ops.unload(None)?;
    let left = ops.health().map(|h| parse_loaded(&h)).unwrap_or_default();
    if !left.is_empty() {
        return Err(format!("Lemonade said it unloaded its models, but {} is still loaded.", left.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let names = loaded.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
    Ok(format!("Unloaded {names}: Lemonade holds no model in memory now. Each loads again by itself on its next use."))
}

/// Where every loaded model lives and the setting, for the status tool.
pub fn status(ops: &mut dyn Ops, keep: KeepLoaded) -> Result<String, String> {
    let Some(h) = ops.health() else { return Err("Lemonade does not answer on this computer.".into()) };
    let loaded = parse_loaded(&h);
    let (sizes, cards) = if loaded.is_empty() { (BTreeMap::new(), vec![]) } else { (ops.sizes(), ops.system_info().map(|i| nvidia_cards(&i)).unwrap_or_default()) };
    Ok(status_text(&loaded, &sizes, &cards, keep))
}

/// One line per loaded model with where it lives, for the Settings page; empty when nothing is loaded or Lemonade does not answer.
pub fn memory_lines(ops: &mut dyn Ops) -> Vec<String> {
    let Some(h) = ops.health() else { return vec![] };
    let loaded = parse_loaded(&h);
    if loaded.is_empty() {
        return vec![];
    }
    let cards = ops.system_info().map(|i| nvidia_cards(&i)).unwrap_or_default();
    model_lines(&loaded, &ops.sizes(), &cards)
}

/// [`memory_lines`] for a page that is drawn many times a second: the last answer at once, read again on a thread of its own when it is
/// older than 5 s (three local HTTP calls never hold a frame).
pub fn memory_lines_cached(data: &std::path::Path) -> Vec<String> {
    static LAST: std::sync::Mutex<(Option<std::time::Instant>, Vec<String>)> = std::sync::Mutex::new((None, Vec::new()));
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (at, lines) = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let stale = at.map_or(true, |t| t.elapsed() >= Duration::from_secs(5));
    if stale && !cfg!(test) && !BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let d = data.to_path_buf();
        let spawned = std::thread::Builder::new().name("iyakki-lemonade-lines".into()).spawn(move || {
            let lines = memory_lines(&mut RealOps { data: d, user: "system".into() });
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = (Some(std::time::Instant::now()), lines);
            BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        if spawned.is_err() {
            BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    lines
}

/// The sizes of a `GET /api/v1/models` answer (Lemonade lists GB).
pub fn sizes_of(models: &Value) -> BTreeMap<String, u64> {
    models
        .get("data")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|m| Some((m.get("id")?.as_str()?.to_string(), m.get("size").and_then(Value::as_f64).filter(|s| *s > 0.0).map(|g| (g * 1024.0) as u64)?))).collect())
        .unwrap_or_default()
}

/// The real machine: Lemonade on its loopback port, the cluster through the core's own kubectl.
pub struct RealOps {
    pub data: std::path::PathBuf,
    pub user: String,
}

impl RealOps {
    fn root() -> String {
        let port = crate::lemonade::local_ports_override().and_then(|o| o.1.first().copied()).unwrap_or(crate::lemonade::local_ports()[0]);
        format!("http://127.0.0.1:{port}")
    }
    fn get(path: &str) -> Option<Value> {
        let up = iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(8));
        let text = crate::gpu_lemonade_backend::call(&up, "GET", &format!("{}{path}", Self::root()), "").ok()?;
        serde_json::from_str(&text).ok()
    }
}

impl Ops for RealOps {
    fn health(&mut self) -> Option<Value> {
        Self::get("/api/v1/health")
    }
    fn system_info(&mut self) -> Option<Value> {
        Self::get("/api/v1/system-info")
    }
    fn sizes(&mut self) -> BTreeMap<String, u64> {
        Self::get("/api/v1/models").map(|v| sizes_of(&v)).unwrap_or_default()
    }
    fn unload(&mut self, model: Option<&str>) -> Result<(), String> {
        let body = match model {
            Some(m) => serde_json::json!({ "model_name": m }).to_string(),
            None => "{}".to_string(),
        };
        let up = iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(60));
        crate::gpu_lemonade_backend::call(&up, "POST", &format!("{}/api/v1/unload", Self::root()), &body).map(|_| ())
    }
    fn card_ready(&mut self) -> bool {
        crate::gpu_steps::nvidia_spec_written(std::path::Path::new("/"))
    }
    fn restart(&mut self) -> Result<(), String> {
        use crate::quickinstall::StepEnv;
        let mut env = crate::quickinstall::RealEnv::new(&self.data, &self.user);
        let Some(g) = env.gpu() else { return Err("the cluster cannot be reached from here".into()) };
        let out = g.kubectl(&["-n", crate::gpu_workloads::NAMESPACE, "rollout", "restart", "deployment/lemonade"]);
        if out.code == Some(0) {
            Ok(())
        } else {
            Err(out.combined().trim().to_string())
        }
    }
    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
    fn note(&mut self, line: &str) {
        log::info!("{line}");
    }
}

/// Is the Lemonade on this computer the one the Store's Setup item installed? Only that one is restarted or has its models unloaded: a
/// server the person runs by hand on the same port is theirs.
pub fn ours(data: &std::path::Path) -> bool {
    crate::quickinstall::marked(data, crate::quickinstall::Item::Lemonade).is_some()
}

/// What the check after the start found (drained by `quickinstall::service_requests`, which shows a refusal on the screen).
static CHECK_DONE: std::sync::Mutex<Vec<Result<String, String>>> = std::sync::Mutex::new(Vec::new());

/// The lines the check left since the last call.
pub fn take_check_results() -> Vec<Result<String, String>> {
    std::mem::take(&mut *CHECK_DONE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Start, once per run of the core, the check after the start and the idle watch (two small threads; each look is one local HTTP call).
pub fn start_once(data: &std::path::Path, nvidia_wanted: &dyn Fn() -> bool) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // the unit tests of this crate call `service_requests` with folders of their own: no thread there
    if cfg!(test) || STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let d = data.to_path_buf();
    if ours(&d) && nvidia_wanted() {
        let d = d.clone();
        let _ = std::thread::Builder::new().name("iyakki-lemonade-card".into()).spawn(move || {
            let mut ops = RealOps { data: d.clone(), user: "system".into() };
            // up to 5 minutes for each wait: the cluster and Lemonade come up after the screen
            let r = check_after_start(&mut ops, crate::gpu_steps::lemonade_compute(&d), true, 60);
            match &r {
                Ok(m) => log::info!("Lemonade after the start: {m}"),
                Err(e) => log::warn!("Lemonade after the start: {e}"),
            }
            // only a refusal, or a restart that was needed, is worth a line on the screen
            if r.is_err() || r.as_ref().is_ok_and(|m| m.contains("after one restart")) {
                CHECK_DONE.lock().unwrap_or_else(|e| e.into_inner()).push(r);
            }
        });
    }
    let _ = std::thread::Builder::new().name("iyakki-lemonade-idle".into()).spawn(move || {
        let mut ops = RealOps { data: d.clone(), user: "system".into() };
        let mut watch = IdleWatch::default();
        let t0 = std::time::Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(30));
            if !ours(&d) {
                continue;
            }
            for r in watch_once(&mut ops, &mut watch, t0.elapsed().as_secs(), keep_loaded(&d)) {
                match r {
                    Ok(m) => log::info!("{m}"),
                    Err(e) => log::warn!("{e}"),
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "lemonade_residency_tests.rs"]
pub(crate) mod tests;
