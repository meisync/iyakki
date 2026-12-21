//! Which llama.cpp backend Lemonade uses after a GPU item of the Store, set through Lemonade's own API (KI-45702).
//!
//! The Store items "GPU for local models (Vulkan)" and "NVIDIA GPU driver (CUDA)" used to set `LEMONADE_LLAMACPP` on the Lemonade
//! Deployment. Lemonade 2026.42.1 ignores that variable: its own setting `llamacpp.backend` stays `auto` and it keeps its default
//! backend (on a Meteor Lake laptop with a 4 GB NVIDIA card it stayed on the Intel Vulkan path, 5.2 tokens/s, where CUDA gave 15).
//! What works, by hand and now in the step:
//!
//! 1. a model load that names the backend (`llamacpp_backend`): Lemonade downloads its own llama.cpp for that backend once (CUDA: about
//!    576 MB from GitHub, kept on Lemonade's volume);
//! 2. `POST /internal/set {"llamacpp":{"backend":"cuda"}}`: every later load, also after an unload, uses it;
//! 3. a load without a backend, and the Lemonade log must name the chosen backend (`llamacpp/cuda/llama-server`).
//!
//! Remove puts the setting back to `auto` ([`reset_backend`]).

use crate::quickinstall::StepEnv;
use iyakki_proxy::Upstream;
use std::time::Duration;

/// A llama.cpp backend of Lemonade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Cuda,
    Vulkan,
}

impl Backend {
    /// The word Lemonade's API uses.
    pub fn word(self) -> &'static str {
        match self {
            Backend::Cuda => "cuda",
            Backend::Vulkan => "vulkan",
        }
    }
    fn what(self) -> &'static str {
        match self {
            Backend::Cuda => "the NVIDIA card with CUDA",
            Backend::Vulkan => "the graphics chip with Vulkan",
        }
    }
}

/// The NVIDIA card as `nvidia-smi --query-gpu=name,memory.total` told it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub total_mib: u64,
}

/// The model the backend is tried with.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    /// The size on disk in MiB, when Lemonade's list says it.
    pub size_mib: Option<u64>,
}

/// The first downloaded chat model of Lemonade's `GET /api/v1/models` answer (not an embedding, speech or image model).
pub fn pick_model(json: &str) -> Option<Model> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let m = v["data"].as_array()?.iter().find(|m| {
        m["downloaded"].as_bool().unwrap_or(true) && !m["labels"].as_array().is_some_and(|l| l.iter().any(|x| matches!(x.as_str(), Some("embeddings" | "reranking" | "tts" | "audio" | "image" | "speech"))))
    })?;
    // Lemonade lists the size in GB
    let size_mib = m["size"].as_f64().filter(|s| *s > 0.0).map(|gb| (gb * 1024.0) as u64);
    Some(Model { id: m["id"].as_str()?.to_string(), size_mib })
}

/// What a model needs in the card's memory: the file and some room for the context (an estimate; the answer of the load is the proof).
pub fn needed_mib(m: &Model) -> Option<u64> {
    m.size_mib.map(|s| s + 200)
}

/// The backend to ask for and why, in plain words. `nvidia`: the NVIDIA item is installed (with the card when known); `vulkan`: the Vulkan
/// item is installed. `None`: no GPU item is installed, so Lemonade stays as it is.
pub fn choose(nvidia: Option<&Card>, nvidia_installed: bool, vulkan: bool, model: &Model) -> Option<(Backend, String)> {
    if nvidia_installed {
        match (nvidia, needed_mib(model)) {
            (Some(c), Some(need)) if c.total_mib < need => {
                if vulkan {
                    return Some((Backend::Vulkan, format!("{} has {} MiB, {} needs about {need} MiB: too much for the card, so Vulkan on the graphics chip (shared memory)", c.name, c.total_mib, model.id)));
                }
                return Some((Backend::Cuda, format!("{} has {} MiB and {} needs about {need} MiB: it may not fit, CUDA is tried anyway (Vulkan is not installed)", c.name, c.total_mib, model.id)));
            }
            (Some(c), Some(need)) => return Some((Backend::Cuda, format!("{} has {} MiB, {} needs about {need} MiB: it fits", c.name, c.total_mib, model.id))),
            (Some(c), None) => return Some((Backend::Cuda, format!("{} has {} MiB; the size of {} is not known, CUDA is tried", c.name, c.total_mib, model.id))),
            (None, _) => return Some((Backend::Cuda, "the NVIDIA driver is installed; the card's memory is not known, CUDA is tried".into())),
        }
    }
    vulkan.then(|| (Backend::Vulkan, "only the Vulkan item is installed".into()))
}

/// The card out of the detail line the NVIDIA step keeps in its marker (`driver 595.99.02 · GeForce MX570 A, 4096 MiB · pods request ...`).
pub fn card_from_detail(detail: &str) -> Option<Card> {
    detail.split(" \u{b7} ").find_map(|part| {
        let (name, mem) = part.rsplit_once(", ")?;
        let mib = mem.trim().strip_suffix(" MiB")?.trim().parse::<u64>().ok()?;
        Some(Card { name: name.trim().to_string(), total_mib: mib })
    })
}

/// Which backend Lemonade's log says it started: the last line that names one, in either form Lemonade writes: the path
/// `llamacpp/<backend>/` (`llamacpp/cuda/llama-server`) or the sentence `Using LlamaCpp Backend: <backend>` (Lemonade 2026.42.1, KI-45702).
/// The Deployment variable `LEMONADE_LLAMACPP=<backend>` names nothing started (this Lemonade ignores it) and is not read.
pub fn backend_in_log(log: &str) -> Option<String> {
    fn word(rest: &str) -> Option<String> {
        let w: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        (!w.is_empty()).then_some(w)
    }
    log.lines().rev().find_map(|l| {
        let low = l.to_ascii_lowercase();
        if let Some(i) = low.find("using llamacpp backend:") {
            return word(low[i + "using llamacpp backend:".len()..].trim_start());
        }
        let i = low.find("llamacpp/")?;
        word(&low[i + "llamacpp/".len()..])
    })
}

fn json_headers() -> Vec<(String, String)> {
    vec![("Content-Type".into(), "application/json".into())]
}

pub(crate) fn call(up: &dyn Upstream, method: &str, url: &str, body: &str) -> Result<String, String> {
    let r = up.request(method, url, &json_headers(), body.as_bytes())?;
    let text = String::from_utf8_lossy(&r.body).into_owned();
    if r.status / 100 == 2 {
        Ok(text)
    } else {
        Err(format!("Lemonade answered HTTP {} to {method} {}: {}", r.status, url.rsplit_once("://").map(|x| x.1).unwrap_or(url).split_once('/').map(|x| format!("/{}", x.1)).unwrap_or_default(), text.chars().take(200).collect::<String>().trim()))
    }
}

const NS: &str = crate::gpu_workloads::NAMESPACE;

fn wait_for_api(env: &mut dyn StepEnv, up: &dyn Upstream, root: &str) -> Result<(), String> {
    env.rollout(NS, "lemonade", Duration::from_secs(900))?;
    for _ in 0..60 {
        if call(up, "GET", &format!("{root}/api/v1/health"), "").is_ok() {
            return Ok(());
        }
        env.sleep(Duration::from_secs(5));
    }
    Err("Lemonade does not answer on its API after 5 minutes".into())
}

/// One try of one backend: a load that names it (the one-time download happens here), the setting, an unload, a load without a name and a
/// look at Lemonade's log. `Ok`: the log says the backend.
fn try_backend(env: &mut dyn StepEnv, up: &dyn Upstream, root: &str, model: &Model, b: Backend) -> Result<(), String> {
    let w = b.word();
    if b == Backend::Cuda {
        env.say("  loading the model once with CUDA: Lemonade downloads its CUDA llama.cpp now (about 576 MB, one time only; this can take several minutes)");
    } else {
        env.say(&format!("  loading {} once with the {w} backend", model.id));
    }
    call(up, "POST", &format!("{root}/api/v1/load"), &serde_json::json!({ "model_name": model.id, "llamacpp_backend": w }).to_string()).map_err(|e| format!("the load with {w} failed: {e}"))?;
    env.say(&format!("  setting Lemonade's own backend to {w} (/internal/set), so every later load uses it"));
    call(up, "POST", &format!("{root}/internal/set"), &serde_json::json!({ "llamacpp": { "backend": w } }).to_string()).map_err(|e| format!("the setting was refused: {e}"))?;
    env.say("  check: unloading the model and loading it again without naming a backend");
    let _ = call(up, "POST", &format!("{root}/api/v1/unload"), "{}");
    call(up, "POST", &format!("{root}/api/v1/load"), &serde_json::json!({ "model_name": model.id }).to_string()).map_err(|e| format!("the check load failed: {e}"))?;
    let log = env.gpu().map(|g| g.kubectl(&["-n", NS, "logs", "deployment/lemonade", "--tail=400"]).combined()).unwrap_or_default();
    match backend_in_log(&log) {
        Some(seen) if seen == w => Ok(()),
        Some(seen) => Err(format!("Lemonade's log says it started llamacpp/{seen}, not {w}")),
        None => Err(format!("Lemonade's log does not name a llama.cpp backend after the check load (looked for llamacpp/{w})")),
    }
}

/// After a GPU item of the Store: set Lemonade's backend through its API and prove it. Says what it does; `Ok` is the plain sentence of what
/// was chosen. `card`: the NVIDIA card when the NVIDIA item is installed (`nvidia_installed`); `vulkan`: the Vulkan item is installed.
pub fn set_backend(env: &mut dyn StepEnv, nvidia_installed: bool, card: Option<Card>, vulkan: bool) -> Result<String, String> {
    if !nvidia_installed && !vulkan {
        return Ok("no GPU item is installed, Lemonade keeps its default backend".into());
    }
    let Some((root, up)) = env.gpu().and_then(|g| g.lemonade_upstream(Duration::from_secs(1800))) else {
        return Err("Lemonade cannot be reached from this step, so its backend was not set".into());
    };
    env.say("  waiting for Lemonade to answer after its restart");
    wait_for_api(env, &*up, &root)?;
    let list = call(&*up, "GET", &format!("{root}/api/v1/models"), "")?;
    let Some(model) = pick_model(&list) else {
        return Err("Lemonade has no downloaded chat model yet: download one in Settings, Models, then press Install of this item again (Lemonade stays on its default backend until then)".into());
    };
    let Some((first, why)) = choose(card.as_ref(), nvidia_installed, vulkan, &model) else {
        return Ok("no GPU item is installed, Lemonade keeps its default backend".into());
    };
    env.say(&format!("  backend choice: {}: {why}", first.word()));
    let mut tried = vec![first];
    let mut last_err = String::new();
    loop {
        let b = *tried.last().unwrap();
        match try_backend(env, &*up, &root, &model, b) {
            Ok(()) => {
                let said = format!("Lemonade runs models on {} ({}; checked in its log with {})", b.what(), b.word(), model.id);
                env.say(&format!("  {said}"));
                return Ok(said);
            }
            Err(e) => {
                env.say(&format!("  note: {} did not work: {e}", b.word()));
                last_err = e;
                if b == Backend::Cuda && vulkan && !tried.contains(&Backend::Vulkan) {
                    env.say("  trying Vulkan on the graphics chip instead");
                    tried.push(Backend::Vulkan);
                    continue;
                }
                break;
            }
        }
    }
    // leave Lemonade as it was found rather than on a backend that does not work
    let _ = call(&*up, "POST", &format!("{root}/internal/set"), &serde_json::json!({ "llamacpp": { "backend": "auto" } }).to_string());
    Err(format!("Lemonade's backend was not set ({last_err}); it keeps its default backend"))
}

/// Remove: put Lemonade's own setting back to the default (`auto`). Waits for the API after the restart the Deployment patch caused.
pub fn reset_backend(up: &dyn Upstream, root: &str, sleep: &mut dyn FnMut(Duration), tries: u32) -> Result<String, String> {
    for i in 0..tries.max(1) {
        if call(up, "GET", &format!("{root}/api/v1/health"), "").is_ok() {
            let _ = call(up, "POST", &format!("{root}/api/v1/unload"), "{}");
            call(up, "POST", &format!("{root}/internal/set"), &serde_json::json!({ "llamacpp": { "backend": "auto" } }).to_string())?;
            return Ok("Lemonade's own backend setting is back to the default (auto)".into());
        }
        if i + 1 < tries {
            sleep(Duration::from_secs(5));
        }
    }
    Err("Lemonade did not answer, so its backend setting was not reset (it is on its volume; install and remove again when Lemonade runs)".into())
}

#[cfg(test)]
#[path = "gpu_lemonade_backend_tests.rs"]
mod tests;
