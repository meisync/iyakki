//! What a work host tells the master about itself (F-FLEET-37, F-FLEET-36): processors and memory from the core (`Os::sysinfo`, never a
//! file of this crate's own), whether a GPU is there, the images and models and tools it really has, and the versions of its layers
//! (`layer=version`, from the layer record of F-UPD-32). The master leases an item by these words, and a hello carries them.
//!
//! The words are the host's own claim: the master uses them only to fit an item, never as proof. Every list is cleaned here, because one
//! name the master's check refuses would refuse the whole hello and the host would never be given work.

use std::path::Path;

use iyakki_core_api::Os;
use iyakki_work_model::{HostCaps, MAX_LIST, MAX_NAME};

/// Plain words about one machine; [`MachineFacts::apply`] puts them into a host's [`HostCaps`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MachineFacts {
    pub cpus: u32,
    pub mem_mb: u64,
    pub gpu: bool,
    pub images: Vec<String>,
    pub tools: Vec<String>,
    pub models: Vec<String>,
    /// `layer=version`.
    pub layers: Vec<String>,
}

/// Names the master's check accepts, sorted, once each, at most as many as it takes.
fn clean(list: Vec<String>) -> Vec<String> {
    let mut v: Vec<String> = list.into_iter().filter(|s| !s.is_empty() && s.len() <= MAX_NAME && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':' | '='))).collect();
    v.sort();
    v.dedup();
    v.truncate(MAX_LIST);
    v
}

impl MachineFacts {
    /// Read the figures of this machine through the core; the lists are what the caller knows (the cluster's images, the installed tools).
    pub fn read(os: &dyn Os, gpu: bool, images: Vec<String>, tools: Vec<String>, models: Vec<String>, layers: Vec<String>) -> MachineFacts {
        let cpus = os.sysinfo().cpu_count().unwrap_or(1).max(1);
        let mem_mb = os.sysinfo().meminfo().map(|m| m.total_kb / 1024).unwrap_or(0);
        MachineFacts { cpus, mem_mb, gpu, images: clean(images), tools: clean(tools), models: clean(models), layers: clean(layers) }
    }

    /// Put the words into a host's caps (its slots stay as the person chose them; tools already named there stay).
    pub fn apply(&self, caps: &mut HostCaps) {
        caps.cpus = self.cpus;
        caps.mem_mb = self.mem_mb;
        caps.gpu = self.gpu;
        caps.images = clean(caps.images.iter().cloned().chain(self.images.iter().cloned()).collect());
        caps.tools = clean(caps.tools.iter().cloned().chain(self.tools.iter().cloned()).collect());
        caps.models = clean(caps.models.iter().cloned().chain(self.models.iter().cloned()).collect());
        caps.layers = clean(self.layers.clone());
    }
}

/// `layer=version` for every layer record now in force on the system at `root` with data volume `data` (the image's `layers.json` and the
/// records of the active patches). Empty when the system keeps no record.
pub fn layer_words(root: &Path, data: &Path) -> Vec<String> {
    crate::devmode::patch::effective_layers_at(root, data).map(|f| f.layers.iter().map(|l| format!("{}={}", l.layer, l.version)).collect()).unwrap_or_default()
}

#[cfg(test)]
#[path = "fleet_machine_tests.rs"]
mod tests;
