//! Where Lemonade's models live (the NVIDIA card or RAM) and when they leave memory (KI-50400, KI-50401; F-AI-21, F-AI-22).
//!
//! Found on a Legion Pro 5 with an RTX 4070 on 2026-12-20: after a restart of the computer the Lemonade container started 35.7 s into the
//! boot, 3.3 s before IYAKKI had written the NVIDIA CDI specs again and 17 s before the NVIDIA device plugin registered. The container had
//! no NVIDIA libraries, Lemonade still chose its `cuda` llama.cpp (it reads `/proc/driver/nvidia/gpus`) and said `"device": "gpu"` in its
//! health answer, and llama-server ran on 8 CPU threads with the whole model in RAM (7 GB, 12.8 tokens/s; 78.5 on the card). Nothing
//! unloaded a model either: Lemonade's own `auto_evict` is about memory pressure, not about time.
//!
//! This file holds the parts without a machine: reading Lemonade's answers, the decision to restart it once after a start, the idle
//! watch, and the sentences. `iyakki_agent::lemonade_residency` does the calls.

use crate::gpu_steps::Compute;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// "Keep the model loaded": how long a model stays in memory without use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeepLoaded {
    Min2,
    #[default]
    Min5,
    Min15,
    Always,
}

impl KeepLoaded {
    pub const ALL: [KeepLoaded; 4] = [KeepLoaded::Min2, KeepLoaded::Min5, KeepLoaded::Min15, KeepLoaded::Always];

    /// The word kept in the file and taken by the chat tool.
    pub fn word(self) -> &'static str {
        match self {
            KeepLoaded::Min2 => "2",
            KeepLoaded::Min5 => "5",
            KeepLoaded::Min15 => "15",
            KeepLoaded::Always => "always",
        }
    }

    /// The words of the setting.
    pub fn label(self) -> &'static str {
        match self {
            KeepLoaded::Min2 => "2 min",
            KeepLoaded::Min5 => "5 min",
            KeepLoaded::Min15 => "15 min",
            KeepLoaded::Always => "always",
        }
    }

    /// `2`, `2 min`, `5m`, `15 minutes`, `always`; anything else is `None` (no other number of minutes is offered).
    pub fn parse(s: &str) -> Option<KeepLoaded> {
        let t = s.trim().to_ascii_lowercase();
        if t == "always" {
            return Some(KeepLoaded::Always);
        }
        let n = t.trim_end_matches("minutes").trim_end_matches("minute").trim_end_matches("min").trim_end_matches('m').trim();
        match n {
            "2" => Some(KeepLoaded::Min2),
            "5" => Some(KeepLoaded::Min5),
            "15" => Some(KeepLoaded::Min15),
            _ => None,
        }
    }

    /// Seconds without use after which a model is unloaded; `None`: never.
    pub fn idle_secs(self) -> Option<u64> {
        match self {
            KeepLoaded::Min2 => Some(120),
            KeepLoaded::Min5 => Some(300),
            KeepLoaded::Min15 => Some(900),
            KeepLoaded::Always => None,
        }
    }

    /// The choice after this one, round the four (the Settings row steps through them).
    pub fn next(self) -> KeepLoaded {
        let i = KeepLoaded::ALL.iter().position(|k| *k == self).unwrap_or(0);
        KeepLoaded::ALL[(i + 1) % KeepLoaded::ALL.len()]
    }

    /// What the setting means, in one sentence.
    pub fn sentence(self) -> String {
        match self.idle_secs() {
            Some(_) => format!("A model leaves memory after {} without use and loads again by itself on the next use.", self.label()),
            None => "Models stay in memory until they are unloaded by hand.".into(),
        }
    }
}

fn keep_file(data: &Path) -> std::path::PathBuf {
    data.join("lemonade-keep-loaded")
}

/// The person's choice (a file on the data volume); with none made, or an unreadable one, it is 5 minutes.
pub fn keep_loaded(data: &Path) -> KeepLoaded {
    std::fs::read_to_string(keep_file(data)).ok().and_then(|t| KeepLoaded::parse(&t)).unwrap_or_default()
}

/// Keep the choice.
pub fn set_keep_loaded(data: &Path, k: KeepLoaded) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    std::fs::write(keep_file(data), format!("{}\n", k.word())).map_err(|e| e.to_string())
}

/// One model in Lemonade's memory, from its health answer (`all_models_loaded`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub name: String,
    /// Lemonade's type word: `llm`, `transcription`, `tts`, `embedding`...
    pub kind: String,
    /// What Lemonade SAYS: `gpu` or `cpu`. For the CUDA backend it is only true when the card was reached ([`reached_card`]).
    pub device: String,
    /// The backend of the server program it started (`cuda`, `vulkan`, `cpu`, `rocm`), from its command line.
    pub backend: Option<String>,
    /// Lemonade's own clock value of the last use (it only has to change when the model is used).
    pub last_use: Option<u64>,
    pub busy: bool,
}

/// The backend folder in `.../bin/llamacpp/cuda/llama-server`.
fn backend_of(program: &str) -> Option<String> {
    let mut parts = program.rsplit('/');
    parts.next()?;
    let b = parts.next()?;
    matches!(b, "cuda" | "vulkan" | "cpu" | "rocm" | "metal" | "system").then(|| b.to_string())
}

/// The loaded models of a health answer (`GET /api/v1/health`).
pub fn parse_loaded(health: &Value) -> Vec<Loaded> {
    let Some(a) = health.get("all_models_loaded").and_then(Value::as_array) else { return vec![] };
    a.iter()
        .filter_map(|m| {
            let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let b = |k: &str| m.get(k).and_then(Value::as_bool).unwrap_or(false);
            let name = s("model_name");
            (!name.is_empty()).then(|| Loaded {
                name,
                kind: s("type"),
                device: s("device"),
                backend: m.get("launch_command").and_then(Value::as_array).and_then(|c| c.first()).and_then(Value::as_str).and_then(backend_of),
                last_use: m.get("last_use").and_then(Value::as_u64),
                busy: b("is_busy") || b("is_streaming"),
            })
        })
        .collect()
}

/// Remembers, per loaded model, since when it has not been used (by this computer's clock: Lemonade's `last_use` is only compared with itself).
#[derive(Debug, Default)]
pub struct IdleWatch {
    seen: BTreeMap<String, (Option<u64>, u64)>,
}

impl IdleWatch {
    /// One look at the loaded models at `now` (seconds of any steady clock). Returns the models to unload: not busy and not used for the
    /// chosen time. A model seen for the first time, used since the last look, or busy, starts its time again. With `Always` nothing is
    /// returned, but the times are kept, so a later change of the setting counts the real idle time.
    pub fn tick(&mut self, now: u64, loaded: &[Loaded], keep: KeepLoaded) -> Vec<String> {
        self.seen.retain(|name, _| loaded.iter().any(|m| &m.name == name));
        let mut out = Vec::new();
        for m in loaded {
            let since = match self.seen.get(&m.name) {
                Some((last, since)) if *last == m.last_use && !m.busy => *since,
                _ => now,
            };
            self.seen.insert(m.name.clone(), (m.last_use, since));
            if let Some(limit) = keep.idle_secs() {
                if !m.busy && now.saturating_sub(since) >= limit {
                    out.push(m.name.clone());
                }
            }
        }
        for name in &out {
            self.seen.remove(name);
        }
        out
    }
}

/// An NVIDIA card as Lemonade's `GET /api/v1/system-info` lists it. `vram_mib` is there only when Lemonade could ask the driver (NVML);
/// from `/proc/driver/nvidia/gpus` alone it knows the name and nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub vram_mib: Option<u64>,
}

/// The NVIDIA cards of a system-info answer.
pub fn nvidia_cards(info: &Value) -> Vec<Card> {
    let Some(a) = info.get("devices").and_then(|d| d.get("nvidia_gpu")).and_then(Value::as_array) else { return vec![] };
    a.iter()
        .filter(|c| c.get("available").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|c| {
            let name = c.get("name").and_then(Value::as_str)?.to_string();
            let vram_mib = c.get("vram_gb").and_then(Value::as_f64).filter(|g| *g > 0.0).map(|g| (g * 1024.0).round() as u64);
            Some(Card { name, vram_mib })
        })
        .collect()
}

/// Did Lemonade reach the NVIDIA card's driver? `None`: it lists no NVIDIA card at all. `Some(false)`: it lists one by name only (the
/// container has no NVIDIA libraries: CUDA cannot work there, whatever its health answer says). `Some(true)`: it read the card's memory.
pub fn reached_card(info: &Value) -> Option<bool> {
    let cards = nvidia_cards(info);
    (!cards.is_empty()).then(|| cards.iter().any(|c| c.vram_mib.is_some()))
}

/// What to do about Lemonade once it answers after a start of the computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AfterStart {
    /// Nothing to check, and why.
    Nothing(String),
    /// It reaches the card.
    Fine(String),
    /// Restart it once, and why.
    Restart(String),
}

/// The decision. `nvidia_installed`: the Store's NVIDIA item is installed on this computer and the computer has the card.
pub fn after_start(compute: Compute, nvidia_installed: bool, info: &Value) -> AfterStart {
    if !nvidia_installed {
        return AfterStart::Nothing("the NVIDIA GPU driver is not installed on this computer".into());
    }
    if compute == Compute::Cpu {
        return AfterStart::Nothing("Lemonade is set to run on the CPU".into());
    }
    let cards = nvidia_cards(info);
    match (reached_card(info), cards.first()) {
        (Some(true), Some(c)) => AfterStart::Fine(format!("Lemonade reaches {}{}", c.name, cards.iter().find_map(|c| c.vram_mib).map(|m| format!(" ({})", gb(m))).unwrap_or_default())),
        (Some(false), Some(c)) => AfterStart::Restart(format!("Lemonade sees {} but not its driver (it started before the NVIDIA device plugin was ready), so its models would run on the CPU and fill the RAM", c.name)),
        _ => AfterStart::Restart("Lemonade does not see the NVIDIA card (it started before the driver was loaded), so its models would run on the CPU and fill the RAM".into()),
    }
}

/// `3379` MiB as "3.3 GB".
pub fn gb(mib: u64) -> String {
    format!("{:.1} GB", mib as f64 / 1024.0)
}

/// Where one loaded model lives, for the Models page and the chat tool: "on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB"
/// or "in RAM: about 3.3 GB". `size_mib`: the model's files (Lemonade does not say what a model really takes, so it is "about").
pub fn where_line(m: &Loaded, size_mib: Option<u64>, cards: &[Card]) -> String {
    let about = size_mib.map(|s| format!("about {}", gb(s)));
    let ram = |why: &str| match &about {
        Some(a) => format!("in RAM: {a}{why}"),
        None => format!("in RAM{why}"),
    };
    let on_gpu = m.device.eq_ignore_ascii_case("gpu");
    match (on_gpu, m.backend.as_deref()) {
        (true, Some("cuda")) => match cards.iter().find(|c| c.vram_mib.is_some()) {
            Some(c) => {
                let total = gb(c.vram_mib.unwrap_or(0));
                match &about {
                    Some(a) => format!("on GPU: {}, {a} of {total}", c.name),
                    None => format!("on GPU: {} ({total})", c.name),
                }
            }
            None => ram(" (Lemonade chose CUDA but did not reach the NVIDIA card, so it runs on the CPU; restart Lemonade)"),
        },
        (true, Some(b)) => match &about {
            Some(a) => format!("on GPU ({b}, memory shared with the system): {a}"),
            None => format!("on GPU ({b}, memory shared with the system)"),
        },
        (true, None) => match &about {
            Some(a) => format!("on GPU: {a}"),
            None => "on GPU".into(),
        },
        (false, _) => ram(""),
    }
}

/// Does a model fit on the card?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Whole,
    /// About this many percent go on the card; the rest stays in RAM.
    Part(u8),
    Unknown,
}

/// The estimate and its sentence. The model's files plus 200 MiB for the context are compared with the card's memory (its total: Lemonade
/// does not say what is free). Lemonade's llama.cpp puts as many layers on the card as fit by itself; this only says what to expect.
pub fn fit(model: &str, size_mib: Option<u64>, card: &Card) -> (Fit, String) {
    match (size_mib, card.vram_mib) {
        (Some(size), Some(vram)) => {
            let need = size + 200;
            if need <= vram {
                (Fit::Whole, format!("{model} needs about {} and {} has {}: it fits on the card", gb(need), card.name, gb(vram)))
            } else {
                let pct = (vram * 100 / need).min(99) as u8;
                (Fit::Part(pct), format!("{model} needs about {} and {} has {}: about {pct}% goes on the card, the rest stays in RAM and answers are slower", gb(need), card.name, gb(vram)))
            }
        }
        _ => (Fit::Unknown, format!("the size of {model} or the memory of {} is not known, so it cannot be said whether it fits", card.name)),
    }
}

/// One line per loaded model: "Qwen3-VL-4B (llm) is on GPU: NVIDIA ..., about 3.3 GB of 8.0 GB." (the Settings page and the status tool).
pub fn model_lines(loaded: &[Loaded], sizes: &BTreeMap<String, u64>, cards: &[Card]) -> Vec<String> {
    loaded.iter().map(|m| format!("{} ({}) is {}.", m.name, if m.kind.is_empty() { "model" } else { &m.kind }, where_line(m, sizes.get(&m.name).copied(), cards))).collect()
}

/// The answer of the status tool: every loaded model with where it lives, then the setting.
pub fn status_text(loaded: &[Loaded], sizes: &BTreeMap<String, u64>, cards: &[Card], keep: KeepLoaded) -> String {
    let mut out = if loaded.is_empty() {
        "No model is loaded in Lemonade: it uses no memory for models now.".to_string()
    } else {
        model_lines(loaded, sizes, cards).join("\n")
    };
    out.push_str(&format!("\nKeep the model loaded: {}. {}", keep.label(), keep.sentence()));
    out
}

#[cfg(test)]
#[path = "lemonade_residency_tests.rs"]
mod tests;
