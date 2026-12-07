//! The answer of the K8S tile's `kubectl` prompt for a developer namespace (F-K8S-33): what the core says to one command line.

use serde::{Deserialize, Serialize};

/// Where a command stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KubePromptStep {
    /// It ran (or was only a read): the text, cut when it was longer than the limit.
    Done { text: String, truncated: bool },
    /// A change waits for the person's answer on this screen: `words` names the exact command; answer with the number.
    Ask { id: u64, words: String },
    /// It was not run, and why (in plain words).
    Refused(String),
}

/// One read-only share of a folder of a developer volume claim (F-SHARE-15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KubeShareInfo {
    pub id: String,
    pub name: String,
    /// The developer namespace, the claim and the folder inside it.
    pub namespace: String,
    pub claim: String,
    pub folder: String,
    /// `link` (a secret address on the network) or `this machine`.
    pub access: String,
    pub urls: Vec<String>,
    /// When it switches itself off (0: never).
    pub until: i64,
    pub clients: usize,
    pub requests: u64,
}
